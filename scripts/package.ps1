<#
.SYNOPSIS
  Build a native desktop release with its license notices (SPEC R-LIC-02).
  Requires cargo-about 0.9.3. Use -Offline only with a populated Cargo cache.
#>
[CmdletBinding()]
param(
    [string]$Destination = 'target/package-rizzdaw',
    [switch]$Offline,
    [switch]$NoticesOnly
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Push-Location $root
try {
    $hostLine = rustc -vV | Where-Object { $_ -like 'host: *' }
    if ($LASTEXITCODE -ne 0 -or !$hostLine) { throw 'Cannot determine Rust host' }
    $triple = $hostLine.Substring(6)
    if ($triple -notin 'x86_64-pc-windows-msvc','x86_64-unknown-linux-gnu') {
        throw "No verified packaging recipe for $triple"
    }
    if (Test-Path -LiteralPath $Destination) { throw "Choose a new destination: $Destination" }
    $dest = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
    $targetDir = Join-Path $root 'target'
    $tmp = Join-Path $targetDir ([guid]::NewGuid().ToString())
    New-Item -ItemType Directory -Path $tmp -Force | Out-Null
    try {
        $flags = @('--locked','--target',$triple)
        if ($Offline) { $flags += '--offline' }
        $notice = Join-Path $tmp 'THIRD_PARTY_LICENSES.md'
        & cargo about generate @flags --fail --workspace --output-file $notice scripts/notices.hbs
        if ($LASTEXITCODE -ne 0) { throw 'Failed to generate third-party notices' }
        $utf8 = New-Object System.Text.UTF8Encoding($false)
        $text = [IO.File]::ReadAllText($notice, $utf8)
        foreach ($crate in 'egui', 'symphonia', 'midir', 'midly') {
            if ($text -notmatch "\b$crate [0-9]") {
                throw "Missing dependency in third-party notices: $crate"
            }
        }
        $text += "`n## Bundled assets`n"
        $assets = [ordered]@{
            'Inter 4.1 (OFL-1.1)' = 'fonts/Inter-LICENSE.txt'
            'JetBrains Mono 2.304 (OFL-1.1)' = 'fonts/JetBrainsMono-OFL.txt'
            'Lucide 0.468.0 (ISC)' = 'icons/LICENSE-lucide.txt'
        }
        foreach ($name in $assets.Keys) {
            $path = Join-Path 'crates/rizz-ui/assets' $assets[$name]
            $license = [IO.File]::ReadAllText((Resolve-Path $path).Path, $utf8)
            if ([string]::IsNullOrWhiteSpace($license)) { throw "Missing notice: $name" }
            $text += "`n### $name`n`n~~~~`n$license`n~~~~`n"
        }
        [IO.File]::WriteAllText($notice, $text, $utf8)
        Copy-Item LICENSE-MIT,LICENSE-APACHE -Destination $tmp
        if (!$NoticesOnly) {
            & cargo build @flags --target-dir $targetDir --release -p rizzdaw -p rizzdaw-cli
            if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }
            $suffix = if ($triple -like '*windows*') { '.exe' } else { '' }
            foreach ($name in 'rizzdaw','rizzdaw-cli') {
                Copy-Item -LiteralPath (Join-Path $targetDir "$triple/release/$name$suffix") -Destination $tmp
            }
            # Include the editable song and the matching action recipe. Use
            # tracked inputs only: a developer may have local renders or edits.
            $guideDir = New-Item -ItemType Directory -Path (Join-Path $tmp 'docs')
            Copy-Item -LiteralPath 'docs/agent-guide.md','docs/mcp.md','docs/pulse.md','docs/pulse-design.md' -Destination $guideDir.FullName
            Copy-Item -LiteralPath 'docs/link.md','docs/link-design.md' -Destination $guideDir.FullName
            Copy-Item -LiteralPath 'docs/signal.md','docs/studio.md','docs/flow.md','docs/workspace.md' -Destination $guideDir.FullName
            Copy-Item -LiteralPath 'docs/compose.md','docs/performance.md','docs/sound.md','docs/inspire.md','docs/vst3.md' -Destination $guideDir.FullName
            Copy-Item -Path 'docs/sound-*.md','docs/inspire-*.md','docs/mastering.md' -Destination $guideDir.FullName
            $tools = New-Item -ItemType Directory -Path (Join-Path $tmp 'scripts')
            Copy-Item -LiteralPath 'scripts/rizz-mcp.py' -Destination $tools.FullName
            $shots = New-Item -ItemType Directory -Path (Join-Path $guideDir.FullName 'screenshots')
            # Ship exactly the screenshots the packaged guides reference, no more.
            $referenced = @{}
            foreach ($md in Get-ChildItem -LiteralPath $guideDir.FullName -Filter '*.md') {
                foreach ($m in [regex]::Matches([IO.File]::ReadAllText($md.FullName), 'screenshots/[A-Za-z0-9-]+\.png')) {
                    $referenced[$m.Value] = $true
                }
            }
            foreach ($rel in $referenced.Keys) {
                $src = Join-Path 'docs' $rel.Replace('/', [IO.Path]::DirectorySeparatorChar)
                if (!(Test-Path -LiteralPath $src)) { throw "Guide references missing screenshot: $rel" }
                Copy-Item -LiteralPath $src -Destination $shots.FullName
            }
            $demoDir = New-Item -ItemType Directory -Path (Join-Path $tmp 'examples/afterglow') -Force
            Copy-Item -LiteralPath 'examples/glass-ferry.json' -Destination (Join-Path $tmp 'examples')
            # Include the curated catalog, not local renders or cache files.
            $factory = @(git ls-files -- examples/factory)
            if ($LASTEXITCODE -ne 0 -or $factory -notcontains 'examples/factory/catalog.json') { throw 'Missing factory catalog' }
            foreach ($rel in $factory) {
                $entry = Join-Path $tmp $rel
                [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($entry))
                Copy-Item -LiteralPath $rel -Destination $entry
            }
            foreach ($file in 'Afterglow-Mix.rizz.json','moonrise.recipe.json','radio-walk.recipe.json','side-street.rack.json','break.wav','sub.wav','chords.wav','glass.wav') {
                Copy-Item -LiteralPath (Join-Path 'examples/afterglow' $file) -Destination $demoDir.FullName
            }
            # Night Market: the flagship listening-tour project. Ship the project,
            # its README and the 38 WAVs; the compose script is a development input.
            $nightDir = New-Item -ItemType Directory -Path (Join-Path $tmp 'examples/night-market') -Force
            Copy-Item -LiteralPath 'examples/night-market/Night Market.rizz.json','examples/night-market/README.md' -Destination $nightDir.FullName
            Copy-Item -Path (Join-Path 'examples/night-market' '*.wav') -Destination $nightDir.FullName
            $nightWavs = (Get-ChildItem -LiteralPath $nightDir.FullName -Filter '*.wav').Count
            if ($nightWavs -ne 38) { throw "Night Market package incomplete: $nightWavs of 38 WAVs" }
        }
        [IO.Directory]::Move($tmp, $dest)
        Write-Host "Output: $dest ($triple)"
    } finally {
        if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force }
    }
} finally {
    Pop-Location
}
