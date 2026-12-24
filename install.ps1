# Link ~/.claude/agents to this repo's agents/claude via a directory
# junction (no admin rights needed), then build agent-guard and room-asks into
# agents/claude/bin: the agents' PreToolUse hooks call
# ~/.claude/agents/bin/agent-guard, and the tally agent runs
# ~/.claude/agents/bin/room-asks. Re-running is safe. An existing real
# directory is moved aside to agents.bak-<timestamp>, never deleted.
# Also links ~/.config/opencode/agents -> agents/opencode/agents, same way, and
# removes a question-guard.js plugin link left by an earlier version (v5.30).
# Also links ~/.claude/skills/illustrate -> skills/illustrate. One link serves
# both Claude Code and OpenCode: OpenCode also reads ~/.claude/skills
# (opencode.ai/docs/skills, "Global compatibility").
$ErrorActionPreference = "Stop"

$repo = Split-Path -Parent $MyInvocation.MyCommand.Path
$target = Join-Path $repo "agents\claude"
$claudeDir = Join-Path $HOME ".claude"
$link = Join-Path $claudeDir "agents"

function Link-Dir($link, $target, $Bak = "") {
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
            $bak = $Bak
            if (-not $bak) { $bak = "$link.bak-" + (Get-Date -Format "yyyyMMdd-HHmmss") }
            $bakParent = Split-Path -Parent $bak
            if (-not (Test-Path $bakParent)) { New-Item -ItemType Directory -Path $bakParent -Force | Out-Null }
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
# A backup inside ~\.claude\skills would load as a duplicate skill, so it goes outside.
$skillBak = Join-Path $claudeDir ("skills.bak-" + (Get-Date -Format "yyyyMMdd-HHmmss") + "\illustrate")
Link-Dir (Join-Path $claudeDir "skills\illustrate") (Join-Path $repo "skills\illustrate") $skillBak

$oldPlugin = Get-Item -LiteralPath (Join-Path $HOME ".config\opencode\plugins\question-guard.js") -Force -ErrorAction SilentlyContinue
if ($oldPlugin -and $oldPlugin.LinkType -and @($oldPlugin.Target) -contains (Join-Path $repo "plugins\opencode\question-guard.js")) {
    $oldPlugin.Delete()
    Write-Host "removed old question-guard plugin link: $($oldPlugin.FullName)"
} elseif ($oldPlugin -and -not $oldPlugin.LinkType -and -not $oldPlugin.PSIsContainer -and (Select-String -LiteralPath $oldPlugin.FullName -SimpleMatch 'export const QuestionGuard' -Quiet)) {
    Remove-Item -LiteralPath $oldPlugin.FullName -Force
    Write-Host "removed old question-guard plugin: $($oldPlugin.FullName)"
}

# agent-guard: without it the hooks fail to start and guard nothing.
if (Get-Command cargo -ErrorAction SilentlyContinue) {
    cargo build --release -p agent-guard --manifest-path (Join-Path $repo "Cargo.toml")
    if ($LASTEXITCODE -ne 0) { throw "cargo build of agent-guard failed" }
    $bin = Join-Path $target "bin"
    New-Item -ItemType Directory -Force -Path $bin | Out-Null
    Copy-Item (Join-Path $repo "target\release\agent-guard.exe") (Join-Path $bin "agent-guard.exe") -Force
    Write-Host "installed: $bin\agent-guard.exe"

    # room-asks: built after the guard, so a failure here never leaves the guard missing.
    # It only warns: the plugin install below must still run.
    try {
        cargo build --release -p room-asks --manifest-path (Join-Path $repo "Cargo.toml")
        if ($LASTEXITCODE -ne 0) { throw "cargo build of room-asks failed" }
        Copy-Item (Join-Path $repo "target\release\room-asks.exe") (Join-Path $bin "room-asks.exe") -Force
        Write-Host "installed: $bin\room-asks.exe"
    } catch {
        Write-Warning "room-asks NOT installed, so the tally agent cannot collect the asks: $_"
    }
} else {
    Write-Warning "cargo not found: agent-guard NOT installed, so the agents' command guard is inactive"
    Write-Warning "cargo not found: room-asks NOT installed, so the tally agent cannot collect the asks"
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
