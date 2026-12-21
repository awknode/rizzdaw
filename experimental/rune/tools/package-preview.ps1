# Build and stage a portable Windows preview of Rune Studio.
# The output folder is self-contained apart from the Windows system libraries.
[CmdletBinding()]
param(
    [string] $Output = '',
    [switch] $SkipBuild,
    [switch] $NoZip
)
$ErrorActionPreference = 'Stop'

$root = (Resolve-Path (Join-Path $PSScriptRoot '../../..')).Path
$manifest = Join-Path $root 'experimental/rune/Cargo.toml'
if ([string]::IsNullOrWhiteSpace($Output)) {
    $Output = Join-Path $root 'experimental/rune/target/rune-studio-preview-windows-x64'
}
$Output = [IO.Path]::GetFullPath($Output)
if ($Output.Length -lt 12) { throw "Refusing unsafe output path: $Output" }

if (-not $SkipBuild) {
    & cargo build --release --locked --manifest-path $manifest --bin studio
    if ($LASTEXITCODE -ne 0) { throw "cargo build returned $LASTEXITCODE" }
}

$metadataJson = & cargo metadata --format-version 1 --no-deps --locked --manifest-path $manifest
if ($LASTEXITCODE -ne 0) { throw "cargo metadata returned $LASTEXITCODE" }
$metadata = $metadataJson | ConvertFrom-Json
$exe = Join-Path $metadata.target_directory 'release/studio.exe'
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
    throw "Missing release Studio binary: $exe"
}

$sourceProject = Get-Item -LiteralPath (Join-Path $root 'examples/night-market/Night Market.rizz.json')
if (Test-Path -LiteralPath $Output) { Remove-Item -LiteralPath $Output -Recurse -Force }
$demo = Join-Path $Output 'demo/Night Market'
New-Item -ItemType Directory -Path $demo -Force | Out-Null
Copy-Item -LiteralPath $exe -Destination (Join-Path $Output 'studio.exe')
Get-ChildItem -LiteralPath $sourceProject.Directory.FullName -File |
    Where-Object { $_.Extension -eq '.wav' -or $_.Name -eq $sourceProject.Name } |
    Copy-Item -Destination $demo

$launcher = @'
@echo off
setlocal
set "RIZZ_PROJECT=%~dp0demo\Night Market\Night Market.rizz.json"
if not defined RIZZ_AUDIO set "RIZZ_AUDIO=1"
"%~dp0studio.exe" %*
set "CODE=%ERRORLEVEL%"
if not "%CODE%"=="0" (
  echo Rune Studio exited with code %CODE%.
  pause
)
exit /b %CODE%
'@
Set-Content -LiteralPath (Join-Path $Output 'Rune Studio Preview.cmd') -Value $launcher -Encoding ASCII

$readme = @'
# RizzDAW / Rune portable preview

Double-click `Rune Studio Preview.cmd`, or run it from a terminal. The launcher
points Studio at the bundled, writable Night Market demo in `demo/Night Market`
and enables the hardware audio device by default.

Useful overrides before launching:

```cmd
set RIZZ_AUDIO=0      rem use the silent null driver
set RIZZ_PROJECT=...  rem open another .rizz.json project
```

The bundled demo project is disposable. Save-as writes sibling `.rizz.json`
projects beside it; imported or exported media stays in the same folder unless
you choose another location. This preview is not an installer and does not
write to the registry.
'@
Set-Content -LiteralPath (Join-Path $Output 'README.md') -Value $readme -Encoding UTF8

$commit = 'unknown'
try { $commit = (& git -C $root rev-parse --short HEAD 2>$null) } catch {}
$rustc = 'unknown'
try { $rustc = (& rustc --version 2>$null) } catch {}
$built = Get-Date -Format 'yyyy-MM-ddTHH:mm:ssK'
$info = @(
    "commit=$commit",
    "built=$built",
    "rustc=$rustc",
    "binary=release studio.exe",
    'demo=examples/night-market/Night Market.rizz.json plus sibling WAV files'
)
Set-Content -LiteralPath (Join-Path $Output 'build-info.txt') -Value $info -Encoding ASCII

$zip = "$Output.zip"
if (-not $NoZip) {
    if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }
    Compress-Archive -Path (Join-Path $Output '*') -DestinationPath $zip -CompressionLevel Optimal
}

Write-Host "Portable preview folder: $Output"
if (-not $NoZip) { Write-Host "Portable preview archive: $zip" }
