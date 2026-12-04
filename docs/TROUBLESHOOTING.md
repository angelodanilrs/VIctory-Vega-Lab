# Troubleshooting

## `victory.exe` is missing

The portable ZIP contains `bin\victory.exe`. If building from source, follow [Build and run](BUILD_AND_RUN.md) and confirm `CARGO_TARGET_DIR` points to the build output.

## Hardware detection fails or lists an unexpected adapter

Use menu option **D3D12 capability diagnostics**. It reports adapter identity and distinguishes unsupported features from query failures. This tool does not change drivers or settings. The Vega test requires physical adapter `1002:1638` and fails if WARP is selected instead.

## The experimental path reports that DXC is missing

The experimental shader path loads `dxcompiler.dll` from an installed x64 Windows SDK. Install the Windows SDK from the [official Microsoft download page](https://developer.microsoft.com/windows/downloads/windows-sdk/), then run diagnostics again. The package does not bundle the DXC DLLs. This prerequisite is only for the experimental Compute-to-Draw route; ordinary runtime diagnostics do not require Rust or Visual Studio.

## A workload is rejected

The registry supports exact shader identities and resource contracts only. Unknown or changed shaders, unsupported resources, pipeline states, dispatches, or bounds remain unsupported. Do not retry by spoofing capabilities or weakening the registration checks.

## Windows blocks the launcher script

The launcher uses `RemoteSigned` for its process. If Windows marks a downloaded archive, review the file's publisher and contents before use. If the script is blocked, use Windows Explorer's file Properties security option to unblock the downloaded ZIP before extracting it, then retry. Do not change the machine-wide PowerShell execution policy.

## Repository fixture tests do not start

Fixture tests compile source and need Cargo plus the MSVC C++ build tools. Check that the pinned MSVC toolchain is installed and the locked dependencies are cached. The launcher reports a missing Cargo installation and does not try to install tools automatically. Runtime menu diagnostics do not need Cargo.

## Storage is low

The Cargo target folder contains regenerable build outputs; the Cargo registry and Rust toolchains are separate. Do not remove worktrees or target data while a build/test is active. The current [cleanup plan](../CLEANUP_PLAN.md) is inventory only and requires user approval before cleanup.