param(
    [string]$CaptureDirectory = (Join-Path $env:LOCALAPPDATA 'VIctory\cache\phase83-meshlet-warp'),
    [string]$OutputDirectory = (Join-Path $env:LOCALAPPDATA 'VIctory\cache\phase834-meshlet-vega-draw'),
    [ValidateSet('serial','parallel','adaptive')]
    [string]$GeometryMode = 'adaptive'
)
$ErrorActionPreference = 'Stop'

$sourceDir = $PSScriptRoot
$buildDir = Join-Path $env:TEMP 'victory-phase834-vega-draw-build'
New-Item -ItemType Directory -Force -Path $buildDir,$OutputDirectory | Out-Null
foreach ($name in @('vertices.bin','meshlets.bin','unique_indices.bin','primitive_indices.bin','cull_data.bin','mesh_info.bin','constants.bin','instance.bin','visible_meshlets.bin','reference.rgba','result.txt')) {
    if (-not (Test-Path -LiteralPath (Join-Path $CaptureDirectory $name))) { throw "Required Phase 8.3.2 WARP capture input is missing: $name in $CaptureDirectory" }
}

$kitsRoot = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
$dxc = Get-ChildItem $kitsRoot -Directory | Sort-Object Name -Descending |
    ForEach-Object { Join-Path $_.FullName 'x64\dxc.exe' } |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $dxc) { throw "DXC was not found below $kitsRoot" }
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (-not (Test-Path $vswhere)) { throw "Visual Studio locator was not found: $vswhere" }
$vs = & $vswhere -latest -products '*' -property installationPath
if (-not $vs) { throw 'Visual Studio C++ Build Tools installation was not found' }
$vcvars = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
if (-not (Test-Path $vcvars)) { throw "MSVC x64 environment script is missing: $vcvars" }
$exe = Join-Path $buildDir 'vega_draw.exe'
$compiler = 'call "{0}" >nul && cl.exe /nologo /std:c++17 /EHsc /W4 /DUNICODE /D_UNICODE "{1}" /Fe:"{2}" /link d3d12.lib dxgi.lib dxguid.lib' -f $vcvars,(Join-Path $sourceDir 'vega_draw.cpp'),$exe
& cmd.exe /d /s /c $compiler
if ($LASTEXITCODE -ne 0) { throw "MSVC failed with exit code $LASTEXITCODE" }

& $exe $dxc $sourceDir $CaptureDirectory $OutputDirectory $GeometryMode
if ($LASTEXITCODE -ne 0) { throw "Vega compute-to-draw harness failed with exit code $LASTEXITCODE" }
Write-Host "Executable: $exe"
Write-Host "DXC: $dxc"
Write-Host "WARP reference: $CaptureDirectory"
Write-Host "Vega outputs: $OutputDirectory"
