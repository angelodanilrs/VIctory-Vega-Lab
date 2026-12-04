# Development history

This document summarizes the public technical milestones represented by this edition. It omits internal workspace references and commit identifiers; detailed validation scope and measurements remain in [test results](TEST_RESULTS.md), [benchmarks](BENCHMARKS.md), and the [compatibility matrix](COMPATIBILITY_MATRIX.md).

| Area | Preserved result |
|---|---|
| Synthetic meshlet scaling | Compute-to-Draw processing, hierarchical scans, deterministic compaction, and buffer reuse were exercised through 32,768 meshlets against CPU/WARP references. Measurements are in [benchmarks](BENCHMARKS.md). |
| Backend selection | Native execution remains the default. Experimental Compute-to-Draw requires explicit opt-in and exact workload registration; unknown contracts fail closed. |
| Sample-specific reference | A Microsoft MIT-licensed meshlet-culling workload was evaluated with its source contract and license notices preserved. Its bounded result does not imply compatibility with arbitrary sample configurations. |
| Console shader fixtures | Repository-authored translated compute and mesh fixtures were tested through the production translator and controlled application-owned paths. Limits are listed in [supported operations](SUPPORTED_SHADER_OPERATIONS.md). |
| Application-owned rendering | Fixed, resource-driven, indexed, variable-count, culling, compaction, and indirect-draw fixtures were validated on WARP and physical Vega as recorded in [test results](TEST_RESULTS.md). |
| Compatibility profiles | A controlled reference profile and explicit unsupported-workload behavior are documented in [application profile specification](APPLICATION_PROFILE_SPECIFICATION.md). No commercial application profile is registered. |

The original VIctory source attribution is preserved in [NOTICE](../NOTICE.md) and [CREDITS](../CREDITS.md). This is a summary of fixture-specific engineering results, not a claim of general Mesh Shader or external-application compatibility.
