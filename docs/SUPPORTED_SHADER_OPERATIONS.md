# Supported shader operations

The statuses below apply only to repository-authored fixtures with exact registered identities. They are not general shader operation support.

| Operation | WARP native reference | Vega Compute-to-Draw | Verified limit |
|---|---|---|---|
| Native mesh pipeline creation and dispatch | Yes | Not applicable | Repository-authored triangle fixture |
| Triangle mesh output | Yes | Yes, for exact registrations | Fixed and bounded fixtures |
| Mesh-stage group-ID selection | Yes | Yes, for exact registrations | One or two groups with checked application-resource selection |
| Mesh SRV reads for vertex positions | Yes | Yes, for exact registrations | Documented typed-buffer descriptor and bounds |
| Packed primitive index reads | Yes | Yes, for exact registrations | Four vertices and two indexed triangles |
| Variable mesh output counts | Yes | Yes, for exact registration | Zero through 8 vertices and 4 primitives |
| Two-meshlet visibility flags | Yes | Yes | Two meshlets, four visibility masks |
| AABB/frustum visibility | Yes | Yes | Exact Q16 bounds/frustum fixture; inside, outside, and boundary cases |
| Geometry compaction | Native output reference | Yes | Two-meshlet registered contract |
| GPU-generated indexed indirect arguments | Native output reference | Yes | One bounded 20-byte `DRAW_INDEXED` argument record |
| Application-owned target rendering | Yes | Yes | Registered fixture's 16x16 RGBA8 target and captured viewport/scissor |

Vega tests assert physical adapter `1002:1638`; native Mesh Shader support is not assumed. Experimental mode is opt-in. Geometry, culling, compaction, and argument generation execute on GPU; CPU readback is for validation only.

## Explicitly unsupported

- Unknown/modified shader identities, unregistered resources, or incompatible PSO state.
- Amplification Shader execution or conversion.
- General conversion of arbitrary console Mesh Shader bytecode.
- Other topologies, resource formats, buffer layouts, descriptor indexing, group counts, meshlet counts, and output bounds beyond exact entries.
- Arbitrary texture/sampler access, synchronization, atomics, wave operations, or application-specific geometry behavior not covered by the registered contracts.
- Automatic fallback. Native execution remains the default; unsupported pipelines on hardware without native support are rejected.

The Microsoft sample-specific executor is separate. Its validation does not widen the application-owned profile. The single indexed WARP timeout and passing targeted recovery are noted in [TEST_RESULTS.md](TEST_RESULTS.md).