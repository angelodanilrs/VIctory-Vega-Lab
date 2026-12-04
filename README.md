<p align="center">
  <img src="docs/assets/logo.svg" alt="VIctory-Vega-Lab logo" width="88"><br>
  <img src="docs/assets/banner.svg" alt="VIctory-Vega-Lab: experimental Direct3D 12 compatibility research" width="100%">
</p>

<p align="center">
  <a href="LICENSE"><img alt="GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-red.svg"></a>
  <img alt="Experimental" src="https://img.shields.io/badge/status-experimental-orange.svg">
  <img alt="Windows 11 x64 tested" src="https://img.shields.io/badge/tested-Windows%2011%20x64-blue.svg">
</p>

# VIctory-Vega-Lab

**Developed and maintained by Angelo.**

VIctory-Vega-Lab is an independent experimental fork of the open-source VIctory source tree. It studies a bounded Direct3D 12 Compute-to-Draw path for selected, repository-authored Mesh Shader fixtures on AMD Vega hardware that reports no native Mesh Shader support.

The native graphics path remains the default. Experimental fallback is opt-in, matches exact registered shader and resource contracts, checks the physical adapter, and rejects unknown workloads. This project does not claim general Mesh Shader support or compatibility with any commercial application.

> Independent research project. Not affiliated with or endorsed by AMD or Microsoft. Product and company names are used only to describe tested hardware and upstream components.

## Contents

- [Project status](#project-status)
- [Implemented features](#implemented-features)
- [Test system](#test-system)
- [Get started](#get-started)
- [Launcher menu](#launcher-menu)
- [Configuration](#configuration)
- [Compatibility](#compatibility)
- [Performance and validation](#performance-and-validation)
- [Limitations](#limitations)
- [Troubleshooting](#troubleshooting)
- [Contributing](#contributing)
- [Credits and license](#credits-and-license)

## Project status

The source code and the `v0.1.0-experimental` Windows x64 package are published. Download the package from the [GitHub pre-release page](https://github.com/angelodanilrs/VIctory-Vega-Lab/releases/tag/v0.1.0-experimental). This repository contains the public project source and its documented test fixtures; it makes no claims about compatibility beyond those fixtures.

## Implemented features

- Read-only DXGI and D3D12 capability diagnostics.
- Exact-match reference profiles for controlled repository fixtures.
- An explicitly selected experimental Vega Compute-to-Draw executor for specific fixed, resource-driven, indexed, variable-count, and bounded culling fixtures.
- GPU culling, geometry compaction, and GPU-generated indexed indirect arguments for a two-meshlet application-owned fixture.
- Native WARP reference execution and independent CPU geometry/pixel checks.
- Fail-closed handling for unknown shader identities, resource layouts, dispatches, and incompatible pipeline states.

These features validate only the exact fixtures and configurations listed in the [compatibility matrix](docs/COMPATIBILITY_MATRIX.md) and [supported operations](docs/SUPPORTED_SHADER_OPERATIONS.md).

## Test system

| Component | Validated configuration |
|---|---|
| CPU | AMD Ryzen 5 5600G |
| GPU | AMD Radeon Vega 7 integrated graphics, PCI ID `1002:1638` |
| System memory | 16 GB DDR4-3200, dual-channel |
| Operating system | Windows 11 x64 |
| Graphics API | Direct3D 12 |
| Reported feature level | 12_1 |
| Reported Shader Model | 6.7 |
| Native Mesh Shader support | Unavailable |
| Discrete GPU | None; the Radeon adapter is integrated UMA graphics |

This is the tested machine, not a minimum requirement or a guarantee for other hardware. WARP is used only as a native correctness reference, not as the target renderer.

## Get started

### Portable package

The package contains `bin\victory.exe`, the launcher, configuration example, documentation, notices, and corresponding public source. Download the [`v0.1.0-experimental` Windows x64 ZIP](https://github.com/angelodanilrs/VIctory-Vega-Lab/releases/tag/v0.1.0-experimental), verify its SHA-256 using the command in [QUICK_START.md](QUICK_START.md), extract it, and double-click `RUN.cmd`. The package does not bundle Microsoft Visual C++ runtime DLLs. Before running it, install the Microsoft Visual C++ Redistributable x64 from the [official Microsoft download](https://aka.ms/vc14/vc_redist.x64.exe). `RUN.cmd` checks for the required runtime and displays this link if it is missing.

The portable executable does not require Rust, Cargo, or the Visual Studio IDE. The Visual C++ Redistributable is a separate prerequisite. The optional experimental Compute-to-Draw path needs the DXC runtime from an installed Windows SDK; the restricted DXC binaries are not bundled. See [Build and run](docs/BUILD_AND_RUN.md).

### Launcher menu

On startup, the launcher detects Windows-reported CPU/GPU names and PCI IDs, then runs the bundled D3D12 diagnostic if `victory.exe` is present. Its menu offers:

| Option | Action | Development tools needed |
|---|---|---|
| 1 | Refresh hardware detection and D3D12 diagnostics | No |
| 2 | Run D3D12 diagnostics | No |
| 3 | Run an executable you are authorized to use, with native behavior by default or an explicit experimental Vega opt-in | No; DXC from the Windows SDK is needed for applicable experimental shader compilation |
| 4 | Run the repository WARP reference fixture | Rust/Cargo, MSVC C++ Build Tools, Windows SDK, source tree, and cached/fetched dependencies |
| 5 | Run the repository fixture on physical Vega `1002:1638` | Same as option 4, plus the physical adapter |
| 6 | Show the exact supported-fixture boundary | No |
| 0 | Exit | No |

Options 1–3 and 6 use the packaged runtime and Windows hardware reporting. Options 4–5 build and run source tests; the ZIP includes the `SOURCE` tree but does not include Rust, Cargo, MSVC tools, the Windows SDK, or Cargo's dependency cache. The Vega test checks the adapter ID and fails rather than falling back to WARP. The launcher reports a missing prerequisite instead of pretending that a test ran.

### Build from source

See [Build and run](docs/BUILD_AND_RUN.md) for the pinned MSVC toolchain and reproducible commands.

## Configuration

Copy `victory.example.toml` to `victory.toml` beside `RUN.cmd` to review the available path settings. Keep application files and user data outside the repository. The Compute-to-Draw path is explicitly selected for a process with `VICTORY_EXPERIMENTAL_MESH_BACKEND=compute_draw`; leaving it unset preserves native behavior. An explicit setting does not make an unregistered workload compatible.

## Compatibility

| Workload class | Status |
|---|---|
| Exact repository-authored reference fixtures | Validated on native WARP and physical Vega where applicable |
| Other native Mesh Shader hardware | Native behavior is retained; no cross-vendor hardware qualification is claimed |
| Unknown or modified shader/resource contract | Unsupported and rejected |
| External commercial applications | No verified profile or compatibility claim |

See the [full matrix](docs/COMPATIBILITY_MATRIX.md), [supported shader operations](docs/SUPPORTED_SHADER_OPERATIONS.md), and [known limitations](docs/KNOWN_LIMITATIONS.md).

## Performance and validation

The 4,096-meshlet synthetic test executor measured a 1,016.680 us baseline median and a 197.440 us optimized median total GPU time. A separate application-owned two-meshlet fixture measured 4.64 us median for compute/cull/compact/argument generation and 7.12 us median for indirect drawing. These are bounded fixture measurements, not application frame times or game performance predictions.

- [Benchmark data and methodology](docs/BENCHMARKS.md)
- [Validation results](docs/TEST_RESULTS.md)
- [Development history](docs/DEVELOPMENT_HISTORY.md)

## Limitations

The fallback is not a general Mesh Shader translator. Amplification Shaders and unknown operations remain unsupported. Registrations are exact and bounded; unsupported inputs fail closed. One indexed WARP test once timed out before readback; targeted WARP and Vega reruns passed, but the original timeout cause was not established. An unrelated all-target Clippy lint remains documented in the validation results.

Read [known limitations](docs/KNOWN_LIMITATIONS.md) before testing a workload.

## Troubleshooting

Common launch, adapter, shader compiler, and source-test issues are covered in [Troubleshooting](docs/TROUBLESHOOTING.md). If a shader compiler prerequisite is absent, the launcher reports it; it does not silently substitute WARP for Vega.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). A new registration needs an authorized shader asset or capture, a complete documented resource contract, independent correctness references, and successful target-hardware validation.

## Credits and license

Angelo is credited for the Vega compatibility modifications, experimental Compute-to-Draw backend, culling and geometry-compaction integration, GPU-generated indirect drawing, compatibility-profile architecture, physical validation, and maintenance. Original VIctory authorship, upstream commit attribution, and third-party notices are preserved in [CREDITS.md](CREDITS.md), [NOTICE.md](NOTICE.md), and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

The project source is licensed under GPL-3.0-or-later; see [LICENSE](LICENSE). Third-party components retain their own licenses. The public binary package includes corresponding source and the required notices; it does not bundle the DXC runtime because of its separate Microsoft distribution terms.
