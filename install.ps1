# Link ~/.claude/agents to this repo's agents/claude via a directory
# junction (no admin rights needed). Re-running is safe. An existing real
# directory is moved aside to agents.bak-<timestamp>, never deleted.
$ErrorActionPreference = "Stop"

$repo = Split-Path -Parent $MyInvocation.MyCommand.Path
$target = Join-Path $repo "agents\claude"
$claudeDir = Join-Path $HOME ".claude"
$link = Join-Path $claudeDir "agents"

if (-not (Test-Path $claudeDir)) { New-Item -ItemType Directory -Path $claudeDir | Out-Null }

if (Test-Path $link) {
    $item = Get-Item $link -Force
    if ($item.LinkType -eq "Junction" -or $item.LinkType -eq "SymbolicLink") {
        if ($item.Target -eq $target) {
            Write-Host "already linked: $link -> $target"
            exit 0
        }
        Write-Host "replacing link $link (was -> $($item.Target))"
        (Get-Item $link -Force).Delete()   # removes the link only, not its target
    } else {
        $bak = "$link.bak-" + (Get-Date -Format "yyyyMMdd-HHmmss")
        Write-Host "moving existing directory aside: $link -> $bak"
        Move-Item $link $bak
    }
}

New-Item -ItemType Junction -Path $link -Target $target | Out-Null
Write-Host "linked: $link -> $target"
Write-Host "start with:  claude --agent orchestrator"
