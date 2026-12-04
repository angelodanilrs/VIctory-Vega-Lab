# Architecture

VIctory-Vega-Lab keeps application loading, translation, device checks, and experimental workload handling in separate runtime layers. The compatibility profile is an exact contract registry; it does not guess shader behavior from names or similar source.

```mermaid
flowchart TD
  A[Authorized application input] --> B[Loader and HLE services]
  B --> C[Console shader translator]
  C --> D[Pipeline metadata and resource contract]
  D --> E{Backend selection}
  E -->|Default| F[Native graphics path]
  E -->|Explicit opt-in + exact match| G[Experimental Compute-to-Draw]
  E -->|Unknown or incompatible| H[Reject]
  I[DXGI / D3D12 capability queries] --> E
  J[Reference fixture profile] --> E
  G --> K[Application-owned command list and target]
  F --> K
```

## Runtime components

| Component | Responsibility |
|---|---|
| Core and loader | Configuration, PE loading, import resolution, and application lifecycle |
| Shader translation | Translates supplied console shader bytecode through the production translator |
| Hardware diagnostics | Queries DXGI adapter identity and D3D12 feature support without changing system settings |
| Profile registry | Identifies only explicitly registered fixture shader/resource contracts |
| Native route | Remains the default execution path |
| Experimental Vega backend | Executes only validated Compute-to-Draw contracts after explicit selection and capability checks |
| Capture and replay | Records controlled queue/resource operations and rejects incomplete or unsupported captures |

## Backend selection invariants

1. Device capabilities come from actual API queries. Unsupported and failed queries remain distinct.
2. A fallback request is explicit; there is no silent WARP substitution.
3. An experimental registration matches exact shader identities, binding layouts, dispatch dimensions, state, and output bounds.
4. An unsupported or modified contract is rejected. Successful native PSO creation is never fabricated.
5. Application-owned fallback commands use the application's command list and render target for registered fixtures.

## Profile model

The current active profile is `org.victory.reference-fixtures`. It lists repository-authored triangle, indexed, variable-count, and bounded culling fixtures. The reserved profile is inactive and has no workload mappings. Neither profile identifies a third-party application. See [profile specification](APPLICATION_PROFILE_SPECIFICATION.md), [supported operations](SUPPORTED_SHADER_OPERATIONS.md), and [capture/replay notes](replay.md).

## Validation model

- **WARP** provides a native Mesh Shader correctness reference; it is not the final rendering target.
- **Physical Vega** validation asserts adapter `1002:1638` and executes the experimental compute/draw route.
- **CPU references** compare bounded generated geometry, indices, visibility, indirect arguments, and fixture pixels.

These methods establish correctness only for the listed contracts. They do not establish general application compatibility.