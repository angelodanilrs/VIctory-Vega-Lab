//! Opt-in routing and shared contracts for experimental mesh processing.
//!
//! Runtime mesh pipelines have no fallback contract by default. Synthetic
//! validation, the documented Microsoft sample capture, and explicitly
//! registered repository application fixtures have dedicated executors.

use std::fmt;

#[cfg(windows)]
pub(crate) mod application_resource_triangle;
#[cfg(windows)]
pub(crate) mod application_triangle;
#[cfg(windows)]
pub mod microsoft_sample;
pub mod profiles;
pub mod synthetic;
#[cfg(windows)]
pub mod synthetic_executor;

/// A checked DXGI adapter identity for the active D3D12 device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterIdentity {
    pub vendor_id: u32,
    pub device_id: u32,
    pub software: bool,
    pub name: String,
}

/// Result of a D3D12 capability query. Failed queries stay distinct from a
/// successful query that reports a feature as unsupported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeatureQuery<T> {
    Reported(T),
    Failed(i32),
}

/// Capabilities reported by DXGI and D3D12 for one actual device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceCapabilities {
    pub adapter: Result<AdapterIdentity, i32>,
    /// Numeric D3D12 mesh shader tier; tier zero is a successful unsupported result.
    pub mesh_shader_tier: FeatureQuery<u32>,
    /// Numeric D3D shader model reported by the driver/runtime.
    pub shader_model: FeatureQuery<u32>,
}

impl DeviceCapabilities {
    pub fn native_mesh_supported(&self) -> bool {
        matches!(self.mesh_shader_tier, FeatureQuery::Reported(tier) if tier != 0)
            && matches!(self.shader_model, FeatureQuery::Reported(model) if model >= 0x66)
    }

    pub fn adapter_is_vega_7_target(&self) -> bool {
        matches!(
            &self.adapter,
            Ok(adapter) if !adapter.software && adapter.vendor_id == 0x1002 && adapter.device_id == 0x1638
        )
    }
}

/// The only workload contracts available to backend selection today.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkloadContract {
    /// A synthetic workload whose input and output layouts are implemented and tested here.
    SyntheticValidation,
    /// The exact, explicitly supplied Microsoft Meshlet Culling sample capture
    /// contract. This is separate from runtime VIctory shader registrations.
    MicrosoftSampleValidation,
    /// An exact VIctory runtime pipeline/resource contract was registered,
    /// but no executor for that particular application workload is enabled.
    RegisteredRuntimeMesh,
    /// The repository-authored Phase 9.7 application-owned triangle fixture.
    ApplicationTriangle,
    /// The exact repository-authored application-owned resource triangle.
    ApplicationResourceTriangle,
    /// A runtime mesh pipeline without an approved, translated input/output contract.
    UnclassifiedRuntimeMesh,
}

/// Exact identities of the mesh pipeline stages. These are BLAKE3 hashes of
/// the original shader containers, not labels or abbreviated census hashes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeshPipelineIdentity {
    pub mesh: [u8; 32],
    pub amplification: Option<[u8; 32]>,
    pub pixel: Option<[u8; 32]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderStage {
    Mesh,
    Amplification,
    Pixel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingKind {
    RootCbv,
    RootSrv,
    RootUav,
    Sampler,
    Other(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingRoot {
    Constants,
    Descriptor,
    Table,
    ImmediateSampler,
    ResourceHeap,
    SamplerHeap,
    Other(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingAccess {
    Read,
    Write,
    ReadWrite,
}

/// A translated, non-dynamically-indexed root resource binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceBindingContract {
    pub stage: ShaderStage,
    pub kind: BindingKind,
    pub root: BindingRoot,
    pub register: u32,
    pub space: u32,
    pub table_offset_dwords: u32,
    pub stride: u32,
    pub descriptor_dwords: u8,
    pub user_data: u8,
    pub root_slot: u8,
    pub access: BindingAccess,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchContract {
    Direct,
    Indirect { argument_stride: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimitiveTopology {
    Point,
    Line,
    Triangle,
}

/// Required geometry semantics and bounds for one exact shader identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeshOutputContract {
    pub topology: PrimitiveTopology,
    pub max_vertices_per_group: u32,
    pub max_primitives_per_group: u32,
    pub signature_hash: [u8; 32],
}

/// Content hashes tying a registration to shader bytes, a frozen input
/// capture, and a native reference output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContractEvidence {
    pub mesh_shader: [u8; 32],
    pub input_capture: [u8; 32],
    pub reference_output: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeMeshRegistration {
    pub name: &'static str,
    pub pipeline: MeshPipelineIdentity,
    pub resources: Vec<ResourceBindingContract>,
    pub dispatch: DispatchContract,
    pub output: MeshOutputContract,
    pub evidence: ContractEvidence,
}

/// Last exact runtime mesh pipeline and dispatch observed by the diagnostic
/// integration fixture. This is report data only; it never affects backend
/// selection or command recording.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(feature = "diagnostics")]
pub struct RuntimeMeshObservation {
    pub pipeline: MeshPipelineIdentity,
    pub resources: Vec<ResourceBindingContract>,
    pub output: Option<MeshOutputContract>,
    pub dispatches: Vec<[u32; 3]>,
    /// Backend that actually recorded each observed dispatch.
    pub executions: Vec<MeshExecutionBackend>,
    /// Why an explicitly requested application fallback was not recorded.
    pub fallback_status: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(feature = "diagnostics")]
pub enum MeshExecutionBackend {
    NativeMesh,
    ApplicationComputeDraw,
    ApplicationResourceComputeDraw,
}

#[cfg(feature = "diagnostics")]
static LAST_RUNTIME_MESH: std::sync::Mutex<Option<RuntimeMeshObservation>> =
    std::sync::Mutex::new(None);
#[cfg(feature = "diagnostics")]
static LAST_RUNTIME_REJECTION: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Takes the most recent pipeline observation, if a mesh PSO was processed.
#[cfg(feature = "diagnostics")]
pub fn take_runtime_mesh_observation() -> Option<RuntimeMeshObservation> {
    LAST_RUNTIME_MESH
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

#[cfg(feature = "diagnostics")]
pub fn take_runtime_mesh_rejection() -> Option<String> {
    LAST_RUNTIME_REJECTION
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

#[cfg(all(windows, feature = "diagnostics"))]
pub fn take_runtime_resource_triangle_geometry() -> Option<(Vec<u8>, Vec<u8>)> {
    application_triangle::take_resource_triangle_geometry()
}

#[cfg(all(windows, feature = "diagnostics"))]
pub fn take_runtime_meshlet_compacted_output() -> Option<(Vec<u8>, Vec<u8>, Vec<u8>)> {
    application_triangle::take_meshlet_compacted_output()
}

#[cfg(all(windows, feature = "diagnostics"))]
pub fn take_runtime_meshlet_memory_usage() -> Option<(u64, u64)> {
    application_triangle::take_meshlet_memory_usage()
}

#[cfg(all(windows, feature = "diagnostics"))]
pub fn take_runtime_meshlet_gpu_timing_us() -> Option<(f64, f64)> {
    application_triangle::take_meshlet_gpu_timing_us()
}

#[cfg(feature = "diagnostics")]
fn observe_mesh_pipeline(
    pipeline: MeshPipelineIdentity,
    resources: Vec<ResourceBindingContract>,
    output: Option<MeshOutputContract>,
) {
    let mut last = LAST_RUNTIME_MESH.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(observation) = last.as_mut()
        && observation.pipeline == pipeline
    {
        observation.resources = resources;
        observation.output = output;
    } else {
        *last = Some(RuntimeMeshObservation {
            pipeline,
            resources,
            output,
            dispatches: Vec::new(),
            executions: Vec::new(),
            fallback_status: None,
        });
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn observe_mesh_dispatch(
    shaders: &[std::sync::Arc<crate::pipeline::Shader>],
    groups: [u32; 3],
) {
    observe_mesh_execution(shaders, groups, MeshExecutionBackend::NativeMesh);
}

#[cfg(feature = "diagnostics")]
pub(crate) fn observe_mesh_execution(
    shaders: &[std::sync::Arc<crate::pipeline::Shader>],
    groups: [u32; 3],
    backend: MeshExecutionBackend,
) {
    let Some(mesh) = shaders.iter().find(|shader| shader.stage == "mesh") else {
        return;
    };
    let identity = MeshPipelineIdentity {
        mesh: mesh.full_hash,
        amplification: shaders
            .iter()
            .find(|shader| shader.stage == "amplification")
            .map(|shader| shader.full_hash),
        pixel: shaders
            .iter()
            .find(|shader| shader.stage == "pixel")
            .map(|shader| shader.full_hash),
    };
    if let Some(observation) = LAST_RUNTIME_MESH
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        && observation.pipeline == identity
    {
        observation.dispatches.push(groups);
        observation.executions.push(backend);
    }
}

/// Records the exact registered application fixture even when native mesh
/// PSO creation was refused and therefore never produced a HostPipeline.
#[cfg(feature = "diagnostics")]
pub(crate) fn observe_application_mesh_execution(
    shaders: &[std::sync::Arc<crate::pipeline::Shader>],
    groups: [u32; 3],
) {
    let Some(mesh) = shaders.iter().find(|shader| shader.stage == "mesh") else {
        return;
    };
    let Some(pixel) = shaders.iter().find(|shader| shader.stage == "pixel") else {
        return;
    };
    let output = mesh
        .programs()
        .and_then(|programs| {
            programs.into_iter().find_map(|program| match program.io {
                victory_shader::native::StageIo::Ms(info) => Some(info),
                _ => None,
            })
        })
        .and_then(|info| {
            let container = victory_shader::Container::parse(mesh.container_bytes()).ok()?;
            let signature = container.part(victory_shader::FourCC::OSG1)?;
            Some(MeshOutputContract {
                topology: match info.topology {
                    1 => PrimitiveTopology::Line,
                    2 => PrimitiveTopology::Triangle,
                    _ => PrimitiveTopology::Point,
                },
                max_vertices_per_group: info.max_vertices,
                max_primitives_per_group: info.max_primitives,
                signature_hash: *blake3::hash(signature.data).as_bytes(),
            })
        });
    let pipeline = MeshPipelineIdentity {
        mesh: mesh.full_hash,
        amplification: None,
        pixel: Some(pixel.full_hash),
    };
    let resources = registered_runtime_mesh(shaders)
        .filter(|registration| registration.pipeline == pipeline)
        .map_or_else(Vec::new, |registration| registration.resources.clone());
    observe_mesh_pipeline(pipeline, resources, output);
    observe_mesh_execution(
        shaders,
        groups,
        MeshExecutionBackend::ApplicationComputeDraw,
    );
}

#[cfg(feature = "diagnostics")]
pub(crate) fn observe_application_resource_mesh_execution(
    shaders: &[std::sync::Arc<crate::pipeline::Shader>],
    groups: [u32; 3],
) {
    // On unsupported hardware, PSO creation may be refused before the normal
    // pipeline observation is installed. Populate the exact registered
    // contract here as well, then replace the generic application execution
    // tag with the resource-driven one.
    observe_application_mesh_execution(shaders, groups);
    if let Some(observation) = LAST_RUNTIME_MESH
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        && observation.executions.last() == Some(&MeshExecutionBackend::ApplicationComputeDraw)
    {
        *observation
            .executions
            .last_mut()
            .expect("last execution checked") =
            MeshExecutionBackend::ApplicationResourceComputeDraw;
    }
    let mesh = shaders.iter().find(|shader| shader.stage == "mesh");
    let pixel = shaders.iter().find(|shader| shader.stage == "pixel");
    if let (Some(mesh), Some(pixel)) = (mesh, pixel)
        && crate::pipeline::phase1032a_culling_shader_identity(&mesh.full_hash, &pixel.full_hash)
            .is_some()
        && let Some(observation) = LAST_RUNTIME_MESH
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
    {
        observation.resources = vec![ResourceBindingContract {
            stage: ShaderStage::Mesh,
            kind: BindingKind::RootSrv,
            root: BindingRoot::ResourceHeap,
            register: 0,
            space: victory_shader::emit::ROOT_CBV_SPACE,
            table_offset_dwords: 0,
            stride: 0,
            descriptor_dwords: 4,
            user_data: 10,
            root_slot: 1,
            access: BindingAccess::Read,
        }];
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn observe_application_fallback_status(status: impl Into<String>) {
    let status = status.into();
    *LAST_RUNTIME_REJECTION
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(status.clone());
    if let Some(observation) = LAST_RUNTIME_MESH
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
    {
        observation.fallback_status = Some(status);
    }
}

#[derive(Default)]
pub struct WorkloadRegistry {
    registrations: Vec<RuntimeMeshRegistration>,
}

impl WorkloadRegistry {
    /// Adds a compile-time reviewed registration only when the evidence hashes
    /// and resource/output contract are complete and internally consistent.
    pub fn register(&mut self, registration: RuntimeMeshRegistration) -> Result<(), &'static str> {
        let all_zero = |hash: &[u8; 32]| hash.iter().all(|&byte| byte == 0);
        if registration.name.is_empty()
            || all_zero(&registration.pipeline.mesh)
            || registration.evidence.mesh_shader != registration.pipeline.mesh
            || all_zero(&registration.evidence.input_capture)
            || all_zero(&registration.evidence.reference_output)
            || all_zero(&registration.output.signature_hash)
            || registration.output.max_vertices_per_group == 0
            || registration.output.max_primitives_per_group == 0
        {
            return Err("registration lacks complete shader, input, output, or geometry evidence");
        }
        if let DispatchContract::Indirect { argument_stride } = registration.dispatch
            && (argument_stride < 12 || argument_stride % 4 != 0)
        {
            return Err("indirect dispatch stride must hold aligned uint3 arguments");
        }
        if self.registrations.iter().any(|existing| {
            existing.name == registration.name
                || (existing.pipeline == registration.pipeline
                    && existing.resources == registration.resources)
        }) {
            return Err("duplicate runtime workload registration");
        }
        self.registrations.push(registration);
        Ok(())
    }

    /// Requires exact shader identities and exact resource bindings.
    pub fn resolve(
        &self,
        pipeline: &MeshPipelineIdentity,
        resources: &[ResourceBindingContract],
    ) -> Option<&RuntimeMeshRegistration> {
        self.registrations.iter().find(|registration| {
            &registration.pipeline == pipeline && registration.resources == resources
        })
    }
}

/// Compile-time registrations for reviewed repository-authored application
/// fixtures. Every entry requires exact shader identity, bindings, output
/// metadata, and evidence hashes; unknown runtime workloads remain unresolved.
fn runtime_registry() -> &'static WorkloadRegistry {
    static REGISTRY: std::sync::OnceLock<WorkloadRegistry> = std::sync::OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mesh = profiles::identity::APPLICATION_RESOURCE_TRIANGLE_MESH_HASH;
        let pixel = profiles::identity::APPLICATION_TRIANGLE_PIXEL_HASH;
        let mut positions = vec![0u8; 32 * 16];
        let triangle = [
            [-1.0f32, -1.0, 0.5, 1.0],
            [3.0, -1.0, 0.5, 1.0],
            [-1.0, 3.0, 0.5, 1.0],
        ];
        for (index, vertex) in triangle.iter().enumerate() {
            for (component, value) in vertex.iter().enumerate() {
                positions[index * 16 + component * 4..index * 16 + component * 4 + 4]
                    .copy_from_slice(&value.to_le_bytes());
            }
        }
        let mut pixels = Vec::with_capacity(16 * 16 * 4);
        for _ in 0..(16 * 16) {
            pixels.extend_from_slice(&[255, 128, 64, 255]);
        }
        let registration = RuntimeMeshRegistration {
            name: "repository-resource-triangle-v1",
            pipeline: MeshPipelineIdentity {
                mesh,
                amplification: None,
                pixel: Some(pixel),
            },
            resources: vec![ResourceBindingContract {
                stage: ShaderStage::Mesh,
                kind: BindingKind::RootSrv,
                root: BindingRoot::ResourceHeap,
                register: 0,
                space: 1,
                table_offset_dwords: 0,
                stride: 0,
                descriptor_dwords: 4,
                user_data: 10,
                root_slot: 1,
                access: BindingAccess::Read,
            }],
            dispatch: DispatchContract::Direct,
            output: MeshOutputContract {
                topology: PrimitiveTopology::Triangle,
                max_vertices_per_group: 3,
                max_primitives_per_group: 1,
                signature_hash: [
                    0xbd, 0xc0, 0xe4, 0x4a, 0xef, 0x80, 0x4a, 0x60, 0xc6, 0xe2, 0xaa, 0x6f, 0x9f,
                    0x8e, 0x9d, 0x97, 0x7a, 0x70, 0x9c, 0x20, 0xfe, 0xb2, 0x0c, 0x7d, 0xf0, 0x39,
                    0x2a, 0x2a, 0x6e, 0x98, 0x83, 0x1c,
                ],
            },
            evidence: ContractEvidence {
                mesh_shader: mesh,
                input_capture: *blake3::hash(&positions).as_bytes(),
                reference_output: *blake3::hash(&pixels).as_bytes(),
            },
        };
        let mut registry = WorkloadRegistry::default();
        registry
            .register(registration)
            .expect("repository resource triangle registration is reviewed and complete");

        // The only indexed application registration is the repository-owned
        // two-triangle fixture. Its identity, two direct-heap resource views,
        // primitive packing, output signature and reference capture are all
        // pinned here; dynamic layouts remain unregistered.
        let indexed_mesh = profiles::identity::APPLICATION_INDEXED_MESH_HASH;
        let mut indexed_input = vec![0u8; 32 * 16];
        let indexed_positions = [
            [-1.1f32, -1.1, 0.5, 1.0],
            [1.1, -1.1, 0.5, 1.0],
            [-1.1, 1.1, 0.5, 1.0],
            [1.1, 1.1, 0.5, 1.0],
        ];
        for (vertex_index, vertex) in indexed_positions.iter().enumerate() {
            for (component_index, value) in vertex.iter().enumerate() {
                let at = vertex_index * 16 + component_index * 4;
                indexed_input[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        let mut indexed_primitives = vec![0u8; 32 * 4];
        for (index, packed) in [0x0020_0400u32, 0x0020_0c01].into_iter().enumerate() {
            indexed_primitives[index * 4..index * 4 + 4].copy_from_slice(&packed.to_le_bytes());
        }
        indexed_input.extend_from_slice(&indexed_primitives);
        let mut indexed_pixels = Vec::with_capacity(16 * 16 * 4);
        for _ in 0..16 * 16 {
            indexed_pixels.extend_from_slice(&[255, 128, 64, 255]);
        }
        let registration = RuntimeMeshRegistration {
            name: "repository-indexed-mesh-v1",
            pipeline: MeshPipelineIdentity {
                mesh: indexed_mesh,
                amplification: None,
                pixel: Some(pixel),
            },
            resources: [0, 1]
                .into_iter()
                .map(|register| ResourceBindingContract {
                    stage: ShaderStage::Mesh,
                    kind: BindingKind::RootSrv,
                    root: BindingRoot::ResourceHeap,
                    register,
                    space: 1,
                    table_offset_dwords: 0,
                    stride: 0,
                    descriptor_dwords: 4,
                    user_data: 10,
                    root_slot: 1,
                    access: BindingAccess::Read,
                })
                .collect(),
            dispatch: DispatchContract::Direct,
            output: MeshOutputContract {
                topology: PrimitiveTopology::Triangle,
                max_vertices_per_group: 4,
                max_primitives_per_group: 2,
                signature_hash: [
                    0xbd, 0xc0, 0xe4, 0x4a, 0xef, 0x80, 0x4a, 0x60, 0xc6, 0xe2, 0xaa, 0x6f, 0x9f,
                    0x8e, 0x9d, 0x97, 0x7a, 0x70, 0x9c, 0x20, 0xfe, 0xb2, 0x0c, 0x7d, 0xf0, 0x39,
                    0x2a, 0x2a, 0x6e, 0x98, 0x83, 0x1c,
                ],
            },
            evidence: ContractEvidence {
                mesh_shader: indexed_mesh,
                input_capture: *blake3::hash(&indexed_input).as_bytes(),
                reference_output: *blake3::hash(&indexed_pixels).as_bytes(),
            },
        };
        registry
            .register(registration)
            .expect("repository indexed mesh registration is reviewed and complete");

        // The variable-count entry is tied to the production-translated
        // repository fixture. Counts occupy primitive SRV words 30 and 31;
        // the first four words are the packed 10:10:10 triangle indices.
        // Only this exact resource-driven contract is eligible for the
        // experimental executor.
        let variable_mesh = profiles::identity::APPLICATION_VARIABLE_MESH_HASH;
        let mut variable_input = vec![0u8; 32 * 16];
        let variable_positions = [
            [-0.9f32, -0.5, 0.5, 1.0],
            [-0.1, -0.5, 0.5, 1.0],
            [-0.9, 0.5, 0.5, 1.0],
            [-0.1, 0.5, 0.5, 1.0],
            [0.1, -0.5, 0.5, 1.0],
            [0.9, -0.5, 0.5, 1.0],
            [0.1, 0.5, 0.5, 1.0],
            [0.9, 0.5, 0.5, 1.0],
        ];
        for (vertex_index, vertex) in variable_positions.iter().enumerate() {
            for (component, value) in vertex.iter().enumerate() {
                let at = vertex_index * 16 + component * 4;
                variable_input[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        let mut variable_primitives = vec![0u8; 32 * 4];
        let variable_words = [0x0020_0001u32, 0x0020_0c01, 0x0060_1404, 0x0060_1c05];
        for (index, word) in variable_words.iter().enumerate() {
            variable_primitives[index * 4..index * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        variable_primitives[30 * 4..30 * 4 + 4].copy_from_slice(&8u32.to_le_bytes());
        variable_primitives[31 * 4..31 * 4 + 4].copy_from_slice(&4u32.to_le_bytes());
        variable_input.extend_from_slice(&variable_primitives);
        let vertex = |index: usize| {
            let p = variable_positions[index];
            ((p[0] + 1.0) * 8.0, (1.0 - p[1]) * 8.0)
        };
        let edge = |a: (f32, f32), b: (f32, f32), p: (f32, f32)| {
            (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
        };
        let mut variable_pixels = Vec::with_capacity(16 * 16 * 4);
        for y in 0..16 {
            for x in 0..16 {
                let point = (x as f32 + 0.5, y as f32 + 0.5);
                let mut covered = false;
                for packed in variable_words {
                    let ids = [
                        packed & 0x3ff,
                        (packed >> 10) & 0x3ff,
                        (packed >> 20) & 0x3ff,
                    ];
                    let [a, b, c] = ids.map(|id| vertex(id as usize));
                    let area = edge(a, b, c);
                    let edges = [edge(a, b, point), edge(b, c, point), edge(c, a, point)];
                    covered |= (area > 0.0 && edges.into_iter().all(|v| v >= 0.0))
                        || (area < 0.0 && edges.into_iter().all(|v| v <= 0.0));
                }
                variable_pixels.extend_from_slice(if covered {
                    &[255, 128, 64, 255]
                } else {
                    &[32, 64, 96, 255]
                });
            }
        }
        let registration = RuntimeMeshRegistration {
            name: "repository-variable-resource-mesh-v1",
            pipeline: MeshPipelineIdentity {
                mesh: variable_mesh,
                amplification: None,
                pixel: Some(pixel),
            },
            resources: [0, 1]
                .into_iter()
                .map(|register| ResourceBindingContract {
                    stage: ShaderStage::Mesh,
                    kind: BindingKind::RootSrv,
                    root: BindingRoot::ResourceHeap,
                    register,
                    space: 1,
                    table_offset_dwords: 0,
                    stride: 0,
                    descriptor_dwords: 4,
                    user_data: 10,
                    root_slot: 1,
                    access: BindingAccess::Read,
                })
                .collect(),
            dispatch: DispatchContract::Direct,
            output: MeshOutputContract {
                topology: PrimitiveTopology::Triangle,
                max_vertices_per_group: 8,
                max_primitives_per_group: 4,
                signature_hash: [
                    0xbd, 0xc0, 0xe4, 0x4a, 0xef, 0x80, 0x4a, 0x60, 0xc6, 0xe2, 0xaa, 0x6f, 0x9f,
                    0x8e, 0x9d, 0x97, 0x7a, 0x70, 0x9c, 0x20, 0xfe, 0xb2, 0x0c, 0x7d, 0xf0, 0x39,
                    0x2a, 0x2a, 0x6e, 0x98, 0x83, 0x1c,
                ],
            },
            evidence: ContractEvidence {
                mesh_shader: variable_mesh,
                input_capture: *blake3::hash(&variable_input).as_bytes(),
                reference_output: *blake3::hash(&variable_pixels).as_bytes(),
            },
        };
        registry
            .register(registration)
            .expect("repository variable mesh registration is reviewed and complete");
        registry
    })
}

/// Finds a reviewed runtime registration from the exact original shader
/// hashes and translated fixed root bindings. Dynamic heap indexing is
/// deliberately left unresolved instead of being reduced to a guessed layout.
pub(crate) fn registered_runtime_mesh(
    shaders: &[std::sync::Arc<crate::pipeline::Shader>],
) -> Option<&'static RuntimeMeshRegistration> {
    let mesh = shaders.iter().find(|shader| shader.stage == "mesh")?;
    let amplification = shaders
        .iter()
        .find(|shader| shader.stage == "amplification");
    let pixel = shaders.iter().find(|shader| shader.stage == "pixel");
    let pipeline = MeshPipelineIdentity {
        mesh: mesh.full_hash,
        amplification: amplification.map(|shader| shader.full_hash),
        pixel: pixel.map(|shader| shader.full_hash),
    };
    let mut resources = Vec::new();
    for shader in [Some(mesh), amplification, pixel].into_iter().flatten() {
        let translated = shader.translated()?;
        let stage = if shader.stage == "mesh" {
            ShaderStage::Mesh
        } else if shader.stage == "amplification" {
            ShaderStage::Amplification
        } else {
            ShaderStage::Pixel
        };
        resources.extend(translated.used.iter().map(|resource| {
            let kind = match resource.kind {
                victory_shader::ResourceType::Cbv => BindingKind::RootCbv,
                victory_shader::ResourceType::Srv => BindingKind::RootSrv,
                victory_shader::ResourceType::Uav => BindingKind::RootUav,
                victory_shader::ResourceType::Sampler => BindingKind::Sampler,
                victory_shader::ResourceType::Other(value) => BindingKind::Other(value),
            };
            let root = match resource.root {
                victory_shader::RootType::Constants => BindingRoot::Constants,
                victory_shader::RootType::Descriptor => BindingRoot::Descriptor,
                victory_shader::RootType::Table => BindingRoot::Table,
                victory_shader::RootType::ImmediateSampler => BindingRoot::ImmediateSampler,
                victory_shader::RootType::ResourceHeap => BindingRoot::ResourceHeap,
                victory_shader::RootType::SamplerHeap => BindingRoot::SamplerHeap,
                victory_shader::RootType::Other(value) => BindingRoot::Other(value),
            };
            let access = match resource.kind {
                victory_shader::ResourceType::Uav => BindingAccess::ReadWrite,
                victory_shader::ResourceType::Sampler => BindingAccess::Read,
                _ => BindingAccess::Read,
            };
            ResourceBindingContract {
                stage,
                kind,
                root,
                register: resource.lower_bound,
                space: victory_shader::emit::ROOT_CBV_SPACE,
                table_offset_dwords: resource.table_offset_dwords,
                stride: resource.stride,
                descriptor_dwords: resource.dwords,
                user_data: resource.user_data,
                root_slot: resource.slot,
                access,
            }
        }));
    }
    #[cfg(feature = "diagnostics")]
    let output = mesh
        .programs()
        .and_then(|programs| {
            programs.into_iter().find_map(|program| match program.io {
                victory_shader::native::StageIo::Ms(info) => Some(info),
                _ => None,
            })
        })
        .and_then(|info| {
            let container = victory_shader::Container::parse(mesh.container_bytes()).ok()?;
            let signature = container.part(victory_shader::FourCC::OSG1)?;
            Some(MeshOutputContract {
                topology: match info.topology {
                    1 => PrimitiveTopology::Line,
                    2 => PrimitiveTopology::Triangle,
                    _ => PrimitiveTopology::Point,
                },
                max_vertices_per_group: info.max_vertices,
                max_primitives_per_group: info.max_primitives,
                signature_hash: *blake3::hash(signature.data).as_bytes(),
            })
        });
    #[cfg(feature = "diagnostics")]
    observe_mesh_pipeline(pipeline.clone(), resources.clone(), output);
    // The profile catalog is the application-facing contract boundary. Keep
    // the evidence-checked runtime registry as a second independent gate.
    let profile = profiles::for_application_id("org.victory.reference-fixtures")?
        .resolve(&pipeline, &resources)?;
    let registration = runtime_registry().resolve(&pipeline, &resources)?;
    (profile.id == registration.name
        && profile.dispatch == registration.dispatch
        && profile.output == &registration.output)
        .then_some(registration)
}

/// Explicit user preference. The unset value resolves to native behavior.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendPreference {
    Native,
    ComputeDraw,
    Invalid,
}

impl BackendPreference {
    pub fn parse(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            None | Some("") | Some("native") => Self::Native,
            Some("compute_draw") => Self::ComputeDraw,
            Some(_) => Self::Invalid,
        }
    }

    /// Reads the explicit experimental switch. No value means native mode.
    pub fn from_environment() -> Self {
        Self::parse(
            std::env::var("VICTORY_EXPERIMENTAL_MESH_BACKEND")
                .ok()
                .as_deref(),
        )
    }
}

/// A selected implementation or a safe refusal with a concrete reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendDecision {
    NativeMesh,
    ExperimentalComputeDraw,
    Unsupported(&'static str),
}

/// Route one explicitly identified workload through the selected executor.
/// The closures are deliberately supplied by the workload implementation;
/// this selector cannot translate an unrecognized mesh shader or manufacture
/// a substitute pipeline.
pub fn execute_selected_backend<T>(
    preference: BackendPreference,
    workload: WorkloadContract,
    caps: &DeviceCapabilities,
    native: impl FnOnce() -> T,
    compute_draw: impl FnOnce() -> T,
) -> Result<T, BackendDecision> {
    match select_backend(preference, workload, caps) {
        BackendDecision::NativeMesh => Ok(native()),
        BackendDecision::ExperimentalComputeDraw => Ok(compute_draw()),
        unsupported @ BackendDecision::Unsupported(_) => Err(unsupported),
    }
}

impl fmt::Display for BackendDecision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NativeMesh => f.write_str("native_mesh"),
            Self::ExperimentalComputeDraw => f.write_str("experimental_compute_draw"),
            Self::Unsupported(reason) => write!(f, "unsupported: {reason}"),
        }
    }
}

/// Chooses a backend without ever converting an unknown runtime workload.
pub fn select_backend(
    preference: BackendPreference,
    workload: WorkloadContract,
    caps: &DeviceCapabilities,
) -> BackendDecision {
    match preference {
        BackendPreference::Invalid => BackendDecision::Unsupported("invalid backend preference"),
        BackendPreference::Native if caps.native_mesh_supported() => BackendDecision::NativeMesh,
        BackendPreference::Native => BackendDecision::Unsupported(
            "native Mesh Shader support is unavailable or its query failed",
        ),
        BackendPreference::ComputeDraw => {
            if workload == WorkloadContract::ApplicationTriangle && !caps.adapter_is_vega_7_target()
            {
                return BackendDecision::Unsupported(
                    "the application triangle executor is validated only for physical adapter 1002:1638",
                );
            }
            if !matches!(
                workload,
                WorkloadContract::SyntheticValidation
                    | WorkloadContract::MicrosoftSampleValidation
                    | WorkloadContract::ApplicationTriangle
                    | WorkloadContract::ApplicationResourceTriangle
                    | WorkloadContract::RegisteredRuntimeMesh
            ) {
                return BackendDecision::Unsupported(
                    "no Compute-to-Draw contract is registered for this runtime pipeline",
                );
            }
            if !caps.adapter_is_vega_7_target() {
                return BackendDecision::Unsupported(
                    "the experimental Compute-to-Draw workloads are validated only for physical adapter 1002:1638",
                );
            }
            match caps.shader_model {
                FeatureQuery::Reported(model) if model >= 0x60 => {
                    BackendDecision::ExperimentalComputeDraw
                }
                FeatureQuery::Reported(_) => {
                    BackendDecision::Unsupported("reported Shader Model is below 6.0")
                }
                FeatureQuery::Failed(_) => {
                    BackendDecision::Unsupported("Shader Model capability query failed")
                }
            }
        }
    }
}

/// Queries the selected D3D12 device and its DXGI adapter without changing
/// device state or synthesizing capability values.
#[cfg(windows)]
pub fn query_device(
    device: &windows::Win32::Graphics::Direct3D12::ID3D12Device,
) -> DeviceCapabilities {
    use std::mem::size_of_val;
    use windows::Win32::Graphics::{
        Direct3D12::{
            D3D_SHADER_MODEL_6_6, D3D12_FEATURE_D3D12_OPTIONS7, D3D12_FEATURE_DATA_D3D12_OPTIONS7,
            D3D12_FEATURE_DATA_SHADER_MODEL, D3D12_FEATURE_SHADER_MODEL,
            D3D12_MESH_SHADER_TIER_NOT_SUPPORTED,
        },
        Dxgi::{
            CreateDXGIFactory2, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_CREATE_FACTORY_FLAGS,
            IDXGIAdapter1, IDXGIFactory4,
        },
    };

    let adapter = unsafe {
        CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))
            .and_then(|factory| factory.EnumAdapterByLuid::<IDXGIAdapter1>(device.GetAdapterLuid()))
            .and_then(|adapter| adapter.GetDesc1())
    }
    .map(|desc| AdapterIdentity {
        vendor_id: desc.VendorId,
        device_id: desc.DeviceId,
        software: desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0,
        name: String::from_utf16_lossy(&desc.Description)
            .trim_end_matches('\0')
            .to_owned(),
    })
    .map_err(|error| error.code().0);

    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS7::default();
    let mesh_shader_tier = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS7,
            (&raw mut options).cast(),
            size_of_val(&options) as u32,
        )
    }
    .map(|()| {
        if options.MeshShaderTier == D3D12_MESH_SHADER_TIER_NOT_SUPPORTED {
            0
        } else {
            options.MeshShaderTier.0 as u32
        }
    })
    .map_err(|error| error.code().0);

    let mut model = D3D12_FEATURE_DATA_SHADER_MODEL {
        HighestShaderModel: D3D_SHADER_MODEL_6_6,
    };
    let shader_model = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_SHADER_MODEL,
            (&raw mut model).cast(),
            size_of_val(&model) as u32,
        )
    }
    .map(|()| model.HighestShaderModel.0 as u32)
    .map_err(|error| error.code().0);

    DeviceCapabilities {
        adapter,
        mesh_shader_tier: mesh_shader_tier
            .map_or_else(FeatureQuery::Failed, FeatureQuery::Reported),
        shader_model: shader_model.map_or_else(FeatureQuery::Failed, FeatureQuery::Reported),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_application_workload_is_registered_only_for_exact_shader_and_two_srv_contract() {
        let registration = runtime_registry()
            .registrations
            .iter()
            .find(|registration| registration.name == "repository-indexed-mesh-v1")
            .expect("reviewed two-triangle application workload");
        assert_eq!(registration.resources.len(), 2);
        assert_eq!(registration.resources[0].register, 0);
        assert_eq!(registration.resources[1].register, 1);
        assert_eq!(registration.output.max_vertices_per_group, 4);
        assert_eq!(registration.output.max_primitives_per_group, 2);
        assert_eq!(registration.dispatch, DispatchContract::Direct);
        assert!(
            runtime_registry()
                .resolve(&registration.pipeline, &registration.resources)
                .is_some()
        );

        let mut unknown = registration.pipeline.clone();
        unknown.mesh[0] ^= 0x80;
        assert!(
            runtime_registry()
                .resolve(&unknown, &registration.resources)
                .is_none()
        );
        let mut incompatible = registration.resources.clone();
        incompatible[1].register = 2;
        assert!(
            runtime_registry()
                .resolve(&registration.pipeline, &incompatible)
                .is_none()
        );
    }

    fn caps(
        vendor_id: u32,
        device_id: u32,
        software: bool,
        mesh: u32,
        model: u32,
    ) -> DeviceCapabilities {
        DeviceCapabilities {
            adapter: Ok(AdapterIdentity {
                vendor_id,
                device_id,
                software,
                name: "test adapter".into(),
            }),
            mesh_shader_tier: FeatureQuery::Reported(mesh),
            shader_model: FeatureQuery::Reported(model),
        }
    }

    #[test]
    fn native_is_default_and_never_implicitly_falls_back() {
        assert_eq!(BackendPreference::parse(None), BackendPreference::Native);
        assert_eq!(
            select_backend(
                BackendPreference::Native,
                WorkloadContract::SyntheticValidation,
                &caps(0x1002, 0x1638, false, 0, 0x67)
            ),
            BackendDecision::Unsupported(
                "native Mesh Shader support is unavailable or its query failed"
            )
        );
    }

    #[test]
    fn compute_draw_is_explicit_and_limited_to_registered_workloads() {
        let vega = caps(0x1002, 0x1638, false, 0, 0x67);
        assert_eq!(
            select_backend(
                BackendPreference::ComputeDraw,
                WorkloadContract::SyntheticValidation,
                &vega
            ),
            BackendDecision::ExperimentalComputeDraw
        );
        assert!(matches!(
            select_backend(
                BackendPreference::ComputeDraw,
                WorkloadContract::UnclassifiedRuntimeMesh,
                &vega
            ),
            BackendDecision::Unsupported(_)
        ));
        assert_eq!(
            select_backend(
                BackendPreference::ComputeDraw,
                WorkloadContract::MicrosoftSampleValidation,
                &vega
            ),
            BackendDecision::ExperimentalComputeDraw
        );
        assert_eq!(
            select_backend(
                BackendPreference::ComputeDraw,
                WorkloadContract::ApplicationTriangle,
                &vega
            ),
            BackendDecision::ExperimentalComputeDraw
        );
        assert!(matches!(
            select_backend(
                BackendPreference::ComputeDraw,
                WorkloadContract::ApplicationTriangle,
                &caps(0x10de, 0x1234, false, 0, 0x67)
            ),
            BackendDecision::Unsupported(_)
        ));
        assert!(matches!(
            select_backend(
                BackendPreference::Native,
                WorkloadContract::MicrosoftSampleValidation,
                &vega
            ),
            BackendDecision::Unsupported(_)
        ));
    }

    #[test]
    fn selected_executor_runs_only_for_the_explicit_synthetic_contract() {
        let vega = caps(0x1002, 0x1638, false, 0, 0x67);
        let result = execute_selected_backend(
            BackendPreference::ComputeDraw,
            WorkloadContract::SyntheticValidation,
            &vega,
            || panic!("native closure must not run"),
            || 42,
        );
        assert_eq!(result, Ok(42));

        let refused = execute_selected_backend(
            BackendPreference::ComputeDraw,
            WorkloadContract::UnclassifiedRuntimeMesh,
            &vega,
            || panic!("unsupported workload must not reach native callback"),
            || panic!("unsupported workload must not reach ComputeDraw callback"),
        );
        assert!(matches!(refused, Err(BackendDecision::Unsupported(_))));
    }

    #[test]
    fn unsupported_adapter_and_failed_queries_are_refused() {
        let other_gpu = caps(0x10de, 0x1234, false, 0, 0x67);
        assert!(matches!(
            select_backend(
                BackendPreference::ComputeDraw,
                WorkloadContract::SyntheticValidation,
                &other_gpu
            ),
            BackendDecision::Unsupported(_)
        ));
        let failed = DeviceCapabilities {
            adapter: Err(-1),
            mesh_shader_tier: FeatureQuery::Failed(-2),
            shader_model: FeatureQuery::Failed(-3),
        };
        assert!(matches!(
            select_backend(
                BackendPreference::Native,
                WorkloadContract::UnclassifiedRuntimeMesh,
                &failed
            ),
            BackendDecision::Unsupported(_)
        ));
    }

    fn test_registration() -> RuntimeMeshRegistration {
        let mesh = [1; 32];
        RuntimeMeshRegistration {
            name: "registry-unit-fixture",
            pipeline: MeshPipelineIdentity {
                mesh,
                amplification: None,
                pixel: Some([2; 32]),
            },
            resources: vec![ResourceBindingContract {
                stage: ShaderStage::Mesh,
                kind: BindingKind::RootSrv,
                root: BindingRoot::Descriptor,
                register: 0,
                space: 7,
                table_offset_dwords: 0,
                stride: 0,
                descriptor_dwords: 2,
                user_data: 0,
                root_slot: 0,
                access: BindingAccess::Read,
            }],
            dispatch: DispatchContract::Indirect {
                argument_stride: 12,
            },
            output: MeshOutputContract {
                topology: PrimitiveTopology::Triangle,
                max_vertices_per_group: 64,
                max_primitives_per_group: 32,
                signature_hash: [3; 32],
            },
            evidence: ContractEvidence {
                mesh_shader: mesh,
                input_capture: [4; 32],
                reference_output: [5; 32],
            },
        }
    }

    #[test]
    fn runtime_registration_requires_and_matches_exact_evidence() {
        let mut registry = WorkloadRegistry::default();
        let registration = test_registration();
        let identity = registration.pipeline.clone();
        let resources = registration.resources.clone();
        registry.register(registration).unwrap();
        assert!(registry.resolve(&identity, &resources).is_some());

        let mut other_pipeline = identity.clone();
        other_pipeline.pixel = Some([9; 32]);
        assert!(registry.resolve(&other_pipeline, &resources).is_none());

        let mut other_resources = resources.clone();
        other_resources[0].register = 1;
        assert!(registry.resolve(&identity, &other_resources).is_none());
    }

    #[test]
    fn runtime_registration_rejects_missing_evidence_and_bad_dispatch_layout() {
        let mut registry = WorkloadRegistry::default();
        let mut missing_evidence = test_registration();
        missing_evidence.evidence.input_capture = [0; 32];
        assert!(registry.register(missing_evidence).is_err());

        let mut invalid_indirect = test_registration();
        invalid_indirect.dispatch = DispatchContract::Indirect { argument_stride: 8 };
        assert!(registry.register(invalid_indirect).is_err());
    }

    #[test]
    fn registered_runtime_mesh_can_select_compute_draw_only_on_target_vega() {
        let vega = caps(0x1002, 0x1638, false, 0, 0x66);
        assert_eq!(
            select_backend(
                BackendPreference::ComputeDraw,
                WorkloadContract::RegisteredRuntimeMesh,
                &vega
            ),
            BackendDecision::ExperimentalComputeDraw
        );
        assert!(matches!(
            select_backend(
                BackendPreference::ComputeDraw,
                WorkloadContract::RegisteredRuntimeMesh,
                &caps(0x10de, 0x1234, false, 0, 0x66)
            ),
            BackendDecision::Unsupported(_)
        ));
        assert!(matches!(
            select_backend(
                BackendPreference::ComputeDraw,
                WorkloadContract::UnclassifiedRuntimeMesh,
                &vega
            ),
            BackendDecision::Unsupported(_)
        ));
    }
}
