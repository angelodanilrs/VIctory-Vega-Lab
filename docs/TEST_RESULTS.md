# Test results

## Historical project validation

These results are carried forward from the selected local development baseline. They are not a claim that every historical test was rerun for this public packaging change.

**Evidence availability:** Three generated validation-evidence directories were accidentally removed during a Cargo storage cleanup. Repository fixture source and the written test/benchmark reports remain, but those raw generated snapshots are unavailable. The historical results below are transcribed from the reports and were not reprocessed from those deleted raw files.

| Check | Result | Scope |
|---|---:|---|
| Phase 10 workspace library tests | 1,163 passed, 49 ignored, 0 failed | Final Phase 10 closure rerun |
| Phase 11 `victory-gpu --lib` | 495 passed, 38 ignored, 0 failed | GPU library suite after profile addition |
| `xtask` | 11 passed, 0 failed | Phase 10 validation |
| `cargo xtask policy` | Passed | 404 source/report files at Phase 10 closure |
| Release build | Passed | `cargo build --offline --locked --release -p victory` |
| Formatting | Passed | `cargo fmt --all -- --check` at the recorded baseline |

## Controlled graphics fixtures

| Fixture | Native WARP reference | Physical Vega `1002:1638` | Evidence |
|---|---|---|---|
| Fixed triangle | Passed | Passed | CPU pixel oracle, adapter checks |
| Resource-driven triangle | Passed | Passed | Application-owned positions, CPU pixel oracle |
| Two-triangle indexed geometry | Passed on targeted recovery | Passed on targeted recovery | CPU geometry/index and pixel references |
| Variable-count geometry | Passed | Passed | Bounded CPU oracle |
| Two-meshlet culling, compaction, indirect draw | Native reference passed | Passed | Visibility and geometry references; physical Vega indirect draw |

## Known test observations

- The indexed WARP fixture once timed out with `0xe10f` before pixel readback. A later exact targeted rerun passed on WARP and the corresponding physical Vega run passed. The original cause was not established and the test assertion was not weakened.
- The HLE all-target Clippy command is blocked by an unrelated existing `clippy::bool_assert_comparison` at `crates/victory-hle/src/modules/gameinput.rs:2299`. The affected GPU and HLE library Clippy checks passed at the recorded baseline.
- Earlier isolated test failures and their passing reruns are described in [COMPATIBILITY_MATRIX.md](COMPATIBILITY_MATRIX.md); they are not hidden or reclassified as fixes.

## Final public-package validation

Portable-package validation recorded for this release preparation:

| Check | Result | Scope |
|---|---|---|
| Release build | Passed | `cargo build --offline --locked --release -p victory` |
| `victory-gpu --lib` tests | 495 passed, 38 ignored, 0 failed | Release preparation |
| Experimental backend selection tests | 8 passed, 0 failed | Native-by-default, unknown-contract rejection, adapter/query refusal |
| `xtask` tests | 11 passed, 0 failed | Includes asset-policy regression |
| GPU and HLE library Clippy | Passed with `-D warnings` | The HLE all-target command still has the recorded unrelated lint at `gameinput.rs:2299` |
| Formatting and policy | Passed | `cargo fmt --all -- --check`; `cargo xtask policy` accepted 554 files |
| Indexed fixture on WARP | Passed | CPU pixel oracle passed |
| Indexed fixture on physical Vega | Passed | Adapter assertion required PCI ID `1002:1638`; no WARP substitution |

The portable launcher was also tested from an extracted path containing spaces and non-ASCII characters. It detected hardware, ran the D3D12 diagnostic, offered WARP and physical-Vega fixture options, and exited normally. These results are historical; the generated raw evidence folders described above are not retained.
