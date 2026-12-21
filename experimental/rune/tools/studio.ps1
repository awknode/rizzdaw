# Open a disposable copy of one of the bundled sessions with its source audio.
[CmdletBinding()]
param(
    [ValidateSet('Night Market','Afterglow Mix','Gravity','Neon Cathedral','Paper Lanterns')]
    [string] $Song = 'Night Market',
    [switch] $Audio,
    [switch] $BuildOnly,
    [switch] $Release
)
$ErrorActionPreference = 'Stop'
$songs = @{
    'Night Market' = 'night-market/Night Market.rizz.json'
    'Afterglow Mix' = 'afterglow/Afterglow-Mix.rizz.json'
    'Gravity' = 'showcase/gravity/Gravity.rizz.json'
    'Neon Cathedral' = 'showcase/neon-cathedral/Neon Cathedral.rizz.json'
    'Paper Lanterns' = 'showcase/paper-lanterns/Paper Lanterns.rizz.json'
}
$root = (Resolve-Path (Join-Path $PSScriptRoot '../../..')).Path
$originalProject = $env:RIZZ_PROJECT
$originalAudio = $env:RIZZ_AUDIO
Push-Location $root
try {
    $manifest = 'experimental/rune/Cargo.toml'
    $profileArgs = @()
    if ($Release) { $profileArgs += '--release' }
    if ($BuildOnly) {
        & cargo build --locked @profileArgs --manifest-path $manifest --bin studio
    } else {
        $project = Get-Item -LiteralPath (Join-Path (Join-Path $root 'examples') $songs[$Song])
        $destination = Join-Path ([IO.Path]::GetTempPath()) ('Rune-Studio-' + [guid]::NewGuid())
        New-Item -ItemType Directory -Path $destination | Out-Null
        Get-ChildItem -LiteralPath $project.Directory.FullName -File |
            Where-Object { $_.Extension -eq '.wav' -or $_.Name -eq $project.Name } |
            Copy-Item -Destination $destination
        $env:RIZZ_PROJECT = Join-Path $destination $project.Name
        $env:RIZZ_AUDIO = if ($Audio) { '1' } else { '0' }
        Write-Host "Test session and exported files: $destination"
        & cargo run --locked @profileArgs --manifest-path $manifest --bin studio
    }
    if ($LASTEXITCODE -ne 0) { throw "Rune Studio returned $LASTEXITCODE" }
} finally {
    Pop-Location
    $env:RIZZ_PROJECT = $originalProject
    $env:RIZZ_AUDIO = $originalAudio
}
