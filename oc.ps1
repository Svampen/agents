# Launch opencode with one of this repo's provider profiles.
#   .\oc.ps1 copilot            # TUI on GitHub Copilot models
#   .\oc.ps1 local run "hi"     # any extra args go straight to opencode
#   .\oc.ps1 openrouter agent list
# Works by pointing OPENCODE_CONFIG at agents/opencode/profiles/<name>.jsonc,
# which opencode merges on top of ~/.config/opencode/opencode.json.
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [ValidateSet("copilot", "local", "openrouter")]
    [string]$Profile,
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$Rest
)
$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $MyInvocation.MyCommand.Path
$env:OPENCODE_CONFIG = Join-Path $repo "agents\opencode\profiles\$Profile.jsonc"
if ($Profile -eq "local" -and -not $env:SPARK_BASE_URL) {
    Write-Warning "SPARK_BASE_URL is not set; the local profile needs SPARK_BASE_URL and SPARK_API_KEY."
}
& opencode @Rest
exit $LASTEXITCODE
