# Compatibility matrix

This matrix describes only the tested system and explicitly registered repository-authored fixtures.

| Target/backend | Status | Validated behavior | Limits |
|---|---|---|---|
| Physical AMD Radeon Vega 7, PCI ID `1002:1638` | Experimental | Application-owned resource triangles, bounded variable geometry, two-meshlet culling/compaction, and GPU-generated indexed indirect drawing | Requires explicit opt-in and an exact registered contract; no native Mesh Shader support |
| WARP | Reference only | Native Mesh Shader execution and application-owned fixture rendering against CPU pixel references | Correctness reference, not the final rendering target |
| Other native Mesh Shader adapters | Native route retained | Native behavior remains the default | No cross-vendor hardware qualification claimed |
| Unknown or changed workload | Unsupported | Fail-closed rejection | No inferred mappings or automatic fallback |
| External application | Not validated | None | No third-party profile is active |

## Target system

Ryzen 5 5600G; Radeon Vega 7 `1002:1638`; 16 GB dual-channel DDR4-3200; Windows 11 x64; Direct3D 12 Feature Level 12_1; Shader Model 6.7; UMA; no native Mesh Shader support. These are test-machine observations, not universal requirements.

## Recorded Phase 10 results

- Workspace library rerun: 1,163 passed, 49 ignored, 0 failed. One earlier guard-page timing failure passed its isolated rerun and the full GPU library rerun.
- WARP native fixed-triangle and two-group frustum fixtures passed; resource-driven application-owned triangle passed on WARP and Vega.
- Physical Vega bounded culling passed visibility masks `11`, `01`, `10`, and `00`, and `inside`, `outside`, and `boundary` cases. Geometry and indirect argument fields matched the CPU reference; all 256 pixels matched the CPU oracle exactly.
- The indexed native WARP fixture once returned `0xe10f` before readback. A targeted WARP rerun passed its CPU pixel oracle, and the matching Vega fallback passed its CPU geometry/pixel references with adapter `1002:1638`. The original timeout cause was not established and was not repaired by changing the test.
- Release build, formatting, xtask tests, and policy check passed at Phase 10 closure. The unrelated all-target Clippy lint remains documented in [TEST_RESULTS.md](TEST_RESULTS.md).

No result predicts frame rate or compatibility for an external application. Registration is limited to the exact entries in [SUPPORTED_SHADER_OPERATIONS.md](SUPPORTED_SHADER_OPERATIONS.md).