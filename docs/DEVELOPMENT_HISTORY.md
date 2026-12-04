# Development history

The public source edition begins at validated source commit `fecc7a3` and uses a sanitized local history. The private development copy preserves its own selected ancestry. Detailed development reports were consolidated here; they are not included as private application research.

| Milestone | Reference commits | Preserved result |
|---|---|---|
| Phase 6 scalability | `c4d758d`, `23948f6` | Synthetic producer/consumer to 32,768 meshlets; CPU geometry and WARP pixel references |
| Phase 7 backend infrastructure | `e0bd681` | Native default, explicit fallback selection, fail-closed routing |
| Phase 8 runtime executor | `d3f04bc`, `51d2cd3` | Controlled runtime executor and queue-aware capture/replay infrastructure |
| Phase 8.3 sample validation | `e8c7527`, `b54a687`, `c1da56a`, `d6b7b61`, `f548ea1`, `31713b7` | Licensed Microsoft sample reference and bounded Vega execution |
| Phase 9 console fixtures | `cdfd929`, `2a65712`, `997aa9b` | Functional translated compute fixtures and repository-authored mesh reference |
| Phase 10 application-owned fixtures | `3ddfca3`, `a245e52`, `e7fce82`, `910cd82`, `c7211d8` | Variable counts, culling, compaction, indirect drawing, closure for exact fixtures |
| Phase 11 profile architecture | `fecc7a3` | Exact-match reference profile and inactive reserved profile |

This table summarizes validated repository milestones; it is not an exhaustive source history. The original upstream author attribution remains in [NOTICE.md](../NOTICE.md) and [CREDITS.md](../CREDITS.md). No earlier upstream history is reachable from this public snapshot.