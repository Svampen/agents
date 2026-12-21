# Launch opencode with one of this repo's provider profiles.
#   .\oc.ps1 <profile> [opencode args...]
#   .\oc.ps1 copilot                   # TUI on the copilot profile
#   .\oc.ps1 openrouter debug agents   # extra args go straight to opencode
# <profile> is any <profile>.jsonc in agents/opencode/profiles/ or in the
# machine-local, gitignored agents/opencode/profiles.local/.
# Requires OpenCode 2 (1.x has no --standalone).
# Works by pointing OPENCODE_CONFIG at the profile's .jsonc file,
# which opencode merges on top of ~/.config/opencode/opencode.json.
# Passes --standalone (private server): OpenCode 2's shared background service
# owns configuration and ignores OPENCODE_CONFIG.
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [string]$Profile,
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$Rest
)
$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $MyInvocation.MyCommand.Path
$profileDirs = @(
    (Join-Path $repo "agents\opencode\profiles"),
    (Join-Path $repo "agents\opencode\profiles.local")
)
$valid = $Profile -notmatch '[/\\]|\.\.'
$config = $null
if ($valid) {
    foreach ($dir in $profileDirs) {
        $candidate = Join-Path $dir "$Profile.jsonc"
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { $config = $candidate; break }
    }
}
if (-not $config) {
    if ($valid -and (Test-Path -LiteralPath (Join-Path $repo "agents\src\opencode\profiles.local\$Profile.jsonc") -PathType Leaf)) {
        [Console]::Error.WriteLine("profile $Profile is defined in agents/src/opencode/profiles.local but not generated yet; run: cargo run -p agentgen")
        exit 2
    }
    $avail = (Get-ChildItem -Path $profileDirs -Filter "*.jsonc" -ErrorAction SilentlyContinue | ForEach-Object { $_.BaseName }) -join " "
    [Console]::Error.WriteLine("usage: oc.ps1 <profile> [opencode args...]; available profiles: $avail")
    exit 2
}
$env:OPENCODE_CONFIG = $config
# Shared OpenCode environment (OPENCODE_ENABLE_EXA, NO_PROXY handling, ...).
. (Join-Path $repo "env\opencode-env.ps1")
$text = Get-Content -LiteralPath $config -Raw
# Warn about env vars the profile references but the shell has not set.
foreach ($name in ([regex]::Matches($text, '\{env:([A-Za-z_][A-Za-z0-9_]*)\}') | ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique)) {
    if (-not [Environment]::GetEnvironmentVariable($name)) {
        Write-Warning "$name is not set; profile $Profile uses it"
    }
}
# Warn about local servers the profile points at; a missing one otherwise shows
# up as an opaque connection error inside the TUI.
$ports = [regex]::Matches($text, '"baseURL"\s*:\s*"https?://(?:127\.0\.0\.1|localhost):(\d+)') | ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique
foreach ($port in $ports) {
    try { $null = Invoke-WebRequest "http://127.0.0.1:$port/health" -TimeoutSec 2 -UseBasicParsing }
    catch { Write-Warning "no server answering on 127.0.0.1:$port; start it before using profile $Profile" }
}
& opencode --standalone @Rest
exit $LASTEXITCODE
