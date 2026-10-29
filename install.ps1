# Link ~/.claude/agents to this repo's agents/claude via a directory
# junction (no admin rights needed), then build agent-guard into
# agents/claude/bin, where the agents' PreToolUse hooks call it as
# ~/.claude/agents/bin/agent-guard. Re-running is safe. An existing real
# directory is moved aside to agents.bak-<timestamp>, never deleted.
# Also links ~/.config/opencode/agents -> agents/opencode/agents, same way, and
# puts the single file ~/.config/opencode/plugins/question-guard.js in place
# (symbolic link; if that needs privileges, a copy; re-run to refresh the copy).
$ErrorActionPreference = "Stop"

$repo = Split-Path -Parent $MyInvocation.MyCommand.Path
$target = Join-Path $repo "agents\claude"
$claudeDir = Join-Path $HOME ".claude"
$link = Join-Path $claudeDir "agents"

function Link-Dir($link, $target) {
    $parent = Split-Path -Parent $link
    if (-not (Test-Path $parent)) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }
    $linked = $false
    if (Test-Path $link) {
        $item = Get-Item $link -Force
        if ($item.LinkType -eq "Junction" -or $item.LinkType -eq "SymbolicLink") {
            if ($item.Target -eq $target) {
                Write-Host "already linked: $link -> $target"
                $linked = $true
            } else {
                Write-Host "replacing link $link (was -> $($item.Target))"
                (Get-Item $link -Force).Delete()   # removes the link only, not its target
            }
        } else {
            $bak = "$link.bak-" + (Get-Date -Format "yyyyMMdd-HHmmss")
            Write-Host "moving existing directory aside: $link -> $bak"
            Move-Item $link $bak
        }
    }
    if (-not $linked) {
        New-Item -ItemType Junction -Path $link -Target $target | Out-Null
        Write-Host "linked: $link -> $target"
    }
}

Link-Dir $link $target
Link-Dir (Join-Path $HOME ".config\opencode\agents") (Join-Path $repo "agents\opencode\agents")

function Link-File($link, $target) {
    $parent = Split-Path -Parent $link
    if (-not (Test-Path $parent)) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }
    # Get-Item, not Test-Path: Test-Path is false for a dangling symlink.
    $item = Get-Item -LiteralPath $link -Force -ErrorAction SilentlyContinue
    if ($item) {
        if ($item.LinkType -eq "SymbolicLink" -and @($item.Target) -contains $target) {
            Write-Host "already linked: $link -> $target"
            return
        }
        if ($item.LinkType -eq "SymbolicLink") {
            Write-Host "replacing link $link (was -> $($item.Target))"
            $item.Delete()
        } elseif ((Get-FileHash $link).Hash -eq (Get-FileHash $target).Hash) {
            Write-Host "already installed (copy): $link"
            return
        } else {
            $bak = "$link.bak-" + (Get-Date -Format "yyyyMMdd-HHmmss")
            Write-Host "moving existing file aside: $link -> $bak"
            Move-Item $link $bak
        }
    }
    try {
        New-Item -ItemType SymbolicLink -Path $link -Target $target -ErrorAction Stop | Out-Null
        Write-Host "linked: $link -> $target"
    } catch {
        Copy-Item $target $link -Force   # no symlink privilege (Developer Mode/admin): copy instead
        Write-Host "copied (symlink not permitted): $target -> $link"
    }
}
Link-File (Join-Path $HOME ".config\opencode\plugins\question-guard.js") (Join-Path $repo "plugins\opencode\question-guard.js")

# agent-guard: without it the hooks fail to start and guard nothing.
if (Get-Command cargo -ErrorAction SilentlyContinue) {
    cargo build --release -p agent-guard --manifest-path (Join-Path $repo "Cargo.toml")
    if ($LASTEXITCODE -ne 0) { throw "cargo build of agent-guard failed" }
    $bin = Join-Path $target "bin"
    New-Item -ItemType Directory -Force -Path $bin | Out-Null
    Copy-Item (Join-Path $repo "target\release\agent-guard.exe") (Join-Path $bin "agent-guard.exe") -Force
    Write-Host "installed: $bin\agent-guard.exe"
} else {
    Write-Warning "cargo not found: agent-guard NOT installed, so the agents' command guard is inactive"
}

# roster mod (Claude Code plugin): local marketplace in plugins/. Both
# commands are tolerated when already added/installed.
if (Get-Command claude -ErrorAction SilentlyContinue) {
    $ErrorActionPreference = "Continue"
    $out = claude plugin marketplace add (Join-Path $repo "plugins") 2>&1 | Out-String
    if ($LASTEXITCODE -ne 0) { Write-Host "note: marketplace add exited $LASTEXITCODE, continuing. Output:`n$out" } else { Write-Host $out }
    $out = claude plugin install roster@agents-roster 2>&1 | Out-String
    if ($LASTEXITCODE -ne 0) { Write-Host "note: plugin install exited $LASTEXITCODE, continuing. Output:`n$out" } else { Write-Host $out }
    $ErrorActionPreference = "Stop"
} else {
    Write-Host "note: claude not on PATH: roster mod NOT installed (run: claude plugin marketplace add <repo>/plugins; claude plugin install roster@agents-roster)"
}
Write-Host "start with:  claude --agent orchestrator"
