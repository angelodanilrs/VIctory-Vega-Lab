use super::*;
use std::{cell::RefCell, collections::HashMap, mem::size_of};
use victory_gpu::mesh_backend::synthetic::{
    MeshletInput, MeshletVertex, cpu_reference as meshlet_cpu,
};
use victory_gpu::mesh_backend::synthetic_executor::{self, MeshletResult};

thread_local! {
    static DEVICES: RefCell<HashMap<bool, (IDXGIAdapter, ID3D12Device)>> = RefCell::new(HashMap::new());
}

fn create_device_on(adapter: &IDXGIAdapter) -> ID3D12Device {
    let mut device = None;
    unsafe {
        D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_12_0, &mut device).unwrap();
    }
    device.unwrap()
}

fn test_adapter(warp: bool) -> (IDXGIAdapter, ID3D12Device) {
    if let Some((adapter, device)) = DEVICES.with(|devices| devices.borrow().get(&warp).cloned()) {
        return (adapter, device);
    }
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
        let result = if warp {
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().unwrap();
            let desc = adapter.cast::<IDXGIAdapter1>().unwrap().GetDesc1().unwrap();
            assert_ne!(
                desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32,
                0,
                "WARP must be software"
            );
            let device = create_device_on(&adapter);
            (adapter, device)
        } else {
            let mut found = None;
            for i in 0.. {
                let Ok(adapter1) = factory.EnumAdapters1(i) else {
                    break;
                };
                let desc = adapter1.GetDesc1().unwrap();
                if desc.VendorId == 0x1002
                    && desc.DeviceId == 0x1638
                    && desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0
                {
                    let adapter: IDXGIAdapter = adapter1.cast().unwrap();
                    let device = create_device_on(&adapter);
                    found = Some((adapter, device));
                    break;
                }
            }
            found.unwrap_or_else(|| {
                panic!(
                    "physical AMD Vega adapter 1002:1638 was not found; refusing software fallback"
                )
            })
        };
        DEVICES.with(|devices| {
            devices
                .borrow_mut()
                .insert(warp, (result.0.clone(), result.1.clone()))
        });
        result
    }
}

fn run_warp_native(input: &[MeshletInput]) -> MeshletResult {
    let (adapter, device) = test_adapter(true);
    let desc = unsafe { adapter.cast::<IDXGIAdapter1>().unwrap().GetDesc1().unwrap() };
    let name = String::from_utf16_lossy(&desc.Description)
        .trim_end_matches(char::from(0))
        .to_owned();
    eprintln!(
        "WARP reference adapter={name:?} PCI={:04X}:{:04X} LUID={:08X}:{:08X}",
        desc.VendorId, desc.DeviceId, desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart
    );
    let queue: ID3D12CommandQueue = unsafe {
        device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                ..Default::default()
            })
            .unwrap()
    };
    synthetic_executor::execute_native_mesh_reference(&device, &queue, input)
        .unwrap_or_else(|decision| panic!("WARP native reference refused: {decision}"))
}

fn run_vega_compute(input: &[MeshletInput]) -> MeshletResult {
    let capabilities = synthetic_executor::runtime_host_capabilities()
        .expect("runtime Host must create a D3D12 device");
    assert!(
        capabilities.adapter_is_vega_7_target(),
        "runtime Host did not select physical Vega 7 adapter: {capabilities:?}"
    );
    assert!(
        matches!(
            capabilities.mesh_shader_tier,
            victory_gpu::mesh_backend::FeatureQuery::Reported(0)
        ),
        "Vega Mesh Shader support must be queried and unsupported"
    );
    eprintln!("runtime Host adapter capabilities={capabilities:?}");
    assert!(matches!(
        victory_gpu::mesh_backend::select_backend(
            victory_gpu::mesh_backend::BackendPreference::ComputeDraw,
            victory_gpu::mesh_backend::WorkloadContract::UnclassifiedRuntimeMesh,
            &capabilities,
        ),
        victory_gpu::mesh_backend::BackendDecision::Unsupported(_)
    ));
    synthetic_executor::execute_runtime_host(
        victory_gpu::mesh_backend::BackendPreference::ComputeDraw,
        input,
    )
    .unwrap_or_else(|decision| panic!("runtime executor refused Vega: {decision}"))
}

#[test]
fn microsoft_sample_parallel_executor_runs_on_runtime_host() {
    let _gpu_test = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let local = std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA for authorized WARP capture");
    let capture = std::path::PathBuf::from(local).join("VIctory/cache/phase83-meshlet-warp");
    let output =
        std::env::temp_dir().join(format!("victory-phase836-runtime-{}", std::process::id()));
    let workload =
        victory_gpu::mesh_backend::microsoft_sample::MicrosoftSampleWorkload::new(capture, &output);
    assert!(
        workload.shader_identity == victory_gpu::mesh_backend::microsoft_sample::shader_identity()
    );
    let caps = victory_gpu::mesh_backend::synthetic_executor::runtime_host_capabilities()
        .expect("runtime Host device");
    assert!(
        caps.adapter_is_vega_7_target(),
        "must execute on physical Vega: {caps:?}"
    );
    let result = victory_gpu::mesh_backend::microsoft_sample::execute_runtime_host(
        victory_gpu::mesh_backend::BackendPreference::ComputeDraw,
        &workload,
    )
    .unwrap_or_else(|error| panic!("runtime Microsoft sample executor failed: {error}"));
    assert!(result.visible_meshlets > 0);
    assert!(result.vertices > 0);
    assert_eq!(result.indices % 3, 0);
    assert!(result.pixel_max_delta <= 1);
}

fn synthetic_workload(count: usize, visibility: u8) -> Vec<MeshletInput> {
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

#[test]
#[should_panic(expected = "workload exceeds validated test maximum")]
fn refuses_meshlet_capacity_overflow() {
    let _ = synthetic_workload(32769, 0);
}

fn verify_pair(name: &str, input: &[MeshletInput]) -> MeshletResult {
    let expected = meshlet_cpu(input);
    let warp = run_warp_native(input);
    let vega = run_vega_compute(input);
    assert_eq!(
        vega.vertices, expected.vertices,
        "{name}: CPU/GPU vertex data"
    );
    assert_eq!(vega.indices, expected.indices, "{name}: CPU/GPU index data");
    assert_eq!(
        vega.stats,
        [
            expected.visible,
            expected.primitives,
            expected.vertices.len() as u32,
            expected.indices.len() as u32
        ],
        "{name}: visible/primitive counts"
    );
    assert_eq!(
        vega.args,
        [expected.indices.len() as u32, 1, 0, 0, 0],
        "{name}: indirect indexed draw arguments"
    );
    let (mut pixels_over_1, mut max_delta) = (0usize, 0u8);
    for (a, b) in warp.pixels.iter().zip(&vega.pixels) {
        let d = a.abs_diff(*b);
        max_delta = max_delta.max(d);
        if d > 1 {
            pixels_over_1 += 1;
        }
    }
    assert_eq!(warp.pixels.len(), vega.pixels.len());
    assert_eq!(
        pixels_over_1, 0,
        "{name}: pixel difference exceeds 1/255; max={max_delta}"
    );
    eprintln!(
        "{name}: input={} visible={} triangles={} vertices={} indices={} pixels=max-delta-{max_delta}/255 Vega compute={:.3}us draw={:.3}us cpu-submit={:.3}us fence-wait={:.3}us pooled-buffers={}B capacity={} grew={} growths={}",
        input.len(),
        expected.visible,
        expected.primitives,
        expected.vertices.len(),
        expected.indices.len(),
        vega.compute_us,
        vega.draw_us,
        vega.cpu_submit_us,
        vega.submit_wait_us,
        vega.buffer_bytes,
        vega.pool_capacity,
        vega.pool_grew,
        vega.pool_growths
    );
    vega
}

#[test]
fn scalable_meshlets_warp_native_vs_runtime_host_vega_executor() {
    let _gpu_test = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dxc_path = std::path::Path::new("C:/Program Files (x86)/Windows Kits/10/bin");
    assert!(
        dxc_path.exists(),
        "Windows SDK DXC is required for SM 6.6 Mesh Shader test"
    );
    for count in [2, 16, 64, 256, 1024, 4096, 8192, 16384, 32768] {
        let workload = synthetic_workload(count, 0);
        verify_pair(&format!("all-visible-{count}"), &workload);
        let expected = meshlet_cpu(&workload);
        let warm = run_vega_compute(&workload);
        assert_eq!(warm.vertices, expected.vertices);
        assert_eq!(warm.indices, expected.indices);
        assert!(!warm.pool_grew, "warmed pool unexpectedly grew for {count}");
        let mut compute = Vec::new();
        let mut draw = Vec::new();
        let mut total = Vec::new();
        let mut sync = Vec::new();
        let mut cpu_submit = Vec::new();
        for _ in 0..5 {
            let sample = run_vega_compute(&workload);
            assert_eq!(sample.vertices, expected.vertices);
            assert_eq!(sample.indices, expected.indices);
            assert!(
                !sample.pool_grew,
                "repeated execution unexpectedly allocated for {count}"
            );
            compute.push(sample.compute_us);
            draw.push(sample.draw_us);
            total.push(sample.total_gpu_us);
            sync.push(sample.sync_us);
            cpu_submit.push(sample.cpu_submit_us);
        }
        let summarize = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            (v[v.len() / 2], v[v.len() - 1])
        };
        let (cm, cw) = summarize(&mut compute);
        let (dm, dw) = summarize(&mut draw);
        let (tm, tw) = summarize(&mut total);
        let (ym, yw) = summarize(&mut sync);
        let (sm, sw) = summarize(&mut cpu_submit);
        let nominal_bytes = count.max(1) * (48 + 16 + 8 * size_of::<MeshletVertex>() + 18 * 4)
            + count.max(1).div_ceil(256) * 24
            + 36;
        eprintln!(
            "BENCH meshlets={count} visible={} triangles={} median/worst-us compute={cm:.3}/{cw:.3} sync-window={ym:.3}/{yw:.3} draw={dm:.3}/{dw:.3} gpu-total-inclusive-sync={tm:.3}/{tw:.3} cpu-record-submit={sm:.3}/{sw:.3} nominal-buffers={nominal_bytes}B iterations=5+warmup",
            expected.visible, expected.primitives
        );
    }
    for (name, input) in [
        ("partial-16", synthetic_workload(16, 1)),
        ("partial-4096", synthetic_workload(4096, 1)),
        ("partial-32768", synthetic_workload(32768, 1)),
        ("all-culled-32768", synthetic_workload(32768, 2)),
        ("empty", synthetic_workload(0, 0)),
    ] {
        verify_pair(name, &input);
    }
}
