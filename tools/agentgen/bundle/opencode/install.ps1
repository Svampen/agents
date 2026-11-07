# Installs the OpenCode roster as global opencode agent files (Windows PowerShell 5.1).
#  - agents\*.md are merged into <home>\.config\opencode\agents. Files that are
#    not ours (not in a previous install's manifest, or edited since -- tracked
#    by a SHA256 in the manifest) are backed up to <name>.bak-<timestamp> before
#    being overwritten; files a previous install shipped but this bundle no
#    longer does are removed if unmodified.
#  - bin\oc.ps1, bin\oc.cmd and bin\opencode-env.ps1 go to
#    %LOCALAPPDATA%\opencode-agents\bin. PATH, environment variables and your
#    $PROFILE are never modified; the script prints what to add.
#  - global.json (share off, autoupdate off, Hindsight MCP) is merged into
#    <home>\.config\opencode\opencode.json with your existing values winning,
#    after a backup (opencode.json.bak.<UTC timestamp>); skipped with
#    -NoGlobalConfig, never done to an opencode.jsonc or to a file that is not
#    plain JSON.
#  - a question-guard.js plugin left in <home>\.config\opencode\plugins by an
#    earlier bundle install is removed (the plugin was dropped in v5.30).
# `.\install.ps1 -Uninstall` removes only manifest-tracked, unmodified agent
# files plus the launcher directory.
# -HomeDir overrides $HOME (every path derives from it; for testing).

param(
    [switch]$Uninstall,
    [switch]$NoGlobalConfig,
    [string]$HomeDir = $HOME
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

$here = $PSScriptRoot
if (-not $here) { $here = Split-Path -Parent $MyInvocation.MyCommand.Path }
$src = Join-Path $here 'agents'
if ($PSBoundParameters.ContainsKey('HomeDir')) {
    if (-not [IO.Path]::IsPathRooted($HomeDir)) { $HomeDir = Join-Path (Get-Location).Path $HomeDir }
    $HomeDir = [IO.Path]::GetFullPath($HomeDir)
    $xdg = Join-Path $HomeDir '.config'
} elseif ($env:XDG_CONFIG_HOME) {
    $xdg = $env:XDG_CONFIG_HOME
} else {
    $xdg = Join-Path $HomeDir '.config'
}
$configDir = Join-Path $xdg 'opencode'
$target = Join-Path $configDir 'agents'
$manifest = Join-Path $target '.opencode-agents-manifest'
$pluginDir = Join-Path $configDir 'plugins'
$pluginFile = Join-Path $pluginDir 'question-guard.js'
if ($PSBoundParameters.ContainsKey('HomeDir')) {
    $localAppData = Join-Path $HomeDir 'AppData\Local'
} elseif ($env:LOCALAPPDATA) {
    $localAppData = $env:LOCALAPPDATA
} else {
    $localAppData = Join-Path $HomeDir 'AppData\Local'
}
$dest = Join-Path $localAppData 'opencode-agents'
$bindir = Join-Path $dest 'bin'
$marker = '.opencode-agents-install'
$skillsSrc = Join-Path $here 'skills\illustrate'
$skillsTarget = Join-Path $configDir 'skills\illustrate'
$skillMarker = '.agents-roster-install'
$ts = Get-Date -Format 'yyyyMMdd-HHmmss'
$utf8 = New-Object System.Text.UTF8Encoding($false)

function Test-Reparse([string]$path) {
    $item = Get-Item -LiteralPath $path -Force -ErrorAction SilentlyContinue
    if ($null -eq $item) { return $false }
    return (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)
}

function Test-Exists([string]$path) {
    return ((Test-Path -LiteralPath $path) -or (Test-Reparse $path))
}

function Get-Sha([string]$path) {
    return (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Read-Text([string]$path) {
    return [IO.File]::ReadAllText($path, $utf8)
}

function Write-Text([string]$path, [string]$text) {
    [IO.File]::WriteAllText($path, $text, $utf8)
}

# True if the file at $path already holds exactly the bytes of $other.
function Test-SameBytes([string]$path, [string]$other) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { return $false }
    return ((Get-Sha $path) -eq (Get-Sha $other))
}

# Parses manifest text into @{ rel = ...; sha = ... } entries (sha empty if none).
function Read-Manifest([string]$path) {
    $entries = @()
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { return $entries }
    foreach ($line in (Read-Text $path).Split("`n")) {
        $line = $line.TrimEnd("`r")
        if ($line -eq '') { continue }
        $i = $line.IndexOf("`t")
        if ($i -ge 0) {
            $entries += , @{ rel = $line.Substring($i + 1); sha = $line.Substring(0, $i); line = $line }
        } else {
            $entries += , @{ rel = $line; sha = ''; line = $line }
        }
    }
    return $entries
}

# A plain top-level "<name>.md" -- the only shape we write -- so a bad manifest
# line can't point outside $target.
function Test-ValidRel([string]$rel) {
    if ($rel -eq '' -or $rel.StartsWith('.')) { return $false }
    if ($rel.IndexOfAny(@('/', '\', ':')) -ge 0) { return $false }
    return $rel.EndsWith('.md', [StringComparison]::OrdinalIgnoreCase)
}

function Get-UniqueBak([string]$path) {
    $base = "$path.bak-$ts"
    if (-not (Test-Exists $base)) { return $base }
    $withpid = "$base-$PID"
    if (-not (Test-Exists $withpid)) { return $withpid }
    $n = 2
    while (Test-Exists "$withpid-$n") { $n++ }
    return "$withpid-$n"
}

# Edited since install: a link, no recorded checksum, or a checksum mismatch.
function Test-Edited([string]$f, [string]$sha) {
    if (Test-Reparse $f) { return $true }
    if ($sha -eq '') { return $true }
    return ((Get-Sha $f) -ne $sha)
}

# The bundled skill (skills\illustrate) lives in a folder of its own, marked so
# a re-install replaces only what this bundle put there: a folder without the
# marker is the user's and is renamed to a backup first. Other skills are never
# touched.
function Install-Skill {
    if (-not (Test-Path -LiteralPath $skillsSrc -PathType Container)) { return }
    $claudeSkill = Join-Path $HOME '.claude\skills\illustrate'
    if (Test-Path -LiteralPath $claudeSkill) {
        Write-Host "skipped skill illustrate: $claudeSkill exists (OpenCode reads ~/.claude/skills too)"
        return
    }
    if (Test-Reparse $skillsTarget) {
        [Console]::Error.WriteLine("kept (is a link, not touching): $skillsTarget")
        return
    }
    if (Test-Path -LiteralPath $skillsTarget) {
        if (Test-Path -LiteralPath (Join-Path $skillsTarget $skillMarker) -PathType Leaf) {
            Remove-Item -LiteralPath $skillsTarget -Recurse -Force
        } else {
            # Back up outside the scanned skills dir: <skills>.bak-<ts>\illustrate
            $sbakDir = Get-UniqueBak (Split-Path -Parent $skillsTarget)
            New-Item -ItemType Directory -Force -Path $sbakDir | Out-Null
            $sbak = Join-Path $sbakDir 'illustrate'
            Move-Item -LiteralPath $skillsTarget -Destination $sbak
            Write-Host "backed up existing skill folder to $sbak"
        }
    }
    New-Item -ItemType Directory -Force -Path $skillsTarget | Out-Null
    Copy-Item -Path (Join-Path $skillsSrc '*') -Destination $skillsTarget -Recurse -Force
    Write-Text (Join-Path $skillsTarget $skillMarker) ("installed " + (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ') + "`n")
    Write-Host "installed skill illustrate ($skillsTarget)"
}

function Uninstall-Skill {
    if (Test-Reparse $skillsTarget) {
        Write-Host "kept (is a link): $skillsTarget"
    } elseif (Test-Path -LiteralPath (Join-Path $skillsTarget $skillMarker) -PathType Leaf) {
        Remove-Item -LiteralPath $skillsTarget -Recurse -Force
        Write-Host "removed skill illustrate ($skillsTarget)"
    } elseif (Test-Path -LiteralPath $skillsTarget) {
        Write-Host "kept (not installed by this bundle): $skillsTarget"
    }
}

if (Test-Reparse $target) {
    [Console]::Error.WriteLine("error: $target is a link; installing here would write into that location")
    [Console]::Error.WriteLine('remove the link or copy this bundle''s agents there manually')
    exit 1
}
if (Test-Reparse $dest) {
    [Console]::Error.WriteLine("refusing to touch ${dest}: it is a link; remove it yourself if you want it gone")
    exit 1
}

# --- uninstall ---

if ($Uninstall) {
    Uninstall-Skill
    $removed = 0
    $kept = 0
    if (Test-Path -LiteralPath $manifest -PathType Leaf) {
        foreach ($e in @(Read-Manifest $manifest)) {
            $rel = $e.rel
            if (-not (Test-ValidRel $rel)) {
                [Console]::Error.WriteLine("warning: skipping unsafe manifest entry: $($e.line)")
                continue
            }
            $f = Join-Path $target $rel
            if (Test-Exists $f) {
                if (Test-Edited $f $e.sha) {
                    $kept++
                    Write-Host "kept (edited since install): $rel"
                } else {
                    Remove-Item -LiteralPath $f -Force
                    $removed++
                    Write-Host "removed: $rel"
                }
            }
        }
        Remove-Item -LiteralPath $manifest -Force
    } else {
        Write-Host "no agent manifest found at $manifest; no agent files to remove"
    }

    if (Test-Path -LiteralPath $dest) {
        if (Test-Path -LiteralPath (Join-Path $dest $marker) -PathType Leaf) {
            Remove-Item -LiteralPath $dest -Recurse -Force
            Write-Host "removed $dest"
        } else {
            [Console]::Error.WriteLine("not removing ${dest}: no $marker file, not installed by this bundle")
            exit 1
        }
    }
    # Backups (*.bak-*) are the user's files; leave them.
    Write-Host "note: the global opencode.json was not reverted (its keys may be yours); backups are $(Join-Path $configDir 'opencode.json.bak.<UTC timestamp>')"
    Write-Host "note: PATH and `$PROFILE were never modified by the installer; remove the bin directory from PATH and the opencode-env.ps1 line from `$PROFILE yourself if you added them"
    Write-Host "uninstalled: removed $removed agent file(s), kept $kept edited file(s) in $target"
    exit 0
}

# --- install / merge ---

if (-not (Test-Path -LiteralPath $src -PathType Container)) {
    [Console]::Error.WriteLine('bundle is incomplete: need agents\ next to install.ps1')
    exit 1
}
$bundleFiles = @(Get-ChildItem -LiteralPath $src -File | Where-Object { $_.Name.EndsWith('.md', [StringComparison]::OrdinalIgnoreCase) } |
    ForEach-Object { $_.Name } | Sort-Object { $_ } -CaseSensitive)
if ($bundleFiles.Count -eq 0) {
    [Console]::Error.WriteLine('bundle is incomplete: no agents\*.md')
    exit 1
}

# Launcher first (it has its own refusals), then agents.
if (Test-Exists $dest) {
    if (-not (Test-Path -LiteralPath (Join-Path $dest $marker) -PathType Leaf)) {
        [Console]::Error.WriteLine("refusing to replace ${dest}: it has no $marker file from a previous install")
        exit 1
    }
}
New-Item -ItemType Directory -Force -Path $bindir | Out-Null
$markerFile = Join-Path $dest $marker
if (-not (Test-Path -LiteralPath $markerFile -PathType Leaf)) {
    Write-Text $markerFile ("installed " + (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ') + "`n")
}
$launcherChanged = 0
foreach ($name in @('oc.ps1', 'oc.cmd', 'opencode-env.ps1')) {
    $from = Join-Path $here "bin\$name"
    if (-not (Test-Path -LiteralPath $from -PathType Leaf)) {
        [Console]::Error.WriteLine("warning: bin\$name is missing from the bundle; not installed")
        continue
    }
    $to = Join-Path $bindir $name
    if (-not (Test-SameBytes $to $from)) {
        Copy-Item -LiteralPath $from -Destination $to -Force
        $launcherChanged++
    }
}
if ($launcherChanged -gt 0) {
    Write-Host "installed launcher to $dest"
} else {
    Write-Host "launcher already up to date ($dest)"
}

New-Item -ItemType Directory -Force -Path $target | Out-Null
$prev = @(Read-Manifest $manifest)
$prevSha = @{}
foreach ($e in $prev) { $prevSha[$e.rel] = $e.sha }

# Manifest is built incrementally and written in finally, so an abort partway
# still tracks every file written; entries from the previous manifest for bundle
# files not reached yet are carried over.
$newLines = New-Object System.Collections.ArrayList
$newRels = @{}

function Complete-Manifest {
    $lines = New-Object System.Collections.ArrayList
    $lines.AddRange($newLines)
    foreach ($e in $prev) {
        $r = $e.rel
        if (-not (Test-ValidRel $r)) { continue }
        if ($bundleFiles -cnotcontains $r) { continue }
        if ($newRels.ContainsKey($r)) { continue }
        if (-not (Test-Exists (Join-Path $target $r))) { continue }
        [void]$lines.Add($e.line)
    }
    $text = ''
    if ($lines.Count -gt 0) { $text = ($lines -join "`n") + "`n" }
    $old = $null
    if (Test-Path -LiteralPath $manifest -PathType Leaf) { $old = Read-Text $manifest }
    if ($old -ne $text) { Write-Text $manifest $text }
}

$installed = 0
$backedUp = 0
$removed = 0
try {
    foreach ($rel in $bundleFiles) {
        $f = Join-Path $target $rel
        $from = Join-Path $src $rel
        $srcSha = Get-Sha $from
        $needCopy = $true
        if (Test-Exists $f) {
            $doBackup = $false
            if (Test-Reparse $f) {
                $doBackup = $true
            } elseif ($prevSha.ContainsKey($rel)) {
                $p = $prevSha[$rel]
                if ($p -ne '') {
                    if ((Get-Sha $f) -ne $p) { $doBackup = $true }
                } elseif ((Get-Sha $f) -ne $srcSha) {
                    $doBackup = $true
                }
            } else {
                $doBackup = $true
            }
            if ($doBackup) {
                $bak = Get-UniqueBak $f
                if (Test-Reparse $f) {
                    Move-Item -LiteralPath $f -Destination $bak
                } else {
                    Copy-Item -LiteralPath $f -Destination $bak
                }
                $backedUp++
                Write-Host "backed up existing $rel to $(Split-Path -Leaf $bak)"
            } elseif ((Get-Sha $f) -eq $srcSha) {
                $needCopy = $false
            }
        }
        if ($needCopy) {
            Copy-Item -LiteralPath $from -Destination $f -Force
            $installed++
        }
        [void]$newLines.Add("$srcSha`t$rel")
        $newRels[$rel] = $true
    }

    foreach ($e in $prev) {
        $rel = $e.rel
        if (-not (Test-ValidRel $rel)) {
            [Console]::Error.WriteLine("warning: skipping unsafe manifest entry: $($e.line)")
            continue
        }
        if ($bundleFiles -ccontains $rel) { continue }
        $f = Join-Path $target $rel
        if (-not (Test-Exists $f)) { continue }
        if (Test-Edited $f $e.sha) {
            Write-Host "kept (edited, no longer in this bundle): $rel"
        } else {
            Remove-Item -LiteralPath $f -Force
            $removed++
            Write-Host "removed: $rel (no longer in this bundle)"
        }
    }
} finally {
    Complete-Manifest
}

Install-Skill

# --- global config ---

# Merges $snip into $cur in place (existing values win, arrays and scalars are
# taken whole from $cur). Returns $true if $cur changed. $path is the dotted path
# of $cur; mcp.hindsight is atomic: an existing entry of any shape is kept.
function Merge-Object($cur, $snip, [string]$path) {
    $changed = $false
    foreach ($p in $snip.PSObject.Properties) {
        $name = $p.Name
        $full = $name
        if ($path -ne '') { $full = "$path.$name" }
        $have = $cur.PSObject.Properties[$name]
        if ($null -eq $have) {
            $cur | Add-Member -NotePropertyName $name -NotePropertyValue $p.Value
            $changed = $true
        } elseif ($full -ne 'mcp.hindsight' -and
                  $have.Value -is [System.Management.Automation.PSCustomObject] -and
                  $p.Value -is [System.Management.Automation.PSCustomObject]) {
            if (Merge-Object $have.Value $p.Value $full) { $changed = $true }
        }
    }
    return $changed
}

function Merge-GlobalConfig {
    $snippet = Join-Path $here 'global.json'
    $cfg = Join-Path $configDir 'opencode.json'
    $cfgc = Join-Path $configDir 'opencode.jsonc'
    if (-not (Test-Path -LiteralPath $snippet -PathType Leaf)) {
        Write-Host 'global.json missing from the bundle; skipping global config'
        return
    }
    if (Test-Path -LiteralPath $cfgc -PathType Leaf) {
        Write-Host "global config: $cfgc exists and has comments; not touching it."
        Write-Host "  merge $snippet into it by hand (your existing values should win)."
        return
    }
    if (-not (Test-Exists $cfg)) {
        New-Item -ItemType Directory -Force -Path $configDir | Out-Null
        Copy-Item -LiteralPath $snippet -Destination $cfg
        Write-Host "global config: wrote $cfg"
        return
    }
    $existing = $null
    $parseOk = $true
    try {
        $raw = Read-Text $cfg
        $existing = $raw | ConvertFrom-Json
    } catch {
        $parseOk = $false
    }
    if (-not $parseOk) {
        Write-Host "global config: $cfg is not plain JSON (comments or a syntax error?); not touching it."
        Write-Host "  Merge $snippet by hand (your existing values should win)."
        return
    }
    if ($existing -isnot [System.Management.Automation.PSCustomObject]) {
        Write-Host "global config: $cfg is not a JSON object; not touching it. Merge $snippet by hand."
        return
    }
    $snip = (Read-Text $snippet) | ConvertFrom-Json
    $perm = $existing.PSObject.Properties['permission']
    if ($null -ne $perm -and $perm.Value -isnot [System.Management.Automation.PSCustomObject]) {
        Write-Host "global config: 'permission' in $cfg is not an object; leaving it alone (add `"hindsight_*`": `"deny`" yourself)."
        $snip.PSObject.Properties.Remove('permission')
    }
    $before = @($existing.PSObject.Properties | ForEach-Object { $_.Name })
    $changed = Merge-Object $existing $snip ''
    if (-not $changed) {
        Write-Host "global config already up to date ($cfg)"
        return
    }
    $added = @($existing.PSObject.Properties | ForEach-Object { $_.Name } | Where-Object { $before -notcontains $_ })
    $json = (ConvertTo-Json -InputObject $existing -Depth 100) + "`n"
    $gbak = "$cfg.bak." + (Get-Date).ToUniversalTime().ToString('yyyyMMddTHHmmssZ')
    try {
        Copy-Item -LiteralPath $cfg -Destination $gbak
    } catch {
        Write-Host "global config: backup failed; $cfg left unchanged."
        return
    }
    # WriteAllText writes through a link, so a dotfiles symlink survives.
    Write-Text $cfg $json
    Write-Host "global config: merged into $cfg (backup $(Split-Path -Leaf $gbak))"
    if ($added.Count -gt 0) {
        Write-Host "  top-level keys added: $($added -join ', ')"
    } else {
        Write-Host '  top-level keys added: none (existing keys extended)'
    }
}

if (-not $NoGlobalConfig) {
    Merge-GlobalConfig
} else {
    Write-Host 'global config: skipped (-NoGlobalConfig)'
}

if (Test-Exists $pluginFile) {
    $pluginItem = Get-Item -LiteralPath $pluginFile -Force
    if (-not $pluginItem.PSIsContainer -and (Select-String -LiteralPath $pluginFile -SimpleMatch 'export const QuestionGuard' -Quiet)) {
        Remove-Item -LiteralPath $pluginFile -Force
        Write-Host "removed old question-guard plugin: $pluginFile"
    } else {
        Write-Host "kept (not ours): $pluginFile"
    }
}

Write-Host "installed $installed agent(s), backed up $backedUp, removed $removed ($target)"

# --- hints (nothing below changes PATH, the environment or $PROFILE) ---

$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
$onPath = $false
if ($userPath) {
    foreach ($p in $userPath.Split(';')) {
        if ($p.TrimEnd('\') -ieq $bindir.TrimEnd('\')) { $onPath = $true }
    }
}
if (-not $onPath) {
    Write-Host "to run 'oc' from any shell, add $bindir to your user PATH (the installer does not):"
    Write-Host "    [Environment]::SetEnvironmentVariable('Path', [Environment]::GetEnvironmentVariable('Path','User') + ';$bindir', 'User')"
}
Write-Host 'to share the OpenCode environment with your PowerShell sessions, add this line to your $PROFILE:'
Write-Host "    . `"$bindir\opencode-env.ps1`""
Write-Host 'note: Skein harnesses on Windows do not read $PROFILE; see docs/opencode-agents.md for how to give them the environment.'
Write-Host "done. Run 'oc', then /connect and choose GitHub Copilot (first time only)."
