# Known limitations

- Registrations cover only exact repository-authored fixtures. There is no general console Mesh Shader translator or universal Mesh Shader fallback.
- Amplification Shaders are unsupported by the fallback.
- Unknown or modified shader identities, new descriptors, different buffer layouts, unsupported pipeline states, dispatch dimensions, and output bounds fail closed.
- The application-owned culling fixture is bounded to two meshlets; this is not a scalable application culling implementation.
- Native Mesh Shader execution remains default and requires hardware support. Vega Compute-to-Draw is explicit opt-in and target-adapter checked.
- WARP is a correctness reference only.
- No external commercial application has a verified profile. No general application or game compatibility is claimed.
- The active profile is fixture-only. It does not authenticate a general application identity from an application manifest.
- The optional Compute-to-Draw path dynamically loads DXC from an installed x64 Windows SDK. The DXC runtime is not bundled because its own Microsoft distribution terms are separate from the project's GPL-3.0-or-later source distribution.
- Windows 11 x64 is the only package operating system validated here. Other Windows versions and GPU vendors are not qualified.
- The indexed WARP queue wait once timed out with `0xe10f`; a targeted rerun passed, but the original cause remains unexplained.
- Warning-denied all-target Clippy retains the unrelated existing lint at `gameinput.rs:2299`; see [test results](TEST_RESULTS.md).