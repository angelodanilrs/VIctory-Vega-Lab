# Quick start

## Run the portable Windows package

1. Install the Microsoft Visual C++ Redistributable x64 from Microsoft's [official download](https://aka.ms/vc14/vc_redist.x64.exe). The package does not bundle the Visual C++ runtime DLLs.
2. Download the [`v0.1.0-experimental` Windows x64 ZIP from GitHub Releases](https://github.com/angelodanilrs/VIctory-Vega-Lab/releases/tag/v0.1.0-experimental).
3. Optionally compare its SHA-256 with the published `SHA256SUMS.txt`:

   ```powershell
   Get-FileHash .\VIctory-Vega-Lab-v0.1.0-experimental-win-x64.zip -Algorithm SHA256
   ```

4. Extract the archive to a folder you can write to.
5. Double-click `RUN.cmd`. If the runtime is missing, the launcher prints the official Microsoft download URL.
6. Review the detected hardware and choose an available menu option.

The normal runtime does not need Rust, Cargo, or the Visual Studio IDE; the Visual C++ Redistributable is still required. The optional experimental Vega fallback requires the DXC runtime from an installed Windows SDK. See [docs/BUILD_AND_RUN.md](docs/BUILD_AND_RUN.md).

The release is a pre-release and supports only the explicitly validated repository-authored workloads. No general Mesh Shader or commercial application compatibility is claimed.

## Build from source

Follow [docs/BUILD_AND_RUN.md](docs/BUILD_AND_RUN.md). The workspace pins the Rust MSVC toolchain in `rust-toolchain.toml` and requires Microsoft C++ Build Tools and a Windows SDK for source builds.

## Run repository fixture tests

The launcher exposes separate WARP-reference and physical Vega fixture tests. These optional source tests require the MSVC Rust/C++ toolchain and a cached Cargo dependency set. The Vega test checks physical adapter `1002:1638` and fails rather than substituting WARP.

No third-party application is currently registered as compatible. The application-run menu accepts a path to software you are authorized to run; it does not bypass protections, and unsupported pipelines remain unsupported.
