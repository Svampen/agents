# Launch opencode with one of this repo's provider profiles.
#   .\oc.ps1 copilot            # TUI on GitHub Copilot models
#   .\oc.ps1 local run "hi"     # any extra args go straight to opencode
#   .\oc.ps1 5090               # local Qwen on a local RTX 5090
#   .\oc.ps1 openrouter debug agents
# Requires OpenCode 2 (1.x has no --standalone).
# Works by pointing OPENCODE_CONFIG at agents/opencode/profiles/<name>.jsonc,
# which opencode merges on top of ~/.config/opencode/opencode.json.
# Passes --standalone (private server): OpenCode 2's shared background service
# owns configuration and ignores OPENCODE_CONFIG.
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [ValidateSet("copilot", "local", "5090", "openrouter")]
    [string]$Profile,
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$Rest
)
$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $MyInvocation.MyCommand.Path
$env:OPENCODE_CONFIG = Join-Path $repo "agents\opencode\profiles\$Profile.jsonc"
# Shared OpenCode environment (OPENCODE_ENABLE_EXA, NO_PROXY handling, ...).
. (Join-Path $repo "env\opencode-env.ps1")
if ($Profile -eq "local" -and -not $env:SPARK_BASE_URL) {
    Write-Warning "SPARK_BASE_URL is not set; the local profile needs SPARK_BASE_URL and SPARK_API_KEY."
}
if ($Profile -eq "5090") {
    # Unlike the hosted profiles this one needs a process running locally, and
    # the failure without it is an opaque connection error inside the TUI.
    try { $null = Invoke-RestMethod "http://127.0.0.1:8080/health" -TimeoutSec 2 }
    catch { Write-Warning "No llama-server on 127.0.0.1:8080 - run start the server first." }
}
& opencode --standalone @Rest
exit $LASTEXITCODE
