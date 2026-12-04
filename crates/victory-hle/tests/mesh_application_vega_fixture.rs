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

fn enable_debug_layer() {
    unsafe {
        let mut debug: Option<ID3D12Debug> = None;
        D3D12GetDebugInterface(&mut debug)
            .expect("D3D12 debug layer is required for the native mesh application fixture");
        debug.expect("D3D12 debug interface").EnableDebugLayer();
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn build_mesh_pe_fixture() -> PathBuf {
    let manifest = workspace_root().join("tests/fixtures/hle-probe/Cargo.toml");
    let target = PathBuf::from(std::env::var_os("CARGO_TARGET_DIR").expect("shared Cargo target"));
    let status = Command::new(env!("CARGO"))
        .args(["build", "--offline", "--manifest-path"])
        .arg(&manifest)
        .args(["--bin", "hle-probe", "--target-dir"])
        .arg(&target)
        .env("CARGO_INCREMENTAL", "0")
        .env("PHASE981_WORKLOAD", "mesh_triangle")
        .status()
        .expect("start repository-authored PE fixture build");
    assert!(status.success(), "mesh PE fixture build failed");
    let executable = target.join("debug/hle-probe.exe");
    assert!(
        executable.is_file(),
        "mesh PE fixture missing: {executable:?}"
    );
    executable
}

fn d3d12_errors(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device) -> Vec<String> {
    let Ok(queue) = device.cast::<ID3D12InfoQueue>() else {
        panic!("runtime WARP device must expose ID3D12InfoQueue");
    };
    let mut errors = Vec::new();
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

#[test]
fn pe_application_uses_runtime_compute_draw_on_physical_vega() {
    if let Some(target) = std::env::var_os("CARGO_TARGET_DIR") {
        assert!(
            PathBuf::from(target).is_dir(),
            "shared Cargo target is unavailable"
        );
    }
    unsafe {
        std::env::remove_var("VICTORY_D3D12_WARP");
        std::env::set_var("VICTORY_EXPERIMENTAL_MESH_BACKEND", "compute_draw");
        std::env::set_var("VICTORY_D3D12_DEBUG", "1");
        std::env::set_var("VICTORY_D3D12_DRED", "light");
        std::env::set_var("VICTORY_PIPELINE_WAIT_MS", "15000");
        std::env::remove_var("VICTORY_SKIP_PIPELINES");
    }
    enable_debug_layer();
    let device = victory_gpu::external::host_device().expect("runtime D3D12 device");
    let info_queue = device
        .cast::<ID3D12InfoQueue>()
        .expect("runtime D3D12 debug info queue");
    unsafe {
        for severity in [
            windows::Win32::Graphics::Direct3D12::D3D12_MESSAGE_SEVERITY_CORRUPTION,
            windows::Win32::Graphics::Direct3D12::D3D12_MESSAGE_SEVERITY_ERROR,
            windows::Win32::Graphics::Direct3D12::D3D12_MESSAGE_SEVERITY_WARNING,
            windows::Win32::Graphics::Direct3D12::D3D12_MESSAGE_SEVERITY_INFO,
            windows::Win32::Graphics::Direct3D12::D3D12_MESSAGE_SEVERITY_MESSAGE,
        ] {
            info_queue
                .SetBreakOnSeverity(severity, false)
                .expect("disable debug-layer breaks so validation reports can be asserted");
        }
    }
    unsafe { info_queue.ClearStoredMessages() };
    let crash_log = std::env::temp_dir().join(format!(
        "phase981-mesh-application-{}.log",
        std::process::id()
    ));
    victory_loader::log_crashes_to(crash_log);
    victory_loader::report_crashes();
    let executable = build_mesh_pe_fixture();
    let original = std::fs::read(&executable).expect("read authorized fixture PE");
    let prepared = prepare(&original).expect("prepare repository-authored fixture PE");
    assert_eq!(prepared.info.machine, 0x8664, "fixture must be x64");
    assert_eq!(
        prepared.info.characteristics & 0x2000,
        0,
        "fixture must not be a DLL"
    );
    assert!(
        prepared.info.imports.iter().any(|module| {
            module.dll.eq_ignore_ascii_case("d3d12_xs.dll")
                && module.entries.iter().any(|entry| {
                    matches!(&entry.symbol, victory_pe::ImportSymbol::Name { name, .. }
                    if name == "D3D12XboxCreateDevice")
                })
        }),
        "fixture must call the production D3D12.X resolver"
    );

    let image_dir = tempfile::tempdir().expect("PE mapping directory");
    let image = std::sync::Arc::new(
        victory_loader::load(&prepared, image_dir.path()).expect("map fixture PE"),
    );
    let resolver = HleResolver::new(HostPolicy::default());
    let imports = image
        .bind_imports(&resolver, UnimplementedPolicy::Trap)
        .expect("bind through production HLE resolver");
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
    // The title PE has returned inside this host process; complete its
    // emulated detach before the test runner performs its own shutdown.
    unsafe { image.detach() };
    let caps = victory_gpu::mesh_backend::synthetic_executor::runtime_host_capabilities()
        .expect("production runtime Host capabilities");
    let adapter = caps.adapter.as_ref().expect("runtime adapter identity");
    assert!(
        !adapter.software,
        "fallback must run on a physical adapter: {adapter:?}"
    );
    assert_eq!(
        (adapter.vendor_id, adapter.device_id),
        (0x1002, 0x1638),
        "fallback must use Vega 7: {adapter:?}"
    );
    assert!(
        !caps.native_mesh_supported(),
        "Vega must not report native Mesh Shader support: {caps:?}"
    );

    let observation = victory_gpu::mesh_backend::take_runtime_mesh_observation()
        .expect("runtime pipeline observation from PE CreatePipelineState stream");
    if result != 0x900d {
        let removal = unsafe { device.GetDeviceRemovedReason() };
        let errors = d3d12_errors(&device);
        panic!(
            "PE pixel check returned {result:#x}; device removal={removal:?}; runtime observation={observation:#?}; D3D12 messages={errors:#?}"
        );
    }
    assert_eq!(
        observation.pipeline.mesh,
        [
            0xb5, 0x33, 0x4b, 0x1f, 0x69, 0x69, 0x3b, 0xb7, 0xca, 0xb6, 0xa8, 0x6e, 0x14, 0x8f,
            0x54, 0xc0, 0xf5, 0x9c, 0x30, 0x00, 0x72, 0x8e, 0x8f, 0x06, 0x13, 0x93, 0x49, 0xeb,
            0x16, 0x8f, 0x73, 0xf7,
        ],
        "the runtime must translate the verified Phase 9.7 mesh container"
    );
    assert_eq!(
        observation.pipeline.pixel,
        Some([
            0x50, 0x70, 0x67, 0xa1, 0xb5, 0xa7, 0x37, 0x5d, 0xc2, 0x84, 0xa3, 0xe9, 0x48, 0xed,
            0xea, 0x96, 0x58, 0x17, 0xe7, 0xdb, 0x92, 0xdc, 0x40, 0x9e, 0x8a, 0x84, 0xc5, 0x91,
            0xc7, 0x2c, 0x90, 0x0e,
        ]),
        "the runtime must translate the repository-authored console pixel shader"
    );
    assert_eq!(observation.pipeline.amplification, None);
    assert!(
        observation.resources.is_empty(),
        "fixture has no shader resource bindings"
    );
    let output = observation.output.expect("parsed mesh output contract");
    assert_eq!(
        output.topology,
        victory_gpu::mesh_backend::PrimitiveTopology::Triangle
    );
    assert_eq!(output.max_vertices_per_group, 3);
    assert_eq!(output.max_primitives_per_group, 1);
    assert_eq!(
        output.signature_hash,
        [
            0xbd, 0xc0, 0xe4, 0x4a, 0xef, 0x80, 0x4a, 0x60, 0xc6, 0xe2, 0xaa, 0x6f, 0x9f, 0x8e,
            0x9d, 0x97, 0x7a, 0x70, 0x9c, 0x20, 0xfe, 0xb2, 0x0c, 0x7d, 0xf0, 0x39, 0x2a, 0x2a,
            0x6e, 0x98, 0x83, 0x1c,
        ]
    );
    assert_eq!(
        observation.dispatches,
        [[2, 1, 1]],
        "PE must issue the verified two-group mesh workload"
    );
    assert_eq!(
        observation.executions,
        [victory_gpu::mesh_backend::MeshExecutionBackend::ApplicationComputeDraw],
        "the runtime command list must record the application Compute-to-Draw route"
    );

    unsafe { device.GetDeviceRemovedReason() }.expect("Vega device must not be removed");
    let errors = d3d12_errors(&device);
    assert!(errors.is_empty(), "D3D12 validation errors: {errors:#?}");
}
