//! Small, exact-match application profile catalogue for experimental mesh
//! compatibility. Profiles describe reviewed fixtures; they do not enable a
//! fallback by themselves. The existing backend preference remains the gate.

use super::{
    BackendPreference, BindingAccess, BindingKind, BindingRoot, DispatchContract,
    MeshOutputContract, MeshPipelineIdentity, PrimitiveTopology, ResourceBindingContract,
    ShaderStage,
};

pub mod identity {
    pub const APPLICATION_TRIANGLE_MESH_HASH: [u8; 32] = [
        0xb5, 0x33, 0x4b, 0x1f, 0x69, 0x69, 0x3b, 0xb7, 0xca, 0xb6, 0xa8, 0x6e, 0x14, 0x8f, 0x54,
        0xc0, 0xf5, 0x9c, 0x30, 0x00, 0x72, 0x8e, 0x8f, 0x06, 0x13, 0x93, 0x49, 0xeb, 0x16, 0x8f,
        0x73, 0xf7,
    ];
    pub const APPLICATION_TRIANGLE_PIXEL_HASH: [u8; 32] = [
        0x50, 0x70, 0x67, 0xa1, 0xb5, 0xa7, 0x37, 0x5d, 0xc2, 0x84, 0xa3, 0xe9, 0x48, 0xed, 0xea,
        0x96, 0x58, 0x17, 0xe7, 0xdb, 0x92, 0xdc, 0x40, 0x9e, 0x8a, 0x84, 0xc5, 0x91, 0xc7, 0x2c,
        0x90, 0x0e,
    ];
    pub const APPLICATION_RESOURCE_TRIANGLE_MESH_HASH: [u8; 32] = [
        0xd7, 0xee, 0x64, 0x32, 0x01, 0x9e, 0xaa, 0xcc, 0xa6, 0x61, 0xb6, 0xd3, 0xfa, 0x02, 0xd1,
        0x6b, 0xaa, 0x83, 0x3c, 0x9d, 0x42, 0x4f, 0x00, 0xb0, 0x58, 0xa7, 0x26, 0x2e, 0x61, 0xd9,
        0x6b, 0xf9,
    ];
    pub const APPLICATION_INDEXED_MESH_HASH: [u8; 32] = [
        0x31, 0xec, 0x0f, 0xd5, 0x3b, 0x04, 0x9c, 0x10, 0xdc, 0x83, 0x40, 0x4a, 0xcf, 0x0c, 0xb9,
        0xf6, 0x53, 0x01, 0x35, 0x6d, 0xb9, 0x3d, 0x86, 0xa4, 0xf5, 0x41, 0x49, 0x7d, 0x54, 0x0f,
        0xb8, 0xba,
    ];
    pub const APPLICATION_VARIABLE_MESH_HASH: [u8; 32] = [
        0x61, 0xce, 0x7d, 0x89, 0x1b, 0x6b, 0xc9, 0x7b, 0x6b, 0x97, 0x91, 0x95, 0xf5, 0x5b, 0xdb,
        0x75, 0x63, 0x65, 0xdc, 0x7e, 0xc5, 0xb3, 0x8b, 0x25, 0x84, 0xed, 0x01, 0xc0, 0x12, 0x94,
        0xb5, 0xc5,
    ];
    pub const APPLICATION_VARIABLE_MESH_HASH_LEGACY: [u8; 32] = [
        0xc3, 0x1e, 0x4a, 0x44, 0xeb, 0xd6, 0x21, 0x3b, 0xc3, 0x4b, 0x03, 0x34, 0xca, 0x69, 0x0e,
        0x40, 0xa3, 0x8e, 0x4f, 0xdc, 0xe0, 0xb8, 0xd2, 0xec, 0x87, 0x37, 0xce, 0x3c, 0xfd, 0x53,
        0x45, 0x68,
    ];
    pub const PHASE1032A_FLAGS_MESH_HASH: [u8; 32] = [
        0xc1, 0x59, 0x03, 0x0d, 0x70, 0x89, 0x69, 0x68, 0xda, 0x8b, 0x59, 0xb1, 0x45, 0xac, 0x51,
        0xa5, 0xfd, 0xd9, 0x42, 0x7d, 0xa4, 0xad, 0xf2, 0xfe, 0xbe, 0xad, 0x49, 0x17, 0xeb, 0x55,
        0xa5, 0xf3,
    ];
    pub const PHASE1032A_FRUSTUM_MESH_HASH: [u8; 32] = [
        0x71, 0xeb, 0xc9, 0xe8, 0x2d, 0x22, 0x21, 0xe4, 0x56, 0x99, 0x0f, 0x4d, 0x1c, 0xf7, 0xda,
        0x7c, 0x2c, 0x4d, 0x51, 0xec, 0xe5, 0x20, 0x9f, 0xbc, 0xe7, 0x9a, 0xb4, 0x21, 0xc1, 0x91,
        0x12, 0xb8,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileId {
    ReferenceFixtures,
    ReservedInactive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupportedOperation {
    FixedTriangle,
    ResourceDrivenVertices,
    IndexedGeometry,
    VariableGeometryCounts,
    MeshletVisibility,
    GeometryCompaction,
    IndexedIndirectDraw,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompatibilitySettings {
    /// Profiles never change the core default. A caller must still explicitly
    /// request the experimental backend through the existing preference API.
    pub default_backend: BackendPreference,
    pub requires_explicit_fallback_opt_in: bool,
    pub fallback_vendor_id: Option<u32>,
    pub fallback_device_id: Option<u32>,
    pub minimum_fallback_shader_model: u32,
}

#[derive(Clone, Debug)]
pub struct ProfileWorkload {
    pub id: &'static str,
    pub pipeline: MeshPipelineIdentity,
    pub resources: &'static [ResourceBindingContract],
    pub dispatch: DispatchContract,
    pub valid_dispatch_dimensions: &'static [[u32; 3]],
    pub output: &'static MeshOutputContract,
    pub operations: &'static [SupportedOperation],
    pub settings: CompatibilitySettings,
}

#[derive(Clone, Copy, Debug)]
pub struct ProfileDescriptor {
    pub id: ProfileId,
    /// Stable identifier for the controlled reference application fixture.
    pub application_id: &'static str,
    pub display_name: &'static str,
    pub active: bool,
    pub workloads: &'static [ProfileWorkload],
}

pub trait ApplicationCompatibilityProfile: Sync {
    fn descriptor(&self) -> &'static ProfileDescriptor;

    fn resolve(
        &self,
        pipeline: &MeshPipelineIdentity,
        resources: &[ResourceBindingContract],
    ) -> Option<&'static ProfileWorkload> {
        self.descriptor()
            .workloads
            .iter()
            .find(|workload| &workload.pipeline == pipeline && workload.resources == resources)
    }
}

struct ReferenceFixtures;
struct ReservedInactive;

const FALLBACK_SETTINGS: CompatibilitySettings = CompatibilitySettings {
    default_backend: BackendPreference::Native,
    requires_explicit_fallback_opt_in: true,
    fallback_vendor_id: Some(0x1002),
    fallback_device_id: Some(0x1638),
    minimum_fallback_shader_model: 0x60,
};
const NO_RESOURCES: &[ResourceBindingContract] = &[];
const ONE_SRV: &[ResourceBindingContract] = &[ResourceBindingContract {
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
}];
const TWO_SRVS: &[ResourceBindingContract] = &[
    ONE_SRV[0],
    ResourceBindingContract {
        register: 1,
        ..ONE_SRV[0]
    },
];
const FIXED: &[SupportedOperation] = &[SupportedOperation::FixedTriangle];
const RESOURCE: &[SupportedOperation] = &[
    SupportedOperation::ResourceDrivenVertices,
    SupportedOperation::FixedTriangle,
];
const INDEXED: &[SupportedOperation] = &[
    SupportedOperation::ResourceDrivenVertices,
    SupportedOperation::IndexedGeometry,
];
const VARIABLE: &[SupportedOperation] = &[
    SupportedOperation::ResourceDrivenVertices,
    SupportedOperation::IndexedGeometry,
    SupportedOperation::VariableGeometryCounts,
];
const CULLING: &[SupportedOperation] = &[
    SupportedOperation::ResourceDrivenVertices,
    SupportedOperation::MeshletVisibility,
    SupportedOperation::GeometryCompaction,
    SupportedOperation::IndexedIndirectDraw,
];
const ONE_GROUP: &[[u32; 3]] = &[[1, 1, 1]];
const CULLING_GROUPS: &[[u32; 3]] = &[[1, 1, 1], [2, 1, 1]];
const TRIANGLE_OUTPUT: MeshOutputContract = MeshOutputContract {
    topology: PrimitiveTopology::Triangle,
    max_vertices_per_group: 3,
    max_primitives_per_group: 1,
    signature_hash: [
        0xbd, 0xc0, 0xe4, 0x4a, 0xef, 0x80, 0x4a, 0x60, 0xc6, 0xe2, 0xaa, 0x6f, 0x9f, 0x8e, 0x9d,
        0x97, 0x7a, 0x70, 0x9c, 0x20, 0xfe, 0xb2, 0x0c, 0x7d, 0xf0, 0x39, 0x2a, 0x2a, 0x6e, 0x98,
        0x83, 0x1c,
    ],
};
const INDEXED_OUTPUT: MeshOutputContract = MeshOutputContract {
    topology: PrimitiveTopology::Triangle,
    max_vertices_per_group: 4,
    max_primitives_per_group: 2,
    signature_hash: TRIANGLE_OUTPUT.signature_hash,
};
const VARIABLE_OUTPUT: MeshOutputContract = MeshOutputContract {
    topology: PrimitiveTopology::Triangle,
    max_vertices_per_group: 8,
    max_primitives_per_group: 4,
    signature_hash: TRIANGLE_OUTPUT.signature_hash,
};

const REFERENCE_WORKLOADS: &[ProfileWorkload] = &[
    ProfileWorkload {
        id: "repository-fixed-triangle-v1",
        pipeline: MeshPipelineIdentity {
            mesh: identity::APPLICATION_TRIANGLE_MESH_HASH,
            amplification: None,
            pixel: Some(identity::APPLICATION_TRIANGLE_PIXEL_HASH),
        },
        resources: NO_RESOURCES,
        dispatch: DispatchContract::Direct,
        valid_dispatch_dimensions: ONE_GROUP,
        output: &TRIANGLE_OUTPUT,
        operations: FIXED,
        settings: FALLBACK_SETTINGS,
    },
    ProfileWorkload {
        id: "repository-resource-triangle-v1",
        pipeline: MeshPipelineIdentity {
            mesh: identity::APPLICATION_RESOURCE_TRIANGLE_MESH_HASH,
            amplification: None,
            pixel: Some(identity::APPLICATION_TRIANGLE_PIXEL_HASH),
        },
        resources: ONE_SRV,
        dispatch: DispatchContract::Direct,
        valid_dispatch_dimensions: ONE_GROUP,
        output: &TRIANGLE_OUTPUT,
        operations: RESOURCE,
        settings: FALLBACK_SETTINGS,
    },
    ProfileWorkload {
        id: "repository-indexed-mesh-v1",
        pipeline: MeshPipelineIdentity {
            mesh: identity::APPLICATION_INDEXED_MESH_HASH,
            amplification: None,
            pixel: Some(identity::APPLICATION_TRIANGLE_PIXEL_HASH),
        },
        resources: TWO_SRVS,
        dispatch: DispatchContract::Direct,
        valid_dispatch_dimensions: ONE_GROUP,
        output: &INDEXED_OUTPUT,
        operations: INDEXED,
        settings: FALLBACK_SETTINGS,
    },
    ProfileWorkload {
        id: "repository-variable-resource-mesh-v1",
        pipeline: MeshPipelineIdentity {
            mesh: identity::APPLICATION_VARIABLE_MESH_HASH,
            amplification: None,
            pixel: Some(identity::APPLICATION_TRIANGLE_PIXEL_HASH),
        },
        resources: TWO_SRVS,
        dispatch: DispatchContract::Direct,
        valid_dispatch_dimensions: ONE_GROUP,
        output: &VARIABLE_OUTPUT,
        operations: VARIABLE,
        settings: FALLBACK_SETTINGS,
    },
    ProfileWorkload {
        id: "repository-variable-resource-mesh-legacy-v1",
        pipeline: MeshPipelineIdentity {
            mesh: identity::APPLICATION_VARIABLE_MESH_HASH_LEGACY,
            amplification: None,
            pixel: Some(identity::APPLICATION_TRIANGLE_PIXEL_HASH),
        },
        resources: TWO_SRVS,
        dispatch: DispatchContract::Direct,
        valid_dispatch_dimensions: ONE_GROUP,
        output: &VARIABLE_OUTPUT,
        operations: VARIABLE,
        settings: FALLBACK_SETTINGS,
    },
    ProfileWorkload {
        id: "repository-meshlet-culling-flags-v1",
        pipeline: MeshPipelineIdentity {
            mesh: identity::PHASE1032A_FLAGS_MESH_HASH,
            amplification: None,
            pixel: Some(identity::APPLICATION_TRIANGLE_PIXEL_HASH),
        },
        resources: ONE_SRV,
        dispatch: DispatchContract::Direct,
        valid_dispatch_dimensions: CULLING_GROUPS,
        output: &TRIANGLE_OUTPUT,
        operations: CULLING,
        settings: FALLBACK_SETTINGS,
    },
    ProfileWorkload {
        id: "repository-meshlet-culling-frustum-v1",
        pipeline: MeshPipelineIdentity {
            mesh: identity::PHASE1032A_FRUSTUM_MESH_HASH,
            amplification: None,
            pixel: Some(identity::APPLICATION_TRIANGLE_PIXEL_HASH),
        },
        resources: ONE_SRV,
        dispatch: DispatchContract::Direct,
        valid_dispatch_dimensions: CULLING_GROUPS,
        output: &TRIANGLE_OUTPUT,
        operations: CULLING,
        settings: FALLBACK_SETTINGS,
    },
];

static REFERENCE_DESCRIPTOR: ProfileDescriptor = ProfileDescriptor {
    id: ProfileId::ReferenceFixtures,
    application_id: "org.victory.reference-fixtures",
    display_name: "Repository Reference Fixtures",
    active: true,
    workloads: REFERENCE_WORKLOADS,
};
static INACTIVE_DESCRIPTOR: ProfileDescriptor = ProfileDescriptor {
    id: ProfileId::ReservedInactive,
    application_id: "org.victory.reserved-inactive",
    display_name: "Reserved Inactive Profile",
    active: false,
    workloads: &[],
};

impl ApplicationCompatibilityProfile for ReferenceFixtures {
    fn descriptor(&self) -> &'static ProfileDescriptor {
        &REFERENCE_DESCRIPTOR
    }
}
impl ApplicationCompatibilityProfile for ReservedInactive {
    fn descriptor(&self) -> &'static ProfileDescriptor {
        &INACTIVE_DESCRIPTOR
    }
}

static REFERENCE_PROFILE: ReferenceFixtures = ReferenceFixtures;
static INACTIVE_PROFILE: ReservedInactive = ReservedInactive;

pub fn profile(id: ProfileId) -> &'static dyn ApplicationCompatibilityProfile {
    match id {
        ProfileId::ReferenceFixtures => &REFERENCE_PROFILE,
        ProfileId::ReservedInactive => &INACTIVE_PROFILE,
    }
}

/// Selects an active profile only by its explicit stable application id.
/// Unknown and inactive application ids are rejected.
pub fn for_application_id(
    application_id: &str,
) -> Option<&'static dyn ApplicationCompatibilityProfile> {
    let descriptor =
        active_profiles().find(|descriptor| descriptor.application_id == application_id)?;
    match descriptor.id {
        ProfileId::ReferenceFixtures => Some(&REFERENCE_PROFILE),
        ProfileId::ReservedInactive => None,
    }
}

pub fn active_profiles() -> impl Iterator<Item = &'static ProfileDescriptor> {
    [REFERENCE_PROFILE.descriptor()]
        .into_iter()
        .filter(|descriptor| descriptor.active)
}

/// Identifies a profile workload by the complete shader-stage identity. The
/// caller must still validate its bindings and pipeline state before use.
pub fn identify(pipeline: &MeshPipelineIdentity) -> Option<&'static ProfileWorkload> {
    profile(ProfileId::ReferenceFixtures)
        .descriptor()
        .workloads
        .iter()
        .find(|workload| &workload.pipeline == pipeline)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_profile_requires_exact_identity_and_resource_contract() {
        let profile = profile(ProfileId::ReferenceFixtures);
        assert_eq!(
            profile.descriptor().application_id,
            "org.victory.reference-fixtures"
        );
        assert_eq!(profile.descriptor().workloads.len(), 7);
        let workload = &profile.descriptor().workloads[2];
        assert_eq!(workload.id, "repository-indexed-mesh-v1");
        assert!(
            workload
                .operations
                .contains(&SupportedOperation::IndexedGeometry)
        );
        assert!(workload.settings.requires_explicit_fallback_opt_in);
        assert_eq!(workload.settings.default_backend, BackendPreference::Native);
        assert_eq!(workload.dispatch, DispatchContract::Direct);
        assert_eq!(workload.output.max_vertices_per_group, 4);
        assert_eq!(workload.output.max_primitives_per_group, 2);
        assert!(workload.valid_dispatch_dimensions.contains(&[1, 1, 1]));
        assert!(
            profile
                .resolve(&workload.pipeline, workload.resources)
                .is_some()
        );

        let mut changed_pipeline = workload.pipeline.clone();
        changed_pipeline.mesh[0] ^= 0x80;
        assert!(
            profile
                .resolve(&changed_pipeline, workload.resources)
                .is_none()
        );
        assert!(profile.resolve(&workload.pipeline, ONE_SRV).is_none());
    }

    #[test]
    fn inactive_profile_has_no_application_workloads() {
        let reserved = profile(ProfileId::ReservedInactive);
        assert!(!reserved.descriptor().active);
        assert!(reserved.descriptor().workloads.is_empty());
        assert!(
            reserved
                .resolve(
                    &REFERENCE_WORKLOADS[0].pipeline,
                    REFERENCE_WORKLOADS[0].resources
                )
                .is_none()
        );
        assert_eq!(active_profiles().count(), 1);
        assert!(for_application_id("org.victory.unrecognized").is_none());
        assert!(for_application_id("org.victory.reserved-inactive").is_none());
        assert!(for_application_id("org.victory.reference-fixtures").is_some());
    }
}
