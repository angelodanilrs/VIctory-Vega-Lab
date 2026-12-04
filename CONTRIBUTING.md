# Contributing

Contributions to this independent experimental edition are welcome under GPL-3.0-or-later. Preserve upstream copyright and third-party notices.

## Before proposing a workload

- Use original, appropriately licensed, or explicitly authorized shader assets and captures.
- Record shader identity, descriptors, resource layout, dispatch contract, outputs, synchronization, and lifetime requirements.
- Add an independent CPU or native reference and negative tests for unknown or incompatible contracts.
- Keep native execution as the default and require explicit experimental selection.
- Validate on the intended physical adapter; use WARP only as a correctness reference.
- Report fixture timings as fixture measurements, never as application FPS predictions.
- Do not add executable dumps, protected assets, credentials, personal paths, or screenshots of private application content.

## Local checks

```powershell
cargo fmt --all -- --check
cargo test --offline --locked -p xtask
cargo xtask policy
cargo test --offline --locked -p victory-gpu --lib
```

For GPU tests, check for an active project GPU-test lock and runtime process first. Reuse the configured shared Cargo target directory, set `CARGO_INCREMENTAL=0` for one-off validation, and stop if free space falls below 5 GiB.

These files are local public-edition preparation. Do not push or publish without maintainer approval.