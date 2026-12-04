#![no_std]
#![no_main]

use core::ffi::c_void;

type Iid = [u8; 16];

const DEVICE_IID: Iid = [
    0xf1, 0x19, 0x98, 0x18, 0xb6, 0x1d, 0x57, 0x4b, 0xbe, 0x54, 0x18, 0x21, 0x33, 0x9b, 0x85, 0xf7,
];
const QUEUE_IID: Iid = [
    0xa6, 0x70, 0xc8, 0x0e, 0x7e, 0x5d, 0x22, 0x4c, 0x8c, 0xfc, 0x5b, 0xaa, 0xe0, 0x76, 0x16, 0xed,
];
const ALLOCATOR_IID: Iid = [
    0xe4, 0xde, 0x02, 0x61, 0x59, 0xaf, 0x09, 0x4b, 0xb9, 0x99, 0xb4, 0x4d, 0x73, 0xf0, 0x9b, 0x24,
];
const LIST_IID: Iid = [
    0x1c, 0xd9, 0x16, 0x71, 0xe4, 0xe7, 0xce, 0x47, 0xb8, 0xc6, 0xec, 0x81, 0x68, 0xf4, 0x37, 0xe5,
];
const PIPELINE_IID: Iid = [
    0xf3, 0x30, 0x5a, 0x76, 0x24, 0xf6, 0x6f, 0x4c, 0xa8, 0x28, 0xac, 0xe9, 0x48, 0x62, 0x24, 0x45,
];
const DESCRIPTOR_HEAP_IID: Iid = [
    0x1d, 0x47, 0xfb, 0x8e, 0x6c, 0x61, 0x49, 0x4f, 0x90, 0xf7, 0x12, 0x7b, 0xb7, 0x63, 0xfa, 0x51,
];
#[cfg(any(
    phase981_mesh,
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
))]
const FENCE_IID: Iid = [
    0xcf, 0x3d, 0x75, 0x0a, 0xd8, 0xc4, 0x91, 0x4b, 0xad, 0xf6, 0xbe, 0x5a, 0x60, 0xd9, 0x5a, 0x76,
];
#[cfg(not(any(
    phase981_mesh,
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
)))]
static COMPUTE_SHADER: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/console_compute_fixture.dxbc"));
#[cfg(phase981_mesh)]
static MESH_SHADER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/phase97_mesh_triangle.dxbc"));
#[cfg(phase1025_indexed_mesh)]
static MESH_SHADER: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/phase1025_indexed_mesh.dxbc"));
#[cfg(phase103_variable_mesh)]
static MESH_SHADER: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/phase103_variable_mesh.dxbc"));
#[cfg(phase1032a_group_id_mesh)]
static MESH_SHADER: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/phase1032a_group_id_mesh.dxbc"));
#[cfg(all(phase102_resource_mesh, not(phase1025_indexed_mesh)))]
static MESH_SHADER: &[u8] = include_bytes!(concat!(
    env!("OUT_DIR"),
    "/phase102_resource_mesh_triangle.dxbc"
));
#[cfg(any(
    phase981_mesh,
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
))]
static PIXEL_SHADER: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/phase981_pixel_constant.dxbc"));
#[cfg(phase102_resource_mesh)]
static RESOURCE_POSITIONS: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/phase102_positions.bin"));
#[cfg(phase1025_indexed_mesh)]
static INDEXED_POSITIONS: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/phase1025_positions.bin"));
#[cfg(phase1025_indexed_mesh)]
static PRIMITIVE_INDICES: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/phase1025_indices.bin"));
#[cfg(phase103_variable_mesh)]
static VARIABLE_POSITIONS: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/phase103_positions.bin"));
#[cfg(phase103_variable_mesh)]
static VARIABLE_PRIMITIVES: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/phase103_primitives.bin"));
#[cfg(phase1032a_group_id_mesh)]
static GROUP_ID_POSITIONS: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/phase1032a_positions.bin"));

#[cfg(phase1032a_group_id_mesh)]
#[used]
#[unsafe(no_mangle)]
pub static PHASE1032A_FIXTURE_ID: &[u8] =
    concat!(env!("PHASE1032A_FIXTURE_ID"), "\0").as_bytes();

#[cfg(all(phase1032a_group_id_mesh, phase1032a_frustum_culling))]
#[used]
#[unsafe(no_mangle)]
pub static PHASE1032A_CFG_ID: &[u8] = b"phase1032a-cfg-frustum-v1\0";

#[cfg(all(phase1032a_group_id_mesh, not(phase1032a_frustum_culling)))]
#[used]
#[unsafe(no_mangle)]
pub static PHASE1032A_CFG_ID: &[u8] = b"phase1032a-cfg-flags-v1\0";

#[cfg(all(phase1032a_group_id_mesh, phase1032a_unconditional))]
#[used]
#[unsafe(no_mangle)]
pub static PHASE1032A_UNCONDITIONAL_ID: &[u8] = b"phase1032a-unconditional-v1\0";

#[cfg(phase1032a_group_id_mesh)]
fn cpu_group_id_contains_pixel(x: usize, y: usize, groups: usize) -> bool {
    #[cfg(phase1032a_frustum_culling)]
    let records_per_group = 11;
    #[cfg(all(not(phase1032a_frustum_culling), not(phase1032a_unconditional)))]
    let records_per_group = 4;
    #[cfg(phase1032a_unconditional)]
    let records_per_group = 3;
    let vertex = |group: usize, index: usize| {
        let at = (group * records_per_group + index) * 16;
        let px = f32::from_bits(u32::from_le_bytes(
            GROUP_ID_POSITIONS[at..at + 4].try_into().unwrap(),
        ));
        let py = f32::from_bits(u32::from_le_bytes(
            GROUP_ID_POSITIONS[at + 4..at + 8].try_into().unwrap(),
        ));
        ((px + 1.0) * 8.0, (1.0 - py) * 8.0)
    };
    let group_visible = |_group: usize| {
        #[cfg(phase1032a_frustum_culling)]
        {
            let record = |index: usize| {
                let at = (_group * records_per_group + index) * 16;
                u32::from_le_bytes(GROUP_ID_POSITIONS[at..at + 4].try_into().unwrap())
            };
            // Independent CPU AABB/frustum overlap oracle. The data are
            // monotonically encoded Q16 values in [0, 65536].
            record(4) >= record(7)
                && record(3) <= record(8)
                && record(6) >= record(9)
                && record(5) <= record(10)
        }
        #[cfg(all(not(phase1032a_frustum_culling), not(phase1032a_unconditional)))]
        {
            let visibility_at = (_group * records_per_group + 3) * 16;
            f32::from_bits(u32::from_le_bytes(
                GROUP_ID_POSITIONS[visibility_at..visibility_at + 4]
                    .try_into()
                    .unwrap(),
            )) != 0.0
        }
        #[cfg(phase1032a_unconditional)]
        {
            true
        }
    };
    let point = (x as f32 + 0.5, y as f32 + 0.5);
    let edge = |from: (f32, f32), to: (f32, f32), p: (f32, f32)| {
        (to.0 - from.0) * (p.1 - from.1) - (to.1 - from.1) * (p.0 - from.0)
    };
    (0..groups).any(|group| {
        if !group_visible(group) {
            return false;
        }
        let [a, b, c] = [vertex(group, 0), vertex(group, 1), vertex(group, 2)];
        let area = edge(a, b, c);
        let edges = [edge(a, b, point), edge(b, c, point), edge(c, a, point)];
        if area > 0.0 {
            edges.into_iter().all(|value| value >= 0.0)
        } else {
            edges.into_iter().all(|value| value <= 0.0)
        }
    })
}

#[cfg(phase102_resource_mesh)]
fn cpu_triangle_contains_pixel(x: usize, y: usize) -> bool {
    let vertex = |index: usize| {
        let at = index * 16;
        let x = f32::from_bits(u32::from_le_bytes(
            RESOURCE_POSITIONS[at..at + 4].try_into().unwrap(),
        ));
        let y = f32::from_bits(u32::from_le_bytes(
            RESOURCE_POSITIONS[at + 4..at + 8].try_into().unwrap(),
        ));
        ((x + 1.0) * 8.0, (1.0 - y) * 8.0)
    };
    let a = vertex(0);
    let b = vertex(1);
    let c = vertex(2);
    let point = (x as f32 + 0.5, y as f32 + 0.5);
    let edge = |from: (f32, f32), to: (f32, f32), p: (f32, f32)| {
        (to.0 - from.0) * (p.1 - from.1) - (to.1 - from.1) * (p.0 - from.0)
    };
    let area = edge(a, b, c);
    let edges = [edge(a, b, point), edge(b, c, point), edge(c, a, point)];
    if area > 0.0 {
        edges.into_iter().all(|value| value >= 0.0)
    } else {
        edges.into_iter().all(|value| value <= 0.0)
    }
}

#[cfg(phase1025_indexed_mesh)]
fn cpu_indexed_contains_pixel(x: usize, y: usize) -> bool {
    let vertex = |index: usize| {
        let at = index * 16;
        let px = f32::from_bits(u32::from_le_bytes(
            INDEXED_POSITIONS[at..at + 4].try_into().unwrap(),
        ));
        let py = f32::from_bits(u32::from_le_bytes(
            INDEXED_POSITIONS[at + 4..at + 8].try_into().unwrap(),
        ));
        ((px + 1.0) * 8.0, (1.0 - py) * 8.0)
    };
    let point = (x as f32 + 0.5, y as f32 + 0.5);
    let edge = |from: (f32, f32), to: (f32, f32), p: (f32, f32)| {
        (to.0 - from.0) * (p.1 - from.1) - (to.1 - from.1) * (p.0 - from.0)
    };
    for primitive in 0..2 {
        let packed = u32::from_le_bytes(
            PRIMITIVE_INDICES[primitive * 4..primitive * 4 + 4]
                .try_into()
                .unwrap(),
        );
        let indices = [
            packed & 0x3ff,
            (packed >> 10) & 0x3ff,
            (packed >> 20) & 0x3ff,
        ];
        if indices.iter().any(|&index| index >= 4) {
            return false;
        }
        let [a, b, c] = indices.map(|index| vertex(index as usize));
        let area = edge(a, b, c);
        let edges = [edge(a, b, point), edge(b, c, point), edge(c, a, point)];
        if (area > 0.0 && edges.into_iter().all(|value| value >= 0.0))
            || (area < 0.0 && edges.into_iter().all(|value| value <= 0.0))
        {
            return true;
        }
    }
    false
}

#[cfg(phase103_variable_mesh)]
fn cpu_variable_contains_pixel(x: usize, y: usize) -> bool {
    let vertex_count =
        u32::from_le_bytes(VARIABLE_PRIMITIVES[120..124].try_into().unwrap()) as usize;
    let primitive_count =
        u32::from_le_bytes(VARIABLE_PRIMITIVES[124..128].try_into().unwrap()) as usize;
    let vertex = |index: usize| {
        let at = index * 16;
        let px = f32::from_bits(u32::from_le_bytes(
            VARIABLE_POSITIONS[at..at + 4].try_into().unwrap(),
        ));
        let py = f32::from_bits(u32::from_le_bytes(
            VARIABLE_POSITIONS[at + 4..at + 8].try_into().unwrap(),
        ));
        ((px + 1.0) * 8.0, (1.0 - py) * 8.0)
    };
    let point = (x as f32 + 0.5, y as f32 + 0.5);
    let edge = |from: (f32, f32), to: (f32, f32), p: (f32, f32)| {
        (to.0 - from.0) * (p.1 - from.1) - (to.1 - from.1) * (p.0 - from.0)
    };
    for primitive in 0..primitive_count {
        let at = primitive * 4;
        let packed = u32::from_le_bytes(VARIABLE_PRIMITIVES[at..at + 4].try_into().unwrap());
        let indices = [
            packed & 0x3ff,
            (packed >> 10) & 0x3ff,
            (packed >> 20) & 0x3ff,
        ];
        if indices.iter().any(|&index| index as usize >= vertex_count) {
            return false;
        }
        let [a, b, c] = indices.map(|index| vertex(index as usize));
        let area = edge(a, b, c);
        let edges = [edge(a, b, point), edge(b, c, point), edge(c, a, point)];
        if (area > 0.0 && edges.into_iter().all(|value| value >= 0.0))
            || (area < 0.0 && edges.into_iter().all(|value| value <= 0.0))
        {
            return true;
        }
    }
    false
}

#[repr(C)]
struct QueueDesc {
    kind: u32,
    priority: i32,
    flags: u32,
    nodes: u32,
}
#[repr(C)]
struct Bytecode {
    pointer: *const u8,
    length: usize,
}

#[cfg(not(any(
    phase981_mesh,
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
)))]
#[repr(C)]
struct ComputePipelineDesc {
    root_signature: *mut c_void,
    shader: Bytecode,
}

#[repr(C)]
struct DescriptorHeapDesc {
    kind: u32,
    count: u32,
    flags: u32,
    nodes: u32,
}

#[link(name = "d3d12_xs", kind = "raw-dylib")]
unsafe extern "system" {
    fn D3D12XboxCreateDevice(
        adapter: *const c_void,
        parameters: *const u32,
        iid: *const Iid,
        out: *mut *mut c_void,
    ) -> i32;
}

unsafe fn method<T: Copy>(object: *mut c_void, slot: usize) -> T {
    let vtable = unsafe { *object.cast::<*const *const c_void>() };
    let function = unsafe { *vtable.add(slot) };
    // COM function pointers and data pointers share the Windows x64 ABI representation.
    unsafe { core::mem::transmute_copy(&function) }
}

/// The loader calls the original PE entry point using this contract. The
/// fixture creates a D3D12.X device, command allocator/list and direct queue,
/// closes the list, and submits it through the production HLE interfaces.
#[cfg(not(any(
    phase981_mesh,
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
)))]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn fixture_entry(_: *mut c_void) -> u32 {
    let parameters = [0x0002_0004u32];
    let mut device = core::ptr::null_mut();
    let hr = unsafe {
        D3D12XboxCreateDevice(
            core::ptr::null(),
            parameters.as_ptr(),
            &DEVICE_IID,
            &mut device,
        )
    };
    if hr < 0 || device.is_null() {
        return 0xe001;
    }

    let node_count: unsafe extern "system" fn(*mut c_void) -> u32 = unsafe { method(device, 7) };
    if unsafe { node_count(device) } != 1 {
        return 0xe002;
    }

    let create_queue: unsafe extern "system" fn(
        *mut c_void,
        *const QueueDesc,
        *const Iid,
        *mut *mut c_void,
    ) -> i32 = unsafe { method(device, 8) };
    let queue_desc = QueueDesc {
        kind: 0,
        priority: 0,
        flags: 0,
        nodes: 1,
    };
    let mut queue = core::ptr::null_mut();
    if unsafe { create_queue(device, &queue_desc, &QUEUE_IID, &mut queue) } < 0 || queue.is_null() {
        return 0xe003;
    }

    let create_allocator: unsafe extern "system" fn(
        *mut c_void,
        u32,
        *const Iid,
        *mut *mut c_void,
    ) -> i32 = unsafe { method(device, 9) };
    let mut allocator = core::ptr::null_mut();
    if unsafe { create_allocator(device, 0, &ALLOCATOR_IID, &mut allocator) } < 0
        || allocator.is_null()
    {
        return 0xe004;
    }

    let create_list: unsafe extern "system" fn(
        *mut c_void,
        u32,
        u32,
        *mut c_void,
        *mut c_void,
        *const Iid,
        *mut *mut c_void,
    ) -> i32 = unsafe { method(device, 12) };
    let mut list = core::ptr::null_mut();
    if unsafe {
        create_list(
            device,
            0,
            0,
            allocator,
            core::ptr::null_mut(),
            &LIST_IID,
            &mut list,
        )
    } < 0
        || list.is_null()
    {
        return 0xe005;
    }

    // The translated root signature directly indexes both heaps. Bind live
    // heap objects before setting the pipeline/root signature; the fixture's
    // zero-group dispatch does not consume any descriptor entries.
    let create_heap: unsafe extern "system" fn(
        *mut c_void,
        *const DescriptorHeapDesc,
        *const Iid,
        *mut *mut c_void,
    ) -> i32 = unsafe { method(device, 14) };
    let views_desc = DescriptorHeapDesc {
        kind: 0,
        count: 1,
        flags: 1,
        nodes: 0,
    };
    let samplers_desc = DescriptorHeapDesc {
        kind: 1,
        count: 1,
        flags: 1,
        nodes: 0,
    };
    let mut views = core::ptr::null_mut();
    let mut samplers = core::ptr::null_mut();
    if unsafe { create_heap(device, &views_desc, &DESCRIPTOR_HEAP_IID, &mut views) } < 0
        || views.is_null()
        || unsafe { create_heap(device, &samplers_desc, &DESCRIPTOR_HEAP_IID, &mut samplers) } < 0
        || samplers.is_null()
    {
        return 0xe008;
    }

    // Create a compute PSO from the repo-authored DXBC/FSSM fixture.
    let create_compute: unsafe extern "system" fn(
        *mut c_void,
        *const ComputePipelineDesc,
        *const Iid,
        *mut *mut c_void,
    ) -> i32 = unsafe { method(device, 11) };
    let compute_desc = ComputePipelineDesc {
        root_signature: core::ptr::null_mut(),
        shader: Bytecode {
            pointer: COMPUTE_SHADER.as_ptr(),
            length: COMPUTE_SHADER.len(),
        },
    };
    let mut pipeline = core::ptr::null_mut();
    if unsafe { create_compute(device, &compute_desc, &PIPELINE_IID, &mut pipeline) } < 0
        || pipeline.is_null()
    {
        return 0xe007;
    }
    let set_heaps: unsafe extern "system" fn(*mut c_void, u32, *const *mut c_void) =
        unsafe { method(list, 32) };
    let set_pipeline: unsafe extern "system" fn(*mut c_void, *mut c_void) =
        unsafe { method(list, 25) };
    let dispatch: unsafe extern "system" fn(*mut c_void, u32, u32, u32) =
        unsafe { method(list, 14) };
    let heaps = [views, samplers];
    unsafe {
        set_heaps(list, heaps.len() as u32, heaps.as_ptr());
        set_pipeline(list, pipeline);
        // Zero groups exercises PSO command recording without any shader
        // resource access; the subsequent harness binds initialized views.
        dispatch(list, 0, 1, 1);
    }
    let close: unsafe extern "system" fn(*mut c_void) -> i32 = unsafe { method(list, 9) };
    if unsafe { close(list) } < 0 {
        return 0xe006;
    }
    let execute: unsafe extern "system" fn(*mut c_void, u32, *const *mut c_void) =
        unsafe { method(queue, 10) };
    unsafe { execute(queue, 1, &list) };

    let release_list: unsafe extern "system" fn(*mut c_void) -> u32 = unsafe { method(list, 2) };
    let release_queue: unsafe extern "system" fn(*mut c_void) -> u32 = unsafe { method(queue, 2) };
    let release_allocator: unsafe extern "system" fn(*mut c_void) -> u32 =
        unsafe { method(allocator, 2) };
    let release_pipeline: unsafe extern "system" fn(*mut c_void) -> u32 =
        unsafe { method(pipeline, 2) };
    let release_views: unsafe extern "system" fn(*mut c_void) -> u32 = unsafe { method(views, 2) };
    let release_samplers: unsafe extern "system" fn(*mut c_void) -> u32 =
        unsafe { method(samplers, 2) };
    unsafe {
        release_list(list);
        release_queue(queue);
        release_allocator(allocator);
        release_pipeline(pipeline);
        release_views(views);
        release_samplers(samplers);
    }
    0x900d
}

#[cfg(any(
    phase981_mesh,
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
))]
#[repr(C)]
struct HeapProperties {
    kind: u32,
    cpu_pages: u32,
    pool: u32,
    creation_nodes: u32,
    visible_nodes: u32,
}

#[cfg(any(
    phase981_mesh,
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
))]
#[repr(C)]
struct ResourceDesc {
    dimension: u32,
    alignment: u64,
    width: u64,
    height: u32,
    depth_or_array_size: u16,
    mip_levels: u16,
    format: u32,
    sample_count: u32,
    sample_quality: u32,
    layout: u32,
    flags: u32,
}

#[cfg(any(
    phase981_mesh,
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
))]
#[repr(C)]
struct ClearValue {
    format: u32,
    color: [f32; 4],
}

#[cfg(any(
    phase981_mesh,
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
))]
#[repr(C)]
struct RtvDesc {
    format: u32,
    dimension: u32,
    mip_slice: u32,
    plane_slice: u32,
    unused0: u32,
    unused1: u32,
}

#[cfg(any(
    phase981_mesh,
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
))]
#[repr(C)]
struct Viewport {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    min_depth: f32,
    max_depth: f32,
}

#[cfg(any(
    phase981_mesh,
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
))]
#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[cfg(any(
    phase981_mesh,
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
))]
#[derive(Clone, Copy)]
#[repr(C)]
struct CopyLocation {
    resource: *mut c_void,
    kind: u32,
    padding: u32,
    offset: u64,
    format: u32,
    width: u32,
    height: u32,
    depth: u32,
    row_pitch: u32,
    tail_padding: u32,
}

#[cfg(any(
    phase981_mesh,
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
))]
#[repr(C)]
struct StreamDesc {
    size: usize,
    stream: *const u8,
}

#[cfg(any(
    phase981_mesh,
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
))]
const RESOURCE_IID: Iid = [
    0xbe, 0x42, 0x64, 0x69, 0x2e, 0xa7, 0x59, 0x40, 0xbc, 0x79, 0x5b, 0x5c, 0x98, 0x04, 0x0f, 0xad,
];

#[cfg(any(
    phase981_mesh,
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
))]
unsafe fn make_committed(
    device: *mut c_void,
    properties: HeapProperties,
    desc: &ResourceDesc,
    state: u32,
    clear: *const c_void,
) -> *mut c_void {
    let create: unsafe extern "system" fn(
        *mut c_void,
        *const HeapProperties,
        u32,
        *const ResourceDesc,
        u32,
        *const c_void,
        *const Iid,
        *mut *mut c_void,
    ) -> i32 = unsafe { method(device, 27) };
    let mut resource = core::ptr::null_mut();
    let hr = unsafe {
        create(
            device,
            &properties,
            0,
            desc,
            state,
            clear,
            &RESOURCE_IID,
            &mut resource,
        )
    };
    if hr < 0 {
        core::ptr::null_mut()
    } else {
        resource
    }
}

#[cfg(any(
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
))]
unsafe fn make_buffer_srv(
    device: *mut c_void,
    heap: *mut c_void,
    data: &[u8],
    format: u32,
    descriptor_index: u32,
) -> *mut c_void {
    let desc = ResourceDesc {
        dimension: 1,
        alignment: 0,
        width: data.len() as u64,
        height: 1,
        depth_or_array_size: 1,
        mip_levels: 1,
        format: 0,
        sample_count: 1,
        sample_quality: 0,
        layout: 1,
        flags: 0,
    };
    let resource = unsafe {
        make_committed(
            device,
            HeapProperties {
                kind: 2,
                cpu_pages: 0,
                pool: 0,
                creation_nodes: 1,
                visible_nodes: 1,
            },
            &desc,
            0xac3,
            core::ptr::null(),
        )
    };
    if resource.is_null() {
        return core::ptr::null_mut();
    }
    let map: unsafe extern "system" fn(*mut c_void, u32, *const c_void, *mut *mut u8) -> i32 =
        unsafe { method(resource, 8) };
    let mut mapped = core::ptr::null_mut();
    if unsafe { map(resource, 0, core::ptr::null(), &mut mapped) } < 0 || mapped.is_null() {
        let release: unsafe extern "system" fn(*mut c_void) -> u32 = unsafe { method(resource, 2) };
        unsafe { release(resource) };
        return core::ptr::null_mut();
    }
    unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), mapped, data.len()) };
    let unmap: unsafe extern "system" fn(*mut c_void, u32, *const c_void) =
        unsafe { method(resource, 9) };
    unsafe { unmap(resource, 0, core::ptr::null()) };

    let cpu_start: unsafe extern "system" fn(*mut c_void) -> u64 = unsafe { method(heap, 9) };
    let create_srv: unsafe extern "system" fn(*mut c_void, *mut c_void, *const [u32; 10], u64) =
        unsafe { method(device, 18) };
    let variant = option_env!("PHASE1025_VARIANT").unwrap_or("full");
    let format = if variant == "incompatible_binding" && descriptor_index == 1 {
        3
    } else {
        format
    };
    let element_bytes = if format == 2 { 16 } else { 4 };
    let mut elements = (data.len() / element_bytes) as u32;
    if variant == "short_capacity" && descriptor_index == 0 {
        elements = 3;
    }
    let view = [format, 1, 0x1688, 0, 0, 0, elements, 0, 0, 0];
    // Console shader-visible view descriptors use a 32-byte slot.
    let handle = unsafe { cpu_start(heap) } + u64::from(descriptor_index) * 32;
    unsafe { create_srv(device, resource, &view, handle) };
    resource
}

/// A complete application-owned mesh graphics pipeline. The mesh and pixel
/// DXBC containers are repository-authored and translated by the runtime.
/// The application creates the target, records DispatchMesh, copies the
/// result back, and checks every texel before returning success to the loader.
#[cfg(any(
    phase981_mesh,
    phase102_resource_mesh,
    phase1025_indexed_mesh,
    phase103_variable_mesh,
    phase1032a_group_id_mesh
))]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn fixture_entry(_: *mut c_void) -> u32 {
    #[cfg(phase1032a_group_id_mesh)]
    {
        let descriptor_base = if cfg!(phase1032a_base_1) { 1u32 } else { 0 };
        let descriptor_capacity = if cfg!(phase1032a_capacity_1) { 1u32 } else { 2 };
        if descriptor_base
            .checked_add(2)
            .is_none_or(|end| end > descriptor_capacity)
        {
            return 0xe118;
        }
    }
    let parameters = [0x0002_0004u32];
    let mut device = core::ptr::null_mut();
    let hr = unsafe {
        D3D12XboxCreateDevice(
            core::ptr::null(),
            parameters.as_ptr(),
            &DEVICE_IID,
            &mut device,
        )
    };
    if hr < 0 || device.is_null() {
        return 0xe101;
    }
    let create_queue: unsafe extern "system" fn(
        *mut c_void,
        *const QueueDesc,
        *const Iid,
        *mut *mut c_void,
    ) -> i32 = unsafe { method(device, 8) };
    let qdesc = QueueDesc {
        kind: 0,
        priority: 0,
        flags: 0,
        nodes: 1,
    };
    let mut queue = core::ptr::null_mut();
    if unsafe { create_queue(device, &qdesc, &QUEUE_IID, &mut queue) } < 0 || queue.is_null() {
        return 0xe102;
    }
    let create_allocator: unsafe extern "system" fn(
        *mut c_void,
        u32,
        *const Iid,
        *mut *mut c_void,
    ) -> i32 = unsafe { method(device, 9) };
    let mut allocator = core::ptr::null_mut();
    if unsafe { create_allocator(device, 0, &ALLOCATOR_IID, &mut allocator) } < 0
        || allocator.is_null()
    {
        return 0xe103;
    }
    let create_list: unsafe extern "system" fn(
        *mut c_void,
        u32,
        u32,
        *mut c_void,
        *mut c_void,
        *const Iid,
        *mut *mut c_void,
    ) -> i32 = unsafe { method(device, 12) };
    let mut list = core::ptr::null_mut();
    if unsafe {
        create_list(
            device,
            0,
            0,
            allocator,
            core::ptr::null_mut(),
            &LIST_IID,
            &mut list,
        )
    } < 0
        || list.is_null()
    {
        return 0xe104;
    }

    // App-owned 16x16 RGBA8 target and matching RTV. States use the standard
    // D3D12 console values consumed by VIctory's checked transition tracker.
    let target_desc = ResourceDesc {
        dimension: 3,
        alignment: 0,
        width: 16,
        height: 16,
        depth_or_array_size: 1,
        mip_levels: 1,
        format: 28,
        sample_count: 1,
        sample_quality: 0,
        layout: 0,
        flags: 1,
    };
    let clear = ClearValue {
        format: 28,
        color: [0.0, 0.0, 0.0, 0.0],
    };
    let target = unsafe {
        make_committed(
            device,
            HeapProperties {
                kind: 1,
                cpu_pages: 0,
                pool: 0,
                creation_nodes: 1,
                visible_nodes: 1,
            },
            &target_desc,
            0x4,
            (&raw const clear).cast(),
        )
    };
    if target.is_null() {
        return 0xe105;
    }
    let create_heap: unsafe extern "system" fn(
        *mut c_void,
        *const DescriptorHeapDesc,
        *const Iid,
        *mut *mut c_void,
    ) -> i32 = unsafe { method(device, 14) };
    let rtv_desc_heap = DescriptorHeapDesc {
        kind: 2,
        count: 1,
        flags: 0,
        nodes: 0,
    };
    let mut rtv_heap = core::ptr::null_mut();
    if unsafe { create_heap(device, &rtv_desc_heap, &DESCRIPTOR_HEAP_IID, &mut rtv_heap) } < 0
        || rtv_heap.is_null()
    {
        return 0xe106;
    }
    let cpu_handle: unsafe extern "system" fn(*mut c_void) -> u64 = unsafe { method(rtv_heap, 9) };
    let handle = unsafe { cpu_handle(rtv_heap) };
    let create_rtv: unsafe extern "system" fn(*mut c_void, *mut c_void, *const RtvDesc, u64) =
        unsafe { method(device, 20) };
    let rtv = RtvDesc {
        format: 28,
        dimension: 4,
        mip_slice: 0,
        plane_slice: 0,
        unused0: 0,
        unused1: 0,
    };
    unsafe { create_rtv(device, target, &rtv, handle) };

    // Pipeline-state stream: root signature (runtime-generated empty root),
    // mesh and pixel DXBC, RT format, sample description, depth-disabled
    // state, and triangle topology. Subobject sizes mirror the runtime parser.
    let mut stream = [0u64; 29];
    let bytes = stream.as_mut_ptr().cast::<u8>();
    unsafe {
        bytes.cast::<u32>().write_unaligned(0); // ROOT_SIGNATURE
        bytes.add(16).cast::<u32>().write_unaligned(24); // MS
        bytes.add(24).cast::<Bytecode>().write_unaligned(Bytecode {
            pointer: MESH_SHADER.as_ptr(),
            length: MESH_SHADER.len(),
        });
        bytes.add(40).cast::<u32>().write_unaligned(2); // PS
        bytes.add(48).cast::<Bytecode>().write_unaligned(Bytecode {
            pointer: PIXEL_SHADER.as_ptr(),
            length: PIXEL_SHADER.len(),
        });
        bytes.add(64).cast::<u32>().write_unaligned(15); // RT_FORMATS
        bytes.add(68).cast::<u32>().write_unaligned(28); // RTFormats[0]
        bytes.add(100).cast::<u32>().write_unaligned(1); // NumRenderTargets
        bytes.add(104).cast::<u32>().write_unaligned(17); // SAMPLE_DESC
        bytes.add(108).cast::<u32>().write_unaligned(1);
        bytes.add(120).cast::<u32>().write_unaligned(11); // DEPTH_STENCIL
        bytes.add(124).cast::<u32>().write_unaligned(0); // DepthEnable=false
        bytes.add(128).cast::<u32>().write_unaligned(0); // DepthWriteMask=ZERO
        bytes.add(132).cast::<u32>().write_unaligned(8); // DepthFunc=ALWAYS
        bytes.add(136).cast::<u32>().write_unaligned(0); // StencilEnable=false
        bytes.add(140).write(0xff); // Stencil read mask
        bytes.add(141).write(0xff); // Stencil write mask
        bytes.add(176).cast::<u32>().write_unaligned(14); // PRIMITIVE_TOPOLOGY
        bytes.add(180).cast::<u32>().write_unaligned(3); // TRIANGLE
        // Explicit solid, uncullled rasterization with depth clipping enabled.
        bytes.add(184).cast::<u32>().write_unaligned(10); // RASTERIZER
        bytes.add(188).cast::<u32>().write_unaligned(3); // FILL_MODE_SOLID
        bytes.add(192).cast::<u32>().write_unaligned(1); // CULL_MODE_NONE
        bytes.add(212).cast::<u32>().write_unaligned(1); // DepthClipEnable=true
    }
    let stream_desc = StreamDesc {
        size: 232,
        stream: bytes,
    };
    let create_pipeline: unsafe extern "system" fn(
        *mut c_void,
        *const StreamDesc,
        *const Iid,
        *mut *mut c_void,
    ) -> i32 = unsafe { method(device, 86) };
    let mut pipeline = core::ptr::null_mut();
    if unsafe { create_pipeline(device, &stream_desc, &PIPELINE_IID, &mut pipeline) } < 0
        || pipeline.is_null()
    {
        return 0xe107;
    }

    let readback_desc = ResourceDesc {
        dimension: 1,
        alignment: 0,
        width: if cfg!(phase1032a_group_id_mesh) {
            2 * 16 * 16 * 4
        } else {
            16 * 16 * 4
        },
        height: 1,
        depth_or_array_size: 1,
        mip_levels: 1,
        format: 0,
        sample_count: 1,
        sample_quality: 0,
        layout: 1,
        flags: 0,
    };
    let readback = unsafe {
        make_committed(
            device,
            HeapProperties {
                kind: 3,
                cpu_pages: 0,
                pool: 0,
                creation_nodes: 1,
                visible_nodes: 1,
            },
            &readback_desc,
            0x400,
            core::ptr::null(),
        )
    };
    if readback.is_null() {
        return 0xe108;
    }
    let shader_heap_desc = DescriptorHeapDesc {
        kind: 0,
        count: if cfg!(any(
            phase1025_indexed_mesh,
            phase103_variable_mesh,
            phase1032a_group_id_mesh
        )) {
            2
        } else {
            1
        },
        flags: 1,
        nodes: 0,
    };
    let sampler_heap_desc = DescriptorHeapDesc {
        kind: 1,
        count: 1,
        flags: 1,
        nodes: 0,
    };
    let mut shader_heap = core::ptr::null_mut();
    let mut sampler_heap = core::ptr::null_mut();
    if unsafe {
        create_heap(
            device,
            &shader_heap_desc,
            &DESCRIPTOR_HEAP_IID,
            &mut shader_heap,
        )
    } < 0
        || shader_heap.is_null()
        || unsafe {
            create_heap(
                device,
                &sampler_heap_desc,
                &DESCRIPTOR_HEAP_IID,
                &mut sampler_heap,
            )
        } < 0
        || sampler_heap.is_null()
    {
        return 0xe10c;
    }

    #[cfg(any(phase102_resource_mesh, phase1025_indexed_mesh, phase103_variable_mesh))]
    let position_buffer = {
        #[cfg(phase102_resource_mesh)]
        let data = RESOURCE_POSITIONS;
        #[cfg(phase1025_indexed_mesh)]
        let data = INDEXED_POSITIONS;
        #[cfg(phase103_variable_mesh)]
        let data = VARIABLE_POSITIONS;
        if data.len() != 32 * 16 {
            return 0xe110;
        }
        let resource = unsafe { make_buffer_srv(device, shader_heap, data, 2, 0) };
        if resource.is_null() {
            return 0xe111;
        }
        resource
    };
    #[cfg(any(phase1025_indexed_mesh, phase103_variable_mesh))]
    let primitive_buffer = {
        #[cfg(phase1025_indexed_mesh)]
        let data = PRIMITIVE_INDICES;
        #[cfg(phase103_variable_mesh)]
        let data = VARIABLE_PRIMITIVES;
        if data.len() != 32 * 4 {
            return 0xe113;
        }
        let resource = unsafe { make_buffer_srv(device, shader_heap, data, 42, 1) };
        if resource.is_null() {
            return 0xe114;
        }
        resource
    };
    #[cfg(phase1032a_group_id_mesh)]
    let group_position_buffers = {
        #[cfg(phase1032a_frustum_culling)]
        let records_per_group = 11;
        #[cfg(all(not(phase1032a_frustum_culling), not(phase1032a_unconditional)))]
        let records_per_group = 4;
        #[cfg(phase1032a_unconditional)]
        let records_per_group = 3;
        if GROUP_ID_POSITIONS.len() != records_per_group * 2 * 16 {
            return 0xe115;
        }
        let left = unsafe {
            make_buffer_srv(
                device,
                shader_heap,
                &GROUP_ID_POSITIONS[..records_per_group * 16],
                2,
                0,
            )
        };
        let right = unsafe {
            make_buffer_srv(
                device,
                shader_heap,
                &GROUP_ID_POSITIONS[records_per_group * 16..],
                2,
                1,
            )
        };
        if left.is_null() || right.is_null() {
            return 0xe116;
        }
        [left, right]
    };

    let set_pipeline: unsafe extern "system" fn(*mut c_void, *mut c_void) =
        unsafe { method(list, 25) };
    let set_targets: unsafe extern "system" fn(*mut c_void, u32, *const u64, i32, *const u64) =
        unsafe { method(list, 50) };
    let set_viewports: unsafe extern "system" fn(*mut c_void, u32, *const Viewport) =
        unsafe { method(list, 21) };
    let set_scissors: unsafe extern "system" fn(*mut c_void, u32, *const Rect) =
        unsafe { method(list, 22) };
    let clear_rtv: unsafe extern "system" fn(*mut c_void, u64, *const [f32; 4], u32, *const Rect) =
        unsafe { method(list, 52) };
    let dispatch_mesh: unsafe extern "system" fn(*mut c_void, u32, u32, u32) =
        unsafe { method(list, 127) };
    let graphics_constants: unsafe extern "system" fn(*mut c_void, u32, u32, *const u32, u32) =
        unsafe { method(list, 40) };
    let set_heaps: unsafe extern "system" fn(*mut c_void, u32, *const *mut c_void) =
        unsafe { method(list, 32) };
    let copy_texture: unsafe extern "system" fn(
        *mut c_void,
        *const CopyLocation,
        u32,
        u32,
        u32,
        *const CopyLocation,
        *const [u32; 6],
    ) = unsafe { method(list, 16) };
    let viewport = Viewport {
        x: 0.0,
        y: 0.0,
        width: 16.0,
        height: 16.0,
        min_depth: 0.0,
        max_depth: 1.0,
    };
    let scissor = Rect {
        left: 0,
        top: 0,
        right: 16,
        bottom: 16,
    };
    let color = [0.125f32, 0.25, 0.375, 1.0];
    let targets = [handle];
    let heaps = [shader_heap, sampler_heap];
    unsafe {
        set_heaps(list, 2, heaps.as_ptr());
        set_targets(list, 1, targets.as_ptr(), 0, core::ptr::null());
        set_viewports(list, 1, &viewport);
        set_scissors(list, 1, &scissor);
        clear_rtv(list, handle, &color, 0, core::ptr::null());
        set_pipeline(list, pipeline);
        #[cfg(not(any(
            phase1025_indexed_mesh,
            phase103_variable_mesh,
            phase1032a_group_id_mesh
        )))]
        let zero = [0u32];
        #[cfg(phase1032a_group_id_mesh)]
        let zero = [if cfg!(phase1032a_base_1) { 1u32 } else { 0 }];
        #[cfg(not(any(phase1025_indexed_mesh, phase103_variable_mesh)))]
        graphics_constants(list, 0, 1, zero.as_ptr(), 0);
        #[cfg(not(any(
            phase102_resource_mesh,
            phase1025_indexed_mesh,
            phase103_variable_mesh,
            phase1032a_group_id_mesh
        )))]
        graphics_constants(list, 1, 1, zero.as_ptr(), 0);
        // The authorized fixture mesh shader is independent of group ID; two
        // groups verify repeated fixed-triangle output through the runtime.
        #[cfg(phase102_resource_mesh)]
        dispatch_mesh(list, 1, 1, 1);
        #[cfg(phase1025_indexed_mesh)]
        graphics_constants(list, 0, 2, [0u32, 1].as_ptr(), 0);
        #[cfg(phase103_variable_mesh)]
        graphics_constants(list, 0, 2, [0u32, 1].as_ptr(), 0);
        #[cfg(phase1032a_group_id_mesh)]
        {
            #[cfg(phase1032a_frustum_culling)]
            dispatch_mesh(list, 2, 1, 1);
            #[cfg(not(phase1032a_frustum_culling))]
            dispatch_mesh(list, 1, 1, 1);
        }
        #[cfg(any(phase1025_indexed_mesh, phase103_variable_mesh))]
        dispatch_mesh(list, 1, 1, 1);
        #[cfg(not(any(
            phase102_resource_mesh,
            phase1025_indexed_mesh,
            phase103_variable_mesh,
            phase1032a_group_id_mesh
        )))]
        dispatch_mesh(list, 2, 1, 1);
        let source = CopyLocation {
            resource: target,
            kind: 0,
            padding: 0,
            offset: 0,
            format: 0,
            width: 0,
            height: 0,
            depth: 0,
            row_pitch: 0,
            tail_padding: 0,
        };
        let destination = CopyLocation {
            resource: readback,
            kind: 1,
            padding: 0,
            offset: 0,
            format: 28,
            width: 16,
            height: 16,
            depth: 1,
            row_pitch: 64,
            tail_padding: 0,
        };
        copy_texture(list, &destination, 0, 0, 0, &source, core::ptr::null());
        #[cfg(all(phase1032a_group_id_mesh, not(phase1032a_frustum_culling)))]
        {
            clear_rtv(list, handle, &color, 0, core::ptr::null());
            dispatch_mesh(list, 2, 1, 1);
            let group_destination = CopyLocation {
                offset: 16 * 16 * 4,
                ..destination
            };
            copy_texture(
                list,
                &group_destination,
                0,
                0,
                0,
                &source,
                core::ptr::null(),
            );
        }
    }
    let close: unsafe extern "system" fn(*mut c_void) -> i32 = unsafe { method(list, 9) };
    if unsafe { close(list) } < 0 {
        return 0xe109;
    }
    let execute: unsafe extern "system" fn(*mut c_void, u32, *const *mut c_void) =
        unsafe { method(queue, 10) };
    let create_fence: unsafe extern "system" fn(
        *mut c_void,
        u64,
        u32,
        *const Iid,
        *mut *mut c_void,
    ) -> i32 = unsafe { method(device, 36) };
    let mut fence = core::ptr::null_mut();
    if unsafe { create_fence(device, 0, 0, &FENCE_IID, &mut fence) } < 0 || fence.is_null() {
        return 0xe10d;
    }
    let signal: unsafe extern "system" fn(*mut c_void, *mut c_void, u64) -> i32 =
        unsafe { method(queue, 14) };
    let completed_value: unsafe extern "system" fn(*mut c_void) -> u64 =
        unsafe { method(fence, 8) };
    unsafe { execute(queue, 1, &list) };
    if unsafe { signal(queue, fence, 1) } < 0 {
        return 0xe10e;
    }
    let mut spins = 0u32;
    loop {
        let value = unsafe { completed_value(fence) };
        // ID3D12Fence::GetCompletedValue returns UINT64_MAX when the device
        // has been removed. Treat that as a failed run instead of proceeding
        // to read back potentially invalid results.
        if value == u64::MAX {
            return 0xe111;
        }
        if value >= 1 {
            break;
        }
        spins += 1;
        if spins == 10_000_000 {
            return 0xe10f;
        }
        core::hint::spin_loop();
    }
    let map: unsafe extern "system" fn(*mut c_void, u32, *const c_void, *mut *mut u8) -> i32 =
        unsafe { method(readback, 8) };
    let mut pixels = core::ptr::null_mut();
    if unsafe { map(readback, 0, core::ptr::null(), &mut pixels) } < 0 || pixels.is_null() {
        return 0xe10a;
    }
    let expected = [255u8, 128, 64, 255];
    #[cfg(not(phase1032a_group_id_mesh))]
    let mut matched = 0u32;
    #[cfg(phase102_resource_mesh)]
    let mut center = false;
    #[cfg(phase102_resource_mesh)]
    let mut corner_clear = false;
    #[cfg(phase102_resource_mesh)]
    let mut cpu_pixel_mismatches = 0u32;
    #[cfg(phase1025_indexed_mesh)]
    let mut cpu_pixel_mismatches = 0u32;
    #[cfg(any(phase102_resource_mesh, phase1025_indexed_mesh))]
    let mut first_mismatch = 0u32;
    #[cfg(phase1025_indexed_mesh)]
    let mut cpu_expected_pixels = 0u32;
    #[cfg(phase103_variable_mesh)]
    let mut cpu_pixel_mismatches = 0u32;
    #[cfg(phase103_variable_mesh)]
    let mut first_mismatch = 0u32;
    #[cfg(phase1032a_group_id_mesh)]
    let mut cpu_pixel_mismatches = 0u32;
    #[cfg(phase1032a_group_id_mesh)]
    let mut first_mismatch = 0u32;
    for y in 0..16usize {
        for x in 0..16usize {
            let actual = unsafe { core::slice::from_raw_parts(pixels.add((y * 16 + x) * 4), 4) };
            #[cfg(not(phase1032a_group_id_mesh))]
            if actual == expected {
                matched += 1;
            }
            #[cfg(phase102_resource_mesh)]
            {
                let expected_pixel = if cpu_triangle_contains_pixel(x, y) {
                    expected
                } else {
                    [32, 64, 96, 255]
                };
                if actual != expected_pixel {
                    cpu_pixel_mismatches += 1;
                    if first_mismatch == 0 {
                        first_mismatch = ((x as u32) << 4) | y as u32;
                    }
                }
                if x == 8 && y == 8 {
                    center = actual == expected;
                }
                if x == 0 && y == 0 {
                    corner_clear = actual == [32, 64, 96, 255];
                }
            }
            #[cfg(phase1025_indexed_mesh)]
            {
                let expected_filled = cpu_indexed_contains_pixel(x, y);
                if expected_filled {
                    cpu_expected_pixels += 1;
                }
                let expected_pixel = if expected_filled {
                    expected
                } else {
                    [32, 64, 96, 255]
                };
                if actual != expected_pixel {
                    cpu_pixel_mismatches += 1;
                    if first_mismatch == 0 {
                        first_mismatch = 1 | ((x as u32) << 4) | ((y as u32) << 8);
                    }
                }
            }
            #[cfg(phase103_variable_mesh)]
            {
                let expected_pixel = if cpu_variable_contains_pixel(x, y) {
                    expected
                } else {
                    [32, 64, 96, 255]
                };
                if actual != expected_pixel {
                    cpu_pixel_mismatches += 1;
                    if first_mismatch == 0 {
                        first_mismatch = ((x as u32) << 4) | y as u32;
                    }
                }
            }
            #[cfg(phase1032a_group_id_mesh)]
            {
                #[cfg(phase1032a_frustum_culling)]
                let expected_filled = cpu_group_id_contains_pixel(x, y, 2);
                #[cfg(all(not(phase1032a_frustum_culling), not(phase1032a_unconditional)))]
                let expected_filled = cpu_group_id_contains_pixel(x, y, 1);
                #[cfg(phase1032a_unconditional)]
                let expected_filled = cpu_group_id_contains_pixel(x, y, 1);
                let expected_pixel = if expected_filled {
                    expected
                } else {
                    [32, 64, 96, 255]
                };
                if actual != expected_pixel {
                    cpu_pixel_mismatches += 1;
                    if first_mismatch == 0 {
                        first_mismatch = ((x as u32) << 4) | y as u32;
                    }
                }
            }
        }
    }
    #[cfg(all(phase1032a_group_id_mesh, not(phase1032a_frustum_culling)))]
    {
        let mut group_two_mismatches = 0u32;
        let mut group_two_first_mismatch = 0u32;
        for y in 0..16usize {
            for x in 0..16usize {
                let at = unsafe { pixels.add(16 * 16 * 4 + (y * 16 + x) * 4) };
                let actual = unsafe { core::slice::from_raw_parts(at, 4) };
                let expected_pixel = if cpu_group_id_contains_pixel(x, y, 2) {
                    expected
                } else {
                    [32, 64, 96, 255]
                };
                if actual != expected_pixel {
                    group_two_mismatches += 1;
                    if group_two_first_mismatch == 0 {
                        group_two_first_mismatch = ((x as u32) << 4) | y as u32;
                    }
                }
            }
        }
        if group_two_mismatches != 0 {
            return 0xe170_0000
                | ((group_two_mismatches & 0xff) << 16)
                | (group_two_first_mismatch & 0xff);
        }
    }
    let unmap: unsafe extern "system" fn(*mut c_void, u32, *const c_void) =
        unsafe { method(readback, 9) };
    unsafe { unmap(readback, 0, core::ptr::null()) };
    #[cfg(phase102_resource_mesh)]
    if match option_env!("PHASE102_VARIANT") {
        Some("full") => matched != 256 || cpu_pixel_mismatches != 0,
        Some("small") => {
            !(center && corner_clear && matched > 0 && matched < 256 && cpu_pixel_mismatches == 0)
        }
        _ => true,
    } {
        return 0xe120_0000
            | (matched & 0xffff)
            | (u32::from(center) << 16)
            | (u32::from(corner_clear) << 17);
    }
    #[cfg(phase1025_indexed_mesh)]
    if cpu_pixel_mismatches != 0
        || match option_env!("PHASE1025_VARIANT") {
            Some("full") => matched != 256,
            Some("small") => matched == 0 || matched == 256,
            _ => true,
        }
    {
        return 0xe130_0000
            | ((cpu_pixel_mismatches & 0xff) << 16)
            | if cpu_pixel_mismatches != 0 {
                first_mismatch
            } else {
                cpu_expected_pixels & 0xffff
            };
    }
    #[cfg(phase103_variable_mesh)]
    if cpu_pixel_mismatches != 0 {
        return 0xe140_0000
            | ((cpu_pixel_mismatches & 0xff) << 16)
            | ((matched & 0x1ff) << 8)
            | (first_mismatch & 0xff);
    }
    #[cfg(phase1032a_group_id_mesh)]
    if cpu_pixel_mismatches != 0 {
        let x = (first_mismatch >> 4) as usize;
        let y = (first_mismatch & 0x0f) as usize;
        let pixel_at = y * 16 + x;
        let actual = unsafe { core::slice::from_raw_parts(pixels.add(pixel_at * 4), 4) };
        // Keep the failure namespace disjoint from E170 (the legacy second
        // snapshot) and encode the first actual RGB value for diagnosis.
        return 0xe180_0000
            | (u32::from(actual[0]) << 16)
            | (u32::from(actual[1]) << 8)
            | u32::from(actual[2]);
    }
    #[cfg(not(any(
        phase102_resource_mesh,
        phase1025_indexed_mesh,
        phase103_variable_mesh,
        phase1032a_group_id_mesh
    )))]
    if matched != 256 {
        return unsafe { pixels.cast::<u32>().add(8 * 16 + 8).read_unaligned() };
    }

    let release: unsafe extern "system" fn(*mut c_void) -> u32 = unsafe { method(pipeline, 2) };
    let release_list: unsafe extern "system" fn(*mut c_void) -> u32 = unsafe { method(list, 2) };
    let release_queue: unsafe extern "system" fn(*mut c_void) -> u32 = unsafe { method(queue, 2) };
    let release_allocator: unsafe extern "system" fn(*mut c_void) -> u32 =
        unsafe { method(allocator, 2) };
    let release_resource: unsafe extern "system" fn(*mut c_void) -> u32 =
        unsafe { method(target, 2) };
    let release_readback: unsafe extern "system" fn(*mut c_void) -> u32 =
        unsafe { method(readback, 2) };
    let release_heap: unsafe extern "system" fn(*mut c_void) -> u32 =
        unsafe { method(rtv_heap, 2) };
    let release_shader_heap: unsafe extern "system" fn(*mut c_void) -> u32 =
        unsafe { method(shader_heap, 2) };
    let release_sampler_heap: unsafe extern "system" fn(*mut c_void) -> u32 =
        unsafe { method(sampler_heap, 2) };
    let release_fence: unsafe extern "system" fn(*mut c_void) -> u32 = unsafe { method(fence, 2) };
    #[cfg(any(phase102_resource_mesh, phase1025_indexed_mesh, phase103_variable_mesh))]
    let release_positions: unsafe extern "system" fn(*mut c_void) -> u32 =
        unsafe { method(position_buffer, 2) };
    #[cfg(any(phase1025_indexed_mesh, phase103_variable_mesh))]
    let release_primitive_indices: unsafe extern "system" fn(*mut c_void) -> u32 =
        unsafe { method(primitive_buffer, 2) };
    #[cfg(phase1032a_group_id_mesh)]
    let release_group_position: unsafe extern "system" fn(*mut c_void) -> u32 =
        unsafe { method(group_position_buffers[0], 2) };
    #[cfg(phase1032a_group_id_mesh)]
    let release_group_position_right: unsafe extern "system" fn(*mut c_void) -> u32 =
        unsafe { method(group_position_buffers[1], 2) };
    unsafe {
        release(pipeline);
        release_list(list);
        release_queue(queue);
        release_allocator(allocator);
        release_resource(target);
        release_readback(readback);
        release_heap(rtv_heap);
        release_shader_heap(shader_heap);
        release_sampler_heap(sampler_heap);
        release_fence(fence);
        #[cfg(phase102_resource_mesh)]
        {
            release_positions(position_buffer);
        }
        #[cfg(phase1025_indexed_mesh)]
        {
            release_positions(position_buffer);
            release_primitive_indices(primitive_buffer);
        }
        #[cfg(phase103_variable_mesh)]
        {
            release_positions(position_buffer);
            release_primitive_indices(primitive_buffer);
        }
        #[cfg(phase1032a_group_id_mesh)]
        {
            release_group_position(group_position_buffers[0]);
            release_group_position_right(group_position_buffers[1]);
        }
    }
    0x900d
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
