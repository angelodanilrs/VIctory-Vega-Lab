$ErrorActionPreference = 'Stop'
$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
Set-Location -LiteralPath $root

function Find-Victory {
    $candidates = @(
        (Join-Path $root 'bin\victory.exe'),
        (Join-Path $root 'target\release\victory.exe'),
        (Join-Path $root 'target\debug\victory.exe')
    )
    if ($env:CARGO_TARGET_DIR) {
        $candidates += Join-Path $env:CARGO_TARGET_DIR 'release\victory.exe'
        $candidates += Join-Path $env:CARGO_TARGET_DIR 'debug\victory.exe'
    }
    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { return $candidate }
    }
    return $null
}

function Find-SourceRoot {
    if (Test-Path -LiteralPath (Join-Path $root 'Cargo.toml') -PathType Leaf) { return $root }
    $nested = Join-Path $root 'SOURCE'
    if (Test-Path -LiteralPath (Join-Path $nested 'Cargo.toml') -PathType Leaf) { return $nested }
    return $null
}

function Show-Hardware {
    Write-Host "`nHardware detected by Windows:" -ForegroundColor Cyan
    try {
        $cpu = Get-CimInstance Win32_Processor | Select-Object -First 1 -ExpandProperty Name
        Write-Host "CPU: $cpu"
    } catch { Write-Host 'CPU: Windows did not return a processor name.' }
    try {
        $gpus = @(Get-CimInstance Win32_VideoController)
        if ($gpus.Count -eq 0) { Write-Host 'GPU: Windows did not return an adapter.' }
        foreach ($gpu in $gpus) {
            $id = if ($gpu.PNPDeviceID -match 'VEN_([0-9A-Fa-f]{4})&DEV_([0-9A-Fa-f]{4})') { "$($Matches[1]):$($Matches[2])" } else { 'PCI ID unavailable' }
            Write-Host "GPU: $($gpu.Name) [$id]"
        }
    } catch { Write-Host 'GPU: Windows adapter query failed.' }
}

function Invoke-Victory([string]$exe, [string[]]$arguments) {
    Write-Host "`n> `"$exe`" $($arguments -join ' ')" -ForegroundColor DarkGray
    & $exe @arguments
    Write-Host "`nExit code: $LASTEXITCODE"
}

function Invoke-Fixture([string]$backend) {
    $cargo = Get-Command cargo.exe -ErrorAction SilentlyContinue
    if (-not $cargo) { Write-Host 'Source fixture tests need Rust/Cargo and the MSVC C++ build tools. See docs\BUILD_AND_RUN.md.' -ForegroundColor Yellow; return }
    $sourceRoot = Find-SourceRoot
    if (-not $sourceRoot) { Write-Host 'Source fixture tests need the included SOURCE tree or a source checkout. No test was started.' -ForegroundColor Yellow; return }
    $previousBackend = $env:PHASE1025_BACKEND
    $previousIncremental = $env:CARGO_INCREMENTAL
    $previousTarget = $env:CARGO_TARGET_DIR
    if (-not $env:CARGO_TARGET_DIR -and $env:LOCALAPPDATA) {
        $env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'VIctory-Vega-Lab\cargo-target'
    }
    $env:PHASE1025_BACKEND = $backend
    $env:CARGO_INCREMENTAL = '0'
    try {
        Push-Location -LiteralPath $sourceRoot
        try {
            & $cargo.Source test --offline --locked --features diagnostics -p victory-hle --test mesh_application_indexed_fixture application_owned_indexed_mesh_fixture_matches_reference -- --exact --nocapture
            $result = $LASTEXITCODE
            Write-Host "`nFixture test exit code: $result"
            if ($backend -eq 'vega_compute_draw' -and $result -ne 0) {
                Write-Host 'The Vega test did not pass. It requires physical adapter 1002:1638 and never substitutes WARP.' -ForegroundColor Yellow
            }
        } finally { Pop-Location }
    } finally {
        if ($null -eq $previousBackend) { Remove-Item Env:PHASE1025_BACKEND -ErrorAction SilentlyContinue } else { $env:PHASE1025_BACKEND = $previousBackend }
        if ($null -eq $previousIncremental) { Remove-Item Env:CARGO_INCREMENTAL -ErrorAction SilentlyContinue } else { $env:CARGO_INCREMENTAL = $previousIncremental }
        if ($null -eq $previousTarget) { Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue } else { $env:CARGO_TARGET_DIR = $previousTarget }
    }
}

$exe = Find-Victory
Clear-Host
Write-Host 'VIctory-Vega-Lab' -ForegroundColor Green
Write-Host 'Developed and maintained by Angelo.'
Write-Host 'Native runtime behavior is the default. Vega fallback is experimental and opt-in.'
Show-Hardware
if ($exe) {
    Write-Host "`nD3D12 capability report:" -ForegroundColor Cyan
    Invoke-Victory $exe @('diagnose')
} else {
    Write-Host "`nCompiled victory.exe was not found. See docs\BUILD_AND_RUN.md."
}
Read-Host 'Press Enter to open the menu' | Out-Null

while ($true) {
    Clear-Host
    Write-Host 'VIctory-Vega-Lab' -ForegroundColor Green
    Write-Host 'Native runtime behavior is the default. Vega fallback is experimental and opt-in.'
    Write-Host ''
    Write-Host '1. Refresh hardware detection and D3D12 diagnostics'
    Write-Host '2. Run D3D12 capability diagnostics'
    Write-Host '3. Run an authorized executable (native default / explicit Vega opt-in)'
    Write-Host '4. Run repository WARP reference fixture (source tests)'
    Write-Host '5. Run repository physical Vega fixture (source tests)'
    Write-Host '6. Show application support status'
    Write-Host '0. Exit'
    $choice = Read-Host "`nChoose"
    if ($null -eq $choice) { return }
    $choice = $choice.Trim()
    if (-not $choice) { return }
    $exe = Find-Victory
    switch ($choice) {
        '1' {
            Show-Hardware
            if ($exe) { Invoke-Victory $exe @('diagnose') }
            else { Write-Host 'Compiled victory.exe was not found.' -ForegroundColor Yellow }
            Read-Host 'Press Enter to continue' | Out-Null
        }
        '2' {
            if ($exe) { Invoke-Victory $exe @('diagnose') }
            else { Write-Host 'Compiled victory.exe not found. Build from docs\BUILD_AND_RUN.md or place a reviewed package in bin\.' -ForegroundColor Yellow }
            Read-Host 'Press Enter to continue' | Out-Null
        }
        '3' {
            if (-not $exe) { Write-Host 'Compiled victory.exe not found. See docs\BUILD_AND_RUN.md.' -ForegroundColor Yellow; Read-Host 'Press Enter to continue' | Out-Null; continue }
            $app = Read-Host 'Full path to an executable you are authorized to run'
            if (-not (Test-Path -LiteralPath $app -PathType Leaf)) { Write-Host 'That file was not found. No application was started.' -ForegroundColor Yellow; Read-Host 'Press Enter to continue' | Out-Null; continue }
            Write-Host '1. Native (default)'
            Write-Host '2. Explicit experimental Vega Compute-to-Draw opt-in for registered contracts only'
            $backendChoice = Read-Host 'Backend choice'
            $oldBackend = $env:VICTORY_EXPERIMENTAL_MESH_BACKEND
            try {
                if ($backendChoice -eq '2') { $env:VICTORY_EXPERIMENTAL_MESH_BACKEND = 'compute_draw' }
                else { Remove-Item Env:VICTORY_EXPERIMENTAL_MESH_BACKEND -ErrorAction SilentlyContinue }
                Invoke-Victory $exe @('run', $app, '--execute')
            } finally {
                if ($null -eq $oldBackend) { Remove-Item Env:VICTORY_EXPERIMENTAL_MESH_BACKEND -ErrorAction SilentlyContinue } else { $env:VICTORY_EXPERIMENTAL_MESH_BACKEND = $oldBackend }
            }
            Read-Host 'Press Enter to continue' | Out-Null
        }
        '4' { Invoke-Fixture 'native_warp'; Read-Host 'Press Enter to continue' | Out-Null }
        '5' { Invoke-Fixture 'vega_compute_draw'; Read-Host 'Press Enter to continue' | Out-Null }
        '6' {
            Write-Host 'No third-party application is currently registered as compatible.' -ForegroundColor Yellow
            Write-Host 'Only exact repository-authored shader/resource contracts listed in docs\COMPATIBILITY_MATRIX.md are validated.'
            Write-Host 'Unknown workloads are rejected; native behavior remains the default.'
            Read-Host 'Press Enter to continue' | Out-Null
        }
        '0' { return }
        default { Write-Host 'Unknown menu choice.' -ForegroundColor Yellow; Start-Sleep -Seconds 1 }
    }
}