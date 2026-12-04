#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::Command;
use victory_hle::{HleResolver, HostPolicy};
use victory_loader::{UnimplementedPolicy, prepare};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_MESSAGE, D3D12_MESSAGE_SEVERITY_WARNING, D3D12GetDebugInterface, ID3D12Debug,
    ID3D12InfoQueue,
};
use windows::core::Interface;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn build_indexed_fixture(variant: &str, variable: bool) -> PathBuf {
    let manifest = workspace_root().join("tests/fixtures/hle-probe/Cargo.toml");
    let target = PathBuf::from(std::env::var_os("CARGO_TARGET_DIR").expect("shared Cargo target"));
    let status = Command::new(env!("CARGO"))
        .args(["build", "--offline", "--locked", "--manifest-path"])
        .arg(&manifest)
        .args(["--bin", "hle-probe", "--target-dir"])
        .arg(&target)
        .env("CARGO_INCREMENTAL", "0")
        .env(
            "PHASE1025_WORKLOAD",
            if variable { "" } else { "indexed_mesh" },
        )
        .env("PHASE1025_VARIANT", if variable { "full" } else { variant })
        .env(
            "PHASE103_WORKLOAD",
            if variable { "variable_mesh" } else { "" },
        )
        .env("PHASE103_VARIANT", if variable { variant } else { "large" })
        .env_remove("PHASE102_WORKLOAD")
        .env_remove("PHASE981_WORKLOAD")
        .status()
        .expect("start repository-authored indexed PE fixture build");
    assert!(
        status.success(),
        "indexed application PE fixture build failed"
    );
    let executable = target.join("debug/hle-probe.exe");
    assert!(
        executable.is_file(),
        "fixture PE is missing: {executable:?}"
    );
    executable
}

fn d3d12_errors(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device) -> Vec<String> {
    let queue = device
        .cast::<ID3D12InfoQueue>()
        .expect("runtime info queue");
    let mut errors = Vec::new();
    unsafe {
        for index in 0..queue.GetNumStoredMessages() {
            let mut size = 0usize;
            if queue.GetMessage(index, None, &mut size).is_err() {
                continue;
            }
            let mut storage = vec![0u64; size.div_ceil(8)];
            if queue
                .GetMessage(
                    index,
                    Some(storage.as_mut_ptr().cast::<D3D12_MESSAGE>()),
                    &mut size,
                )
                .is_ok()
            {
                let message = &*storage.as_ptr().cast::<D3D12_MESSAGE>();
                if message.Severity.0 <= D3D12_MESSAGE_SEVERITY_WARNING.0 {
                    let bytes = std::slice::from_raw_parts(
                        message.pDescription,
                        message.DescriptionByteLength.saturating_sub(1),
                    );
                    errors.push(String::from_utf8_lossy(bytes).into_owned());
                }
            }
        }
    }
    errors
}

fn latest_fixture_artifact(name: &str) -> PathBuf {
    let target = PathBuf::from(std::env::var_os("CARGO_TARGET_DIR").expect("shared Cargo target"));
    let build = target.join("debug/build");
    let mut newest = None;
    let mut newest_time = std::time::SystemTime::UNIX_EPOCH;
    for entry in std::fs::read_dir(build).expect("fixture build output") {
        let candidate = match entry {
            Ok(entry) => entry.path().join("out").join(name),
            Err(_) => continue,
        };
        if candidate.is_file()
            && let Ok(time) = std::fs::metadata(&candidate).and_then(|metadata| metadata.modified())
            && time >= newest_time
        {
            newest_time = time;
            newest = Some(candidate);
        }
    }
    newest.expect("generated indexed fixture artifact")
}

fn run_fixture(variable: bool) {
    let backend = std::env::var(if variable {
        "PHASE103_BACKEND"
    } else {
        "PHASE1025_BACKEND"
    })
    .unwrap_or_else(|_| "native_warp".into());
    assert!(matches!(
        backend.as_str(),
        "native_warp" | "vega_compute_draw"
    ));
    let variant = std::env::var(if variable {
        "PHASE103_TEST_VARIANT"
    } else {
        "PHASE1025_TEST_VARIANT"
    })
    .unwrap_or_else(|_| if variable { "large" } else { "full" }.into());
    if variable {
        assert!(matches!(
            variant.as_str(),
            "zero" | "small" | "large" | "over_limit"
        ));
    } else {
        assert!(matches!(
            variant.as_str(),
            "full" | "small" | "invalid_indices" | "short_capacity" | "incompatible_binding"
        ));
    }
    let executable = build_indexed_fixture(&variant, variable);
    unsafe {
        if backend == "native_warp" {
            std::env::set_var("VICTORY_D3D12_WARP", "1");
            std::env::remove_var("VICTORY_EXPERIMENTAL_MESH_BACKEND");
        } else {
            std::env::remove_var("VICTORY_D3D12_WARP");
            std::env::set_var("VICTORY_EXPERIMENTAL_MESH_BACKEND", "compute_draw");
        }
        std::env::set_var("VICTORY_D3D12_DEBUG", "1");
        std::env::set_var("VICTORY_D3D12_DRED", "light");
        std::env::set_var("VICTORY_PIPELINE_WAIT_MS", "15000");
        std::env::remove_var("VICTORY_SKIP_PIPELINES");
    }
    unsafe {
        let mut debug: Option<ID3D12Debug> = None;
        D3D12GetDebugInterface(&mut debug).expect("D3D12 debug layer available");
        debug.expect("D3D12 debug interface").EnableDebugLayer();
    }
    let device = victory_gpu::external::host_device().expect("runtime D3D12 device");
    let info = device.cast::<ID3D12InfoQueue>().expect("D3D12 info queue");
    unsafe {
        for severity in [
            windows::Win32::Graphics::Direct3D12::D3D12_MESSAGE_SEVERITY_CORRUPTION,
            windows::Win32::Graphics::Direct3D12::D3D12_MESSAGE_SEVERITY_ERROR,
            windows::Win32::Graphics::Direct3D12::D3D12_MESSAGE_SEVERITY_WARNING,
            windows::Win32::Graphics::Direct3D12::D3D12_MESSAGE_SEVERITY_INFO,
            windows::Win32::Graphics::Direct3D12::D3D12_MESSAGE_SEVERITY_MESSAGE,
        ] {
            info.SetBreakOnSeverity(severity, false).unwrap();
        }
        info.ClearStoredMessages();
    }

    let bytes = std::fs::read(&executable).expect("read repository-authored application fixture");
    let prepared = prepare(&bytes).expect("validate application fixture PE");
    assert_eq!(prepared.info.machine, 0x8664);
    let image_dir = tempfile::tempdir().expect("PE mapping directory");
    let image = std::sync::Arc::new(
        victory_loader::load(&prepared, image_dir.path())
            .expect("map application fixture through loader"),
    );
    let imports = image
        .bind_imports(
            &HleResolver::new(HostPolicy::default()),
            UnimplementedPolicy::Trap,
        )
        .expect("resolve application fixture through production HLE");
    assert_eq!(imports.hle, 1);
    assert!(
        imports.missing.is_empty(),
        "unresolved imports: {:?}",
        imports.missing
    );
    let thread = unsafe { image.clone().spawn_main(Vec::new()) }.expect("run PE entrypoint");
    let result = thread
        .join()
        .expect("fixture thread join")
        .expect("fixture result");
    unsafe { image.detach() };
    let observation = victory_gpu::mesh_backend::take_runtime_mesh_observation();
    if matches!(
        variant.as_str(),
        "invalid_indices" | "short_capacity" | "incompatible_binding" | "over_limit"
    ) {
        assert_eq!(
            backend, "vega_compute_draw",
            "negative contract cases run only on Vega fallback"
        );
        assert_ne!(
            result, 0x900d,
            "invalid contract unexpectedly rendered successfully"
        );
        assert!(
            observation
                .as_ref()
                .is_none_or(|value| value.dispatches.is_empty()),
            "rejected workload recorded a dispatch"
        );
        let rejection = victory_gpu::mesh_backend::take_runtime_mesh_rejection();
        let status = rejection.as_deref().unwrap_or_default();
        let expected = match variant.as_str() {
            "invalid_indices" => "invalid vertex index",
            "short_capacity" => "resource contract validation failed",
            "incompatible_binding" => "resource contract validation failed",
            "over_limit" => "counts exceed registered output limits",
            _ => unreachable!(),
        };
        assert!(
            status.contains(expected),
            "unexpected rejection reason: {status:?}"
        );
        assert!(
            unsafe { device.GetDeviceRemovedReason() }.is_ok(),
            "D3D12 device removed during rejection test"
        );
        let errors = d3d12_errors(&device);
        assert!(errors.is_empty(), "D3D12 validation messages: {errors:#?}");
        return;
    }
    if result != 0x900d {
        panic!(
            "application PE failed before expected completion: PE={result:#010x}; observation={observation:#?}; removal={:?}; D3D12 messages={:#?}",
            unsafe { device.GetDeviceRemovedReason() },
            d3d12_errors(&device)
        );
    }
    let observation = observation.expect("translated mesh pipeline and DispatchMesh observation");
    assert_eq!(observation.pipeline.amplification, None);
    assert!(observation.pipeline.pixel.is_some());
    assert_eq!(
        observation.resources.len(),
        2,
        "application-owned mesh SRV count"
    );
    assert_eq!(observation.resources[0].register, 0);
    assert_eq!(observation.resources[1].register, 1);
    assert!(observation.resources.iter().all(|binding| {
        binding.stage == victory_gpu::mesh_backend::ShaderStage::Mesh
            && binding.root == victory_gpu::mesh_backend::BindingRoot::ResourceHeap
            && binding.kind == victory_gpu::mesh_backend::BindingKind::RootSrv
            && binding.access == victory_gpu::mesh_backend::BindingAccess::Read
            && binding.user_data == 10
            && binding.root_slot == 1
            && binding.descriptor_dwords == 4
    }));
    assert_eq!(observation.dispatches, [[1, 1, 1]]);
    let output = observation.output.expect("translated mesh output contract");
    assert_eq!(
        output.topology,
        victory_gpu::mesh_backend::PrimitiveTopology::Triangle
    );
    assert_eq!(output.max_vertices_per_group, if variable { 8 } else { 4 });
    assert_eq!(
        output.max_primitives_per_group,
        if variable { 4 } else { 2 }
    );
    let expected_backend = if backend == "native_warp" {
        let caps =
            victory_gpu::mesh_backend::synthetic_executor::runtime_host_capabilities().unwrap();
        assert!(
            caps.adapter.as_ref().unwrap().software,
            "reference must be WARP"
        );
        assert!(caps.native_mesh_supported());
        victory_gpu::mesh_backend::MeshExecutionBackend::NativeMesh
    } else {
        let caps =
            victory_gpu::mesh_backend::synthetic_executor::runtime_host_capabilities().unwrap();
        let adapter = caps.adapter.as_ref().unwrap();
        assert!(!adapter.software);
        assert_eq!((adapter.vendor_id, adapter.device_id), (0x1002, 0x1638));
        assert!(!caps.native_mesh_supported());
        victory_gpu::mesh_backend::MeshExecutionBackend::ApplicationResourceComputeDraw
    };
    assert_eq!(observation.executions, [expected_backend]);
    if backend == "vega_compute_draw" {
        let (vertices, indices) =
            victory_gpu::mesh_backend::take_runtime_resource_triangle_geometry()
                .expect("diagnostic GPU geometry readback from application command list");
        if variable {
            let source_positions = std::fs::read(latest_fixture_artifact("phase103_positions.bin"))
                .expect("variable fixture vertex input");
            let source_primitives =
                std::fs::read(latest_fixture_artifact("phase103_primitives.bin"))
                    .expect("variable fixture primitive input");
            let vertex_count =
                u32::from_le_bytes(source_primitives[30 * 4..31 * 4].try_into().unwrap()) as usize;
            let primitive_count =
                u32::from_le_bytes(source_primitives[31 * 4..32 * 4].try_into().unwrap()) as usize;
            let mut expected_vertices = vec![0u8; 8 * 16];
            for index in 0..vertex_count {
                expected_vertices[index * 16..index * 16 + 12]
                    .copy_from_slice(&source_positions[index * 16..index * 16 + 12]);
                expected_vertices[index * 16 + 12..index * 16 + 16]
                    .copy_from_slice(&1.0f32.to_le_bytes());
            }
            assert_eq!(
                vertices, expected_vertices,
                "Vega variable vertex output differs from application-buffer CPU reference"
            );
            let mut expected_indices = Vec::with_capacity(4 * 3 * 4);
            for primitive in 0..4 {
                let packed = if primitive < primitive_count {
                    u32::from_le_bytes(
                        source_primitives[primitive * 4..primitive * 4 + 4]
                            .try_into()
                            .unwrap(),
                    )
                } else {
                    0
                };
                for index in if primitive < primitive_count {
                    [
                        packed & 0x3ff,
                        (packed >> 10) & 0x3ff,
                        (packed >> 20) & 0x3ff,
                    ]
                } else {
                    [0, 0, 0]
                } {
                    expected_indices.extend_from_slice(&index.to_le_bytes());
                }
            }
            assert_eq!(
                indices, expected_indices,
                "Vega variable index output differs from decoded CPU reference"
            );
        } else {
            let source_positions =
                std::fs::read(latest_fixture_artifact("phase1025_positions.bin"))
                    .expect("fixture vertex input");
            let source_primitives = std::fs::read(latest_fixture_artifact("phase1025_indices.bin"))
                .expect("fixture primitive input");
            assert_eq!(
                vertices,
                source_positions[..4 * 16],
                "Vega generated vertices differ from application buffer reference"
            );
            let mut expected_indices = Vec::with_capacity(6 * 4);
            for packed in source_primitives[..2 * 4].chunks_exact(4) {
                let packed = u32::from_le_bytes(packed.try_into().unwrap());
                for index in [
                    packed & 0x3ff,
                    (packed >> 10) & 0x3ff,
                    (packed >> 20) & 0x3ff,
                ] {
                    expected_indices.extend_from_slice(&index.to_le_bytes());
                }
            }
            assert_eq!(
                indices, expected_indices,
                "Vega generated indices differ from decoded application primitive buffer"
            );
        }
    }
    assert!(
        unsafe { device.GetDeviceRemovedReason() }.is_ok(),
        "D3D12 device removed"
    );
    let errors = d3d12_errors(&device);
    assert!(errors.is_empty(), "D3D12 validation messages: {errors:#?}");
    println!(
        "Phase 10.3.1 variable={variable} {backend}/{variant}: mesh={:02x?}; resources={:?}; output={output:?}",
        observation.pipeline.mesh, observation.resources
    );
}

#[test]
fn application_owned_indexed_mesh_fixture_matches_reference() {
    run_fixture(false);
}

#[test]
fn application_owned_variable_mesh_fixture_matches_cpu_reference_on_warp() {
    run_fixture(true);
}
