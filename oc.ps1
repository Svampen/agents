# Launch opencode with one of this repo's provider profiles.
#   .\oc.ps1 <profile> [opencode args...]
#   .\oc.ps1 copilot                   # TUI on the copilot profile
#   .\oc.ps1 openrouter debug agents   # extra args go straight to opencode
# <profile> is any agents/opencode/profiles/<profile>.jsonc.
# Requires OpenCode 2 (1.x has no --standalone).
# Works by pointing OPENCODE_CONFIG at agents/opencode/profiles/<name>.jsonc,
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
$profiles = Join-Path $repo "agents\opencode\profiles"
$config = Join-Path $profiles "$Profile.jsonc"
if (($Profile -match '[/\\]|\.\.') -or -not (Test-Path -LiteralPath $config -PathType Leaf)) {
    $avail = (Get-ChildItem -Path $profiles -Filter "*.jsonc" -ErrorAction SilentlyContinue | ForEach-Object { $_.BaseName }) -join " "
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
