# Quick start

## Run the portable Windows package

1. Download the prepared Windows x64 ZIP after publication is approved.
2. Optionally compare its SHA-256 with the published `SHA256SUMS.txt`:

   ```powershell
   Get-FileHash .\VIctory-Vega-Lab-v0.1.0-experimental-win-x64.zip -Algorithm SHA256
   ```

3. Extract the archive to a folder you can write to.
4. Double-click `RUN.cmd`.
5. Review the detected hardware and choose an available menu option.

The normal runtime does not need Rust, Cargo, or Visual Studio. The optional experimental Vega fallback requires the DXC runtime from an installed Windows SDK. See [docs/BUILD_AND_RUN.md](docs/BUILD_AND_RUN.md).

The prepared local archive has not been published. The public repository page will provide the download link only after owner approval.

## Build from source

Follow [docs/BUILD_AND_RUN.md](docs/BUILD_AND_RUN.md). The workspace pins the Rust MSVC toolchain in `rust-toolchain.toml` and requires Microsoft C++ Build Tools and a Windows SDK for source builds.

## Run repository fixture tests

The launcher exposes separate WARP-reference and physical Vega fixture tests. These optional source tests require the MSVC Rust/C++ toolchain and a cached Cargo dependency set. The Vega test checks physical adapter `1002:1638` and fails rather than substituting WARP.

No third-party application is currently registered as compatible. The application-run menu accepts a path to software you are authorized to run; it does not bypass protections, and unsupported pipelines remain unsupported.