<#
.SYNOPSIS
  Build a native desktop release with its license notices (SPEC R-LIC-02).
  Requires cargo-about 0.9.3. Use -Offline only with a populated Cargo cache.

.PACKAGING ARRANGEMENT (explicit, reproducible)
  Every file in the output is produced by this script from the pinned source
  tree — no manual post-package additions. In particular READ-ME-FIRST.md is
  rendered here from scripts/package-readme.md with the revision, tree hash
  and commit date of the packaged pin (never the wall-clock build date), so
  rebuilding the same pin reproduces the same document byte-for-byte. The
  strict release audit treats the file as intentional package content.
#>
[CmdletBinding()]
param(
    [string]$Destination = 'target/package-rizzdaw',
    [string]$Variant = 'evaluation',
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
        # The Rune desktop is an independent workspace: cargo-about --workspace
        # cannot see its graph, so its notices are generated separately with
        # the clipboard-chain BSL-1.0 crates (owner-approved 2026-12-17).
        $runeNotice = Join-Path $tmp 'THIRD_PARTY_LICENSES_RUNE.md'
        Push-Location (Join-Path $root 'experimental/rune')
        try {
            # Release Engineering's reviewed generation inputs (pin 3610ffc5):
            # rune-about.toml clarifies the workspace-inherited MIT licensing so
            # the Anomaly attribution survives, and the matching template renders
            # the per-crate rows the verifier requires.
            & cargo about generate --locked --fail --output-file $runeNotice (Join-Path $root 'docs/handoff/rune-notices.hbs')
            if ($LASTEXITCODE -ne 0) { throw 'Failed to generate Rune third-party notices' }
        } finally {
            Pop-Location
        }
        $runeText = [IO.File]::ReadAllText($runeNotice, $utf8)
        foreach ($crate in 'clipboard-win', 'error-code', 'midir') {
            if ($runeText -notmatch "\b$crate [0-9]") {
                throw "Missing dependency in Rune third-party notices: $crate"
            }
        }
        if ($runeText -notmatch 'Boost Software License') {
            throw 'Rune notices missing the full BSL-1.0 license text'
        }
        # 0.9.2 MIDI I/O path (CR-draft-092-release): midir 0.11.2 must carry
        # its MIT grant and the Reisert/RtMidi copyright, not just a crate row.
        if ($runeText -notmatch 'midir 0\.') {
            throw 'Rune notices missing the midir dependency row'
        }
        if ($runeText -notmatch 'Patrick Reisert') {
            throw 'Rune notices missing the midir MIT copyright attribution'
        }
        Copy-Item LICENSE-MIT,LICENSE-APACHE -Destination $tmp
        # READ-ME-FIRST.md is intentional package content, rendered from the
        # source-controlled template with the pin's own provenance. The commit
        # date (not the build date) keeps the output reproducible per pin.
        $readmeTemplate = Join-Path $root 'scripts/package-readme.md'
        if (!(Test-Path -LiteralPath $readmeTemplate)) { throw 'Missing scripts/package-readme.md template' }
        $readme = [IO.File]::ReadAllText($readmeTemplate, $utf8)
        $revision = (& git rev-parse HEAD 2>$null)
        $tree = (& git rev-parse 'HEAD^{tree}' 2>$null)
        $commitDate = (& git show -s --format='%cI' HEAD 2>$null)
        # The checkout-local branch name is deliberately not rendered: it
        # differs between attached and detached worktrees for identical source,
        # which broke byte-reproducibility across verifier checkouts. Revision,
        # tree, commit date and variant already pin the build completely.
        if (!$revision -or !$tree -or !$commitDate) { throw 'Cannot establish git provenance for READ-ME-FIRST.md' }
        $readme = $readme.Replace('@REVISION@', $revision).Replace('@TREE@', $tree).Replace('@DATE@', $commitDate).Replace('@VARIANT@', $Variant)
        if ($readme -match '@[A-Z]+@') { throw 'Unrendered placeholder remains in READ-ME-FIRST.md' }
        [IO.File]::WriteAllText((Join-Path $tmp 'READ-ME-FIRST.md'), $readme, $utf8)
        # The independent verifier Release Engineering wrote for exactly this
        # package layout (pin 3610ffc5): root licenses, BSL-1.0 rows and full
        # text, and the Anomaly MIT attribution for every Rune workspace crate.
        # Packaging fails rather than shipping notices QA cannot certify.
        & python (Join-Path $root 'docs/handoff/check_rune_notices.py') $tmp
        if ($LASTEXITCODE -ne 0) { throw 'Rune notices failed the independent verification checks' }
        if (!$NoticesOnly) {
            & cargo build @flags --target-dir $targetDir --release -p rizzdaw -p rizzdaw-cli
            if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }
            # The Rune desktop is the 0.9.2 shipping frontend. It lives in its
            # own workspace under experimental/rune. Build it locked into a
            # dedicated target dir and copy from exactly that output, so a
            # caller's CARGO_TARGET_DIR or stale default target cannot leak in.
            $runeTarget = Join-Path $targetDir 'rune-package'
            $runeFlags = @('--locked','--target',$triple,'--release','--manifest-path',(Join-Path $root 'experimental/rune/Cargo.toml'),'--bin','studio','--target-dir',$runeTarget)
            if ($Offline) { $runeFlags += '--offline' }
            & cargo build @runeFlags
            if ($LASTEXITCODE -ne 0) { throw 'Rune studio release build failed' }
            $suffix = if ($triple -like '*windows*') { '.exe' } else { '' }
            foreach ($name in 'rizzdaw','rizzdaw-cli') {
                Copy-Item -LiteralPath (Join-Path $targetDir "$triple/release/$name$suffix") -Destination $tmp
            }
            Copy-Item -LiteralPath (Join-Path $runeTarget "$triple/release/studio$suffix") -Destination $tmp
            # Include the editable song and the matching action recipe. Use
            # tracked inputs only: a developer may have local renders or edits.
            $guideDir = New-Item -ItemType Directory -Path (Join-Path $tmp 'docs')
            Copy-Item -LiteralPath 'docs/agent-guide.md','docs/mcp.md','docs/pulse.md','docs/pulse-design.md' -Destination $guideDir.FullName
            Copy-Item -LiteralPath 'docs/link.md','docs/link-design.md' -Destination $guideDir.FullName
            Copy-Item -LiteralPath 'docs/signal.md','docs/studio.md','docs/flow.md','docs/workspace.md' -Destination $guideDir.FullName
            Copy-Item -LiteralPath 'docs/compose.md','docs/performance.md','docs/sound.md','docs/inspire.md','docs/vst3.md' -Destination $guideDir.FullName
            Copy-Item -Path 'docs/sound-*.md','docs/inspire-*.md','docs/mastering.md' -Destination $guideDir.FullName
            # 0.9.2 offline guides (carried CR-091-package structure): the guides linked from the
            # shipped documentation must resolve inside the package.
            Copy-Item -LiteralPath 'docs/agent-modulation.md','docs/agent-sound-design.md','docs/first-run.md','docs/flow-automation.md' -Destination $guideDir.FullName
            Copy-Item -LiteralPath 'docs/forge.md','docs/forge-design.md','docs/forge-playback.md','docs/forge-warp-quality.md' -Destination $guideDir.FullName
            Copy-Item -LiteralPath 'docs/listen.md','docs/listen-design.md','docs/modulation.md','docs/modulation-design.md' -Destination $guideDir.FullName
            Copy-Item -LiteralPath 'docs/routing.md','docs/styles.md' -Destination $guideDir.FullName
            $schemaDir = New-Item -ItemType Directory -Path (Join-Path $guideDir.FullName 'schema')
            Copy-Item -LiteralPath 'docs/schema/forge-patch.schema.json','docs/schema/listen.schema.json','docs/schema/modulators.schema.json' -Destination $schemaDir.FullName
            Copy-Item -LiteralPath 'docs/schema/style.schema.json','docs/schema/rizz-preset-v1.schema.json','docs/schema/rizz-project-v1.schema.json' -Destination $schemaDir.FullName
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
            # Include the curated catalog, not local renders, cache files or
            # the development-only generators that produced it.
            $factory = @(git ls-files -- examples/factory | Where-Object { $_ -notlike '*.py' })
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
            # 0.9.2 examples (carried CR-091-package structure): the Forge recipe and the two
            # directory style packs the CLI documentation exercises.
            $forgeDir = New-Item -ItemType Directory -Path (Join-Path $tmp 'examples/forge') -Force
            Copy-Item -LiteralPath 'examples/forge/prism-relay.recipe.json' -Destination $forgeDir.FullName
            foreach ($pack in 'minimal','dubstep') {
                $packDir = New-Item -ItemType Directory -Path (Join-Path $tmp "examples/styles/$pack") -Force
                Copy-Item -LiteralPath "examples/styles/$pack/style.json" -Destination $packDir.FullName
            }
            Copy-Item -LiteralPath 'examples/styles/dubstep/README.md' -Destination (Join-Path $tmp 'examples/styles/dubstep')
        }
        # SHA-256 manifest over every shipped file, so a receiver can verify
        # the package contents exactly rather than trusting the archive.
        $rows = foreach ($file in Get-ChildItem -LiteralPath $tmp -Recurse -File) {
            $rel = $file.FullName.Substring($tmp.Length + 1).Replace([IO.Path]::DirectorySeparatorChar, '/')
            if ($rel -eq 'SHA256SUMS.txt') { continue }
            $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
            "$hash  $rel"
        }
        [IO.File]::WriteAllLines((Join-Path $tmp 'SHA256SUMS.txt'), [string[]]$rows, $utf8)
        # License-notice compliance gate (Release Engineering's verifier, pin
        # 3610ffc5): the staged package must carry the full BSL-1.0 text and the
        # Anomaly-copyright Rune MIT crate rows before it may ship at all.
        & python (Join-Path $root 'docs/handoff/check_rune_notices.py') $tmp
        if ($LASTEXITCODE -ne 0) { throw 'Rune license notices failed verification — see check output above' }
        [IO.Directory]::Move($tmp, $dest)
        Write-Host "Output: $dest ($triple)"
    } finally {
        if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force }
    }
} finally {
    Pop-Location
}
