# Synthetic Vega Compute-to-Draw Test

This standalone Windows SDK test writes three fixed triangle vertices with a D3D12 Compute Shader, transitions the result to a vertex buffer, draws it with conventional VS/PS stages, reads back both generated data and an offscreen render target, then checks known values/pixels. It is not a port of a VIctory workload.

Build from an MSVC Developer PowerShell:

```powershell
cl /nologo /std:c++17 /EHsc /W4 /DUNICODE /D_UNICODE main.cpp /link d3d12.lib dxgi.lib d3dcompiler.lib dxguid.lib
.\main.exe
```

The program selects an enumerated D3D12 adapter with PCI vendor/device `1002:1638`, reports all matching adapter LUIDs, and explicitly checks that D3D12 Mesh Shader support is *not* required by or used in the test. It exits nonzero if no matching hardware adapter can create a D3D12 device or a correctness check fails.
