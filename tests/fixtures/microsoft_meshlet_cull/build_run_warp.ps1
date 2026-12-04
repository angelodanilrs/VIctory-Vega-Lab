param(
    [string]$OutputDirectory = (Join-Path $env:LOCALAPPDATA 'VIctory\cache\phase83-meshlet-warp'),
    [int]$MeshletCount = 2,
    [ValidateSet('fixture','empty','all-visible','partial','all-culled','cone','translated','camera-behind')]
    [string]$Scene = 'fixture'
)
$ErrorActionPreference = 'Stop'

$sourceDir = $PSScriptRoot
$buildDir = Join-Path $env:TEMP 'victory-phase832-meshlet-warp-build'
New-Item -ItemType Directory -Force -Path $buildDir,$OutputDirectory | Out-Null

$kitsRoot = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
$dxc = Get-ChildItem $kitsRoot -Directory | Sort-Object Name -Descending |
    ForEach-Object { Join-Path $_.FullName 'x64\dxc.exe' } |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $dxc) { throw "DXC was not found below $kitsRoot" }

if ($MeshletCount -gt 2 -or $Scene -ne 'fixture') { $amplificationShader = 'MeshletASReference.hlsl' }
else { $amplificationShader = 'MeshletAS.hlsl' }
foreach ($shader in @(
    @{ File=$amplificationShader; Profile='as_6_5'; Output='MeshletAS.dxil' },
    @{ File='MeshletMS.hlsl'; Profile='ms_6_5'; Output='MeshletMS.dxil' },
    @{ File='MeshletPS.hlsl'; Profile='ps_6_5'; Output='MeshletPS.dxil' }
)) {
    $args = @('-nologo','-T',$shader.Profile,'-E','main','-I',$sourceDir,'-Fo',(Join-Path $buildDir $shader.Output),(Join-Path $sourceDir $shader.File))
    & $dxc @args
    if ($LASTEXITCODE -ne 0) { throw "DXC failed for $($shader.File) with exit code $LASTEXITCODE" }
}

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (-not (Test-Path $vswhere)) { throw "Visual Studio locator was not found: $vswhere" }
$vs = & $vswhere -latest -products '*' -property installationPath
if (-not $vs) { throw 'Visual Studio C++ Build Tools installation was not found' }
$vcvars = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
if (-not (Test-Path $vcvars)) { throw "MSVC x64 environment script is missing: $vcvars" }
$exe = Join-Path $buildDir 'warp_reference.exe'
$compiler = 'call "{0}" >nul && cl.exe /nologo /std:c++17 /EHsc /W4 /DUNICODE /D_UNICODE "{1}" /Fe:"{2}" /link d3d12.lib dxgi.lib dxguid.lib' -f $vcvars,(Join-Path $sourceDir 'warp_reference.cpp'),$exe
& cmd.exe /d /s /c $compiler
if ($LASTEXITCODE -ne 0) { throw "MSVC failed with exit code $LASTEXITCODE" }

& $exe $buildDir $OutputDirectory $MeshletCount $Scene
if ($LASTEXITCODE -ne 0) { throw "WARP reference harness failed with exit code $LASTEXITCODE" }
Write-Host "DXC: $dxc"
Write-Host "Executable: $exe"
Write-Host "Reference outputs: $OutputDirectory"
