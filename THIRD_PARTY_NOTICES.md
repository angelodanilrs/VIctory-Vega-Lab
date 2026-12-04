# Third-party notices

This file is a navigation and inventory aid. It does not replace the license text shipped with any dependency or source file. Review each component's license before redistributing a modified package.

## Corresponding source and GPL distribution

The project manifest declares GPL-3.0-or-later, and the complete license text is in `LICENSE`. GPLv3 section 6 permits conveying object code only with one of its specified corresponding-source methods. The portable ZIP pairs the executable with a `SOURCE/` copy, including the workspace manifests, lockfile, build scripts, and source-controlled license notices; the public repository is intended to provide the same source revision. Keep a direct, working source link alongside any future binary release and retain access to that source for as long as the binary is offered. See the [GNU GPLv3 text](https://www.gnu.org/licenses/gpl-3.0.en.html). This checklist is not a legal opinion.

Cargo registry dependencies are not vendored in the ZIP. `Cargo.lock` pins package versions, and the source build fetches them from their declared registries or uses a populated Cargo cache. The package includes the available license texts and a metadata inventory; those do not replace review of each dependency's actual terms.

## Included source notices

- Microsoft Meshlet Culling reference fixture: MIT License; complete notice is retained beside the fixture source in `tests/fixtures/microsoft_meshlet_cull/`.
- Mesa/ACO GFX10 opcode-name table: Valve Corporation notice, MIT License, retained in the source file `crates/victory-shader/src/gfx10/opcodes.rs`.
- AMD texture-layout implementation: MIT notice retained in the relevant source file.
- AMD FidelityFX SDK license text is retained under `third_party/`. No SDK binary/package is included. That license's binary-only redistribution terms are not permission to redistribute SDK source or binaries.

## Portable package runtime dependency

- `bin/vcruntime140.dll` is the unmodified x64 Microsoft Visual C++ runtime DLL, file version `14.44.35211.0`, copied from the Visual Studio 2022 Community redist directory. Microsoft lists files under the Visual Studio `VC\Redist` tree as distributable in unmodified form, subject to the Visual Studio license terms and a validly licensed Visual Studio installation. Redistribution of this DLL by a future publisher remains subject to those terms. See Microsoft's [Visual C++ file redistribution guidance](https://learn.microsoft.com/cpp/windows/redistributing-visual-cpp-files) and [Visual Studio 2022 distributable code list](https://learn.microsoft.com/visualstudio/releases/2022/redistribution).
- The DirectX Shader Compiler runtime is not bundled. Its release-package terms are separate; the optional experimental path documents installation of the Windows SDK prerequisite instead.

## Rust package dependencies

The workspace is GPL-3.0-or-later. Cargo dependencies are resolved by `Cargo.lock`. The entries below come from package metadata declared by the locked dependencies. License expressions are reproduced as metadata and are not legal advice; available license texts are included in `third_party/licenses/cargo/`. Package versions and expressions should be re-audited whenever Cargo.lock changes.

| Package | Version | Declared license expression |
|---|---:|---|
| `adler2` | `2.0.1` | `0BSD OR MIT OR Apache-2.0` |
| `aho-corasick` | `1.1.5` | `Unlicense OR MIT` |
| `anstream` | `1.0.0` | `MIT OR Apache-2.0` |
| `anstyle` | `1.0.14` | `MIT OR Apache-2.0` |
| `anstyle-parse` | `1.0.0` | `MIT OR Apache-2.0` |
| `anstyle-query` | `1.1.5` | `MIT OR Apache-2.0` |
| `anstyle-wincon` | `3.0.11` | `MIT OR Apache-2.0` |
| `anyhow` | `1.0.104` | `MIT OR Apache-2.0` |
| `arrayvec` | `0.7.8` | `MIT OR Apache-2.0` |
| `bitflags` | `2.13.2` | `MIT OR Apache-2.0` |
| `blake3` | `1.8.7` | `CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception` |
| `block-buffer` | `0.10.4` | `MIT OR Apache-2.0` |
| `cc` | `1.11.3` | `MIT OR Apache-2.0` |
| `cfg-if` | `1.0.5` | `MIT OR Apache-2.0` |
| `clap` | `4.6.9` | `MIT OR Apache-2.0` |
| `clap_builder` | `4.6.7` | `MIT OR Apache-2.0` |
| `clap_derive` | `4.6.9` | `MIT OR Apache-2.0` |
| `clap_lex` | `1.1.2` | `MIT OR Apache-2.0` |
| `colorchoice` | `1.0.5` | `MIT OR Apache-2.0` |
| `constant_time_eq` | `0.4.2` | `CC0-1.0 OR MIT-0 OR Apache-2.0` |
| `cpufeatures` | `0.2.17` | `MIT OR Apache-2.0` |
| `cpufeatures` | `0.3.1` | `MIT OR Apache-2.0` |
| `crypto-common` | `0.1.7` | `MIT OR Apache-2.0` |
| `digest` | `0.10.7` | `MIT OR Apache-2.0` |
| `equivalent` | `1.0.3` | `Apache-2.0 OR MIT` |
| `errno` | `0.3.15` | `MIT OR Apache-2.0` |
| `fastrand` | `2.5.0` | `Apache-2.0 OR MIT` |
| `find-msvc-tools` | `0.1.15` | `MIT OR Apache-2.0` |
| `generic-array` | `0.14.7` | `MIT` |
| `getrandom` | `0.4.3` | `MIT OR Apache-2.0` |
| `hashbrown` | `0.17.2` | `MIT OR Apache-2.0` |
| `heck` | `0.5.0` | `MIT OR Apache-2.0` |
| `indexmap` | `2.14.2` | `Apache-2.0 OR MIT` |
| `is_terminal_polyfill` | `1.70.2` | `MIT OR Apache-2.0` |
| `lazy_static` | `1.5.1` | `MIT OR Apache-2.0` |
| `libc` | `0.2.191` | `MIT OR Apache-2.0` |
| `libmimalloc-sys` | `0.1.49` | `MIT` |
| `linux-raw-sys` | `0.12.1` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` |
| `log` | `0.4.35` | `MIT OR Apache-2.0` |
| `matchers` | `0.2.0` | `MIT` |
| `memchr` | `2.8.3` | `Unlicense OR MIT` |
| `mimalloc` | `0.1.52` | `MIT` |
| `miniz_oxide` | `0.9.1` | `MIT OR Zlib OR Apache-2.0` |
| `nu-ansi-term` | `0.50.3` | `MIT` |
| `object` | `0.41.0` | `Apache-2.0 OR MIT` |
| `once_cell` | `1.21.4` | `MIT OR Apache-2.0` |
| `once_cell_polyfill` | `1.70.2` | `MIT OR Apache-2.0` |
| `opus-pure` | `0.2.4` | `BSD-3-Clause` |
| `pin-project-lite` | `0.2.18` | `Apache-2.0 OR MIT` |
| `proc-macro2` | `1.0.107` | `MIT OR Apache-2.0` |
| `quote` | `1.0.47` | `MIT OR Apache-2.0` |
| `r-efi` | `6.0.0` | `MIT OR Apache-2.0 OR LGPL-2.1-or-later` |
| `regex-automata` | `0.4.19` | `MIT OR Apache-2.0` |
| `regex-syntax` | `0.8.12` | `MIT OR Apache-2.0` |
| `rustix` | `1.1.6` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` |
| `same-file` | `1.0.6` | `Unlicense/MIT` |
| `serde` | `1.0.229` | `MIT OR Apache-2.0` |
| `serde_core` | `1.0.229` | `MIT OR Apache-2.0` |
| `serde_derive` | `1.0.229` | `MIT OR Apache-2.0` |
| `serde_spanned` | `1.1.3` | `MIT OR Apache-2.0` |
| `sha2` | `0.10.9` | `MIT OR Apache-2.0` |
| `sharded-slab` | `0.1.7` | `MIT` |
| `shlex` | `2.0.1` | `MIT OR Apache-2.0` |
| `smallvec` | `1.16.6` | `MIT OR Apache-2.0` |
| `strsim` | `0.11.1` | `MIT` |
| `syn` | `2.0.119` | `MIT OR Apache-2.0` |
| `syn` | `3.0.10` | `MIT OR Apache-2.0` |
| `tempfile` | `3.27.0` | `MIT OR Apache-2.0` |
| `thiserror` | `2.0.21` | `MIT OR Apache-2.0` |
| `thiserror-impl` | `2.0.21` | `MIT OR Apache-2.0` |
| `thread_local` | `1.1.10` | `MIT OR Apache-2.0` |
| `toml` | `1.2.2+spec-1.1.0` | `MIT OR Apache-2.0` |
| `toml_datetime` | `1.1.3+spec-1.1.0` | `MIT OR Apache-2.0` |
| `toml_parser` | `1.1.6+spec-1.1.0` | `MIT OR Apache-2.0` |
| `toml_writer` | `1.2.0+spec-1.1.0` | `MIT OR Apache-2.0` |
| `tracing` | `0.1.44` | `MIT` |
| `tracing-attributes` | `0.1.31` | `MIT` |
| `tracing-core` | `0.1.36` | `MIT` |
| `tracing-log` | `0.2.0` | `MIT` |
| `tracing-subscriber` | `0.3.23` | `MIT` |
| `typenum` | `1.20.1` | `MIT OR Apache-2.0` |
| `unicode-ident` | `1.0.27` | `(MIT OR Apache-2.0) AND Unicode-3.0` |
| `utf8parse` | `0.2.2` | `Apache-2.0 OR MIT` |
| `valuable` | `0.1.1` | `MIT` |
| `version_check` | `0.9.5` | `MIT/Apache-2.0` |
| `walkdir` | `2.5.1` | `Unlicense/MIT` |
| `winapi-util` | `0.1.11` | `Unlicense OR MIT` |
| `windows` | `0.62.2` | `MIT OR Apache-2.0` |
| `windows-collections` | `0.3.2` | `MIT OR Apache-2.0` |
| `windows-core` | `0.62.2` | `MIT OR Apache-2.0` |
| `windows-future` | `0.3.2` | `MIT OR Apache-2.0` |
| `windows-implement` | `0.60.2` | `MIT OR Apache-2.0` |
| `windows-interface` | `0.59.3` | `MIT OR Apache-2.0` |
| `windows-link` | `0.2.1` | `MIT OR Apache-2.0` |
| `windows-numerics` | `0.3.1` | `MIT OR Apache-2.0` |
| `windows-result` | `0.4.1` | `MIT OR Apache-2.0` |
| `windows-strings` | `0.5.1` | `MIT OR Apache-2.0` |
| `windows-sys` | `0.61.2` | `MIT OR Apache-2.0` |
| `windows-threading` | `0.2.1` | `MIT OR Apache-2.0` |
| `winnow` | `1.0.5` | `MIT` |
| `zlib-rs` | `0.6.8` | `Zlib` |

Two registry archives omit a license text despite declaring an expression. Standard SPDX license texts for the declared `r-efi 6.0.0` alternatives and the upstream `valuable 0.1.1` license are included in the bundle. This directory is a notice bundle, not a substitute for checking each package's source and terms.
