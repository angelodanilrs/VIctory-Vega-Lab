//! Command-list Compute-to-Draw path for the exact repository-owned Phase 9.7
//! triangle contract. It records into the caller's open list and bound target;
//! it does not allocate a private queue or render target.

use std::mem::ManuallyDrop;
use std::sync::OnceLock;

use windows::Win32::Foundation::RECT;
use windows::Win32::Foundation::{E_FAIL, FreeLibrary, HMODULE};
use windows::Win32::Graphics::Direct3D::Dxc::{
    CLSID_DxcCompiler, DXC_CP_UTF8, DXC_OUT_ERRORS, DXC_OUT_OBJECT, DxcBuffer, IDxcBlob,
    IDxcCompiler3, IDxcIncludeHandler, IDxcResult,
};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Error, Interface, PCWSTR, Result, s};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use crate::host::HostList;

fn at<T>(result: Result<T>, stage: &'static str) -> Result<T> {
    result.map_err(|error| windows::core::Error::new(error.code(), format!("{stage}: {error}")))
}

const COMPUTE: &str = r#"
#define RS "RootFlags(0), UAV(u0), UAV(u1)"
RWByteAddressBuffer vertices : register(u0);
RWByteAddressBuffer indices : register(u1);

[RootSignature(RS)]
[numthreads(3, 1, 1)]
void main(uint3 tid : SV_GroupThreadID, uint3 group : SV_GroupID) {
    float4 p[3] = {
        float4(-1.0, -1.0, 0.5, 1.0),
        float4( 3.0, -1.0, 0.5, 1.0),
        float4(-1.0,  3.0, 0.5, 1.0)
    };
    if (tid.x < 3) {
        uint vertex = group.x * 3 + tid.x;
        vertices.Store4(vertex * 16, asuint(p[tid.x]));
        indices.Store(vertex * 4, vertex);
    }
}
"#;

// D3D12 rejects mixing this translated DXIL pixel shader with FXC/DXBC VS.
const VERTEX_HLSL: &str = include_str!("shaders/application_triangle_vs.hlsl");

static VERTEX_DXIL: OnceLock<std::result::Result<Vec<u8>, String>> = OnceLock::new();
static RESOURCE_COMPUTE_DXIL: OnceLock<std::result::Result<Vec<u8>, String>> = OnceLock::new();
static INDEXED_RESOURCE_COMPUTE_DXIL: OnceLock<std::result::Result<Vec<u8>, String>> =
    OnceLock::new();
static VARIABLE_RESOURCE_COMPUTE_DXIL: OnceLock<std::result::Result<Vec<u8>, String>> =
    OnceLock::new();
static MESHLET_FLAGS_COMPACT_DXIL: OnceLock<std::result::Result<Vec<u8>, String>> = OnceLock::new();
static MESHLET_FRUSTUM_COMPACT_DXIL: OnceLock<std::result::Result<Vec<u8>, String>> =
    OnceLock::new();
#[cfg(feature = "diagnostics")]
static LAST_RESOURCE_GEOMETRY: std::sync::Mutex<
    Option<(ID3D12Resource, ID3D12Resource, usize, usize)>,
> = std::sync::Mutex::new(None);
#[cfg(feature = "diagnostics")]
static LAST_MESHLET_COMPACT: std::sync::Mutex<
    Option<(
        ID3D12Resource,
        ID3D12Resource,
        ID3D12Resource,
        usize,
        usize,
        usize,
    )>,
> = std::sync::Mutex::new(None);
#[cfg(feature = "diagnostics")]
static LAST_MESHLET_MEMORY: std::sync::Mutex<Option<(u64, u64)>> = std::sync::Mutex::new(None);
#[cfg(feature = "diagnostics")]
static LAST_MESHLET_TIMING: std::sync::Mutex<Option<(ID3D12Resource, u64)>> =
    std::sync::Mutex::new(None);

const RESOURCE_COMPUTE: &str = r#"
#define RS "RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED), RootConstants(num32BitConstants=1, b0), UAV(u0), UAV(u1)"
cbuffer Root : register(b0) { uint ResourceIndex; };
RWByteAddressBuffer vertices : register(u0);
RWByteAddressBuffer indices : register(u1);

[RootSignature(RS)]
[numthreads(3, 1, 1)]
void main(uint3 tid : SV_GroupThreadID) {
    Buffer<float4> positions = ResourceDescriptorHeap[ResourceIndex];
    float4 position = positions.Load(tid.x);
    uint address = tid.x * 16;
    vertices.Store4(address, asuint(float4(position.xyz, 1.0)));
    indices.Store(tid.x * 4, tid.x);
}
"#;

const INDEXED_RESOURCE_COMPUTE: &str = r#"
#define RS "RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED), RootConstants(num32BitConstants=2, b0), UAV(u0), UAV(u1)"
cbuffer Root : register(b0) { uint PositionIndex; uint PrimitiveIndex; };
RWByteAddressBuffer vertices : register(u0);
RWByteAddressBuffer indices : register(u1);

[RootSignature(RS)]
[numthreads(6, 1, 1)]
void main(uint3 tid : SV_GroupThreadID) {
    Buffer<float4> positions = ResourceDescriptorHeap[PositionIndex];
    Buffer<uint> primitives = ResourceDescriptorHeap[PrimitiveIndex];
    if (tid.x < 4) {
        float4 p = positions.Load(tid.x);
        vertices.Store4(tid.x * 16, asuint(float4(p.xyz, 1.0)));
    } else {
        uint packed = primitives.Load(tid.x - 4);
        uint primitive = tid.x - 4;
        indices.Store(primitive * 12, packed & 0x3ff);
        indices.Store(primitive * 12 + 4, (packed >> 10) & 0x3ff);
        indices.Store(primitive * 12 + 8, (packed >> 20) & 0x3ff);
    }
}
"#;

const VARIABLE_RESOURCE_COMPUTE: &str = r#"
#define RS "RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED), RootConstants(num32BitConstants=2, b0), UAV(u0), UAV(u1)"
cbuffer Root : register(b0) { uint PositionIndex; uint PrimitiveIndex; };
RWByteAddressBuffer vertices : register(u0);
RWByteAddressBuffer indices : register(u1);

[RootSignature(RS)]
[numthreads(8, 1, 1)]
void main(uint3 tid : SV_GroupThreadID) {
    Buffer<float4> positions = ResourceDescriptorHeap[PositionIndex];
    Buffer<uint> primitives = ResourceDescriptorHeap[PrimitiveIndex];
    uint vertexCount = min(primitives.Load(30), 8);
    uint primitiveCount = min(primitives.Load(31), 4);
    if (tid.x < 8) {
        float4 p = tid.x < vertexCount ? positions.Load(tid.x) : float4(0.0, 0.0, 0.0, 0.0);
        vertices.Store4(tid.x * 16, asuint(float4(p.xyz, tid.x < vertexCount ? 1.0 : 0.0)));
    }
    if (tid.x < 4) {
        uint packed = tid.x < primitiveCount ? primitives.Load(tid.x) : 0;
        uint i0 = packed & 0x3ff;
        uint i1 = (packed >> 10) & 0x3ff;
        uint i2 = (packed >> 20) & 0x3ff;
        if (tid.x >= primitiveCount || i0 >= vertexCount || i1 >= vertexCount || i2 >= vertexCount) {
            i0 = 0; i1 = 0; i2 = 0;
        }
        indices.Store(tid.x * 12, i0);
        indices.Store(tid.x * 12 + 4, i1);
        indices.Store(tid.x * 12 + 8, i2);
    }
}
"#;

// The two fixture meshlets are scanned in one group. Lane 0/1 performs the
// same culling predicate as the native reference, then an exclusive prefix
// assigns compacted output slots. The fixed capacity is six vertices and six
// indices; indirect arguments expose only the compacted prefix to the draw.
const MESHLET_FLAGS_COMPACT_COMPUTE: &str = r#"
#define RS "RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED | SAMPLER_HEAP_DIRECTLY_INDEXED), RootConstants(num32BitConstants=2, b0), UAV(u0), UAV(u1), UAV(u2)"
cbuffer Root : register(b0) { uint DescriptorBase; uint MeshletCount; };
RWByteAddressBuffer vertices : register(u0);
RWByteAddressBuffer indices : register(u1);
RWByteAddressBuffer arguments : register(u2);
groupshared uint visiblePrefix[2];

float4 loadMeshletRecord(uint lane, uint record) {
    if (lane == 0) {
        Buffer<float4> first = ResourceDescriptorHeap[DescriptorBase];
        return first.Load(record);
    }
    Buffer<float4> second = ResourceDescriptorHeap[DescriptorBase + 1];
    return second.Load(record);
}

[RootSignature(RS)]
[numthreads(2, 1, 1)]
void main(uint lane : SV_GroupThreadID) {
    bool active = lane < MeshletCount;
    bool visible = active && loadMeshletRecord(lane, 3).x != 0.0;
    visiblePrefix[lane] = visible ? 1 : 0;
    GroupMemoryBarrierWithGroupSync();
    uint totalVisible = visiblePrefix[0] + visiblePrefix[1];
    uint compactSlot = lane == 0 ? 0 : visiblePrefix[0];

    // Clear each lane's reserved slot before any lane scatters compact data.
    [unroll] for (uint vertex = 0; vertex < 3; ++vertex) {
        uint reservedVertex = lane * 3 + vertex;
        vertices.Store4(reservedVertex * 16, uint4(0, 0, 0, 0));
        indices.Store(reservedVertex * 4, 0);
    }
    GroupMemoryBarrierWithGroupSync();
    if (visible) {
        uint vertexBase = compactSlot * 3;
        [unroll] for (uint vertex = 0; vertex < 3; ++vertex) {
            vertices.Store4((vertexBase + vertex) * 16, asuint(loadMeshletRecord(lane, vertex)));
            indices.Store((vertexBase + vertex) * 4, vertexBase + vertex);
        }
    }
    GroupMemoryBarrierWithGroupSync();
    if (lane == 1) {
        arguments.Store(0, totalVisible * 3);
        arguments.Store(4, 1);
        arguments.Store(8, 0);
        arguments.Store(12, 0);
        arguments.Store(16, 0);
    }
}
"#;

const MESHLET_FRUSTUM_COMPACT_COMPUTE: &str = r#"
#define RS "RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED | SAMPLER_HEAP_DIRECTLY_INDEXED), RootConstants(num32BitConstants=2, b0), UAV(u0), UAV(u1), UAV(u2)"
cbuffer Root : register(b0) { uint DescriptorBase; uint MeshletCount; };
RWByteAddressBuffer vertices : register(u0);
RWByteAddressBuffer indices : register(u1);
RWByteAddressBuffer arguments : register(u2);
groupshared uint visiblePrefix[2];

float4 loadMeshletRecord(uint lane, uint record) {
    if (lane == 0) {
        Buffer<float4> first = ResourceDescriptorHeap[DescriptorBase];
        return first.Load(record);
    }
    Buffer<float4> second = ResourceDescriptorHeap[DescriptorBase + 1];
    return second.Load(record);
}

[RootSignature(RS)]
[numthreads(2, 1, 1)]
void main(uint lane : SV_GroupThreadID) {
    bool active = lane < MeshletCount;
    uint minX = active ? asuint(loadMeshletRecord(lane, 3).x) : 0;
    uint maxX = active ? asuint(loadMeshletRecord(lane, 4).x) : 0;
    uint minY = active ? asuint(loadMeshletRecord(lane, 5).x) : 0;
    uint maxY = active ? asuint(loadMeshletRecord(lane, 6).x) : 0;
    uint left = active ? asuint(loadMeshletRecord(lane, 7).x) : 0;
    uint right = active ? asuint(loadMeshletRecord(lane, 8).x) : 0;
    uint bottom = active ? asuint(loadMeshletRecord(lane, 9).x) : 0;
    uint top = active ? asuint(loadMeshletRecord(lane, 10).x) : 0;
    bool visible = active && maxX >= left && minX <= right && maxY >= bottom && minY <= top;
    visiblePrefix[lane] = visible ? 1 : 0;
    GroupMemoryBarrierWithGroupSync();
    uint totalVisible = visiblePrefix[0] + visiblePrefix[1];
    uint compactSlot = lane == 0 ? 0 : visiblePrefix[0];

    [unroll] for (uint vertex = 0; vertex < 3; ++vertex) {
        uint reservedVertex = lane * 3 + vertex;
        vertices.Store4(reservedVertex * 16, uint4(0, 0, 0, 0));
        indices.Store(reservedVertex * 4, 0);
    }
    GroupMemoryBarrierWithGroupSync();
    if (visible) {
        uint vertexBase = compactSlot * 3;
        [unroll] for (uint vertex = 0; vertex < 3; ++vertex) {
            vertices.Store4((vertexBase + vertex) * 16, asuint(loadMeshletRecord(lane, vertex)));
            indices.Store((vertexBase + vertex) * 4, vertexBase + vertex);
        }
    }
    GroupMemoryBarrierWithGroupSync();
    if (lane == 1) {
        arguments.Store(0, totalVisible * 3);
        arguments.Store(4, 1);
        arguments.Store(8, 0);
        arguments.Store(12, 0);
        arguments.Store(16, 0);
    }
}
"#;

struct DxcModule(HMODULE);

impl Drop for DxcModule {
    fn drop(&mut self) {
        // SAFETY: this handle was returned by LoadLibraryW and all COM objects
        // created from it are dropped before the module guard.
        let _ = unsafe { FreeLibrary(self.0) };
    }
}

fn load_dxc_module() -> std::result::Result<DxcModule, String> {
    use std::os::windows::ffi::OsStrExt;

    let program_files = std::env::var_os("ProgramFiles(x86)")
        .ok_or_else(|| "32-bit Program Files path is unavailable".to_owned())?;
    let sdk_bins = std::path::PathBuf::from(program_files).join("Windows Kits/10/bin");
    let mut versions = std::fs::read_dir(sdk_bins)
        .map_err(|error| format!("cannot enumerate installed Windows SDKs: {error}"))?
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path().join("x64/dxcompiler.dll"))
        .filter(|path| path.is_file())
        .collect::<Vec<_>>();
    versions.sort();
    versions.reverse();

    for path in versions {
        let wide = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        // Load by an absolute path under the installed Windows SDK, avoiding
        // the current-directory DLL search path.
        let module = unsafe { LoadLibraryW(wide.as_ptr()) };
        if !module.is_null() {
            return Ok(DxcModule(HMODULE(module)));
        }
    }
    Err("dxcompiler.dll was not found in an installed x64 Windows SDK".to_owned())
}

fn compile_dxil(source: &str, target: &str) -> std::result::Result<Vec<u8>, String> {
    let module = load_dxc_module()?;
    let proc = unsafe { GetProcAddress(module.0.0, c"DxcCreateInstance".as_ptr().cast()) }
        .ok_or_else(|| "dxcompiler.dll does not export DxcCreateInstance".to_owned())?;
    type CreateInstance = unsafe extern "system" fn(
        *const windows::core::GUID,
        *const windows::core::GUID,
        *mut *mut std::ffi::c_void,
    ) -> windows::core::HRESULT;
    // FARPROC and this COM entrypoint are both system-call function pointers.
    let create: CreateInstance = unsafe { std::mem::transmute(proc) };
    let mut raw = std::ptr::null_mut();
    unsafe { create(&CLSID_DxcCompiler, &IDxcCompiler3::IID, &mut raw) }
        .ok()
        .map_err(|error| format!("DxcCreateInstance(IDxcCompiler3) failed: {error}"))?;
    if raw.is_null() {
        return Err("DxcCreateInstance(IDxcCompiler3) returned null".to_owned());
    }
    // SAFETY: DxcCreateInstance returned an owned IDxcCompiler3 pointer.
    let compiler: IDxcCompiler3 = unsafe { Interface::from_raw(raw.cast()) };
    let source = DxcBuffer {
        Ptr: source.as_ptr().cast(),
        Size: source.len(),
        Encoding: DXC_CP_UTF8.0,
    };
    let arg_storage = [
        "-E",
        "main",
        "-T",
        target,
        "-Qstrip_debug",
        "-Qstrip_reflect",
    ]
    .map(|arg| {
        arg.encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>()
    });
    let args = arg_storage
        .iter()
        .map(|arg| PCWSTR(arg.as_ptr()))
        .collect::<Vec<_>>();
    let result: IDxcResult = unsafe {
        compiler.Compile::<Option<&IDxcIncludeHandler>, IDxcResult>(&source, Some(&args), None)
    }
    .map_err(|error| format!("DXC Compile failed: {error}"))?;
    let status =
        unsafe { result.GetStatus() }.map_err(|error| format!("DXC GetStatus failed: {error}"))?;
    if status.is_err() {
        let mut name = None;
        let mut errors: Option<IDxcBlob> = None;
        let diagnostic = unsafe { result.GetOutput(DXC_OUT_ERRORS, &mut name, &mut errors) }
            .ok()
            .and(errors)
            .map(|blob| unsafe {
                String::from_utf8_lossy(std::slice::from_raw_parts(
                    blob.GetBufferPointer().cast::<u8>(),
                    blob.GetBufferSize(),
                ))
                .into_owned()
            })
            .unwrap_or_else(|| "DXC returned no diagnostic text".to_owned());
        return Err(format!("DXC rejected {target}: {status}; {diagnostic}"));
    }
    let mut name = None;
    let mut output: Option<IDxcBlob> = None;
    unsafe { result.GetOutput(DXC_OUT_OBJECT, &mut name, &mut output) }
        .map_err(|error| format!("DXC did not return object bytecode: {error}"))?;
    let output = output.ok_or_else(|| "DXC returned an empty object output".to_owned())?;
    let bytecode = unsafe {
        std::slice::from_raw_parts(
            output.GetBufferPointer().cast::<u8>(),
            output.GetBufferSize(),
        )
    }
    .to_vec();
    drop(output);
    drop(result);
    drop(compiler);
    drop(module);
    Ok(bytecode)
}

fn vertex_dxil() -> Result<&'static [u8]> {
    VERTEX_DXIL
        .get_or_init(|| compile_dxil(VERTEX_HLSL, "vs_6_6"))
        .as_deref()
        .map_err(|error| Error::new(E_FAIL, error.clone()))
}

fn resource_compute_dxil() -> Result<&'static [u8]> {
    RESOURCE_COMPUTE_DXIL
        .get_or_init(|| compile_dxil(RESOURCE_COMPUTE, "cs_6_6"))
        .as_deref()
        .map_err(|error| Error::new(E_FAIL, error.clone()))
}

fn indexed_resource_compute_dxil() -> Result<&'static [u8]> {
    INDEXED_RESOURCE_COMPUTE_DXIL
        .get_or_init(|| compile_dxil(INDEXED_RESOURCE_COMPUTE, "cs_6_6"))
        .as_deref()
        .map_err(|error| Error::new(E_FAIL, error.clone()))
}

fn variable_resource_compute_dxil() -> Result<&'static [u8]> {
    VARIABLE_RESOURCE_COMPUTE_DXIL
        .get_or_init(|| compile_dxil(VARIABLE_RESOURCE_COMPUTE, "cs_6_7"))
        .as_deref()
        .map_err(|error| Error::new(E_FAIL, error.clone()))
}

fn meshlet_flags_compact_compute_dxil() -> Result<&'static [u8]> {
    MESHLET_FLAGS_COMPACT_DXIL
        .get_or_init(|| compile_dxil(MESHLET_FLAGS_COMPACT_COMPUTE, "cs_6_6"))
        .as_deref()
        .map_err(|error| Error::new(E_FAIL, error.clone()))
}

fn meshlet_frustum_compact_compute_dxil() -> Result<&'static [u8]> {
    MESHLET_FRUSTUM_COMPACT_DXIL
        .get_or_init(|| compile_dxil(MESHLET_FRUSTUM_COMPACT_COMPUTE, "cs_6_6"))
        .as_deref()
        .map_err(|error| Error::new(E_FAIL, error.clone()))
}

fn graphics_root_signature(device: &ID3D12Device) -> Result<ID3D12RootSignature> {
    let desc = D3D12_VERSIONED_ROOT_SIGNATURE_DESC {
        Version: D3D_ROOT_SIGNATURE_VERSION_1_1,
        Anonymous: D3D12_VERSIONED_ROOT_SIGNATURE_DESC_0 {
            Desc_1_1: D3D12_ROOT_SIGNATURE_DESC1 {
                Flags: D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT
                    | D3D12_ROOT_SIGNATURE_FLAG_CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED
                    | D3D12_ROOT_SIGNATURE_FLAG_SAMPLER_HEAP_DIRECTLY_INDEXED,
                ..Default::default()
            },
        },
    };
    let (mut serialized, mut errors): (Option<ID3DBlob>, Option<ID3DBlob>) = (None, None);
    // SAFETY: the empty v1.1 descriptor remains valid for the duration of serialization.
    unsafe {
        at(
            D3D12SerializeVersionedRootSignature(&desc, &mut serialized, Some(&mut errors)),
            "Serialize graphics root signature",
        )?;
        let serialized = serialized.ok_or_else(windows::core::Error::empty)?;
        let bytes = std::slice::from_raw_parts(
            serialized.GetBufferPointer().cast::<u8>(),
            serialized.GetBufferSize(),
        );
        at(
            device.CreateRootSignature(0, bytes),
            "Create graphics root signature",
        )
    }
}

pub(crate) struct ApplicationDrawArgs<'a> {
    pub device: &'a ID3D12Device,
    pub list: &'a HostList,
    pub pixel_dxil: &'a [u8],
    pub target: &'a ID3D12Resource,
    pub groups: [u32; 3],
    pub viewport: D3D12_VIEWPORT,
    pub scissor: RECT,
}

#[derive(Clone, Copy, Default)]
struct ComputeDrawOptions {
    indexed_geometry: bool,
    variable_geometry: bool,
    variable_primitive_count: Option<u32>,
    indirect_meshlet: bool,
}

/// Exact runtime state accepted for the single verified application fixture.
/// Kept pure so altered dispatches, targets, and raster state can be tested
/// without issuing graphics commands.
pub(crate) fn supports_state(
    groups: [u32; 3],
    target_count: usize,
    has_target: bool,
    has_depth: bool,
    has_dynamic_graphics_overrides: bool,
    viewports: &[D3D12_VIEWPORT],
    scissors: &[RECT],
) -> bool {
    matches!(groups, [1 | 2, 1, 1])
        && target_count == 1
        && has_target
        && !has_depth
        && !has_dynamic_graphics_overrides
        && viewports.len() == 1
        && {
            let viewport = viewports[0];
            viewport.TopLeftX == 0.0
                && viewport.TopLeftY == 0.0
                && viewport.Width == 16.0
                && viewport.Height == 16.0
                && viewport.MinDepth == 0.0
                && viewport.MaxDepth == 1.0
        }
        && scissors.len() == 1
        && {
            let rect = scissors[0];
            rect.left == 0 && rect.top == 0 && rect.right == 16 && rect.bottom == 16
        }
}

fn compile(
    source: &str,
    entry: windows::core::PCSTR,
    target: windows::core::PCSTR,
) -> Result<Vec<u8>> {
    let (mut output, mut errors): (Option<ID3DBlob>, Option<ID3DBlob>) = (None, None);
    // SAFETY: source and entry strings remain live through compilation; output pointers are owned.
    unsafe {
        at(
            D3DCompile(
                source.as_ptr().cast(),
                source.len(),
                s!("phase982_application_triangle"),
                None,
                None,
                entry,
                target,
                0,
                0,
                &mut output,
                Some(&mut errors),
            ),
            "D3DCompile",
        )?;
    }
    let Some(output) = output else {
        return Err(windows::core::Error::empty());
    };
    // SAFETY: the blob owns the returned byte span.
    let bytes = unsafe {
        std::slice::from_raw_parts(
            output.GetBufferPointer().cast::<u8>(),
            output.GetBufferSize(),
        )
    };
    Ok(bytes.to_vec())
}

fn buffer_desc(bytes: u64) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    }
}

#[cfg(feature = "diagnostics")]
fn readback_desc(bytes: u64) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    }
}

#[cfg(feature = "diagnostics")]
pub fn take_resource_triangle_geometry() -> Option<(Vec<u8>, Vec<u8>)> {
    let (vertices, indices, vertex_len, index_len) = LAST_RESOURCE_GEOMETRY
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take()?;
    let read = |resource: ID3D12Resource, len: usize| {
        let mut mapped = std::ptr::null_mut();
        unsafe { resource.Map(0, None, Some(&mut mapped)) }?;
        let bytes = unsafe { std::slice::from_raw_parts(mapped.cast::<u8>(), len) }.to_vec();
        unsafe { resource.Unmap(0, None) };
        Ok::<_, windows::core::Error>(bytes)
    };
    Some((
        read(vertices, vertex_len).ok()?,
        read(indices, index_len).ok()?,
    ))
}

#[cfg(feature = "diagnostics")]
pub fn take_meshlet_compacted_output() -> Option<(Vec<u8>, Vec<u8>, Vec<u8>)> {
    let (vertices, indices, arguments, vertex_len, index_len, argument_len) = LAST_MESHLET_COMPACT
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take()?;
    let read = |resource: ID3D12Resource, len: usize| {
        let mut mapped = std::ptr::null_mut();
        unsafe { resource.Map(0, None, Some(&mut mapped)) }?;
        let bytes = unsafe { std::slice::from_raw_parts(mapped.cast::<u8>(), len) }.to_vec();
        unsafe { resource.Unmap(0, None) };
        Ok::<_, windows::core::Error>(bytes)
    };
    Some((
        read(vertices, vertex_len).ok()?,
        read(indices, index_len).ok()?,
        read(arguments, argument_len).ok()?,
    ))
}

#[cfg(feature = "diagnostics")]
pub fn take_meshlet_memory_usage() -> Option<(u64, u64)> {
    LAST_MESHLET_MEMORY
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take()
}

#[cfg(feature = "diagnostics")]
pub fn take_meshlet_gpu_timing_us() -> Option<(f64, f64)> {
    let (resource, frequency) = LAST_MESHLET_TIMING
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take()?;
    if frequency == 0 {
        return None;
    }
    let mut mapped = std::ptr::null_mut();
    let range = D3D12_RANGE { Begin: 0, End: 32 };
    unsafe { resource.Map(0, Some(&range), Some(&mut mapped)) }.ok()?;
    let stamps = unsafe { std::slice::from_raw_parts(mapped.cast::<u64>(), 4) };
    let compute_us = stamps[1].saturating_sub(stamps[0]) as f64 * 1_000_000.0 / frequency as f64;
    let draw_us = stamps[3].saturating_sub(stamps[2]) as f64 * 1_000_000.0 / frequency as f64;
    unsafe { resource.Unmap(0, None) };
    Some((compute_us, draw_us))
}

fn transition(
    resource: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: unsafe { std::mem::transmute_copy(resource) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
        ..Default::default()
    }
}

fn indexed_draw_signature(device: &ID3D12Device) -> Result<ID3D12CommandSignature> {
    let argument = D3D12_INDIRECT_ARGUMENT_DESC {
        Type: D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED,
        ..Default::default()
    };
    let desc = D3D12_COMMAND_SIGNATURE_DESC {
        ByteStride: 20,
        NumArgumentDescs: 1,
        pArgumentDescs: &argument,
        NodeMask: 0,
    };
    let mut signature = None;
    unsafe {
        at(
            device.CreateCommandSignature(&desc, None::<&ID3D12RootSignature>, &mut signature),
            "Create bounded meshlet DRAW_INDEXED command signature",
        )?;
    }
    signature.ok_or_else(windows::core::Error::empty)
}

/// Records one or two groups of the fixed mesh contract into the application's
/// current command list. Each verified group emits the same triangle.
/// All checks needed to call this function are performed by the runtime dispatch
/// gate before any commands are recorded.
pub(crate) fn record(args: ApplicationDrawArgs<'_>) -> Result<()> {
    let cs = compile(COMPUTE, s!("main"), s!("cs_5_1"))?;
    let cs_root = at(
        unsafe { args.device.CreateRootSignature(0, &cs) },
        "Create fixed-triangle compute root signature",
    )?;
    record_with_compute(args, &cs, cs_root, None, ComputeDrawOptions::default())
}

/// Records the exact resource-driven triangle using the caller's directly
/// indexed application view heap. The graphics PSO/draw recording is shared
/// with the fixed-triangle executor above.
pub(crate) fn record_resource(
    args: ApplicationDrawArgs<'_>,
    heaps: [ID3D12DescriptorHeap; 2],
    resource_index: u32,
) -> Result<()> {
    let cs = resource_compute_dxil()?;
    let cs_root = at(
        unsafe { args.device.CreateRootSignature(0, cs) },
        "Create resource-triangle compute root signature",
    )?;
    record_with_compute(
        args,
        cs,
        cs_root,
        Some((heaps, [resource_index, 0], 1)),
        ComputeDrawOptions::default(),
    )
}

/// Records two indexed triangles sourced from the application's position and
/// primitive SRVs. The verified source contract has four RGBA32F positions
/// and two packed EXP_PRIM words; no replacement geometry is embedded here.
pub(crate) fn record_indexed_resource(
    args: ApplicationDrawArgs<'_>,
    heaps: [ID3D12DescriptorHeap; 2],
    position_index: u32,
    primitive_index: u32,
) -> Result<()> {
    let cs = indexed_resource_compute_dxil()?;
    let cs_root = at(
        unsafe { args.device.CreateRootSignature(0, cs) },
        "Create indexed-resource compute root signature",
    )?;
    record_with_compute(
        args,
        cs,
        cs_root,
        Some((heaps, [position_index, primitive_index], 2)),
        ComputeDrawOptions {
            indexed_geometry: true,
            ..ComputeDrawOptions::default()
        },
    )
}

/// Records the exact variable-count mesh fixture from application-owned
/// position and primitive SRVs. Count metadata resides in primitive-buffer
/// elements 30 and 31. The GPU scatters into the registered 8/4 capacity;
/// inactive vertices are zeroed and inactive triangles degenerate.
pub(crate) fn record_variable_resource(
    args: ApplicationDrawArgs<'_>,
    heaps: [ID3D12DescriptorHeap; 2],
    position_index: u32,
    primitive_index: u32,
    primitive_count: u32,
) -> Result<()> {
    let cs = variable_resource_compute_dxil()?;
    let cs_root = at(
        unsafe { args.device.CreateRootSignature(0, cs) },
        "Create variable-resource compute root signature",
    )?;
    record_with_compute(
        args,
        cs,
        cs_root,
        Some((heaps, [position_index, primitive_index], 2)),
        ComputeDrawOptions {
            indexed_geometry: true,
            variable_geometry: true,
            variable_primitive_count: Some(primitive_count),
            ..ComputeDrawOptions::default()
        },
    )
}

/// Records this exact two-meshlet workload on the application's command list
/// and render target. Visibility, exclusive scan, geometry scatter, and
/// indexed-indirect argument generation all happen in the GPU dispatch.
pub(crate) fn record_meshlet_culling(
    args: ApplicationDrawArgs<'_>,
    heaps: [ID3D12DescriptorHeap; 2],
    descriptor_base: u32,
    frustum: bool,
) -> Result<()> {
    if !matches!(args.groups, [1 | 2, 1, 1]) {
        return Err(Error::new(
            E_FAIL,
            "meshlet culling supports only DispatchMesh(1,1,1) or DispatchMesh(2,1,1)",
        ));
    }
    let cs = if frustum {
        meshlet_frustum_compact_compute_dxil()?
    } else {
        meshlet_flags_compact_compute_dxil()?
    };
    let cs_root = at(
        unsafe { args.device.CreateRootSignature(0, cs) },
        "Create meshlet-culling compute root signature",
    )?;
    let meshlet_count = args.groups[0];
    record_with_compute(
        args,
        cs,
        cs_root,
        Some((heaps, [descriptor_base, meshlet_count], 2)),
        ComputeDrawOptions {
            indirect_meshlet: true,
            ..ComputeDrawOptions::default()
        },
    )
}

fn record_with_compute(
    args: ApplicationDrawArgs<'_>,
    cs: &[u8],
    cs_root: ID3D12RootSignature,
    resource_input: Option<([ID3D12DescriptorHeap; 2], [u32; 2], u32)>,
    options: ComputeDrawOptions,
) -> Result<()> {
    let ComputeDrawOptions {
        indexed_geometry,
        variable_geometry,
        variable_primitive_count,
        indirect_meshlet,
    } = options;
    let ApplicationDrawArgs {
        device,
        list,
        pixel_dxil,
        target,
        groups,
        viewport,
        scissor,
    } = args;
    let target_desc = unsafe { target.GetDesc() };
    if target_desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
        || target_desc.Width != 16
        || target_desc.Height != 16
        || target_desc.Format != DXGI_FORMAT_R8G8B8A8_UNORM
        || target_desc.SampleDesc.Count != 1
        || target_desc.SampleDesc.Quality != 0
    {
        return Err(windows::core::Error::empty());
    }
    let (vertex_count, index_count, compute_groups) = if indirect_meshlet {
        (6u32, 6u32, 1u32)
    } else if variable_geometry {
        (8u32, 12u32, 1u32)
    } else if indexed_geometry {
        (4u32, 6u32, 1u32)
    } else {
        let count = groups[0]
            .checked_mul(3)
            .ok_or_else(|| Error::new(E_FAIL, "triangle output size overflow"))?;
        (count, count, groups[0])
    };
    let draw_index_count = if indirect_meshlet {
        0
    } else if variable_geometry {
        variable_primitive_count
            .filter(|&count| count <= 4)
            .ok_or_else(|| {
                Error::new(
                    E_FAIL,
                    "variable primitive count exceeds registered capacity",
                )
            })?
            .checked_mul(3)
            .ok_or_else(|| Error::new(E_FAIL, "variable draw index count overflow"))?
    } else {
        index_count
    };

    let vs = vertex_dxil()?;
    let graphics_root = graphics_root_signature(device)?;
    let bytecode = |bytes: &[u8]| D3D12_SHADER_BYTECODE {
        pShaderBytecode: bytes.as_ptr().cast(),
        BytecodeLength: bytes.len(),
    };
    let compute_pso: ID3D12PipelineState = at(
        unsafe {
            device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&cs_root),
                CS: bytecode(cs),
                ..Default::default()
            })
        },
        "Create compute PSO",
    )?;

    let blend_target = D3D12_RENDER_TARGET_BLEND_DESC {
        SrcBlend: D3D12_BLEND_ONE,
        DestBlend: D3D12_BLEND_ZERO,
        BlendOp: D3D12_BLEND_OP_ADD,
        SrcBlendAlpha: D3D12_BLEND_ONE,
        DestBlendAlpha: D3D12_BLEND_ZERO,
        BlendOpAlpha: D3D12_BLEND_OP_ADD,
        LogicOp: D3D12_LOGIC_OP_NOOP,
        RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
        ..Default::default()
    };
    let blend = D3D12_BLEND_DESC {
        RenderTarget: [blend_target; 8],
        ..Default::default()
    };
    let keep = D3D12_DEPTH_STENCILOP_DESC {
        StencilFailOp: D3D12_STENCIL_OP_KEEP,
        StencilDepthFailOp: D3D12_STENCIL_OP_KEEP,
        StencilPassOp: D3D12_STENCIL_OP_KEEP,
        StencilFunc: D3D12_COMPARISON_FUNC_ALWAYS,
    };
    let input = D3D12_INPUT_ELEMENT_DESC {
        SemanticName: s!("POSITION"),
        Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
        InputSlot: 0,
        AlignedByteOffset: 0,
        InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
        ..Default::default()
    };
    let graphics_desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
        pRootSignature: unsafe { std::mem::transmute_copy(&graphics_root) },
        VS: bytecode(vs),
        PS: bytecode(pixel_dxil),
        BlendState: blend,
        SampleMask: u32::MAX,
        RasterizerState: D3D12_RASTERIZER_DESC {
            FillMode: D3D12_FILL_MODE_SOLID,
            CullMode: D3D12_CULL_MODE_NONE,
            DepthClipEnable: true.into(),
            ..Default::default()
        },
        DepthStencilState: D3D12_DEPTH_STENCIL_DESC {
            DepthEnable: false.into(),
            DepthWriteMask: D3D12_DEPTH_WRITE_MASK_ZERO,
            DepthFunc: D3D12_COMPARISON_FUNC_ALWAYS,
            StencilEnable: false.into(),
            StencilReadMask: 0xff,
            StencilWriteMask: 0xff,
            FrontFace: keep,
            BackFace: keep,
        },
        InputLayout: D3D12_INPUT_LAYOUT_DESC {
            pInputElementDescs: &input,
            NumElements: 1,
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
    let graphics_pso: ID3D12PipelineState = at(
        unsafe { device.CreateGraphicsPipelineState(&graphics_desc) },
        "Create graphics PSO",
    )?;

    let default_heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        ..Default::default()
    };
    let mut vertex_buffer: Option<ID3D12Resource> = None;
    let mut index_buffer: Option<ID3D12Resource> = None;
    let mut indirect_buffer: Option<ID3D12Resource> = None;
    // SAFETY: descriptions and output slots are valid; resources begin in UAV state.
    unsafe {
        at(
            device.CreateCommittedResource(
                &default_heap,
                D3D12_HEAP_FLAG_NONE,
                &buffer_desc(u64::from(vertex_count) * 16),
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                None,
                &mut vertex_buffer,
            ),
            "Create generated vertex buffer",
        )?;
        at(
            device.CreateCommittedResource(
                &default_heap,
                D3D12_HEAP_FLAG_NONE,
                &buffer_desc(u64::from(index_count) * 4),
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                None,
                &mut index_buffer,
            ),
            "Create generated index buffer",
        )?;
        if indirect_meshlet {
            at(
                device.CreateCommittedResource(
                    &default_heap,
                    D3D12_HEAP_FLAG_NONE,
                    &buffer_desc(20),
                    D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    None,
                    &mut indirect_buffer,
                ),
                "Create GPU-generated indexed-draw arguments",
            )?;
        }
    }
    let vertex_buffer = vertex_buffer.ok_or_else(windows::core::Error::empty)?;
    let index_buffer = index_buffer.ok_or_else(windows::core::Error::empty)?;
    let indirect_buffer = if indirect_meshlet {
        Some(indirect_buffer.ok_or_else(windows::core::Error::empty)?)
    } else {
        None
    };
    let command_signature = indirect_meshlet
        .then(|| indexed_draw_signature(device))
        .transpose()?;
    #[cfg(feature = "diagnostics")]
    let timestamp_resources = if indirect_meshlet {
        let frequency = crate::host::host()
            .map(crate::host::Host::timestamp_frequency)
            .unwrap_or(0);
        if frequency == 0 {
            None
        } else {
            let mut query_heap: Option<ID3D12QueryHeap> = None;
            let mut query_readback: Option<ID3D12Resource> = None;
            let readback_heap = D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_READBACK,
                ..Default::default()
            };
            unsafe {
                at(
                    device.CreateQueryHeap(
                        &D3D12_QUERY_HEAP_DESC {
                            Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                            Count: 4,
                            NodeMask: 0,
                        },
                        &mut query_heap,
                    ),
                    "Create diagnostic meshlet timestamp heap",
                )?;
                at(
                    device.CreateCommittedResource(
                        &readback_heap,
                        D3D12_HEAP_FLAG_NONE,
                        &readback_desc(32),
                        D3D12_RESOURCE_STATE_COPY_DEST,
                        None,
                        &mut query_readback,
                    ),
                    "Create diagnostic meshlet timestamp readback",
                )?;
            }
            Some((
                query_heap.ok_or_else(windows::core::Error::empty)?,
                query_readback.ok_or_else(windows::core::Error::empty)?,
                frequency,
            ))
        }
    } else {
        None
    };
    #[cfg(feature = "diagnostics")]
    if indirect_meshlet {
        let descs = [buffer_desc(6 * 16), buffer_desc(6 * 4), buffer_desc(20)];
        let allocation_bytes = descs
            .iter()
            .map(|desc| unsafe { device.GetResourceAllocationInfo(0, std::slice::from_ref(desc)) }.SizeInBytes)
            .sum();
        *LAST_MESHLET_MEMORY
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some((140, allocation_bytes));
    }

    // Retain every object referenced by commands until this host list resets.
    list.keep(&cs_root);
    list.keep(&graphics_root);
    list.keep(&compute_pso);
    list.keep(&graphics_pso);
    list.keep(&vertex_buffer);
    list.keep(&index_buffer);
    if let Some(buffer) = &indirect_buffer {
        list.keep(buffer);
    }
    if let Some(signature) = &command_signature {
        list.keep(signature);
    }
    #[cfg(feature = "diagnostics")]
    if let Some((heap, readback, frequency)) = &timestamp_resources {
        list.keep(heap);
        list.keep(readback);
        *LAST_MESHLET_TIMING
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some((readback.clone(), *frequency));
    }
    list.keep(target);
    if let Some((heaps, _, _)) = &resource_input {
        for heap in heaps {
            list.keep(heap);
        }
    }

    unsafe {
        if let Some((heaps, _, _)) = &resource_input {
            list.list
                .SetDescriptorHeaps(&[Some(heaps[0].clone()), Some(heaps[1].clone())]);
        }
        list.list.SetComputeRootSignature(&cs_root);
        list.list.SetPipelineState(&compute_pso);
        if let Some((_, indices, count)) = &resource_input {
            list.list
                .SetComputeRoot32BitConstants(0, *count, indices.as_ptr().cast(), 0);
        }
        let uav_root_start = u32::from(resource_input.is_some());
        list.list.SetComputeRootUnorderedAccessView(
            uav_root_start,
            vertex_buffer.GetGPUVirtualAddress(),
        );
        list.list.SetComputeRootUnorderedAccessView(
            uav_root_start + 1,
            index_buffer.GetGPUVirtualAddress(),
        );
        if let Some(buffer) = &indirect_buffer {
            list.list.SetComputeRootUnorderedAccessView(
                uav_root_start + 2,
                buffer.GetGPUVirtualAddress(),
            );
        }
        #[cfg(feature = "diagnostics")]
        if indirect_meshlet {
            list.note_op(|| "meshlet cull, compact geometry, and generate indexed args".into());
        }
        #[cfg(feature = "diagnostics")]
        if let Some((heap, _, _)) = &timestamp_resources {
            list.list.EndQuery(heap, D3D12_QUERY_TYPE_TIMESTAMP, 0);
        }
        list.list.Dispatch(compute_groups, 1, 1);
        #[cfg(feature = "diagnostics")]
        if let Some((heap, _, _)) = &timestamp_resources {
            list.list.EndQuery(heap, D3D12_QUERY_TYPE_TIMESTAMP, 1);
        }
        let mut generated_transitions = vec![
            transition(
                &vertex_buffer,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER,
            ),
            transition(
                &index_buffer,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                D3D12_RESOURCE_STATE_INDEX_BUFFER,
            ),
        ];
        if let Some(buffer) = &indirect_buffer {
            generated_transitions.push(transition(
                buffer,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT,
            ));
        }
        list.list.ResourceBarrier(&generated_transitions);
        list.list.SetGraphicsRootSignature(&graphics_root);
        list.list.SetPipelineState(&graphics_pso);
        list.list.RSSetViewports(&[viewport]);
        list.list.RSSetScissorRects(&[scissor]);
        list.list.IASetPrimitiveTopology(
            windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
        );
        list.list.IASetVertexBuffers(
            0,
            Some(&[D3D12_VERTEX_BUFFER_VIEW {
                BufferLocation: vertex_buffer.GetGPUVirtualAddress(),
                SizeInBytes: vertex_count * 16,
                StrideInBytes: 16,
            }]),
        );
        list.list.IASetIndexBuffer(Some(&D3D12_INDEX_BUFFER_VIEW {
            BufferLocation: index_buffer.GetGPUVirtualAddress(),
            SizeInBytes: index_count * 4,
            Format: DXGI_FORMAT_R32_UINT,
        }));
        if let (Some(signature), Some(buffer)) = (&command_signature, &indirect_buffer) {
            #[cfg(feature = "diagnostics")]
            if let Some((heap, _, _)) = &timestamp_resources {
                list.list.EndQuery(heap, D3D12_QUERY_TYPE_TIMESTAMP, 2);
            }
            #[cfg(feature = "diagnostics")]
            list.note_op(|| "application-owned indexed ExecuteIndirect".into());
            list.list.ExecuteIndirect(signature, 1, buffer, 0, None, 0);
            #[cfg(feature = "diagnostics")]
            if let Some((heap, _, _)) = &timestamp_resources {
                list.list.EndQuery(heap, D3D12_QUERY_TYPE_TIMESTAMP, 3);
                list.list.ResolveQueryData(
                    heap,
                    D3D12_QUERY_TYPE_TIMESTAMP,
                    0,
                    4,
                    &timestamp_resources.as_ref().unwrap().1,
                    0,
                );
            }
            #[cfg(feature = "diagnostics")]
            list.note_op(|| "application-owned indexed ExecuteIndirect complete".into());
        } else {
            list.list.DrawIndexedInstanced(draw_index_count, 1, 0, 0, 0);
        }
        #[cfg(feature = "diagnostics")]
        if resource_input.is_some() {
            let vertex_len = vertex_count as usize * 16;
            let index_len = index_count as usize * 4;
            let readback_heap = D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_READBACK,
                ..Default::default()
            };
            let mut vertex_readback = None;
            let mut index_readback = None;
            let mut argument_readback = None;
            at(
                device.CreateCommittedResource(
                    &readback_heap,
                    D3D12_HEAP_FLAG_NONE,
                    &readback_desc(vertex_len as u64),
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    None,
                    &mut vertex_readback,
                ),
                "Create diagnostic vertex readback",
            )?;
            at(
                device.CreateCommittedResource(
                    &readback_heap,
                    D3D12_HEAP_FLAG_NONE,
                    &readback_desc(index_len as u64),
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    None,
                    &mut index_readback,
                ),
                "Create diagnostic index readback",
            )?;
            if indirect_meshlet {
                at(
                    device.CreateCommittedResource(
                        &readback_heap,
                        D3D12_HEAP_FLAG_NONE,
                        &readback_desc(20),
                        D3D12_RESOURCE_STATE_COPY_DEST,
                        None,
                        &mut argument_readback,
                    ),
                    "Create diagnostic indirect-argument readback",
                )?;
            }
            let vertex_readback = vertex_readback.ok_or_else(windows::core::Error::empty)?;
            let index_readback = index_readback.ok_or_else(windows::core::Error::empty)?;
            let mut readback_transitions = vec![
                transition(
                    &vertex_buffer,
                    D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                ),
                transition(
                    &index_buffer,
                    D3D12_RESOURCE_STATE_INDEX_BUFFER,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                ),
            ];
            if let Some(buffer) = &indirect_buffer {
                readback_transitions.push(transition(
                    buffer,
                    D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                ));
            }
            list.list.ResourceBarrier(&readback_transitions);
            list.list
                .CopyBufferRegion(&vertex_readback, 0, &vertex_buffer, 0, vertex_len as u64);
            list.list
                .CopyBufferRegion(&index_readback, 0, &index_buffer, 0, index_len as u64);
            list.keep(&vertex_readback);
            list.keep(&index_readback);
            if let Some(argument_buffer) = argument_readback {
                list.list.CopyBufferRegion(
                    &argument_buffer,
                    0,
                    indirect_buffer
                        .as_ref()
                        .expect("created with indirect mode"),
                    0,
                    20,
                );
                list.keep(&argument_buffer);
                *LAST_MESHLET_COMPACT
                    .lock()
                    .unwrap_or_else(|error| error.into_inner()) = Some((
                    vertex_readback,
                    index_readback,
                    argument_buffer,
                    vertex_len,
                    index_len,
                    20,
                ));
            } else {
                *LAST_RESOURCE_GEOMETRY
                    .lock()
                    .unwrap_or_else(|error| error.into_inner()) =
                    Some((vertex_readback, index_readback, vertex_len, index_len));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport() -> D3D12_VIEWPORT {
        D3D12_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: 16.0,
            Height: 16.0,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        }
    }

    fn scissor() -> RECT {
        RECT {
            left: 0,
            top: 0,
            right: 16,
            bottom: 16,
        }
    }

    #[test]
    fn accepts_only_the_verified_application_triangle_state() {
        let viewports = [viewport()];
        let scissors = [scissor()];
        assert!(supports_state(
            [1, 1, 1],
            1,
            true,
            false,
            false,
            &viewports,
            &scissors
        ));
        assert!(supports_state(
            [2, 1, 1],
            1,
            true,
            false,
            false,
            &[viewport()],
            &[scissor()],
        ));
        assert!(!supports_state(
            [3, 1, 1],
            1,
            true,
            false,
            false,
            &[viewport()],
            &[scissor()],
        ));
        assert!(!supports_state(
            [0, 1, 1],
            1,
            true,
            false,
            false,
            &viewports,
            &scissors
        ));
        assert!(!supports_state(
            [1, 1, 1],
            2,
            true,
            false,
            false,
            &viewports,
            &scissors
        ));
        assert!(!supports_state(
            [1, 1, 1],
            1,
            true,
            true,
            false,
            &viewports,
            &scissors
        ));
        assert!(!supports_state(
            [1, 1, 1],
            1,
            true,
            false,
            true,
            &viewports,
            &scissors
        ));
        let mut wrong_viewport = viewport();
        wrong_viewport.Width = 32.0;
        assert!(!supports_state(
            [1, 1, 1],
            1,
            true,
            false,
            false,
            &[wrong_viewport],
            &scissors
        ));
        let mut wrong_scissor = scissor();
        wrong_scissor.right = 32;
        assert!(!supports_state(
            [1, 1, 1],
            1,
            true,
            false,
            false,
            &viewports,
            &[wrong_scissor]
        ));
    }

    #[test]
    fn helper_vertex_shader_compiles_to_dxil_with_installed_sdk() {
        let dxil = vertex_dxil().expect("Windows SDK DXC should compile the fixed helper VS");
        assert!(
            dxil.starts_with(b"DXBC"),
            "DXC output must be a DXIL container"
        );
        assert!(dxil.len() > 64, "DXC output must not be empty or truncated");
    }
}
