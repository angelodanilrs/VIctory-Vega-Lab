# Build and run

## Portable runtime

The Windows x64 package contains `bin\victory.exe`, the launcher, configuration example, documentation, notices, and corresponding public source. It does not bundle the Microsoft Visual C++ runtime. Install the Microsoft Visual C++ Redistributable x64 from the [official Microsoft download](https://aka.ms/vc14/vc_redist.x64.exe) before running the package. `RUN.cmd` reports this prerequisite if `vcruntime140.dll` is unavailable. Running the packaged executable does not require Rust, Cargo, or the Visual Studio IDE.

Windows 11 x64 is the only end-user operating system exercised for this package. Direct3D 12 and DXGI are provided by Windows. The experimental Compute-to-Draw path uses DXC dynamically. DXC is not bundled: its official release terms impose separate redistribution conditions, so install the Windows SDK from Microsoft's official [Windows SDK download page](https://developer.microsoft.com/windows/downloads/windows-sdk/) if the exact registered experimental path requires shader compilation. The runtime searches the installed x64 Windows SDK for `dxcompiler.dll`; WARP is never substituted for physical Vega.

The official [DXC release page](https://github.com/microsoft/DirectXShaderCompiler/releases) documents its separate licensing and redistribution terms. The package does not contain DXC DLLs, the Windows SDK, or proprietary data. The Microsoft Visual C++ Redistributable is installed separately using the official Microsoft download above.

## Build from source

Requirements:

- Windows 11 x64.
- Rust/Cargo `1.98.1-x86_64-pc-windows-msvc` (pinned by `rust-toolchain.toml`).
- Microsoft C++ Build Tools with the Desktop development with C++ workload and x64 MSVC tools.
- A Windows SDK.
- Network access for the first dependency fetch, or all locked dependencies in the Cargo cache.

Official instructions: [Rust installation](https://www.rust-lang.org/tools/install), [Windows MSVC Rust target requirements](https://doc.rust-lang.org/rustc/platform-support/windows-msvc.html), [MSVC Build Tools](https://learn.microsoft.com/en-us/cpp/overview/acquire-msvc?view=msvc-170), and [Windows SDK downloads](https://developer.microsoft.com/windows/downloads/windows-sdk/).

Install the pinned toolchain if needed:

```powershell
rustup toolchain install 1.98.1-x86_64-pc-windows-msvc --component rustfmt --component clippy
rustup show
```

Fetch locked dependencies only when they are not cached:

```powershell
cargo fetch --locked
```

Build from the source root:

```powershell
$env:CARGO_INCREMENTAL = "0"
cargo build --release --offline --locked -p victory
```

The output is `target\release\victory.exe`, unless `CARGO_TARGET_DIR` points elsewhere. No local application assets are bundled or required for the build.

## Diagnose and run an authorized executable

```powershell
$env:CARGO_TARGET_DIR = "<your shared target directory>"
& "$env:CARGO_TARGET_DIR\release\victory.exe" diagnose
$app = Read-Host "Full path to an executable you are authorized to run"
& "$env:CARGO_TARGET_DIR\release\victory.exe" run $app --execute
```

Run only software you are authorized to use. The runtime does not bypass authentication, DRM, anti-cheat, or other protections. Unknown graphics workloads are not inferred to be compatible.

Native behavior is the default. To explicitly request the bounded fallback in the current process:

```powershell
$env:VICTORY_EXPERIMENTAL_MESH_BACKEND = "compute_draw"
$app = Read-Host "Full path to an executable you are authorized to run"
& "$env:CARGO_TARGET_DIR\release\victory.exe" run $app --execute
Remove-Item Env:VICTORY_EXPERIMENTAL_MESH_BACKEND
```

The runtime still verifies adapter identity and the exact registered shader/resource contract. This setting does not make an unknown application supported.

## Repository fixture tests

Optional fixture tests need the Rust/MSVC source toolchain and the repository source tree. With diagnostics enabled, run the indexed reference workload on WARP:

```powershell
$env:CARGO_INCREMENTAL = "0"
$env:PHASE1025_BACKEND = "native_warp"
cargo test --offline --locked --features diagnostics -p victory-hle --test mesh_application_indexed_fixture application_owned_indexed_mesh_fixture_matches_reference -- --exact --nocapture
```

Run the matching test on the physical Vega adapter:

```powershell
$env:PHASE1025_BACKEND = "vega_compute_draw"
cargo test --offline --locked --features diagnostics -p victory-hle --test mesh_application_indexed_fixture application_owned_indexed_mesh_fixture_matches_reference -- --exact --nocapture
```

The Vega case asserts adapter `1002:1638` and fails if WARP is selected. See [test results](TEST_RESULTS.md) and [supported operations](SUPPORTED_SHADER_OPERATIONS.md) for precise fixture limits.
