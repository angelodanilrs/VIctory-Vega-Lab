# VIctory-Vega-Lab v0.1.0-experimental

**Release title:** VIctory-Vega-Lab v0.1.0-experimental — AMD Vega Compatibility Research

This is an experimental graphics compatibility project validated only for explicitly registered repository-authored workloads. Native execution remains the default. WARP is used only as a correctness reference. The Vega Compute-to-Draw path is opt-in and fail-closed for every unknown or incompatible contract.

## Included

- Windows x64 runtime executable and `RUN.cmd` launcher.
- Read-only D3D12 diagnostics.
- Source-authored reference fixture options, public corresponding source, configuration example, documentation, GPL license, and third-party notices.
- Unmodified Visual C++ runtime DLL required by the executable, copied app-locally from the licensed Visual Studio redist directory.

## Known limits

- No general Mesh Shader translation or third-party application profile is included.
- The experimental path supports exact registered fixture contracts only.
- The DXC runtime is not bundled. Installing the Windows SDK is required for the optional experimental path that compiles helper shaders.
- No clean-machine test, other GPU qualification, or commercial application compatibility claim is made.
- The historical WARP indexed fixture timeout and unrelated Clippy lint remain documented in `docs/TEST_RESULTS.md`.

## Verification

The ZIP is accompanied by `SHA256SUMS.txt`. Verify the archive before extraction. It has not been published; the release and checksum remain local until publication is explicitly approved.