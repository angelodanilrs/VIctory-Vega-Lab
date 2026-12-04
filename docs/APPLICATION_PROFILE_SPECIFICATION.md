# Application profile specification

## Purpose

A profile is a reviewed set of exact pipeline/resource contracts that the experimental backend may execute. It is not a general shader translator. Profiles cannot change the core default or bypass device checks.

## Profile data

The implementation is in `crates/victory-gpu/src/mesh_backend/profiles.rs`. A profile descriptor includes a stable ID and display name, active/inactive state, and workload entries. Entries can bind:

- Exact mesh, amplification, and pixel shader container hashes.
- Exact translated resource-binding records.
- Accepted dispatch form and dimensions.
- Output topology and per-group vertex/primitive limits.
- Validated fixture operations and resource bounds.
- Backend opt-in and adapter/Shader Model requirements.

Lookup is exact. Unknown IDs, inactive profiles, altered shader bytes, resource-layout differences, and unsupported dispatch configurations resolve to no workload.

## Selection order

1. Core runtime behavior remains native by default.
2. Experimental Compute-to-Draw must be explicitly requested.
3. Capability queries must report a supported adapter and Shader Model; failed queries do not imply support.
4. The active profile ID, pipeline identity, bindings, dispatch, limits, and state must match a registration.
5. Pipeline validation and resource lifetime checks run before execution.
6. Unsupported contracts are rejected; there is no implicit WARP or Vega substitution.

## Current profiles

- `org.victory.reference-fixtures`: active for repository-authored fixtures only. Covers the bounded operations in [SUPPORTED_SHADER_OPERATIONS.md](SUPPORTED_SHADER_OPERATIONS.md).
- `org.victory.reserved-inactive`: inactive placeholder with no workload mappings.
- Unknown profile IDs: unsupported.

No profile in this edition identifies a commercial application.

## Adding a registration

A proposed entry requires authorized shader/capture evidence, stable shader identity, descriptor and buffer layouts, dispatch/output semantics, synchronization and lifetime requirements, independent reference results, and reproducible WARP plus physical target-hardware validation. Similarity to another shader is insufficient.