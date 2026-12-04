//! Runtime executor for an explicitly controlled synthetic meshlet workload.
//! It always uses the caller's device and direct queue.

use super::{BackendDecision, BackendPreference, DeviceCapabilities, WorkloadContract};
use crate::mesh_backend::synthetic::{MeshletInput, MeshletVertex};
use crate::mesh_backend::{execute_selected_backend, query_device};
use std::{cell::RefCell, collections::HashMap, mem::ManuallyDrop, mem::size_of};
use windows::Win32::Foundation::{CloseHandle, RECT};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::core::{Interface, PCSTR, s};
#[derive(Default)]
struct MeshletBufferPool {
    capacity: u64,
    input: Option<ID3D12Resource>,
    input_map: *mut u8,
    meta: Option<ID3D12Resource>,
    blocks: Option<ID3D12Resource>,
    vertices: Option<ID3D12Resource>,
    indices: Option<ID3D12Resource>,
    args: Option<ID3D12Resource>,
    stats: Option<ID3D12Resource>,
    outputs_copy_source: bool,
    growths: u32,
}

thread_local! {
    static BUFFERS: RefCell<HashMap<usize, MeshletBufferPool>> = RefCell::new(HashMap::new());
}

const MESHLET_MS: &str = r#"
ByteAddressBuffer input : register(t0);
struct V { float4 position : SV_Position; float4 color : COLOR0; };
[numthreads(1,1,1)]
[RootSignature("SRV(t0)")]
[outputtopology("triangle")]
void main(uint3 group : SV_GroupID, out vertices V v[8], out indices uint3 tri[6]) {
    uint at = group.x * 48;
    float4 rect = asfloat(input.Load4(at));
    float4 color = asfloat(input.Load4(at + 16));
    uint visible = input.Load(at + 32);
    uint nverts = clamp(input.Load(at + 36), 3, 8);
    uint primitives = min(min(input.Load(at + 40), nverts - 2), 6);
    bool emit = visible != 0 && primitives != 0;
    SetMeshOutputCounts(emit ? nverts : 0, emit ? primitives : 0);
    if (!emit) return;
    float2 center=(rect.xy+rect.zw)*0.5;
    float2 shape[8]={float2(-1,-1),float2(0,-1),float2(1,-1),float2(1,0),float2(1,1),float2(0,1),float2(-1,1),float2(-1,0)};
    for (uint i=0; i<nverts; ++i) {
        v[i].position=float4(center+shape[i*8/nverts]*(rect.zw-rect.xy)*0.5,0.5,1);
        v[i].color=color;
    }
    for (uint i=0; i<primitives; ++i) tri[i]=uint3(0,i+1,i+2);
}
float4 ps(V v) : SV_Target { return v.color; }
"#;

const MESHLET_CS: &str = r#"
#define RS "SRV(t0), UAV(u0), UAV(u1), UAV(u2), UAV(u3), UAV(u4), UAV(u5), RootConstants(num32BitConstants=1,b0)"
ByteAddressBuffer input : register(t0);
RWByteAddressBuffer meta : register(u0);
RWByteAddressBuffer blocks : register(u1);
RWByteAddressBuffer vertices : register(u2);
RWByteAddressBuffer indices : register(u3);
RWByteAddressBuffer args : register(u4);
RWByteAddressBuffer stats : register(u5);
cbuffer C : register(b0) { uint count; };
[RootSignature(RS)]
[numthreads(256,1,1)]
void classify(uint3 tid : SV_DispatchThreadID) {
    if (tid.x>=count) return;
    uint at=tid.x*48, vis=input.Load(at+32), nv=clamp(input.Load(at+36),3,8), prim=min(min(input.Load(at+40),nv-2),6);
    uint active=(vis!=0 && prim!=0)?1:0;
    meta.Store(tid.x*16,active?nv:0);
    meta.Store(tid.x*16+4,active?prim*3:0);
    meta.Store(tid.x*16+8,0); meta.Store(tid.x*16+12,0);
}
groupshared uint scanV[256];
groupshared uint scanI[256];
groupshared uint scanM[256];
groupshared uint scanP[256];
[numthreads(256,1,1)]
void scanLocal(uint3 tid : SV_DispatchThreadID, uint3 gid : SV_GroupID, uint lane : SV_GroupIndex) {
    uint vc=tid.x<count?meta.Load(tid.x*16):0;
    uint ic=tid.x<count?meta.Load(tid.x*16+4):0;
    scanV[lane]=vc; scanI[lane]=ic; scanM[lane]=vc?1:0; scanP[lane]=ic/3;
    GroupMemoryBarrierWithGroupSync();
    for(uint offset=1;offset<256;offset<<=1) {
        uint av=lane>=offset?scanV[lane-offset]:0;
        uint ai=lane>=offset?scanI[lane-offset]:0;
        uint am=lane>=offset?scanM[lane-offset]:0;
        uint ap=lane>=offset?scanP[lane-offset]:0;
        GroupMemoryBarrierWithGroupSync();
        scanV[lane]+=av; scanI[lane]+=ai; scanM[lane]+=am; scanP[lane]+=ap;
        GroupMemoryBarrierWithGroupSync();
    }
    if(tid.x<count) {
        meta.Store(tid.x*16+8,scanV[lane]-vc);
        meta.Store(tid.x*16+12,scanI[lane]-ic);
    }
    if(lane==255) {
        uint b=gid.x*24;
        blocks.Store(b,scanV[lane]); blocks.Store(b+4,scanI[lane]);
        blocks.Store(b+8,scanM[lane]); blocks.Store(b+12,scanP[lane]);
    }
}
groupshared uint blockV[128];
groupshared uint blockI[128];
groupshared uint blockM[128];
groupshared uint blockP[128];
[numthreads(128,1,1)]
void scanBlocks(uint lane : SV_GroupIndex) {
    uint nblocks=(count+255)/256;
    uint b=lane*24;
    blockV[lane]=lane<nblocks?blocks.Load(b):0;
    blockI[lane]=lane<nblocks?blocks.Load(b+4):0;
    blockM[lane]=lane<nblocks?blocks.Load(b+8):0;
    blockP[lane]=lane<nblocks?blocks.Load(b+12):0;
    GroupMemoryBarrierWithGroupSync();
    for(uint offset=1;offset<128;offset<<=1) {
        uint av=lane>=offset?blockV[lane-offset]:0;
        uint ai=lane>=offset?blockI[lane-offset]:0;
        uint am=lane>=offset?blockM[lane-offset]:0;
        uint ap=lane>=offset?blockP[lane-offset]:0;
        GroupMemoryBarrierWithGroupSync();
        blockV[lane]+=av; blockI[lane]+=ai; blockM[lane]+=am; blockP[lane]+=ap;
        GroupMemoryBarrierWithGroupSync();
    }
    if(lane<nblocks) {
        blocks.Store(lane*24+16,blockV[lane]-(lane<nblocks?blocks.Load(lane*24):0));
        blocks.Store(lane*24+20,blockI[lane]-(lane<nblocks?blocks.Load(lane*24+4):0));
    }
    if(lane==127) {
        uint nv=blockV[lane], ni=blockI[lane], nm=blockM[lane], np=blockP[lane];
        args.Store(0,ni); args.Store(4,1); args.Store(8,0); args.Store(12,0); args.Store(16,0);
        stats.Store(0,nm); stats.Store(4,np); stats.Store(8,nv); stats.Store(12,ni);
    }
}
[numthreads(256,1,1)]
void scatter(uint3 tid : SV_DispatchThreadID) {
    if(tid.x>=count) return;
    uint at=tid.x*48, nv=meta.Load(tid.x*16), ni=meta.Load(tid.x*16+4);
    if(nv==0 || ni==0) return;
    uint block=tid.x/256;
    uint vertexBase=meta.Load(tid.x*16+8)+blocks.Load(block*24+16);
    uint indexBase=meta.Load(tid.x*16+12)+blocks.Load(block*24+20);
    uint prim=ni/3;
    float4 rect=asfloat(input.Load4(at)), color=asfloat(input.Load4(at+16));
    float2 center=(rect.xy+rect.zw)*0.5;
    float2 shape[8]={float2(-1,-1),float2(0,-1),float2(1,-1),float2(1,0),float2(1,1),float2(0,1),float2(-1,1),float2(-1,0)};
    for(uint i=0;i<nv;i++) {
        float2 xy=center+shape[i*8/nv]*(rect.zw-rect.xy)*0.5;
        vertices.Store4((vertexBase+i)*32,asuint(float4(xy,0.5,1)));
        vertices.Store4((vertexBase+i)*32+16,asuint(color));
    }
    for(uint i=0;i<prim;i++) {
        uint o=(indexBase+i*3)*4;
        indices.Store(o,vertexBase); indices.Store(o+4,vertexBase+i+1); indices.Store(o+8,vertexBase+i+2);
    }
}
[RootSignature(RS)]
[numthreads(64,1,1)]
void small(uint3 tid : SV_DispatchThreadID) {
    if(tid.x==0) {
        uint nvtotal=0, nitotal=0, visible=0, primtotal=0;
        for(uint j=0;j<count;j++) {
            uint a=j*48, vis=input.Load(a+32), nv=clamp(input.Load(a+36),3,8), prim=min(min(input.Load(a+40),nv-2),6);
            if(vis!=0 && prim!=0) { nvtotal+=nv; nitotal+=prim*3; visible++; primtotal+=prim; }
        }
        args.Store(0,nitotal); args.Store(4,1); args.Store(8,0); args.Store(12,0); args.Store(16,0);
        stats.Store(0,visible); stats.Store(4,primtotal); stats.Store(8,nvtotal); stats.Store(12,nitotal);
    }
    if(tid.x>=count) return;
    uint at=tid.x*48, vis=input.Load(at+32), nv=clamp(input.Load(at+36),3,8), prim=min(min(input.Load(at+40),nv-2),6);
    if(vis==0 || prim==0) return;
    uint vertexBase=0, indexBase=0;
    for(uint j=0;j<tid.x;j++) {
        uint a=j*48, pv=input.Load(a+32), pnv=clamp(input.Load(a+36),3,8), pp=min(min(input.Load(a+40),pnv-2),6);
        if(pv!=0 && pp!=0) { vertexBase+=pnv; indexBase+=pp*3; }
    }
    float4 rect=asfloat(input.Load4(at)), color=asfloat(input.Load4(at+16));
    float2 center=(rect.xy+rect.zw)*0.5;
    float2 shape[8]={float2(-1,-1),float2(0,-1),float2(1,-1),float2(1,0),float2(1,1),float2(0,1),float2(-1,1),float2(-1,0)};
    for(uint i=0;i<nv;i++) {
        float2 xy=center+shape[i*8/nv]*(rect.zw-rect.xy)*0.5;
        vertices.Store4((vertexBase+i)*32,asuint(float4(xy,0.5,1)));
        vertices.Store4((vertexBase+i)*32+16,asuint(color));
    }
    for(uint i=0;i<prim;i++) {
        uint o=(indexBase+i*3)*4;
        indices.Store(o,vertexBase); indices.Store(o+4,vertexBase+i+1); indices.Store(o+8,vertexBase+i+2);
    }
}
"#;

const MESHLET_VSPS: &str = r#"
#define RS "RootFlags(ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT)"
struct V { float4 position : POSITION; float4 color : COLOR0; };
struct O { float4 position : SV_Position; float4 color : COLOR0; };
[RootSignature(RS)] O vs(V v) { O o; o.position=v.position; o.color=v.color; return o; }
float4 ps(O v) : SV_Target { return v.color; }
"#;

#[derive(Clone, Copy)]
#[allow(dead_code)]
enum MeshletPath {
    NativeMesh,
    ComputeDraw,
}

pub struct MeshletResult {
    pub pixels: Vec<u8>,
    pub vertices: Vec<MeshletVertex>,
    pub indices: Vec<u32>,
    pub args: [u32; 5],
    pub stats: [u32; 4],
    pub compute_us: f64,
    pub draw_us: f64,
    pub total_gpu_us: f64,
    pub sync_us: f64,
    pub submit_wait_us: f64,
    pub cpu_submit_us: f64,
    pub buffer_bytes: u64,
    pub pool_capacity: u64,
    pub pool_grew: bool,
    pub pool_growths: u32,
}

#[derive(Clone, Copy, PartialEq)]
enum In {
    Card,
    Upload,
    Back,
}

fn code(bytes: &[u8]) -> D3D12_SHADER_BYTECODE {
    D3D12_SHADER_BYTECODE {
        pShaderBytecode: bytes.as_ptr().cast(),
        BytecodeLength: bytes.len(),
    }
}

fn compile(source: &str, entry: PCSTR, target: PCSTR) -> Vec<u8> {
    let (mut output, mut errors): (Option<ID3DBlob>, Option<ID3DBlob>) = (None, None);
    unsafe {
        let result = D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            None,
            None,
            None,
            entry,
            target,
            1 << 20,
            0,
            &mut output,
            Some(&mut errors),
        );
        if result.is_err() {
            let blob = errors.unwrap();
            let text = std::slice::from_raw_parts(
                blob.GetBufferPointer().cast::<u8>(),
                blob.GetBufferSize(),
            );
            panic!("{}", String::from_utf8_lossy(text));
        }
        let blob = output.unwrap();
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
            .to_vec()
    }
}

fn dxc(source: &str, entry: &str, target: &str) -> Option<Vec<u8>> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let sdk = std::fs::read_dir("C:/Program Files (x86)/Windows Kits/10/bin").ok()?;
    let exe = sdk
        .flatten()
        .map(|entry| entry.path().join("x64/dxc.exe"))
        .filter(|path| path.exists())
        .max()?;
    let dir = std::env::temp_dir().join(format!(
        "victory-meshlet-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir(&dir).ok()?;
    let from = dir.join("shader.hlsl");
    let to = dir.join("shader.dxil");
    let result = (|| {
        std::fs::write(&from, source).ok()?;
        let output = std::process::Command::new(exe)
            .args(["-T", target, "-E", entry, "-Fo"])
            .arg(&to)
            .arg(&from)
            .output()
            .ok()?;
        if !output.status.success() {
            panic!(
                "DXC failed for {target}/{entry}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        std::fs::read(&to).ok()
    })();
    let _ = std::fs::remove_file(&from);
    let _ = std::fs::remove_file(&to);
    let _ = std::fs::remove_dir(&dir);
    result
}

fn buffer_desc(size: u64, flags: D3D12_RESOURCE_FLAGS) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: flags,
        ..Default::default()
    }
}

fn texture_desc(
    size: u32,
    format: DXGI_FORMAT,
    flags: D3D12_RESOURCE_FLAGS,
) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(size),
        Height: size,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Flags: flags,
        ..Default::default()
    }
}

fn committed(
    device: &ID3D12Device,
    place: In,
    desc: &D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> (ID3D12Resource, *mut u8) {
    let heap = match place {
        In::Card => D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        },
        In::Upload => D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_UPLOAD,
            ..Default::default()
        },
        In::Back => D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_READBACK,
            ..Default::default()
        },
    };
    let mut resource: Option<ID3D12Resource> = None;
    let mut data = std::ptr::null_mut();
    unsafe {
        device
            .CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                desc,
                state,
                None,
                &mut resource,
            )
            .unwrap();
        let resource = resource.unwrap();
        if place != In::Card {
            resource.Map(0, None, Some(&mut data)).unwrap();
        }
        (resource, data.cast())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyntheticResourceContract {
    pub input_stride: u32,
    pub max_meshlets: u32,
    pub max_vertices_per_meshlet: u32,
    pub max_indices_per_meshlet: u32,
    pub vertex_stride: u32,
    pub indirect_argument_stride: u32,
    pub threads_per_group: u32,
    pub input_srv_register: u32,
    pub metadata_uav_register: u32,
    pub block_totals_uav_register: u32,
    pub vertices_uav_register: u32,
    pub indices_uav_register: u32,
    pub indirect_arguments_uav_register: u32,
    pub statistics_uav_register: u32,
    pub element_count_root_register: u32,
}

pub const SYNTHETIC_RESOURCE_CONTRACT: SyntheticResourceContract = SyntheticResourceContract {
    input_stride: 48,
    max_meshlets: 32768,
    max_vertices_per_meshlet: 8,
    max_indices_per_meshlet: 18,
    vertex_stride: 32,
    indirect_argument_stride: 20,
    threads_per_group: 256,
    input_srv_register: 0,
    metadata_uav_register: 0,
    block_totals_uav_register: 1,
    vertices_uav_register: 2,
    indices_uav_register: 3,
    indirect_arguments_uav_register: 4,
    statistics_uav_register: 5,
    element_count_root_register: 0,
};

pub const VERIFIED_SHADER_SOURCE_IDENTITY: [u8; 32] = [
    0xfe, 0xa2, 0x8b, 0xac, 0x53, 0x63, 0xc1, 0x17, 0xab, 0x63, 0xc1, 0xfc, 0x33, 0xe3, 0x15, 0x98,
    0xf7, 0xbc, 0x71, 0x2e, 0x79, 0xf8, 0x60, 0xf5, 0x17, 0xac, 0xf0, 0x50, 0x78, 0xcd, 0xef, 0x2a,
];

pub fn synthetic_shader_source_identity() -> [u8; 32] {
    let mut hash = blake3::Hasher::new();
    hash.update(MESHLET_CS.as_bytes());
    hash.update(MESHLET_VSPS.as_bytes());
    *hash.finalize().as_bytes()
}
fn meshlet_root(device: &ID3D12Device, dxil: &[u8]) -> ID3D12RootSignature {
    // The test shaders embed their exact root-signature serialization.
    unsafe { device.CreateRootSignature(0, dxil).unwrap() }
}

fn moved(
    res: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: unsafe { std::mem::transmute_copy(res) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
        ..Default::default()
    }
}
fn meshlet_uav_barrier(resource: &ID3D12Resource) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            UAV: ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                pResource: ManuallyDrop::new(Some(resource.clone())),
            }),
        },
        ..Default::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyntheticWorkloadRegistration {
    pub shader_source_identity: [u8; 32],
    pub resources: SyntheticResourceContract,
}

/// The sole registered contract is this module's fixed controlled workload.
pub fn registered_synthetic_workload() -> &'static SyntheticWorkloadRegistration {
    static REGISTERED: std::sync::OnceLock<SyntheticWorkloadRegistration> =
        std::sync::OnceLock::new();
    REGISTERED.get_or_init(|| SyntheticWorkloadRegistration {
        shader_source_identity: VERIFIED_SHADER_SOURCE_IDENTITY,
        resources: SYNTHETIC_RESOURCE_CONTRACT,
    })
}
pub fn execute_selected(
    preference: BackendPreference,
    capabilities: &DeviceCapabilities,
    device: &ID3D12Device,
    queue: &ID3D12CommandQueue,
    input: &[MeshletInput],
) -> Result<MeshletResult, BackendDecision> {
    let actual_capabilities = query_device(device);
    if &actual_capabilities != capabilities {
        return Err(BackendDecision::Unsupported(
            "caller capability snapshot does not match the D3D12 device",
        ));
    }
    let mut queue_device: Option<ID3D12Device> = None;
    if unsafe { queue.GetDevice(&mut queue_device) }.is_err() {
        return Err(BackendDecision::Unsupported(
            "command queue device query failed",
        ));
    }
    let Some(queue_device) = queue_device else {
        return Err(BackendDecision::Unsupported(
            "command queue has no D3D12 device",
        ));
    };
    if unsafe { queue_device.GetAdapterLuid() } != unsafe { device.GetAdapterLuid() } {
        return Err(BackendDecision::Unsupported(
            "command queue belongs to a different D3D12 adapter",
        ));
    }
    if unsafe { queue.GetDesc() }.Type != D3D12_COMMAND_LIST_TYPE_DIRECT {
        return Err(BackendDecision::Unsupported(
            "synthetic executor requires the runtime direct queue",
        ));
    }
    let registration = registered_synthetic_workload();
    let bounds = match crate::mesh_backend::synthetic::output_bounds(input) {
        Ok(bounds) => bounds,
        Err(_) => {
            return Err(BackendDecision::Unsupported(
                "synthetic meshlet workload exceeds its validated geometry bounds",
            ));
        }
    };
    if registration.shader_source_identity != synthetic_shader_source_identity()
        || registration.resources != SYNTHETIC_RESOURCE_CONTRACT
        || bounds.meshlet_count > registration.resources.max_meshlets
    {
        return Err(BackendDecision::Unsupported(
            "synthetic workload registration or resource bounds are invalid",
        ));
    }
    execute_selected_backend(
        preference,
        WorkloadContract::SyntheticValidation,
        capabilities,
        || {
            Err(BackendDecision::Unsupported(
                "native execution remains owned by the caller",
            ))
        },
        || Ok(meshlet_run(MeshletPath::ComputeDraw, device, queue, input)),
    )?
}
/// Native Mesh Shader execution is exposed only as a comparison reference for
/// controlled diagnostics. Runtime dispatch never calls this function.
pub fn execute_native_mesh_reference(
    device: &ID3D12Device,
    queue: &ID3D12CommandQueue,
    input: &[MeshletInput],
) -> Result<MeshletResult, BackendDecision> {
    let capabilities = query_device(device);
    if !capabilities.native_mesh_supported() {
        return Err(BackendDecision::Unsupported(
            "native Mesh Shader reference is unsupported or its query failed",
        ));
    }
    let mut queue_device: Option<ID3D12Device> = None;
    if unsafe { queue.GetDevice(&mut queue_device) }.is_err()
        || queue_device.is_none()
        || unsafe { queue_device.as_ref().unwrap().GetAdapterLuid() }
            != unsafe { device.GetAdapterLuid() }
        || unsafe { queue.GetDesc() }.Type != D3D12_COMMAND_LIST_TYPE_DIRECT
    {
        return Err(BackendDecision::Unsupported(
            "reference command queue does not match the device direct queue",
        ));
    }
    Ok(meshlet_run(MeshletPath::NativeMesh, device, queue, input))
}
/// Capabilities queried from the runtime Host's already selected D3D12 device.
pub fn runtime_host_capabilities() -> Option<DeviceCapabilities> {
    crate::host::host().map(|host| query_device(&host.device))
}
/// Run only the explicitly selected synthetic contract on the runtime Host's
/// existing D3D12 device and direct queue. Unknown and native preferences are
/// returned to the caller; this function never substitutes a backend.
pub fn execute_runtime_host(
    preference: BackendPreference,
    input: &[MeshletInput],
) -> Result<MeshletResult, BackendDecision> {
    let Some(host) = crate::host::host() else {
        return Err(BackendDecision::Unsupported(
            "runtime D3D12 device is unavailable",
        ));
    };
    let capabilities = query_device(&host.device);
    execute_selected(preference, &capabilities, &host.device, host.queue(), input)
}
fn meshlet_run(
    path: MeshletPath,
    device: &ID3D12Device,
    queue: &ID3D12CommandQueue,
    input: &[MeshletInput],
) -> MeshletResult {
    assert!(
        input.len() <= 32768,
        "meshlet workload exceeds bounded capacity"
    );
    const W: u32 = 64;
    let pool_key = device.as_raw() as usize;
    unsafe {
        let meshlet_bytes =
            std::slice::from_raw_parts(input.as_ptr().cast::<u8>(), std::mem::size_of_val(input));
        let input_size = meshlet_bytes.len().max(48);
        let mut pool =
            BUFFERS.with(|pools| pools.borrow_mut().remove(&pool_key).unwrap_or_default());
        let needed = input.len().max(1) as u64;
        let grew = pool.capacity < needed;
        if grew {
            pool.capacity = needed
                .max(pool.capacity.saturating_mul(2))
                .next_power_of_two();
            let cap = pool.capacity;
            let (input_resource, input_map) = committed(
                device,
                In::Upload,
                &buffer_desc(cap * 48, D3D12_RESOURCE_FLAG_NONE),
                D3D12_RESOURCE_STATE_GENERIC_READ,
            );
            pool.input = Some(input_resource);
            pool.input_map = input_map;
            if matches!(path, MeshletPath::ComputeDraw) {
                let block_capacity = (cap as u32).div_ceil(256).max(1) as u64;
                pool.meta = Some(
                    committed(
                        device,
                        In::Card,
                        &buffer_desc(cap * 16, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS),
                        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    )
                    .0,
                );
                pool.blocks = Some(
                    committed(
                        device,
                        In::Card,
                        &buffer_desc(
                            block_capacity * 24,
                            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                        ),
                        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    )
                    .0,
                );
                pool.vertices = Some(
                    committed(
                        device,
                        In::Card,
                        &buffer_desc(
                            cap * 8 * size_of::<MeshletVertex>() as u64,
                            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                        ),
                        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    )
                    .0,
                );
                pool.indices = Some(
                    committed(
                        device,
                        In::Card,
                        &buffer_desc(cap * 18 * 4, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS),
                        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    )
                    .0,
                );
                pool.args = Some(
                    committed(
                        device,
                        In::Card,
                        &buffer_desc(20, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS),
                        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    )
                    .0,
                );
                pool.stats = Some(
                    committed(
                        device,
                        In::Card,
                        &buffer_desc(16, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS),
                        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    )
                    .0,
                );
            }
            pool.outputs_copy_source = false;
            pool.growths += 1;
        }
        let input_buf = pool.input.as_ref().unwrap().clone();
        let input_map = pool.input_map;
        std::ptr::write_bytes(input_map, 0, input_size);
        if !meshlet_bytes.is_empty() {
            std::ptr::copy_nonoverlapping(meshlet_bytes.as_ptr(), input_map, meshlet_bytes.len());
        }

        let allocator: ID3D12CommandAllocator = device
            .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
            .unwrap();
        let list: ID3D12GraphicsCommandList = device
            .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
            .unwrap();
        let mut list6: Option<ID3D12GraphicsCommandList6> = None;
        if matches!(path, MeshletPath::NativeMesh) {
            list6 = Some(list.cast().unwrap());
        }

        let ms = if matches!(path, MeshletPath::NativeMesh) {
            Some(dxc(MESHLET_MS, "main", "ms_6_6").unwrap())
        } else {
            None
        };
        let ps_dxil = if matches!(path, MeshletPath::NativeMesh) {
            Some(dxc(MESHLET_MS, "ps", "ps_6_0").unwrap())
        } else {
            None
        };
        let cs = if matches!(path, MeshletPath::ComputeDraw) {
            Some([
                dxc(MESHLET_CS, "classify", "cs_6_0").unwrap(),
                dxc(MESHLET_CS, "scanLocal", "cs_6_0").unwrap(),
                dxc(MESHLET_CS, "scanBlocks", "cs_6_0").unwrap(),
                dxc(MESHLET_CS, "scatter", "cs_6_0").unwrap(),
                dxc(MESHLET_CS, "small", "cs_6_0").unwrap(),
            ])
        } else {
            None
        };
        let (root, pso, gpipeline, signature, extra_compute) = match path {
            MeshletPath::NativeMesh => {
                #[repr(C, align(8))]
                struct Sub<T>(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE, T);
                #[repr(C)]
                struct Stream {
                    root: Sub<*mut std::ffi::c_void>,
                    ms: Sub<D3D12_SHADER_BYTECODE>,
                    ps: Sub<D3D12_SHADER_BYTECODE>,
                    blend: Sub<D3D12_BLEND_DESC>,
                    mask: Sub<u32>,
                    raster: Sub<D3D12_RASTERIZER_DESC>,
                    depth: Sub<D3D12_DEPTH_STENCIL_DESC>,
                    targets: Sub<D3D12_RT_FORMAT_ARRAY>,
                    dsv: Sub<DXGI_FORMAT>,
                    samples: Sub<DXGI_SAMPLE_DESC>,
                    topology: Sub<D3D12_PRIMITIVE_TOPOLOGY_TYPE>,
                }
                let root = meshlet_root(device, ms.as_ref().unwrap());
                let mut formats = D3D12_RT_FORMAT_ARRAY {
                    NumRenderTargets: 1,
                    ..Default::default()
                };
                formats.RTFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
                let mut blend = D3D12_BLEND_DESC::default();
                blend.RenderTarget[0].RenderTargetWriteMask = 15;
                let mut stream = Stream {
                    root: Sub(
                        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE,
                        root.as_raw(),
                    ),
                    ms: Sub(
                        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS,
                        code(ms.as_ref().unwrap()),
                    ),
                    ps: Sub(
                        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS,
                        code(ps_dxil.as_ref().unwrap()),
                    ),
                    blend: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_BLEND, blend),
                    mask: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_MASK, u32::MAX),
                    raster: Sub(
                        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER,
                        D3D12_RASTERIZER_DESC {
                            FillMode: D3D12_FILL_MODE_SOLID,
                            CullMode: D3D12_CULL_MODE_NONE,
                            ..Default::default()
                        },
                    ),
                    depth: Sub(
                        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL,
                        D3D12_DEPTH_STENCIL_DESC::default(),
                    ),
                    targets: Sub(
                        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS,
                        formats,
                    ),
                    dsv: Sub(
                        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL_FORMAT,
                        DXGI_FORMAT_UNKNOWN,
                    ),
                    samples: Sub(
                        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_DESC,
                        DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                    ),
                    topology: Sub(
                        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PRIMITIVE_TOPOLOGY,
                        D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                    ),
                };
                let desc = D3D12_PIPELINE_STATE_STREAM_DESC {
                    SizeInBytes: size_of::<Stream>(),
                    pPipelineStateSubobjectStream: (&raw mut stream).cast(),
                };
                let pso: ID3D12PipelineState = device
                    .cast::<ID3D12Device2>()
                    .unwrap()
                    .CreatePipelineState(&desc)
                    .unwrap();
                (root, pso, None, None, None)
            }
            MeshletPath::ComputeDraw => {
                let vs = compile(MESHLET_VSPS, s!("vs"), s!("vs_5_1"));
                let ps = compile(MESHLET_VSPS, s!("ps"), s!("ps_5_1"));
                let root: ID3D12RootSignature = device.CreateRootSignature(0, &vs).unwrap();
                let shaders = cs.as_ref().unwrap();
                let cpuroot = meshlet_root(device, &shaders[0]);
                let make_compute = |shader: &[u8]| {
                    device
                        .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                            pRootSignature: std::mem::transmute_copy(&cpuroot),
                            CS: code(shader),
                            ..Default::default()
                        })
                        .unwrap()
                };
                let compute_pipelines: [ID3D12PipelineState; 5] =
                    shaders.each_ref().map(|shader| make_compute(shader));
                let input_layout = [
                    D3D12_INPUT_ELEMENT_DESC {
                        SemanticName: s!("POSITION"),
                        Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
                        InputSlot: 0,
                        AlignedByteOffset: 0,
                        InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
                        ..Default::default()
                    },
                    D3D12_INPUT_ELEMENT_DESC {
                        SemanticName: s!("COLOR"),
                        SemanticIndex: 0,
                        Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
                        InputSlot: 0,
                        AlignedByteOffset: 16,
                        InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
                        ..Default::default()
                    },
                ];
                let mut blend = D3D12_BLEND_DESC::default();
                blend.RenderTarget[0].RenderTargetWriteMask = 15;
                let raster = D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                };
                let depth = D3D12_DEPTH_STENCIL_DESC {
                    DepthEnable: false.into(),
                    DepthWriteMask: D3D12_DEPTH_WRITE_MASK_ZERO,
                    DepthFunc: D3D12_COMPARISON_FUNC_LESS_EQUAL,
                    StencilEnable: false.into(),
                    StencilReadMask: 0xff,
                    StencilWriteMask: 0xff,
                    ..Default::default()
                };
                let graphics_desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    VS: code(&vs),
                    PS: code(&ps),
                    BlendState: blend,
                    SampleMask: u32::MAX,
                    RasterizerState: raster,
                    DepthStencilState: depth,
                    InputLayout: D3D12_INPUT_LAYOUT_DESC {
                        pInputElementDescs: input_layout.as_ptr(),
                        NumElements: input_layout.len() as u32,
                    },
                    PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                    NumRenderTargets: 1,
                    RTVFormats: [
                        DXGI_FORMAT_R8G8B8A8_UNORM,
                        DXGI_FORMAT_UNKNOWN,
                        DXGI_FORMAT_UNKNOWN,
                        DXGI_FORMAT_UNKNOWN,
                        DXGI_FORMAT_UNKNOWN,
                        DXGI_FORMAT_UNKNOWN,
                        DXGI_FORMAT_UNKNOWN,
                        DXGI_FORMAT_UNKNOWN,
                    ],
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    ..Default::default()
                };
                let gpso: ID3D12PipelineState =
                    device.CreateGraphicsPipelineState(&graphics_desc).unwrap();
                let arg = D3D12_INDIRECT_ARGUMENT_DESC {
                    Type: D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED,
                    ..Default::default()
                };
                let sig_desc = D3D12_COMMAND_SIGNATURE_DESC {
                    ByteStride: 20,
                    NumArgumentDescs: 1,
                    pArgumentDescs: &arg,
                    NodeMask: 0,
                };
                let mut sig: Option<ID3D12CommandSignature> = None;
                device
                    .CreateCommandSignature(&sig_desc, None::<&ID3D12RootSignature>, &mut sig)
                    .unwrap();
                (
                    cpuroot,
                    compute_pipelines[0].clone(),
                    Some((root, gpso)),
                    Some(sig.unwrap()),
                    Some([
                        compute_pipelines[1].clone(),
                        compute_pipelines[2].clone(),
                        compute_pipelines[3].clone(),
                        compute_pipelines[4].clone(),
                    ]),
                )
            }
        };
        let target_desc = texture_desc(
            W,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
        );
        let (target, _) = committed(
            device,
            In::Card,
            &target_desc,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
        );
        let rtv_heap: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 1,
                ..Default::default()
            })
            .unwrap();
        device.CreateRenderTargetView(&target, None, rtv_heap.GetCPUDescriptorHandleForHeapStart());
        let count = input.len() as u64;
        let vb_size = count
            .max(1)
            .checked_mul(8 * size_of::<MeshletVertex>() as u64)
            .expect("vertex buffer size overflow");
        let ib_size = count
            .max(1)
            .checked_mul(18 * 4)
            .expect("index buffer size overflow");
        assert!(
            vb_size <= u32::MAX as u64 && ib_size <= u32::MAX as u64,
            "test buffer exceeds D3D12 view size"
        );
        let buffer_bytes = pool.capacity * 48
            + pool.capacity * 16
            + (pool.capacity as u32).div_ceil(256).max(1) as u64 * 24
            + pool.capacity * (8 * size_of::<MeshletVertex>() as u64 + 18 * 4)
            + 20
            + 16;
        let (meta, blocks, vb, ib, args, stats) = if matches!(path, MeshletPath::ComputeDraw) {
            (
                pool.meta.clone(),
                pool.blocks.clone(),
                pool.vertices.clone(),
                pool.indices.clone(),
                pool.args.clone(),
                pool.stats.clone(),
            )
        } else {
            (None, None, None, None, None, None)
        };
        let read_pixels = committed(
            device,
            In::Back,
            &buffer_desc(u64::from(W) * u64::from(W) * 4, D3D12_RESOURCE_FLAG_NONE),
            D3D12_RESOURCE_STATE_COPY_DEST,
        )
        .0;
        let read_vb = if vb.is_some() {
            Some(
                committed(
                    device,
                    In::Back,
                    &buffer_desc(vb_size, D3D12_RESOURCE_FLAG_NONE),
                    D3D12_RESOURCE_STATE_COPY_DEST,
                )
                .0,
            )
        } else {
            None
        };
        let read_ib = if ib.is_some() {
            Some(
                committed(
                    device,
                    In::Back,
                    &buffer_desc(ib_size, D3D12_RESOURCE_FLAG_NONE),
                    D3D12_RESOURCE_STATE_COPY_DEST,
                )
                .0,
            )
        } else {
            None
        };
        let read_args = if args.is_some() {
            Some(
                committed(
                    device,
                    In::Back,
                    &buffer_desc(20, D3D12_RESOURCE_FLAG_NONE),
                    D3D12_RESOURCE_STATE_COPY_DEST,
                )
                .0,
            )
        } else {
            None
        };
        let read_stats = if stats.is_some() {
            Some(
                committed(
                    device,
                    In::Back,
                    &buffer_desc(16, D3D12_RESOURCE_FLAG_NONE),
                    D3D12_RESOURCE_STATE_COPY_DEST,
                )
                .0,
            )
        } else {
            None
        };
        let mut queries: Option<ID3D12QueryHeap> = None;
        device
            .CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC {
                    Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                    Count: 4,
                    NodeMask: 0,
                },
                &mut queries,
            )
            .unwrap();
        let queries = queries.unwrap();
        let query_read = committed(
            device,
            In::Back,
            &buffer_desc(32, D3D12_RESOURCE_FLAG_NONE),
            D3D12_RESOURCE_STATE_COPY_DEST,
        )
        .0;
        let freq = queue.GetTimestampFrequency().unwrap();
        let cpu_record_begin = std::time::Instant::now();
        if matches!(path, MeshletPath::ComputeDraw) {
            list.SetComputeRootSignature(&root);
            list.SetPipelineState(&pso);
            list.SetComputeRootShaderResourceView(0, input_buf.GetGPUVirtualAddress());
            let outputs = [
                meta.as_ref().unwrap(),
                blocks.as_ref().unwrap(),
                vb.as_ref().unwrap(),
                ib.as_ref().unwrap(),
                args.as_ref().unwrap(),
                stats.as_ref().unwrap(),
            ];
            for (i, res) in outputs.iter().enumerate() {
                list.SetComputeRootUnorderedAccessView(i as u32 + 1, res.GetGPUVirtualAddress());
            }
            list.SetComputeRoot32BitConstant(7, input.len() as u32, 0);
            if pool.outputs_copy_source {
                list.ResourceBarrier(&[
                    moved(
                        vb.as_ref().unwrap(),
                        D3D12_RESOURCE_STATE_COPY_SOURCE,
                        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    ),
                    moved(
                        ib.as_ref().unwrap(),
                        D3D12_RESOURCE_STATE_COPY_SOURCE,
                        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    ),
                    moved(
                        args.as_ref().unwrap(),
                        D3D12_RESOURCE_STATE_COPY_SOURCE,
                        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    ),
                    moved(
                        stats.as_ref().unwrap(),
                        D3D12_RESOURCE_STATE_COPY_SOURCE,
                        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    ),
                ]);
            }
            list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            if input.len() <= 16 {
                list.SetPipelineState(&extra_compute.as_ref().unwrap()[3]);
                list.Dispatch(1, 1, 1);
            } else {
                let groups = (input.len() as u32).div_ceil(256).max(1);
                list.Dispatch(groups, 1, 1);
                list.ResourceBarrier(&[meshlet_uav_barrier(meta.as_ref().unwrap())]);
                list.SetPipelineState(&extra_compute.as_ref().unwrap()[0]);
                list.Dispatch(groups, 1, 1);
                list.ResourceBarrier(&[
                    meshlet_uav_barrier(meta.as_ref().unwrap()),
                    meshlet_uav_barrier(blocks.as_ref().unwrap()),
                ]);
                list.SetPipelineState(&extra_compute.as_ref().unwrap()[1]);
                list.Dispatch(1, 1, 1);
                list.ResourceBarrier(&[meshlet_uav_barrier(blocks.as_ref().unwrap())]);
                list.SetPipelineState(&extra_compute.as_ref().unwrap()[2]);
                list.Dispatch(groups, 1, 1);
            }
            list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            list.ResourceBarrier(&[
                moved(
                    vb.as_ref().unwrap(),
                    D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER,
                ),
                moved(
                    ib.as_ref().unwrap(),
                    D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    D3D12_RESOURCE_STATE_INDEX_BUFFER,
                ),
                moved(
                    args.as_ref().unwrap(),
                    D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT,
                ),
            ]);
        }
        let rtv = rtv_heap.GetCPUDescriptorHandleForHeapStart();
        list.OMSetRenderTargets(1, Some(&rtv), false, None);
        list.ClearRenderTargetView(rtv, &[0.0, 0.0, 0.0, 0.0], None);
        list.RSSetViewports(&[D3D12_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: W as f32,
            Height: W as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        }]);
        list.RSSetScissorRects(&[RECT {
            left: 0,
            top: 0,
            right: W as i32,
            bottom: W as i32,
        }]);
        list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 2);
        match path {
            MeshletPath::NativeMesh => {
                list.SetGraphicsRootSignature(&root);
                list.SetPipelineState(&pso);
                list.SetGraphicsRootShaderResourceView(0, input_buf.GetGPUVirtualAddress());
                list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0);
                list6
                    .as_ref()
                    .unwrap()
                    .DispatchMesh(input.len() as u32, 1, 1);
                list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            }
            MeshletPath::ComputeDraw => {
                let (graphics_root, gpso) = gpipeline.as_ref().unwrap();
                list.SetGraphicsRootSignature(graphics_root);
                list.SetPipelineState(gpso);
                list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                list.IASetVertexBuffers(
                    0,
                    Some(&[D3D12_VERTEX_BUFFER_VIEW {
                        BufferLocation: vb.as_ref().unwrap().GetGPUVirtualAddress(),
                        SizeInBytes: vb_size as u32,
                        StrideInBytes: size_of::<MeshletVertex>() as u32,
                    }]),
                );
                list.IASetIndexBuffer(Some(&D3D12_INDEX_BUFFER_VIEW {
                    BufferLocation: ib.as_ref().unwrap().GetGPUVirtualAddress(),
                    SizeInBytes: ib_size as u32,
                    Format: DXGI_FORMAT_R32_UINT,
                }));
                list.ExecuteIndirect(
                    signature.as_ref().unwrap(),
                    1,
                    args.as_ref().unwrap(),
                    0,
                    None,
                    0,
                );
            }
        }
        list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 3);
        if let Some(vb) = &vb {
            list.ResourceBarrier(&[
                moved(
                    vb,
                    D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                ),
                moved(
                    ib.as_ref().unwrap(),
                    D3D12_RESOURCE_STATE_INDEX_BUFFER,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                ),
                moved(
                    args.as_ref().unwrap(),
                    D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                ),
                moved(
                    stats.as_ref().unwrap(),
                    D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                ),
            ]);
            list.CopyBufferRegion(read_vb.as_ref().unwrap(), 0, vb, 0, vb_size);
            list.CopyBufferRegion(
                read_ib.as_ref().unwrap(),
                0,
                ib.as_ref().unwrap(),
                0,
                ib_size,
            );
            list.CopyBufferRegion(
                read_args.as_ref().unwrap(),
                0,
                args.as_ref().unwrap(),
                0,
                20,
            );
            list.CopyBufferRegion(
                read_stats.as_ref().unwrap(),
                0,
                stats.as_ref().unwrap(),
                0,
                16,
            );
        }
        list.ResourceBarrier(&[moved(
            &target,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
            Offset: 0,
            Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                Width: W,
                Height: W,
                Depth: 1,
                RowPitch: W * 4,
            },
        };
        list.CopyTextureRegion(
            &D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&read_pixels),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: footprint,
                },
            },
            0,
            0,
            0,
            &D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&target),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    SubresourceIndex: 0,
                },
            },
            None,
        );
        list.ResolveQueryData(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0, 4, &query_read, 0);
        list.Close().unwrap();
        let lists = [Some(list.cast().unwrap())];
        queue.ExecuteCommandLists(&lists);
        let cpu_submit_us = cpu_record_begin.elapsed().as_secs_f64() * 1e6;
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        queue.Signal(&fence, 1).unwrap();
        let event = CreateEventW(None, false, false, None).unwrap();
        fence.SetEventOnCompletion(1, event).unwrap();
        let began = std::time::Instant::now();
        WaitForSingleObject(event, INFINITE);
        let submit_wait_us = began.elapsed().as_secs_f64() * 1e6;
        let map_read = |resource: &ID3D12Resource, size: usize| {
            let mut p = std::ptr::null_mut();
            resource.Map(0, None, Some(&mut p)).unwrap();
            let b = std::slice::from_raw_parts(p.cast::<u8>(), size).to_vec();
            resource.Unmap(0, None);
            b
        };
        let pixels = map_read(&read_pixels, (W * W * 4) as usize);
        let (vertices, indices, draw_args, draw_stats) = if vb.is_some() {
            let v = map_read(read_vb.as_ref().unwrap(), vb_size as usize);
            let i = map_read(read_ib.as_ref().unwrap(), ib_size as usize);
            let a = map_read(read_args.as_ref().unwrap(), 20);
            let s = map_read(read_stats.as_ref().unwrap(), 16);
            let count = u32::from_le_bytes(a[0..4].try_into().unwrap()) as usize;
            let nverts = u32::from_le_bytes(s[2 * 4..3 * 4].try_into().unwrap()) as usize;
            let v: Vec<MeshletVertex> =
                std::slice::from_raw_parts(v.as_ptr().cast::<MeshletVertex>(), nverts).to_vec();
            let i: Vec<u32> = i[..count * 4]
                .chunks_exact(4)
                .map(|x| u32::from_le_bytes(x.try_into().unwrap()))
                .collect();
            let mut ar = [0; 5];
            for (k, x) in ar.iter_mut().enumerate() {
                *x = u32::from_le_bytes(a[k * 4..k * 4 + 4].try_into().unwrap());
            }
            let mut st = [0; 4];
            for (k, x) in st.iter_mut().enumerate() {
                *x = u32::from_le_bytes(s[k * 4..k * 4 + 4].try_into().unwrap());
            }
            (v, i, ar, st)
        } else {
            (Vec::new(), Vec::new(), [0; 5], [0; 4])
        };
        let q = map_read(&query_read, 32);
        let t0 = u64::from_le_bytes(q[0..8].try_into().unwrap());
        let t1 = u64::from_le_bytes(q[8..16].try_into().unwrap());
        let t2 = u64::from_le_bytes(q[16..24].try_into().unwrap());
        let t3 = u64::from_le_bytes(q[24..32].try_into().unwrap());
        let gpu_scale = 1e6 / freq as f64;
        let compute_us = if matches!(path, MeshletPath::ComputeDraw) {
            (t1 - t0) as f64 * gpu_scale
        } else {
            0.0
        };
        let draw_us = (t3 - t2) as f64 * gpu_scale;
        let total_gpu_us = (t3 - t0) as f64 * gpu_scale;
        let _ = CloseHandle(event);
        if matches!(path, MeshletPath::ComputeDraw) {
            pool.outputs_copy_source = true;
        }
        let pool_capacity = pool.capacity;
        let pool_growths = pool.growths;
        BUFFERS.with(|pools| {
            pools.borrow_mut().insert(pool_key, pool);
        });
        MeshletResult {
            pixels,
            vertices,
            indices,
            args: draw_args,
            stats: draw_stats,
            compute_us,
            draw_us,
            total_gpu_us,
            sync_us: (total_gpu_us - compute_us - draw_us).max(0.0),
            submit_wait_us,
            cpu_submit_us,
            buffer_bytes,
            pool_capacity,
            pool_grew: grew,
            pool_growths,
        }
    }
}

pub fn synthetic_workload(count: usize, visibility: u8) -> Vec<MeshletInput> {
    assert!(count <= 32768, "workload exceeds validated test maximum");
    let columns = (count as f32).sqrt().ceil() as usize;
    let rows = count.div_ceil(columns.max(1));
    (0..count)
        .map(|i| {
            let col = i % columns;
            let row = i / columns;
            let sx = 1.92 / columns as f32;
            let sy = 1.92 / rows as f32;
            let left = -0.96 + col as f32 * sx + sx * 0.08;
            let top = -0.96 + row as f32 * sy + sy * 0.08;
            let palette = [
                [1.0, 0.2, 0.1, 1.0],
                [0.1, 1.0, 0.2, 1.0],
                [0.2, 0.1, 1.0, 1.0],
                [1.0, 0.8, 0.1, 1.0],
            ];
            MeshletInput {
                rect: [left, top, left + sx * 0.84, top + sy * 0.84],
                color: palette[i % palette.len()],
                visible: match visibility {
                    0 => 1,
                    1 => u32::from(i % 3 != 0),
                    _ => 0,
                },
                vertices: 3 + (i % 6) as u32,
                primitives: 1 + (i % 6) as u32,
                padding: 0,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_registration_has_an_identity_and_checked_resource_layout() {
        let registered = registered_synthetic_workload();
        assert_eq!(
            registered.shader_source_identity,
            VERIFIED_SHADER_SOURCE_IDENTITY
        );
        assert_eq!(
            synthetic_shader_source_identity(),
            VERIFIED_SHADER_SOURCE_IDENTITY
        );
        assert_eq!(registered.resources, SYNTHETIC_RESOURCE_CONTRACT);
        assert_eq!(
            registered.resources.input_stride as usize,
            size_of::<MeshletInput>()
        );
        assert_eq!(
            registered.resources.vertex_stride as usize,
            size_of::<MeshletVertex>()
        );
        eprintln!(
            "synthetic shader source identity={:02x?}",
            registered.shader_source_identity
        );
    }
}
