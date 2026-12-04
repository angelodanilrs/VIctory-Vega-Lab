//! Runtime bridge for the verified Microsoft Meshlet Culling sample contract.
//!
//! This deliberately accepts a frozen sample capture rather than attempting
//! to interpret a VIctory mesh pipeline. The backend always uses the parallel
//! GPU path; the CPU reference is only used by the bridge to validate results.

use super::{BackendDecision, BackendPreference, DeviceCapabilities, WorkloadContract};
use std::path::{Path, PathBuf};

const CULL_CS: &[u8] =
    include_bytes!("../../../../tests/fixtures/microsoft_meshlet_cull/MeshletCullCS.hlsl");
const GEOMETRY_CS: &[u8] =
    include_bytes!("../../../../tests/fixtures/microsoft_meshlet_cull/MeshletGeometryCS.hlsl");
const VERTEX_SHADER: &[u8] =
    include_bytes!("../../../../tests/fixtures/microsoft_meshlet_cull/MeshletVS.hlsl");
const PIXEL_SHADER: &[u8] =
    include_bytes!("../../../../tests/fixtures/microsoft_meshlet_cull/MeshletPSVega.hlsl");
const SAMPLE_COMMON: &[u8] =
    include_bytes!("../../../../tests/fixtures/microsoft_meshlet_cull/MeshletCommon.hlsli");
const SAMPLE_SHARED: &[u8] =
    include_bytes!("../../../../tests/fixtures/microsoft_meshlet_cull/Shared.hlsli");
const SAMPLE_UTILS: &[u8] =
    include_bytes!("../../../../tests/fixtures/microsoft_meshlet_cull/MeshletUtils.hlsli");
const SAMPLE_PIXEL_SOURCE: &[u8] =
    include_bytes!("../../../../tests/fixtures/microsoft_meshlet_cull/MeshletPS.hlsl");

/// Hash covering the exact shader source set used by this sample executor.
pub fn shader_identity() -> [u8; 32] {
    let mut hash = blake3::Hasher::new();
    for (name, source) in [
        ("MeshletCullCS.hlsl", CULL_CS),
        ("MeshletGeometryCS.hlsl", GEOMETRY_CS),
        ("MeshletVS.hlsl", VERTEX_SHADER),
        ("MeshletPSVega.hlsl", PIXEL_SHADER),
        ("MeshletCommon.hlsli", SAMPLE_COMMON),
        ("Shared.hlsli", SAMPLE_SHARED),
        ("MeshletUtils.hlsli", SAMPLE_UTILS),
        ("MeshletPS.hlsl", SAMPLE_PIXEL_SOURCE),
    ] {
        hash.update(name.as_bytes());
        hash.update(&(source.len() as u64).to_le_bytes());
        hash.update(source);
    }
    *hash.finalize().as_bytes()
}

/// Explicit directories containing the captured sample resources and outputs.
/// The capture is never found implicitly: callers must provide this contract.
#[derive(Clone, Debug)]
pub struct MicrosoftSampleWorkload {
    pub shader_identity: [u8; 32],
    pub capture_directory: PathBuf,
    pub output_directory: PathBuf,
}

impl MicrosoftSampleWorkload {
    pub fn new(
        capture_directory: impl Into<PathBuf>,
        output_directory: impl Into<PathBuf>,
    ) -> Self {
        Self {
            shader_identity: shader_identity(),
            capture_directory: capture_directory.into(),
            output_directory: output_directory.into(),
        }
    }
}

/// Results written by the bridge after the GPU outputs pass the CPU and WARP
/// reference checks embedded in the verified sample harness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MicrosoftSampleResult {
    pub visible_meshlets: u32,
    pub vertices: u32,
    pub indices: u32,
    pub pixel_max_delta: u32,
    pub output_directory: PathBuf,
}

#[cfg(all(windows, target_env = "msvc"))]
unsafe extern "C" {
    fn victory_microsoft_sample_execute(
        device: *mut std::ffi::c_void,
        queue: *mut std::ffi::c_void,
        dxc: *const u16,
        source_dir: *const u16,
        capture_dir: *const u16,
        output_dir: *const u16,
        error: *mut u8,
        error_capacity: usize,
    ) -> i32;
}

/// Executes the explicitly identified sample contract through the runtime
/// Host's existing D3D12 device and direct queue. No alternate adapter is
/// created, and WARP is never substituted for the Vega device.
pub fn execute_runtime_host(
    preference: BackendPreference,
    workload: &MicrosoftSampleWorkload,
) -> Result<MicrosoftSampleResult, String> {
    let host = crate::host::host().ok_or("runtime Host D3D12 device is unavailable")?;
    execute_on(preference, &host.device, host.queue(), workload)
}

/// Caller-owned device/queue entry point, used by controlled runtime tests and
/// future explicit integrations. A device/queue LUID check is performed by
/// the bridge before any resources are submitted.
pub fn execute_on(
    preference: BackendPreference,
    device: &windows::Win32::Graphics::Direct3D12::ID3D12Device,
    queue: &windows::Win32::Graphics::Direct3D12::ID3D12CommandQueue,
    workload: &MicrosoftSampleWorkload,
) -> Result<MicrosoftSampleResult, String> {
    verify_shader_identity(workload.shader_identity)?;
    validate_capture(&workload.capture_directory)?;
    let caps = super::query_device(device);
    match super::select_backend(
        preference,
        WorkloadContract::MicrosoftSampleValidation,
        &caps,
    ) {
        super::BackendDecision::ExperimentalComputeDraw => {}
        decision => return Err(format!("sample backend refused: {decision}")),
    }
    #[cfg(all(windows, target_env = "msvc"))]
    {
        let dxc = locate_dxc().ok_or("DXC was not found in the Windows 10/11 SDK")?;
        std::fs::create_dir_all(&workload.output_directory)
            .map_err(|e| format!("create sample output directory: {e}"))?;
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/microsoft_meshlet_cull");
        let dxc = wide(&dxc);
        let source = wide(&source);
        let capture = wide(&workload.capture_directory);
        let output = wide(&workload.output_directory);
        let mut error = [0u8; 1024];
        // The FFI bridge AddRefs the supplied objects, verifies the adapter
        // identity and direct queue type, then records only on these objects.
        let result = unsafe {
            victory_microsoft_sample_execute(
                windows::core::Interface::as_raw(device),
                windows::core::Interface::as_raw(queue),
                dxc.as_ptr(),
                source.as_ptr(),
                capture.as_ptr(),
                output.as_ptr(),
                error.as_mut_ptr(),
                error.len(),
            )
        };
        if result != 0 {
            let message = String::from_utf8_lossy(&error)
                .trim_end_matches('\0')
                .to_owned();
            return Err(if message.is_empty() {
                format!("Microsoft sample D3D12 executor failed with status {result}")
            } else {
                message
            });
        }
        parse_result(&workload.output_directory)
    }
    #[cfg(not(all(windows, target_env = "msvc")))]
    {
        let _ = (device, queue);
        Err("Microsoft sample runtime bridge is available only on Windows MSVC builds".into())
    }
}

fn validate_capture(directory: &Path) -> Result<(), String> {
    for name in [
        "vertices.bin",
        "meshlets.bin",
        "unique_indices.bin",
        "primitive_indices.bin",
        "cull_data.bin",
        "mesh_info.bin",
        "constants.bin",
        "instance.bin",
        "visible_meshlets.bin",
        "reference.rgba",
        "result.txt",
    ] {
        if !directory.join(name).is_file() {
            return Err(format!("sample capture is incomplete: missing {name}"));
        }
    }
    let metadata = std::fs::read_to_string(directory.join("capture.json"))
        .map_err(|e| format!("read sample capture metadata: {e}"))?;
    for binding in [
        "b0 Constants",
        "b1 MeshInfo",
        "b2 Instance",
        "t0 Vertices",
        "t1 Meshlets",
        "t2 UniqueVertexIndices",
        "t3 PrimitiveIndices",
        "t4 MeshletCullData",
    ] {
        if !metadata.contains(binding) {
            return Err(format!(
                "sample capture does not match the reviewed resource contract: {binding}"
            ));
        }
    }
    let native_reference = std::fs::read_to_string(directory.join("result.txt"))
        .map_err(|e| format!("read WARP reference metadata: {e}"))?;
    if !native_reference.contains("adapter=WARP") {
        return Err("sample capture is missing its native WARP reference identity".into());
    }
    Ok(())
}

fn verify_shader_identity(identity: [u8; 32]) -> Result<(), String> {
    if identity == shader_identity() {
        Ok(())
    } else {
        Err("unrecognized Microsoft sample shader identity".into())
    }
}

#[cfg(all(windows, target_env = "msvc"))]
fn locate_dxc() -> Option<PathBuf> {
    std::fs::read_dir("C:/Program Files (x86)/Windows Kits/10/bin")
        .ok()?
        .flatten()
        .map(|entry| entry.path().join("x64/dxc.exe"))
        .filter(|path| path.is_file())
        .max()
}

#[cfg(all(windows, target_env = "msvc"))]
fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

fn parse_result(directory: &Path) -> Result<MicrosoftSampleResult, String> {
    let text = std::fs::read_to_string(directory.join("geometry_render_result.txt"))
        .map_err(|e| format!("read Microsoft sample GPU result: {e}"))?;
    let value = |key: &str| -> Result<u32, String> {
        text.lines()
            .find_map(|line| line.strip_prefix(&format!("{key}=")))
            .ok_or_else(|| format!("Microsoft sample result is missing {key}"))?
            .parse()
            .map_err(|e| format!("invalid Microsoft sample result {key}: {e}"))
    };
    if !text.contains("adapter=AMD 1002:1638")
        || !text.contains("mesh_shader_tier=NOT_SUPPORTED")
        || !text.contains("geometry_mode=parallel")
    {
        return Err("sample result does not prove parallel execution on physical Vega".into());
    }
    let pixel_max_delta = value("pixel_max_delta")?;
    if pixel_max_delta > 1 || value("pixel_channels_over_1_255")? != 0 {
        return Err(format!(
            "WARP/Vega pixel tolerance failed: maximum delta {pixel_max_delta}/255"
        ));
    }
    Ok(MicrosoftSampleResult {
        visible_meshlets: text
            .lines()
            .find_map(|line| line.strip_prefix("visible_meshlets="))
            .map(|list| {
                if list.is_empty() {
                    0
                } else {
                    list.split(',').count() as u32
                }
            })
            .ok_or("sample result is missing visible meshlet IDs")?,
        vertices: value("vertices")?,
        indices: value("indices")?,
        pixel_max_delta,
        output_directory: directory.to_owned(),
    })
}

/// Exposes the same capability-gated policy decision without running a GPU
/// workload, useful for ensuring unidentified runtime pipelines stay closed.
pub fn decision_for(caps: &DeviceCapabilities, preference: BackendPreference) -> BackendDecision {
    super::select_backend(
        preference,
        WorkloadContract::MicrosoftSampleValidation,
        caps,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_embedded_sample_shader_set_is_accepted() {
        let identity = shader_identity();
        assert!(verify_shader_identity(identity).is_ok());
        let mut unknown = identity;
        unknown[0] ^= 0x80;
        assert!(verify_shader_identity(unknown).is_err());
    }
}
