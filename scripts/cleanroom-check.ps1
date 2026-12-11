<#
.SYNOPSIS
  Clean-room denylist guard (SPEC R-CR-02, R-LIC-04).

.DESCRIPTION
  Scans every tracked file, plus untracked files that are not git-ignored, for
  case-insensitive matches of the denylist patterns below. Reports each hit as
  file:line and exits 1 if any hit is found, 0 otherwise. This script itself is
  excluded from the scan because it necessarily contains the patterns.
#>
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$self = 'scripts/cleanroom-check.ps1'

# Case-insensitive .NET regular expressions.
$bs = [string][char]92            # a single backslash
$bsEsc = $bs + $bs                # regex-escaped backslash
$sep = '[/' + $bsEsc + ']'        # either path separator
$patterns = @(
    @{ Name = 'denylisted name';            Regex = 'redacted-name' },
    @{ Name = 'denylisted name';            Regex = 'redacted-name' },
    # Any path reference to a "<backslash>re<backslash>" directory (forbidden
    # reference-material tree). Built from [char]92 so the pattern survives any
    # tool that rewrites backslashes.
    @{ Name = 'forbidden path (bs-re-bs)';   Regex = ($bsEsc + 're' + $bsEsc) },
    # Forward-slash or mixed form rooted in a user profile, e.g. Users/<name>/re/
    @{ Name = 'forbidden path (Users/*/re)'; Regex = ($sep + 'Users' + $sep + '[^/' + $bsEsc + '\s]+' + $sep + 're(' + $sep + '|$|[^A-Za-z0-9_.-])') }
)

Push-Location $repoRoot
try {
    $files = & git ls-files --cached --others --exclude-standard -z
    if ($LASTEXITCODE -ne 0) { throw 'git ls-files failed' }
} finally {
    Pop-Location
}
$fileList = ($files -join '') -split "`0" | Where-Object { $_ -ne '' } | Sort-Object -Unique

$hits = New-Object System.Collections.Generic.List[string]
$options = [System.Text.RegularExpressions.RegexOptions]::IgnoreCase
$compiled = $patterns | ForEach-Object {
    @{ Name = $_.Name; Re = New-Object System.Text.RegularExpressions.Regex($_.Regex, $options) }
}

foreach ($rel in $fileList) {
    if ($rel -eq $self) { continue }
    $full = Join-Path $repoRoot $rel
    if (-not (Test-Path -LiteralPath $full -PathType Leaf)) { continue }

    # File names are checked too.
    foreach ($p in $compiled) {
        if ($p.Re.IsMatch($rel)) { $hits.Add("${rel}:0: $($p.Name) in file path") }
    }

    $bytes = [System.IO.File]::ReadAllBytes($full)
    if ($bytes.Length -eq 0) { continue }
    # Decode as UTF-8 (lossy for binary files, which is fine for ASCII patterns).
    $text = [System.Text.Encoding]::UTF8.GetString($bytes)
    $lines = $text -split "`r?`n"
    for ($i = 0; $i -lt $lines.Length; $i++) {
        foreach ($p in $compiled) {
            if ($p.Re.IsMatch($lines[$i])) {
                $hits.Add("${rel}:$($i + 1): $($p.Name)")
            }
        }
    }
}

if ($hits.Count -gt 0) {
    Write-Host "cleanroom-check: FAILED ($($hits.Count) hit(s))" -ForegroundColor Red
    foreach ($h in $hits) { Write-Host "  $h" }
    exit 1
}
Write-Host "cleanroom-check: OK ($($fileList.Count) files scanned)" -ForegroundColor Green
exit 0
