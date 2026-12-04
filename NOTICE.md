# Notices

## Modification notice

This edition modifies the upstream VIctory source. Angelo's Vega-specific changes and maintenance are reflected in this public source tree through 2026-12-04. The modified project is distributed under GPL-3.0-or-later; see [LICENSE](LICENSE).

## Upstream source

This edition is based on the open-source VIctory source tree at commit `fecc7a3`. The selected branch history identifies RAZDA4A XEN as the upstream commit author. Original upstream authorship and source copyright remain with their respective authors; this project does not claim to have created the original runtime.

Angelo is credited for the Vega-specific modifications, experimental compatibility backend, testing, and maintenance of this edition.

## Main project license

The project source is distributed under GPL-3.0-or-later. Preserve the accompanying `LICENSE` file and any source-level copyright or license notices. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for components with separate terms.

## Third-party source and documents

- Microsoft Meshlet Culling sample fixture: MIT, copyright Microsoft. Its complete `LICENSE` and per-file notices remain under `tests/fixtures/microsoft_meshlet_cull/`.
- Mesa/ACO GFX10 opcode-name table: based on Mesa tag `mesa-22.3.0`; its source-file notice attributes the table to Valve Corporation under the MIT license. The notice remains in `crates/victory-shader/src/gfx10/opcodes.rs`.
- AMD texture-layout implementation: the source file retains AMD’s MIT copyright and SPDX notice.
- The AMD FidelityFX SDK license document is retained under `third_party/`. No FidelityFX SDK binary or proprietary SDK package is included in this source snapshot. The SDK document’s binary-only redistribution terms are not permission to redistribute SDK source or binaries.
- Cargo registry dependencies and their declared license expressions are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). They are fetched from their package sources and are not vendored here.

This notice summarizes source-tree findings; it does not replace the license text or each dependency’s own license.
