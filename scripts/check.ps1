<#
.SYNOPSIS
  Full repository verification (SPEC 10.3). Exits non-zero if any step fails.

.DESCRIPTION
  Steps: cargo fmt check, cargo clippy -D warnings, cargo test (workspace),
  cargo deny check licenses bans advisories, clean-room denylist check.
  All steps run; a summary is printed at the end.
#>
[CmdletBinding()]
param()

$ErrorActionPreference = 'Continue'
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $repoRoot

# Make sure rustup-installed tools are reachable.
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if ((Test-Path $cargoBin) -and -not (($env:PATH -split ';') -contains $cargoBin)) {
    $env:PATH = "$cargoBin;$env:PATH"
}

$steps = @(
    @{ Name = 'fmt';        Cmd = { cargo fmt --all -- --check } },
    @{ Name = 'perf';       Cmd = { cargo check --locked --manifest-path benches/perf/Cargo.toml } },
    @{ Name = 'journeys';   Cmd = { cargo check --locked --manifest-path tests/journeys/Cargo.toml --features gui --tests } },
    @{ Name = 'clippy';     Cmd = { cargo clippy --workspace --all-targets -- -D warnings } },
    @{ Name = 'test';       Cmd = { cargo test --workspace } },
    @{ Name = 'test-fault'; Cmd = { cargo test -p rizz-persist --features fault-injection } },
    @{ Name = 'deny';       Cmd = { cargo deny check licenses bans advisories } },
    @{ Name = 'cleanroom';  Cmd = { & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'cleanroom-check.ps1') } }
)

$results = @()
foreach ($s in $steps) {
    Write-Host "==> $($s.Name)" -ForegroundColor Cyan
    $global:LASTEXITCODE = 0
    try {
        & $s.Cmd
        $code = $LASTEXITCODE
    } catch {
        Write-Host $_ -ForegroundColor Red
        $code = 1
    }
    if ($null -eq $code) { $code = 0 }
    $results += [pscustomobject]@{ Step = $s.Name; ExitCode = $code }
}

Write-Host ''
Write-Host 'check.ps1 summary:'
$failed = $false
foreach ($r in $results) {
    $status = if ($r.ExitCode -eq 0) { 'PASS' } else { $failed = $true; "FAIL (exit $($r.ExitCode))" }
    Write-Host ("  {0,-10} {1}" -f $r.Step, $status)
}
if ($failed) { Write-Host 'check.ps1: FAILED' -ForegroundColor Red; exit 1 }
Write-Host 'check.ps1: ALL PASSED' -ForegroundColor Green
exit 0
