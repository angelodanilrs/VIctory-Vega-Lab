#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use victory_hle::{HleResolver, HostPolicy};
use victory_loader::{UnimplementedPolicy, prepare};
use victory_pe::ImportSymbol;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::{
    Common::{DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_UNKNOWN},
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIFactory4,
};
use windows::core::Interface;

static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());

struct EnvRestore(Vec<(&'static str, Option<std::ffi::OsString>)>);

impl EnvRestore {
    fn capture(names: &[&'static str]) -> Self {
        Self(
            names
                .iter()
                .map(|&name| (name, std::env::var_os(name)))
                .collect(),
        )
    }
}

impl Drop for EnvRestore {
    fn drop(&mut self) {
        for (name, value) in self.0.drain(..) {
            unsafe {
                if let Some(value) = value {
                    std::env::set_var(name, value);
                } else {
                    std::env::remove_var(name);
                }
            }
        }
    }
}

fn d3d12_messages(device: &ID3D12Device) -> String {
    let Ok(queue) = device.cast::<ID3D12InfoQueue>() else {
        return "ID3D12InfoQueue unavailable".to_owned();
    };
    let mut messages = Vec::new();
    unsafe {
        for index in 0..queue.GetNumStoredMessages() {
            let mut size = 0usize;
            if queue.GetMessage(index, None, &mut size).is_err() {
                continue;
            }
            let mut storage = vec![0u64; size.div_ceil(8)];
            let message = storage.as_mut_ptr().cast::<D3D12_MESSAGE>();
            if queue.GetMessage(index, Some(message), &mut size).is_ok() {
                let message = &*message;
                if message.Severity.0 <= D3D12_MESSAGE_SEVERITY_ERROR.0 {
                    let bytes = std::slice::from_raw_parts(
                        message.pDescription,
                        message.DescriptionByteLength.saturating_sub(1),
                    );
                    messages.push(String::from_utf8_lossy(bytes).into_owned());
                }
            }
        }
    }
    messages.join(" | ")
}

fn locate_dxc() -> PathBuf {
    std::fs::read_dir("C:/Program Files (x86)/Windows Kits/10/bin")
        .expect("Windows SDK bin directory")
        .flatten()
        .map(|entry| entry.path().join("x64/dxc.exe"))
        .filter(|path| path.is_file())
        .max()
        .expect("DXC from Windows SDK")
}

fn compile_hlsl_control() -> Vec<u8> {
    let source = r#"
#define RS "RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED | SAMPLER_HEAP_DIRECTLY_INDEXED), RootConstants(num32BitConstants=5, b0)"
cbuffer Params : register(b0) {
    uint value;
    uint pad0;
    uint pad1;
    uint pad2;
    uint outputIndex;
};
[RootSignature(RS)]
[numthreads(1, 1, 1)]
void main() {
    RWByteAddressBuffer output = ResourceDescriptorHeap[outputIndex];
    output.Store(0, value);
}
"#;
    let dir = tempfile::tempdir().expect("temporary HLSL control directory");
    let source_path = dir.path().join("control.hlsl");
    let output_path = dir.path().join("control.dxil");
    std::fs::write(&source_path, source).expect("write HLSL control source");
    let output = Command::new(locate_dxc())
        .args(["-nologo", "-E", "main", "-T", "cs_6_6", "-Fo"])
        .arg(&output_path)
        .arg(&source_path)
        .output()
        .expect("launch Windows SDK DXC");
    assert!(
        output.status.success(),
        "DXC failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::read(output_path).expect("read compiled HLSL control DXIL")
}

fn raw_twin_base_from_dxil(dxil: &[u8]) -> u32 {
    let dir = tempfile::tempdir().expect("temporary DXIL inspection directory");
    let path = dir.path().join("translated.dxil");
    std::fs::write(&path, dxil).expect("write translator DXIL for inspection");
    let output = Command::new(locate_dxc())
        .arg("-dumpbin")
        .arg(&path)
        .output()
        .expect("run DXC disassembler");
    assert!(
        output.status.success(),
        "DXC disassembly failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    if text.contains("0x200000") || text.contains("2097152") {
        1 << 21
    } else {
        0
    }
}

fn enable_d3d12_diagnostics() {
    unsafe {
        let mut debug: Option<ID3D12Debug> = None;
        if D3D12GetDebugInterface(&mut debug).is_ok()
            && let Some(debug) = debug
        {
            debug.EnableDebugLayer();
        }
        let mut dred: Option<ID3D12DeviceRemovedExtendedDataSettings> = None;
        if D3D12GetDebugInterface(&mut dred).is_ok()
            && let Some(dred) = dred
        {
            dred.SetAutoBreadcrumbsEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
            dred.SetPageFaultEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
        }
    }
}

// Keep the fixture's shader, dispatch, output, and descriptor inputs explicit;
// grouping these would hide the contract being exercised by this test harness.
#[allow(clippy::too_many_arguments)]
fn dispatch_compute_raw_uav(
    device: &ID3D12Device,
    dxil: &[u8],
    constants: [u32; 5],
    groups: [u32; 3],
    output_words: usize,
    descriptor_index: u32,
    input_words: Option<&[u32]>,
    structured_input: bool,
) -> Vec<u32> {
    // Mirrors the FSSM fixture: five user-data dwords at b0; dword 4
    // selects descriptor heap view zero for the raw UAV.
    let parameter = D3D12_ROOT_PARAMETER1 {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
        Anonymous: D3D12_ROOT_PARAMETER1_0 {
            Constants: D3D12_ROOT_CONSTANTS {
                ShaderRegister: 0,
                RegisterSpace: 0,
                Num32BitValues: 5,
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let root_desc = D3D12_VERSIONED_ROOT_SIGNATURE_DESC {
        Version: D3D_ROOT_SIGNATURE_VERSION_1_1,
        Anonymous: D3D12_VERSIONED_ROOT_SIGNATURE_DESC_0 {
            Desc_1_1: D3D12_ROOT_SIGNATURE_DESC1 {
                NumParameters: 1,
                pParameters: &parameter,
                Flags: D3D12_ROOT_SIGNATURE_FLAG_CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED
                    | D3D12_ROOT_SIGNATURE_FLAG_SAMPLER_HEAP_DIRECTLY_INDEXED,
                ..Default::default()
            },
        },
    };
    let mut blob = None;
    unsafe { D3D12SerializeVersionedRootSignature(&root_desc, &mut blob, None) }
        .expect("serialize fixture root signature");
    let blob = blob.expect("fixture root signature blob");
    let root_bytes = unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
    };
    let root: ID3D12RootSignature = unsafe { device.CreateRootSignature(0, root_bytes) }
        .expect("create fixture root signature");
    let mut pso_desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
        pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
        CS: D3D12_SHADER_BYTECODE {
            pShaderBytecode: dxil.as_ptr().cast(),
            BytecodeLength: dxil.len(),
        },
        ..Default::default()
    };
    let pso: ID3D12PipelineState = unsafe { device.CreateComputePipelineState(&pso_desc) }
        .expect("create compute PSO from supplied DXIL");
    unsafe { std::mem::ManuallyDrop::drop(&mut pso_desc.pRootSignature) };

    let output_desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: (output_words * 4) as u64,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let mut output = None;
    unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_DEFAULT,
                ..Default::default()
            },
            D3D12_HEAP_FLAG_NONE,
            &output_desc,
            D3D12_RESOURCE_STATE_COMMON,
            None,
            &mut output,
        )
    }
    .expect("allocate default-heap UAV");
    let output: ID3D12Resource = output.expect("default-heap UAV resource");
    let input_resources = input_words.map(|words| {
        let desc = D3D12_RESOURCE_DESC {
            Flags: D3D12_RESOURCE_FLAG_NONE,
            Width: (words.len() * 4) as u64,
            ..output_desc
        };
        let mut input = None;
        unsafe {
            device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_DEFAULT,
                    ..Default::default()
                },
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_COMMON,
                None,
                &mut input,
            )
        }
        .expect("allocate default-heap raw SRV");
        let input: ID3D12Resource = input.expect("raw SRV resource");
        let mut upload = None;
        unsafe {
            device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_UPLOAD,
                    ..Default::default()
                },
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_GENERIC_READ,
                None,
                &mut upload,
            )
        }
        .expect("allocate raw SRV upload data");
        let upload: ID3D12Resource = upload.expect("raw SRV upload resource");
        let mut pointer = std::ptr::null_mut();
        unsafe { upload.Map(0, None, Some(&mut pointer)) }.expect("map raw SRV upload");
        for (index, word) in words.iter().enumerate() {
            unsafe { pointer.cast::<u32>().add(index).write_unaligned(*word) };
        }
        unsafe { upload.Unmap(0, None) };
        (input, upload, words.len())
    });
    let views: ID3D12DescriptorHeap = unsafe {
        device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: descriptor_index + 1 + u32::from(input_resources.is_some()),
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            ..Default::default()
        })
    }
    .expect("create shader-visible UAV heap");
    let samplers: ID3D12DescriptorHeap = unsafe {
        device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER,
            NumDescriptors: 1,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            ..Default::default()
        })
    }
    .expect("create shader-visible sampler heap");
    let descriptor_stride = unsafe {
        device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize
    };
    if let Some((input, _, input_len)) = &input_resources {
        let mut srv_handle = unsafe { views.GetCPUDescriptorHandleForHeapStart() };
        srv_handle.ptr += descriptor_index as usize * descriptor_stride;
        let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: if structured_input {
                DXGI_FORMAT_UNKNOWN
            } else {
                DXGI_FORMAT_R32_TYPELESS
            },
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_SRV {
                    NumElements: *input_len as u32,
                    StructureByteStride: if structured_input { 4 } else { 0 },
                    Flags: if structured_input {
                        D3D12_BUFFER_SRV_FLAG_NONE
                    } else {
                        D3D12_BUFFER_SRV_FLAG_RAW
                    },
                    ..Default::default()
                },
            },
        };
        unsafe { device.CreateShaderResourceView(input, Some(&srv), srv_handle) };
    }
    let uav = D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: DXGI_FORMAT_R32_TYPELESS,
        ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_UAV {
                NumElements: output_words as u32,
                Flags: D3D12_BUFFER_UAV_FLAG_RAW,
                ..Default::default()
            },
        },
    };
    let mut uav_handle = unsafe { views.GetCPUDescriptorHandleForHeapStart() };
    uav_handle.ptr +=
        (descriptor_index as usize + usize::from(input_resources.is_some())) * descriptor_stride;
    unsafe {
        device.CreateUnorderedAccessView(&output, None, Some(&uav), uav_handle);
    }
    let readback_desc = D3D12_RESOURCE_DESC {
        Flags: D3D12_RESOURCE_FLAG_NONE,
        ..output_desc
    };
    let mut readback = None;
    unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_READBACK,
                ..Default::default()
            },
            D3D12_HEAP_FLAG_NONE,
            &readback_desc,
            D3D12_RESOURCE_STATE_COPY_DEST,
            None,
            &mut readback,
        )
    }
    .expect("allocate readback buffer");
    let readback: ID3D12Resource = readback.expect("readback resource");
    let upload_desc = D3D12_RESOURCE_DESC {
        Flags: D3D12_RESOURCE_FLAG_NONE,
        ..output_desc
    };
    let mut upload = None;
    unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_UPLOAD,
                ..Default::default()
            },
            D3D12_HEAP_FLAG_NONE,
            &upload_desc,
            D3D12_RESOURCE_STATE_GENERIC_READ,
            None,
            &mut upload,
        )
    }
    .expect("allocate upload initialization buffer");
    let upload: ID3D12Resource = upload.expect("upload initialization buffer");
    let mut upload_ptr = std::ptr::null_mut();
    unsafe { upload.Map(0, None, Some(&mut upload_ptr)) }
        .expect("map upload initialization buffer");
    for index in 0..output_words {
        unsafe {
            upload_ptr
                .cast::<u32>()
                .add(index)
                .write_unaligned(0xDEAD_BEEF)
        };
    }
    unsafe { upload.Unmap(0, None) };
    let queue: ID3D12CommandQueue = unsafe {
        device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
            Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
            ..Default::default()
        })
    }
    .expect("create direct queue");
    let allocator: ID3D12CommandAllocator =
        unsafe { device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT) }
            .expect("create command allocator");
    let list: ID3D12GraphicsCommandList =
        unsafe { device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, &pso) }
            .expect("create command list");
    unsafe {
        list.CopyBufferRegion(&output, 0, &upload, 0, (output_words * 4) as u64);
        if let Some((input, input_upload, input_len)) = &input_resources {
            list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                        pResource: std::mem::transmute_copy(input),
                        Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                        StateBefore: D3D12_RESOURCE_STATE_COMMON,
                        StateAfter: D3D12_RESOURCE_STATE_COPY_DEST,
                    }),
                },
                ..Default::default()
            }]);
            list.CopyBufferRegion(input, 0, input_upload, 0, (*input_len * 4) as u64);
            list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                        pResource: std::mem::transmute_copy(input),
                        Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                        StateBefore: D3D12_RESOURCE_STATE_COPY_DEST,
                        StateAfter: D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                    }),
                },
                ..Default::default()
            }]);
        }
        list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                    pResource: std::mem::transmute_copy(&output),
                    Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                    StateBefore: D3D12_RESOURCE_STATE_COPY_DEST,
                    StateAfter: D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                }),
            },
            ..Default::default()
        }]);
        // Directly indexed root-signature flags require their heaps bound
        // before SetComputeRootSignature. Keep both local COM references
        // alive until the queue fence completes; SetDescriptorHeaps does not
        // extend the caller's ownership lifetime.
        list.SetDescriptorHeaps(&[Some(views.clone()), Some(samplers.clone())]);
        list.SetComputeRootSignature(&root);
        list.SetPipelineState(&pso);
        list.SetComputeRoot32BitConstants(0, constants.len() as u32, constants.as_ptr().cast(), 0);
        list.Dispatch(groups[0], groups[1], groups[2]);
        list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                    pResource: std::mem::transmute_copy(&output),
                    Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                    StateBefore: D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    StateAfter: D3D12_RESOURCE_STATE_COPY_SOURCE,
                }),
            },
            ..Default::default()
        }]);
        list.CopyBufferRegion(&readback, 0, &output, 0, (output_words * 4) as u64);
        list.Close().expect("close translated compute list");
    }
    let fence: ID3D12Fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }
        .expect("create completion fence before submission");
    unsafe { queue.ExecuteCommandLists(&[Some(list.cast().expect("command-list interface"))]) };
    unsafe { queue.Signal(&fence, 1) }.expect("signal completion fence");
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let completed = unsafe { fence.GetCompletedValue() };
        if completed == u64::MAX {
            let removed = unsafe { device.GetDeviceRemovedReason() };
            panic!(
                "translated compute submission removed the device: {removed:?}; D3D12 messages: {}",
                d3d12_messages(device)
            );
        }
        if completed >= 1 {
            break;
        }
        if let Err(removed) = unsafe { device.GetDeviceRemovedReason() } {
            panic!(
                "translated compute submission removed the device: {removed}; D3D12 messages: {}",
                d3d12_messages(device)
            );
        }
        assert!(
            Instant::now() < deadline,
            "bounded D3D12 readback timed out; D3D12 messages: {}",
            d3d12_messages(device)
        );
        std::thread::yield_now();
    }
    let mut mapped = std::ptr::null_mut();
    unsafe { readback.Map(0, None, Some(&mut mapped)) }.expect("map output readback");
    let actual = (0..output_words)
        .map(|index| unsafe { mapped.cast::<u32>().add(index).read_unaligned() })
        .collect();
    unsafe { readback.Unmap(0, None) };
    let messages = d3d12_messages(device);
    if !messages.is_empty() {
        eprintln!("D3D12 debug messages after successful compute/readback: {messages}");
    }
    assert!(
        messages.is_empty(),
        "D3D12 debug warnings or errors: {messages}"
    );
    actual
}

#[test]
fn hlsl_control_writes_root_constant_to_raw_uav_on_warp() {
    let _gpu = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    enable_d3d12_diagnostics();
    let factory: IDXGIFactory4 = unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }
        .expect("create DXGI factory for WARP control");
    let adapter: IDXGIAdapter = unsafe { factory.EnumWarpAdapter() }.expect("select WARP");
    let mut device = None;
    unsafe { D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device) }
        .expect("create WARP control device");
    let device: ID3D12Device = device.expect("WARP control device");
    let dxil = compile_hlsl_control();
    let actual = dispatch_compute_raw_uav(
        &device,
        &dxil,
        [42, 0, 0, 0, 0],
        [1, 1, 1],
        1,
        0,
        None,
        false,
    );
    assert_eq!(actual, [42], "HLSL control raw-UAV output on WARP");
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn build_application_fixture(shader_variant: &str) -> (PathBuf, PathBuf) {
    let manifest = workspace_root().join("tests/fixtures/hle-probe/Cargo.toml");
    let target = PathBuf::from(std::env::var_os("CARGO_TARGET_DIR").expect("shared Cargo target"))
        .join("phase962-application-fixture");
    let status = Command::new(env!("CARGO"))
        .args(["build", "--offline", "--manifest-path"])
        .arg(&manifest)
        .args(["--bin", "hle-probe", "--target-dir"])
        .arg(&target)
        .env("CARGO_INCREMENTAL", "0")
        .env("PHASE962_SHADER", shader_variant)
        .status()
        .expect("start fixture build");
    assert!(
        status.success(),
        "original application fixture build failed"
    );
    let executable = target.join("debug/hle-probe.exe");
    assert!(
        executable.is_file(),
        "fixture executable missing: {executable:?}"
    );
    let shader_dir = std::fs::read_dir(target.join("debug/build"))
        .expect("fixture Cargo build output")
        .flatten()
        .map(|entry| entry.path().join("out/console_compute_fixture.dxbc"))
        .find(|path| path.is_file())
        .expect("build-authored DXBC/FSSM shader fixture");
    (executable, shader_dir.parent().unwrap().to_owned())
}

fn build_mesh_group_fixture(
    visibility_mask: u32,
    descriptor_base: u32,
    descriptor_capacity: u32,
    cull_mode: &str,
    frustum_case: &str,
    frustum_predicates: u32,
) -> (PathBuf, PathBuf) {
    let manifest = workspace_root().join("tests/fixtures/hle-probe/Cargo.toml");
    let target = PathBuf::from(std::env::var_os("CARGO_TARGET_DIR").expect("shared Cargo target"))
        .join("phase1032a-application-fixture");
    let status = Command::new(env!("CARGO"))
        .args(["build", "--offline", "--manifest-path"])
        .arg(&manifest)
        .args(["--bin", "hle-probe", "--target-dir"])
        .arg(&target)
        .env("CARGO_INCREMENTAL", "0")
        .env("PHASE962_SHADER", "constant")
        .env("PHASE1032A_WORKLOAD", "group_id")
        .env("PHASE1032A_VISIBILITY_MASK", visibility_mask.to_string())
        .env("PHASE1032A_CULL_MODE", cull_mode)
        .env("PHASE1032A_FRUSTUM_CASE", frustum_case)
        .env(
            "PHASE1032A_FRUSTUM_PREDICATES",
            frustum_predicates.to_string(),
        )
        .env("PHASE1032A_DESCRIPTOR_BASE", descriptor_base.to_string())
        .env(
            "PHASE1032A_DESCRIPTOR_CAPACITY",
            descriptor_capacity.to_string(),
        )
        .status()
        .expect("start mesh group-id PE fixture build");
    assert!(status.success(), "mesh group-id PE fixture build failed");
    let executable = target.join("debug/hle-probe.exe");
    assert!(
        executable.is_file(),
        "fixture executable missing: {executable:?}"
    );
    let variant = if cull_mode == "frustum" {
        format!("frustum-{frustum_case}-predicates-{frustum_predicates:02x}")
    } else if cull_mode == "unconditional" {
        "unconditional".to_owned()
    } else {
        format!("flags-{visibility_mask:02x}")
    };
    let fixture_identity = format!(
        "phase1032a-v1|{variant}|mask={visibility_mask:02x}|base={descriptor_base}|capacity={descriptor_capacity}"
    );
    let build_dirs = std::fs::read_dir(target.join("debug/build"))
        .expect("fixture Cargo build output")
        .flatten()
        .map(|entry| entry.path().join("out"))
        .filter(|out| {
            std::fs::read_to_string(out.join("phase1032a_fixture.identity"))
                .is_ok_and(|value| value == fixture_identity)
        })
        .collect::<Vec<_>>();
    assert!(
        !build_dirs.is_empty(),
        "no fixture OUT_DIR has identity {fixture_identity}"
    );
    let shader_dir = build_dirs[0].clone();
    let selected_shader = std::fs::read(shader_dir.join("phase1032a_group_id_mesh.dxbc"))
        .expect("read selected fixture shader");
    let selected_positions = std::fs::read(shader_dir.join("phase1032a_positions.bin"))
        .expect("read selected fixture resources");
    for candidate in &build_dirs[1..] {
        assert_eq!(
            std::fs::read(candidate.join("phase1032a_group_id_mesh.dxbc"))
                .expect("read duplicate fixture shader"),
            selected_shader,
            "same-identity fixture OUT_DIRs have different shaders"
        );
        assert_eq!(
            std::fs::read(candidate.join("phase1032a_positions.bin"))
                .expect("read duplicate fixture resources"),
            selected_positions,
            "same-identity fixture OUT_DIRs have different input data"
        );
    }
    assert!(
        shader_dir.join("phase1032a_group_id_mesh.dxbc").is_file(),
        "build-authored mesh group-id DXBC/FSSM shader missing for {fixture_identity}"
    );
    let pe = std::fs::read(&executable).expect("read built fixture PE for identity check");
    eprintln!(
        "Phase 10.3.2A fixture selected: identity={fixture_identity}, executable={executable:?}, bytes={}",
        pe.len()
    );
    assert!(
        pe.windows(fixture_identity.len())
            .any(|window| window == fixture_identity.as_bytes()),
        "built PE does not embed selected fixture identity {fixture_identity}; executable={executable:?}"
    );
    let cfg_identity = if cull_mode == "frustum" {
        b"phase1032a-cfg-frustum-v1".as_slice()
    } else if cull_mode == "unconditional" {
        b"phase1032a-unconditional-v1".as_slice()
    } else {
        b"phase1032a-cfg-flags-v1".as_slice()
    };
    assert!(
        pe.windows(cfg_identity.len())
            .any(|window| window == cfg_identity),
        "PE's compiled cfg does not match requested fixture {fixture_identity}; executable={executable:?}"
    );
    (executable, shader_dir)
}

fn run_application_pe(executable: &Path) -> u32 {
    let original = std::fs::read(executable).expect("read fixture PE");
    let prepared = prepare(&original).expect("prepare fixture PE");
    assert_eq!(prepared.info.machine, 0x8664, "fixture PE architecture");
    assert_ne!(prepared.info.entry_rva, 0, "fixture PE entry point");
    assert!(prepared.info.imports.iter().any(|module| {
        module.dll.eq_ignore_ascii_case("d3d12_xs.dll")
            && module.entries.iter().any(|entry| {
                matches!(&entry.symbol, ImportSymbol::Name { name, .. } if name == "D3D12XboxCreateDevice")
            })
    }));

    let image_dir = tempfile::tempdir().expect("fixture image mapping directory");
    let image = std::sync::Arc::new(
        victory_loader::load(&prepared, image_dir.path()).expect("map fixture image"),
    );
    let resolver = HleResolver::new(HostPolicy::default());
    let report = image
        .bind_imports(&resolver, UnimplementedPolicy::Trap)
        .expect("bind fixture imports with production HLE resolver");
    assert_eq!(report.hle, 1, "D3D12.X device import resolves through HLE");
    assert!(
        report.missing.is_empty(),
        "unresolved imports: {:?}",
        report.missing
    );
    let result = unsafe { image.clone().spawn_main(Vec::new()) }
        .expect("start fixture PE")
        .join()
        .expect("fixture thread join")
        .expect("fixture entry");
    unsafe { image.detach() };
    result
}

#[test]
#[cfg(feature = "diagnostics")]
fn application_mesh_stage_group_id_selects_distinct_resource_geometry_on_warp() {
    let _gpu = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _env = EnvRestore::capture(&[
        "VICTORY_D3D12_DEBUG",
        "VICTORY_D3D12_DRED",
        "VICTORY_D3D12_WARP",
        "VICTORY_RAW_VIEWS",
        "VICTORY_SHADER_SAVE",
        "PHASE1032A_TEST_CULL_MODE",
        "PHASE1032A_TEST_MASK",
    ]);
    unsafe {
        std::env::set_var("VICTORY_D3D12_DEBUG", "1");
        std::env::set_var("VICTORY_D3D12_DRED", "light");
        std::env::set_var("VICTORY_D3D12_WARP", "1");
        std::env::set_var("VICTORY_RAW_VIEWS", "0");
    }
    enable_d3d12_diagnostics();
    let shader_output =
        PathBuf::from(std::env::var_os("CARGO_TARGET_DIR").unwrap()).join("phase1032a-shader-dump");
    std::fs::create_dir_all(&shader_output).expect("create translator evidence directory");
    unsafe { std::env::set_var("VICTORY_SHADER_SAVE", &shader_output) };

    let cull_mode =
        std::env::var("PHASE1032A_TEST_CULL_MODE").unwrap_or_else(|_| "unconditional".into());
    assert!(matches!(cull_mode.as_str(), "unconditional" | "flags"));
    let visibility_mask = std::env::var("PHASE1032A_TEST_MASK")
        .unwrap_or_else(|_| "3".into())
        .parse::<u32>()
        .expect("visibility test mask is a u32");
    assert!(
        visibility_mask <= 3,
        "visibility test mask must be in 0..=3"
    );
    let (executable, shader_dir) =
        build_mesh_group_fixture(visibility_mask, 0, 2, &cull_mode, "inside", 15);
    let container = std::fs::read(shader_dir.join("phase1032a_group_id_mesh.dxbc"))
        .expect("read selected repository-authored console mesh fixture");
    assert!(container.starts_with(b"DXBC"));
    assert_eq!(
        run_application_pe(&executable),
        0x900d,
        "mode {cull_mode}, visibility mask {visibility_mask:02b}: CPU pixel oracles"
    );

    let caps = victory_gpu::mesh_backend::synthetic_executor::runtime_host_capabilities()
        .expect("fixture created the runtime D3D12 Host");
    let adapter = caps.adapter.expect("query the runtime adapter identity");
    assert!(
        adapter.software,
        "the reference fixture must run on WARP: {adapter:?}"
    );
    assert!(
        adapter.name.contains("Microsoft"),
        "unexpected WARP adapter identity: {adapter:?}"
    );
    let device = victory_gpu::external::host_device().expect("runtime WARP device");
    let messages = d3d12_messages(&device);
    assert!(
        messages.is_empty(),
        "D3D12 validation errors during mesh group-id fixture: {messages}"
    );
    let (out_of_range, _) = build_mesh_group_fixture(3, 1, 2, "flags", "inside", 15);
    assert_eq!(
        run_application_pe(&out_of_range),
        0xe118,
        "descriptor range fails closed"
    );
    let (short_capacity, _) = build_mesh_group_fixture(3, 0, 1, "flags", "inside", 15);
    assert_eq!(
        run_application_pe(&short_capacity),
        0xe118,
        "insufficient descriptor capacity fails closed"
    );
}

#[test]
#[cfg(feature = "diagnostics")]
fn application_mesh_stage_frustum_culling_matches_cpu_reference_on_warp() {
    let _gpu = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _env = EnvRestore::capture(&[
        "VICTORY_D3D12_DEBUG",
        "VICTORY_D3D12_DRED",
        "VICTORY_D3D12_WARP",
        "VICTORY_RAW_VIEWS",
        "VICTORY_SHADER_SAVE",
        "PHASE1032A_FRUSTUM_TEST_CASE",
        "PHASE1032A_FRUSTUM_PREDICATES",
    ]);
    unsafe {
        std::env::set_var("VICTORY_D3D12_DEBUG", "1");
        std::env::set_var("VICTORY_D3D12_DRED", "light");
        std::env::set_var("VICTORY_D3D12_WARP", "1");
        std::env::set_var("VICTORY_RAW_VIEWS", "0");
    }
    enable_d3d12_diagnostics();
    let predicates = std::env::var("PHASE1032A_FRUSTUM_PREDICATES")
        .unwrap_or_else(|_| "15".into())
        .parse::<u32>()
        .expect("frustum predicate mask is a u32");
    assert!(predicates <= 15);
    let case = std::env::var("PHASE1032A_FRUSTUM_TEST_CASE").unwrap_or_else(|_| "inside".into());
    assert!(matches!(case.as_str(), "inside" | "outside" | "boundary"));
    let (executable, shader_dir) = build_mesh_group_fixture(3, 0, 2, "frustum", &case, predicates);
    let container = std::fs::read(shader_dir.join("phase1032a_group_id_mesh.dxbc"))
        .expect("read selected repository-authored console frustum fixture");
    assert!(container.starts_with(b"DXBC"));
    assert_eq!(
        run_application_pe(&executable),
        0x900d,
        "frustum case {case}, predicate mask {predicates:04b}"
    );
    let caps = victory_gpu::mesh_backend::synthetic_executor::runtime_host_capabilities()
        .expect("fixture created the runtime D3D12 Host");
    let adapter = caps.adapter.expect("query the runtime adapter identity");
    assert!(
        adapter.software && adapter.name.contains("Microsoft"),
        "not WARP: {adapter:?}"
    );
    let device = victory_gpu::external::host_device().expect("runtime WARP device");
    let messages = d3d12_messages(&device);
    assert!(
        messages.is_empty(),
        "D3D12 validation errors during frustum culling fixture: {messages}"
    );
}

#[test]
#[cfg(feature = "diagnostics")]
fn application_meshlet_culling_uses_gpu_compute_on_physical_vega() {
    let _gpu = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _env = EnvRestore::capture(&[
        "VICTORY_D3D12_DEBUG",
        "VICTORY_D3D12_DRED",
        "VICTORY_D3D12_WARP",
        "VICTORY_RAW_VIEWS",
        "VICTORY_SHADER_SAVE",
        "VICTORY_EXPERIMENTAL_MESH_BACKEND",
        "VICTORY_PIPELINE_WAIT_MS",
        "VICTORY_SKIP_PIPELINES",
        "PHASE1032B_CULL_MODE",
        "PHASE1032B_VISIBILITY_MASK",
        "PHASE1032B_FRUSTUM_CASE",
    ]);
    unsafe {
        std::env::remove_var("VICTORY_D3D12_WARP");
        std::env::set_var("VICTORY_D3D12_DEBUG", "1");
        std::env::set_var("VICTORY_D3D12_DRED", "light");
        std::env::set_var("VICTORY_RAW_VIEWS", "0");
        std::env::set_var("VICTORY_EXPERIMENTAL_MESH_BACKEND", "compute_draw");
        std::env::set_var("VICTORY_PIPELINE_WAIT_MS", "15000");
        std::env::remove_var("VICTORY_SKIP_PIPELINES");
    }
    enable_d3d12_diagnostics();
    let device = victory_gpu::external::host_device().expect("physical Vega runtime device");
    let caps = victory_gpu::mesh_backend::synthetic_executor::runtime_host_capabilities()
        .expect("runtime Host capabilities");
    let adapter = caps.adapter.as_ref().expect("runtime adapter identity");
    assert!(
        !adapter.software,
        "WARP must not substitute for Vega: {adapter:?}"
    );
    assert_eq!((adapter.vendor_id, adapter.device_id), (0x1002, 0x1638));
    assert!(!caps.native_mesh_supported());

    let mode = std::env::var("PHASE1032B_CULL_MODE").unwrap_or_else(|_| "flags".into());
    assert!(matches!(mode.as_str(), "flags" | "frustum"));
    let mask = std::env::var("PHASE1032B_VISIBILITY_MASK")
        .unwrap_or_else(|_| "3".into())
        .parse::<u32>()
        .expect("visibility mask");
    assert!(mask <= 3);
    let case = std::env::var("PHASE1032B_FRUSTUM_CASE").unwrap_or_else(|_| "inside".into());
    assert!(matches!(case.as_str(), "inside" | "outside" | "boundary"));
    let (executable, shader_dir) = build_mesh_group_fixture(mask, 0, 2, &mode, &case, 15);
    let shader = std::fs::read(shader_dir.join("phase1032a_group_id_mesh.dxbc"))
        .expect("selected application culling shader");
    assert!(shader.starts_with(b"DXBC"));
    let result = run_application_pe(&executable);
    let observation = victory_gpu::mesh_backend::take_runtime_mesh_observation();
    if observation.is_none() {
        panic!(
            "no runtime dispatch observation; result={result:#x}; reason={:?}; device removal={:?}; messages={:?}",
            victory_gpu::mesh_backend::take_runtime_mesh_rejection(),
            unsafe { device.GetDeviceRemovedReason() },
            d3d12_messages(&device)
        );
    }
    let observation = observation.expect("checked observation");
    let expected_mesh = if mode == "frustum" {
        [
            0x71, 0xeb, 0xc9, 0xe8, 0x2d, 0x22, 0x21, 0xe4, 0x56, 0x99, 0x0f, 0x4d, 0x1c, 0xf7,
            0xda, 0x7c, 0x2c, 0x4d, 0x51, 0xec, 0xe5, 0x20, 0x9f, 0xbc, 0xe7, 0x9a, 0xb4, 0x21,
            0xc1, 0x91, 0x12, 0xb8,
        ]
    } else {
        [
            0xc1, 0x59, 0x03, 0x0d, 0x70, 0x89, 0x69, 0x68, 0xda, 0x8b, 0x59, 0xb1, 0x45, 0xac,
            0x51, 0xa5, 0xfd, 0xd9, 0x42, 0x7d, 0xa4, 0xad, 0xf2, 0xfe, 0xbe, 0xad, 0x49, 0x17,
            0xeb, 0x55, 0xa5, 0xf3,
        ]
    };
    assert_eq!(
        observation.pipeline.mesh, expected_mesh,
        "exact mesh shader identity"
    );
    let compacted_output = victory_gpu::mesh_backend::take_runtime_meshlet_compacted_output()
        .expect("diagnostic readback of Vega-generated compacted buffers and indirect args");
    let memory = victory_gpu::mesh_backend::take_runtime_meshlet_memory_usage()
        .expect("diagnostic D3D12 allocation information");
    assert_eq!(memory.0, 140, "logical VB+IB+argument buffer bytes");
    assert!(
        memory.1 >= memory.0,
        "D3D12 reported resource allocation size"
    );
    let gpu_timing = victory_gpu::mesh_backend::take_runtime_meshlet_gpu_timing_us()
        .expect("D3D12 timestamp duration for compute and indexed indirect draw");
    assert!(gpu_timing.0.is_finite() && gpu_timing.0 >= 0.0);
    assert!(gpu_timing.1.is_finite() && gpu_timing.1 >= 0.0);
    if result != 0x900d {
        panic!(
            "application CPU pixel oracle returned {result:#x}; mode={mode} mask={mask} case={case}; GPU args={:?}; compacted indices={:?}; compacted vertices={:?}; observation={observation:#?}; device removal={:?}; messages={:?}",
            compacted_output
                .2
                .chunks_exact(4)
                .map(|w| u32::from_le_bytes(w.try_into().unwrap()))
                .collect::<Vec<_>>(),
            compacted_output
                .1
                .chunks_exact(4)
                .map(|w| u32::from_le_bytes(w.try_into().unwrap()))
                .collect::<Vec<_>>(),
            compacted_output
                .0
                .chunks_exact(4)
                .map(|w| f32::from_le_bytes(w.try_into().unwrap()))
                .collect::<Vec<_>>(),
            unsafe { device.GetDeviceRemovedReason() },
            d3d12_messages(&device)
        );
    }
    assert_eq!(observation.pipeline.amplification, None);
    assert_eq!(observation.resources.len(), 1);
    assert_eq!(
        observation.resources[0].kind,
        victory_gpu::mesh_backend::BindingKind::RootSrv
    );
    assert_eq!(
        observation.resources[0].root,
        victory_gpu::mesh_backend::BindingRoot::ResourceHeap
    );
    assert_eq!(observation.resources[0].register, 0);
    assert_eq!(observation.resources[0].root_slot, 1);
    assert_eq!(
        observation.pipeline.pixel,
        Some([
            0x50, 0x70, 0x67, 0xa1, 0xb5, 0xa7, 0x37, 0x5d, 0xc2, 0x84, 0xa3, 0xe9, 0x48, 0xed,
            0xea, 0x96, 0x58, 0x17, 0xe7, 0xdb, 0x92, 0xdc, 0x40, 0x9e, 0x8a, 0x84, 0xc5, 0x91,
            0xc7, 0x2c, 0x90, 0x0e,
        ])
    );
    assert_eq!(observation.dispatches.last(), Some(&[2, 1, 1]));
    assert_eq!(
        observation.executions.last(),
        Some(&victory_gpu::mesh_backend::MeshExecutionBackend::ApplicationResourceComputeDraw)
    );

    let input = std::fs::read(shader_dir.join("phase1032a_positions.bin"))
        .expect("application-owned meshlet data");
    let records = if mode == "frustum" { 11usize } else { 4 };
    assert_eq!(input.len(), records * 2 * 16);
    let visible = |group: usize| {
        let word = |record: usize| {
            u32::from_le_bytes(
                input[(group * records + record) * 16..(group * records + record) * 16 + 4]
                    .try_into()
                    .unwrap(),
            )
        };
        if mode == "frustum" {
            word(4) >= word(7) && word(3) <= word(8) && word(6) >= word(9) && word(5) <= word(10)
        } else {
            f32::from_bits(word(3)) != 0.0
        }
    };
    let (vertices, indices, arguments) = compacted_output;
    let mut expected_vertices = vec![0u8; 6 * 16];
    let mut expected_indices = vec![0u8; 6 * 4];
    let mut compacted_meshlets = 0u32;
    for group in 0..2 {
        if visible(group) {
            let vertex_base = compacted_meshlets as usize * 3;
            for vertex in 0..3 {
                expected_vertices[(vertex_base + vertex) * 16..(vertex_base + vertex + 1) * 16]
                    .copy_from_slice(
                        &input
                            [(group * records + vertex) * 16..(group * records + vertex + 1) * 16],
                    );
                let expected_index = (vertex_base + vertex) as u32;
                expected_indices[(vertex_base + vertex) * 4..(vertex_base + vertex + 1) * 4]
                    .copy_from_slice(&expected_index.to_le_bytes());
            }
            compacted_meshlets += 1;
        }
    }
    assert_eq!(vertices, expected_vertices, "GPU compacted vertex output");
    assert_eq!(indices, expected_indices, "GPU compacted index output");
    let expected_arguments = [compacted_meshlets * 3, 1, 0, 0, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    assert_eq!(
        arguments, expected_arguments,
        "GPU indexed indirect arguments"
    );
    eprintln!(
        "Phase 10.3.3 Vega measurements per final dispatch: GPU compute+scan+scatter+args={:.3} us, indirect draw={:.3} us, logical buffers={} bytes, D3D12 allocation-info={} bytes",
        gpu_timing.0, gpu_timing.1, memory.0, memory.1
    );
    unsafe { device.GetDeviceRemovedReason() }.expect("Vega device remains active");
    assert!(
        d3d12_messages(&device).is_empty(),
        "D3D12 validation errors"
    );
}

#[test]
fn original_pe_fixture_translates_dispatches_and_renders_sample_on_vega() {
    let _gpu = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let reference_only = std::env::var_os("PHASE962_REFERENCE_ONLY").is_some();
    unsafe {
        std::env::set_var("VICTORY_D3D12_DEBUG", "1");
        std::env::set_var("VICTORY_D3D12_DRED", "light");
        // Use the runtime's normal raw-twin preference. Its bounded device
        // probe decides whether the adapter can create the required heap.
        if reference_only {
            std::env::set_var("VICTORY_RAW_VIEWS", "0");
        } else {
            std::env::remove_var("VICTORY_RAW_VIEWS");
        }
    }
    enable_d3d12_diagnostics();
    let local = std::env::var_os("LOCALAPPDATA").expect("authorized capture location");
    let specs: [(
        &str,
        &str,
        Vec<([u32; 5], Vec<u32>)>,
        [u32; 3],
        usize,
        Option<Vec<u32>>,
        bool,
    ); 8] = [
        (
            "constant-uav",
            "constant",
            vec![([42, 0, 0, 0, 0], vec![42])],
            [1, 1, 1],
            1,
            None,
            false,
        ),
        (
            "integer-add",
            "integer_add",
            vec![([19, 23, 0, 0, 0], vec![42])],
            [1, 1, 1],
            1,
            None,
            false,
        ),
        (
            "float-add",
            "float_add",
            vec![(
                [1.5f32.to_bits(), 2.25f32.to_bits(), 0, 0, 0],
                vec![3.75f32.to_bits()],
            )],
            [1, 1, 1],
            1,
            None,
            false,
        ),
        (
            "conditional",
            "branch",
            vec![([7, 7, 0, 0, 0], vec![1]), ([7, 5, 0, 0, 0], vec![0])],
            [1, 1, 1],
            1,
            None,
            false,
        ),
        (
            "thread-ids",
            "thread_ids",
            vec![([0; 5], vec![0, 1, 2, 3])],
            [1, 1, 1],
            4,
            None,
            false,
        ),
        (
            "group-ids",
            "group_ids",
            vec![([0; 5], vec![0, 1, 2, 3])],
            [4, 1, 1],
            4,
            None,
            false,
        ),
        (
            "raw-buffer-copy",
            "raw_buffer_copy",
            vec![([0; 5], vec![0x2a])],
            [1, 1, 1],
            1,
            Some(vec![0x2a, 0x1234_5678]),
            false,
        ),
        (
            "structured-buffer-copy",
            "structured_copy",
            vec![([0; 5], vec![0x2a])],
            [1, 1, 1],
            1,
            Some(vec![0x2a]),
            true,
        ),
    ];
    let mut translated_cases = Vec::new();
    for (name, variant, references, groups, output_words, input_words, structured_input) in specs {
        let (executable, shader_dir) = build_application_fixture(variant);
        let shader_container = std::fs::read(shader_dir.join("console_compute_fixture.dxbc"))
            .expect("read generated console shader");
        assert!(shader_container.starts_with(b"DXBC"));
        let shader_output = PathBuf::from(&local).join(format!(
            "VIctory/cache/phase962-{name}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&shader_output).expect("create translator evidence directory");
        unsafe { std::env::set_var("VICTORY_SHADER_SAVE", &shader_output) };

        let original = std::fs::read(&executable).expect("read repository-authored fixture PE");
        let prepared = prepare(&original).expect("prepare fixture PE");
        assert_eq!(
            prepared.info.characteristics & 0x2000,
            0,
            "fixture PE characteristics"
        );
        assert_eq!(prepared.info.machine, 0x8664, "fixture PE architecture");
        assert_ne!(prepared.info.entry_rva, 0, "fixture PE entry point");
        assert!(prepared.info.imports.iter().any(|module| {
            module.dll.eq_ignore_ascii_case("d3d12_xs.dll")
                && module.entries.iter().any(|entry| {
                    matches!(&entry.symbol, ImportSymbol::Name { name, .. } if name == "D3D12XboxCreateDevice")
                })
        }), "fixture must import production D3D12.X device entry point");

        let image_dir = tempfile::tempdir().expect("image mapping directory");
        let image = std::sync::Arc::new(
            victory_loader::load(&prepared, image_dir.path()).expect("map fixture image"),
        );
        let resolver = HleResolver::new(HostPolicy::default());
        let report = image
            .bind_imports(&resolver, UnimplementedPolicy::Trap)
            .expect("bind fixture imports with production HLE resolver");
        assert_eq!(report.hle, 1, "D3D12.X import must resolve through HLE");
        assert!(
            report.missing.is_empty(),
            "unresolved imports: {:?}",
            report.missing
        );
        let thread = unsafe { image.clone().spawn_main(Vec::new()) }.expect("start fixture entry");
        assert_eq!(
            thread
                .join()
                .expect("fixture thread join")
                .expect("fixture entry"),
            0x900d
        );
        // The PE runs embedded in the test host; it has completed and no
        // title code can run again before the host process exits.
        unsafe { image.detach() };
        let translated = std::fs::read_dir(&shader_output)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| {
                path.extension().is_some_and(|ext| ext == "dxil")
                    && path
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .contains(".compute.")
            })
            .expect("compute PSO creation must save production translator DXIL");
        let dxil = std::fs::read(&translated).expect("read translator-produced DXIL");
        translated_cases.push((
            name,
            dxil,
            references,
            groups,
            output_words,
            input_words,
            structured_input,
        ));
    }

    // Execute exact translator output with the existing runtime device. No
    // direct HLSL compilation is involved in this output test.
    let device = victory_gpu::external::host_device().expect("runtime Host device");
    let runtime_caps = victory_gpu::mesh_backend::synthetic_executor::runtime_host_capabilities()
        .expect("runtime Host capabilities");
    assert!(
        runtime_caps.adapter_is_vega_7_target(),
        "refusing to execute the hardware validation on a substituted adapter: {runtime_caps:?}"
    );
    let factory: IDXGIFactory4 = unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }
        .expect("create DXGI factory for WARP reference");
    let warp_adapter: IDXGIAdapter =
        unsafe { factory.EnumWarpAdapter() }.expect("select WARP reference adapter");
    let mut warp_device = None;
    unsafe { D3D12CreateDevice(&warp_adapter, D3D_FEATURE_LEVEL_12_0, &mut warp_device) }
        .expect("create WARP reference device");
    let warp_device = warp_device.expect("WARP D3D12 device");
    let raw_base = raw_twin_base_from_dxil(&translated_cases[0].1);
    eprintln!("Production runtime raw-twin descriptor base: {raw_base:#x}");
    for (name, dxil, ..) in &translated_cases {
        assert_eq!(
            raw_twin_base_from_dxil(dxil),
            raw_base,
            "{name}: all fixture translations must use the runtime-selected raw-twin base"
        );
    }
    if raw_base == 0 {
        for (name, dxil, references, groups, output_words, input_words, structured_input) in
            &translated_cases
        {
            assert_eq!(
                raw_twin_base_from_dxil(dxil),
                raw_base,
                "{name}: descriptor-mode mismatch"
            );
            for (constants, expected_words) in references {
                let actual = dispatch_compute_raw_uav(
                    &warp_device,
                    dxil,
                    *constants,
                    *groups,
                    *output_words,
                    raw_base,
                    input_words.as_deref(),
                    *structured_input,
                );
                assert_eq!(actual, *expected_words, "{name}: WARP vs CPU reference");
                eprintln!("Translated {name} on WARP ({raw_base:#x} descriptor base): {actual:?}");
            }
        }
    } else {
        eprintln!(
            "WARP does not accept a {}-descriptor shader-visible heap (CreateDescriptorHeap returned E_INVALIDARG); use the separate raw-view-disabled WARP reference pass.",
            raw_base + 1
        );
    }
    if reference_only {
        assert_eq!(
            raw_base, 0,
            "WARP reference pass must use descriptor base zero"
        );
        return;
    }
    // All translated fixtures pass WARP and the CPU oracle before Vega work.
    for (name, dxil, references, groups, output_words, input_words, structured_input) in
        &translated_cases
    {
        for (constants, expected_words) in references {
            let actual = dispatch_compute_raw_uav(
                &device,
                dxil,
                *constants,
                *groups,
                *output_words,
                raw_base,
                input_words.as_deref(),
                *structured_input,
            );
            assert_eq!(actual, *expected_words, "{name}: Vega vs CPU reference");
            eprintln!("Translated {name} on Vega ({raw_base:#x} descriptor base): {actual:?}");
        }
    }
    // The exact Microsoft sample contract consumes the same runtime Host.
    // It remains separate from the no-op shader fixture's compute contract.
    let capture = PathBuf::from(&local).join("VIctory/cache/phase83-meshlet-warp");
    let output = PathBuf::from(local).join(format!(
        "VIctory/cache/phase95-sample-{}",
        std::process::id()
    ));
    let workload =
        victory_gpu::mesh_backend::microsoft_sample::MicrosoftSampleWorkload::new(capture, output);
    let caps = victory_gpu::mesh_backend::synthetic_executor::runtime_host_capabilities()
        .expect("runtime Host created by loaded fixture");
    assert!(
        caps.adapter_is_vega_7_target(),
        "refusing any non-Vega adapter: {caps:?}"
    );
    assert!(
        matches!(
            caps.mesh_shader_tier,
            victory_gpu::mesh_backend::FeatureQuery::Reported(0)
        ),
        "Vega Mesh Shader capability must be reported unsupported: {caps:?}"
    );
    assert!(matches!(
        victory_gpu::mesh_backend::select_backend(
            victory_gpu::mesh_backend::BackendPreference::ComputeDraw,
            victory_gpu::mesh_backend::WorkloadContract::UnclassifiedRuntimeMesh,
            &caps,
        ),
        victory_gpu::mesh_backend::BackendDecision::Unsupported(_)
    ));
    let result = victory_gpu::mesh_backend::microsoft_sample::execute_runtime_host(
        victory_gpu::mesh_backend::BackendPreference::ComputeDraw,
        &workload,
    )
    .expect("execute exact sample fallback on existing runtime Host");
    assert!(result.visible_meshlets > 0);
    assert!(result.vertices > 0);
    assert_eq!(result.indices % 3, 0);
    assert!(result.pixel_max_delta <= 1, "WARP pixel delta: {result:?}");
}
