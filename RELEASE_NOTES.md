# VIctory-Vega-Lab v0.1.0-experimental

**Release title:** VIctory-Vega-Lab v0.1.0-experimental — AMD Vega Compatibility Research

This is an experimental graphics compatibility project validated only for explicitly registered repository-authored workloads. Native execution remains the default. WARP is used only as a correctness reference. The Vega Compute-to-Draw path is opt-in and fail-closed for every unknown or incompatible contract.

## Included

- Windows x64 runtime executable and `RUN.cmd` launcher.
- Read-only D3D12 diagnostics.
- Source-authored reference fixture options, corresponding source, configuration example, documentation, GPL license, and third-party notices.
- No Microsoft runtime DLL, DXC DLL, or other third-party executable is bundled.

## Tested hardware

- AMD Ryzen 5 5600G with integrated AMD Radeon Vega 7 graphics, PCI ID `1002:1638`.
- Windows 11 x64; Direct3D 12 feature level 12_1 and Shader Model 6.7.
- Native Mesh Shader support is unavailable on the target adapter. The fallback is validated only for the explicitly registered repository fixtures.

## Installation and dependencies

1. Install the Microsoft Visual C++ Redistributable x64 from the [official Microsoft download](https://aka.ms/vc14/vc_redist.x64.exe). It is required by the executable and is not included in the ZIP.
2. Download the ZIP after release publication, verify it against `SHA256SUMS.txt`, extract it, and run `RUN.cmd`.
3. Install the Windows SDK for DXC only if using the optional experimental Compute-to-Draw path. DXC and the SDK are not bundled.

The portable package does not require Rust, Cargo, or the Visual Studio IDE. Building source and running fixture tests do require the MSVC Rust/C++ toolchain and a Windows SDK.

## Known limits

- No general Mesh Shader translation or third-party application profile is included.
- The experimental path supports exact registered fixture contracts only.
- The DXC runtime is not bundled. Installing the Windows SDK is required for the optional experimental path that compiles helper shaders.
- No clean-machine test, other GPU qualification, or commercial application compatibility claim is made.
- The historical WARP indexed fixture timeout and unrelated Clippy lint remain documented in `docs/TEST_RESULTS.md`.

## Developer credits

Developed and maintained by Angelo. Upstream authors and third-party notices are preserved in `CREDITS.md`, `NOTICE.md`, and `THIRD_PARTY_NOTICES.md`.

## Verification

The pre-release is published at https://github.com/angelodanilrs/VIctory-Vega-Lab/releases/tag/v0.1.0-experimental. The ZIP and its SHA-256 checksum are available as release assets; verify the archive before extraction.
