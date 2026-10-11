# Launch opencode. The roster itself is installed as global agent files in
# ~/.config/opencode/agents, so no profile or OPENCODE_CONFIG is needed.
#   oc [opencode args...]
$ErrorActionPreference = 'Stop'

if (-not (Get-Command opencode -ErrorAction SilentlyContinue)) {
    [Console]::Error.WriteLine('oc: opencode is not on PATH; install it first (https://opencode.ai)')
    exit 127
}

# Shared OpenCode environment (websearch on non-OpenCode providers, NO_PROXY
# handling, ...); installed next to this launcher.
$envFile = Join-Path $PSScriptRoot 'opencode-env.ps1'
if (Test-Path -LiteralPath $envFile) {
    . $envFile
}
& opencode @args
exit $LASTEXITCODE
