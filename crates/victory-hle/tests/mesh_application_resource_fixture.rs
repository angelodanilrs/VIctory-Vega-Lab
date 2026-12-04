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

fn build_resource_mesh_fixture(variant: &str) -> PathBuf {
    let manifest = workspace_root().join("tests/fixtures/hle-probe/Cargo.toml");
    let target = PathBuf::from(std::env::var_os("CARGO_TARGET_DIR").expect("shared Cargo target"));
    let status = Command::new(env!("CARGO"))
        .args(["build", "--offline", "--locked", "--manifest-path"])
        .arg(&manifest)
        .args(["--bin", "hle-probe", "--target-dir"])
        .arg(&target)
        .env("CARGO_INCREMENTAL", "0")
        .env("PHASE102_WORKLOAD", "resource_mesh")
        .env("PHASE102_VARIANT", variant)
        .status()
        .expect("start repository-authored application fixture build");
    assert!(status.success(), "resource-driven PE fixture build failed");
    let executable = target.join("debug/hle-probe.exe");
    assert!(
        executable.is_file(),
        "fixture PE is missing: {executable:?}"
    );
    executable
}

fn d3d12_errors(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device) -> Vec<String> {
    let queue = device.cast::<ID3D12InfoQueue>().expect("WARP info queue");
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

fn run_fixture(
    variant: &str,
) -> (
    [u8; 32],
    Vec<[u32; 3]>,
    victory_gpu::mesh_backend::RuntimeMeshObservation,
) {
    let executable = build_resource_mesh_fixture(variant);
    let bytes = std::fs::read(&executable).expect("read repository-authored fixture PE");
    let prepared = prepare(&bytes).expect("validate fixture PE");
    assert_eq!(prepared.info.machine, 0x8664);
    assert_eq!(prepared.info.characteristics & 0x2000, 0);
    assert!(prepared.info.imports.iter().any(|module| {
        module.dll.eq_ignore_ascii_case("d3d12_xs.dll")
            && module.entries.iter().any(|entry| {
                matches!(&entry.symbol, victory_pe::ImportSymbol::Name { name, .. }
                    if name == "D3D12XboxCreateDevice")
            })
    }));

    let image_dir = tempfile::tempdir().expect("PE mapping directory");
    let image = std::sync::Arc::new(
        victory_loader::load(&prepared, image_dir.path()).expect("map fixture through loader"),
    );
    let imports = image
        .bind_imports(
            &HleResolver::new(HostPolicy::default()),
            UnimplementedPolicy::Trap,
        )
        .expect("resolve fixture imports through production HLE");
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
    // The PE fixture is embedded in this test process. Its entry thread has
    // returned, so finish the emulated image lifecycle before host shutdown.
    unsafe { image.detach() };
    let observation = victory_gpu::mesh_backend::take_runtime_mesh_observation()
        .expect("runtime observation from translated mesh PSO and DispatchMesh");
    if result != 0x900d {
        let device = victory_gpu::external::host_device().expect("runtime D3D12 device");
        let removal = unsafe { device.GetDeviceRemovedReason() };
        let errors = d3d12_errors(&device);
        panic!(
            "application-owned {variant} oracle failed: PE={result:#010x}; removal={removal:?}; observation={observation:#?}; D3D12 messages={errors:#?}"
        );
    }
    assert_eq!(observation.pipeline.amplification, None);
    assert!(observation.pipeline.pixel.is_some());
    assert_eq!(
        observation.resources.len(),
        1,
        "one direct-indexed mesh SRV"
    );
    let binding = observation.resources[0];
    assert_eq!(binding.stage, victory_gpu::mesh_backend::ShaderStage::Mesh);
    assert_eq!(
        binding.root,
        victory_gpu::mesh_backend::BindingRoot::ResourceHeap
    );
    assert_eq!(
        binding.kind,
        victory_gpu::mesh_backend::BindingKind::RootSrv
    );
    assert_eq!(
        binding.access,
        victory_gpu::mesh_backend::BindingAccess::Read
    );
    assert_eq!(binding.register, 0, "t0 is the first heap resource binding");
    assert_eq!(binding.descriptor_dwords, 4);
    assert_eq!(
        binding.user_data, 10,
        "direct resource heap base starts at s18"
    );
    assert_eq!(binding.root_slot, 1);
    let output = observation
        .output
        .as_ref()
        .expect("translated mesh output metadata");
    assert_eq!(
        output.topology,
        victory_gpu::mesh_backend::PrimitiveTopology::Triangle
    );
    assert_eq!(output.max_vertices_per_group, 3);
    assert_eq!(output.max_primitives_per_group, 1);
    assert_eq!(observation.dispatches, [[1, 1, 1]]);
    let expected_execution =
        if std::env::var("PHASE102_BACKEND").as_deref() == Ok("vega_compute_draw") {
            victory_gpu::mesh_backend::MeshExecutionBackend::ApplicationResourceComputeDraw
        } else {
            victory_gpu::mesh_backend::MeshExecutionBackend::NativeMesh
        };
    assert_eq!(observation.executions, [expected_execution]);
    println!(
        "Phase 10.2 {variant}: mesh_hash={:02x?}, binding={binding:?}",
        observation.pipeline.mesh
    );
    (
        observation.pipeline.mesh,
        observation.dispatches.clone(),
        observation,
    )
}

#[test]
fn resource_driven_mesh_shader_executes_through_application_path() {
    let backend = std::env::var("PHASE102_BACKEND").unwrap_or_else(|_| "native_warp".into());
    assert!(matches!(
        backend.as_str(),
        "native_warp" | "vega_compute_draw"
    ));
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
    let crash_log =
        std::env::temp_dir().join(format!("phase102-resource-mesh-{}.log", std::process::id()));
    victory_loader::log_crashes_to(crash_log.clone());
    victory_loader::report_crashes();
    eprintln!("Phase 10.2 crash diagnostics: {}", crash_log.display());
    unsafe {
        let mut debug: Option<ID3D12Debug> = None;
        D3D12GetDebugInterface(&mut debug).expect("D3D12 debug layer available");
        debug.expect("D3D12 debug interface").EnableDebugLayer();
    }
    let device = victory_gpu::external::host_device().expect("production runtime WARP device");
    let queue = device.cast::<ID3D12InfoQueue>().expect("D3D12 info queue");
    unsafe {
        for severity in [
            windows::Win32::Graphics::Direct3D12::D3D12_MESSAGE_SEVERITY_CORRUPTION,
            windows::Win32::Graphics::Direct3D12::D3D12_MESSAGE_SEVERITY_ERROR,
            windows::Win32::Graphics::Direct3D12::D3D12_MESSAGE_SEVERITY_WARNING,
            windows::Win32::Graphics::Direct3D12::D3D12_MESSAGE_SEVERITY_INFO,
            windows::Win32::Graphics::Direct3D12::D3D12_MESSAGE_SEVERITY_MESSAGE,
        ] {
            queue.SetBreakOnSeverity(severity, false).unwrap();
        }
        queue.ClearStoredMessages();
    }

    let variant = std::env::var("PHASE102_TEST_VARIANT").unwrap_or_else(|_| "full".into());
    assert!(matches!(variant.as_str(), "full" | "small"));
    let (mesh_hash, dispatches, observation) = run_fixture(&variant);
    let caps = victory_gpu::mesh_backend::synthetic_executor::runtime_host_capabilities()
        .expect("runtime D3D12 adapter capabilities");
    let expected_backend = if backend == "native_warp" {
        let adapter = caps.adapter.as_ref().expect("WARP adapter identity");
        assert!(
            adapter.software,
            "native reference must be WARP: {adapter:?}"
        );
        assert!(caps.native_mesh_supported(), "WARP mesh support: {caps:?}");
        victory_gpu::mesh_backend::MeshExecutionBackend::NativeMesh
    } else {
        let adapter = caps
            .adapter
            .as_ref()
            .expect("physical Vega adapter identity");
        assert!(
            !adapter.software,
            "Vega route must not use WARP: {adapter:?}"
        );
        assert_eq!((adapter.vendor_id, adapter.device_id), (0x1002, 0x1638));
        assert!(
            !caps.native_mesh_supported(),
            "Vega lacks native Mesh Shaders"
        );
        victory_gpu::mesh_backend::MeshExecutionBackend::ApplicationResourceComputeDraw
    };
    assert_eq!(
        mesh_hash,
        [
            0xd7, 0xee, 0x64, 0x32, 0x01, 0x9e, 0xaa, 0xcc, 0xa6, 0x61, 0xb6, 0xd3, 0xfa, 0x02,
            0xd1, 0x6b, 0xaa, 0x83, 0x3c, 0x9d, 0x42, 0x4f, 0x00, 0xb0, 0x58, 0xa7, 0x26, 0x2e,
            0x61, 0xd9, 0x6b, 0xf9,
        ],
        "verified resource mesh shader identity"
    );
    assert_eq!(dispatches, [[1, 1, 1]]);
    assert_eq!(observation.executions, [expected_backend]);
    assert_eq!(observation.resources.len(), 1);
    assert_eq!(
        observation.resources[0].root,
        victory_gpu::mesh_backend::BindingRoot::ResourceHeap
    );
    assert_eq!(observation.resources[0].register, 0);
    assert_eq!(observation.resources[0].space, 1);
    assert_eq!(observation.resources[0].user_data, 10);
    assert_eq!(observation.resources[0].root_slot, 1);

    if backend == "vega_compute_draw" {
        let (vertices, indices) =
            victory_gpu::mesh_backend::take_runtime_resource_triangle_geometry()
                .expect("compute output readback from the same application list");
        let reference: [[f32; 4]; 3] = match variant.as_str() {
            "full" => [
                [-1.0, -1.0, 0.5, 1.0],
                [3.0, -1.0, 0.5, 1.0],
                [-1.0, 3.0, 0.5, 1.0],
            ],
            "small" => [
                [-0.5, -0.5, 0.5, 1.0],
                [0.5, -0.5, 0.5, 1.0],
                [0.0, 0.5, 0.5, 1.0],
            ],
            _ => unreachable!(),
        };
        let expected_vertices = reference
            .iter()
            .flat_map(|vertex| vertex.iter().flat_map(|component| component.to_le_bytes()))
            .collect::<Vec<_>>();
        let expected_indices = [0u32, 1, 2]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        assert_eq!(
            vertices, expected_vertices,
            "generated positions must match the CPU reference exactly"
        );
        assert_eq!(
            indices, expected_indices,
            "generated triangle indices must match the CPU reference exactly"
        );
    }
    unsafe { device.GetDeviceRemovedReason() }.expect("runtime D3D12 device not removed");
    let errors = d3d12_errors(&device);
    assert!(errors.is_empty(), "D3D12 validation messages: {errors:#?}");
}
