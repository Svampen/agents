# OpenCode environment for PowerShell. Meant to be DOT-SOURCED, never run.
#
# Source it from your profile so `oc.ps1` and Skein harnesses get the same
# settings:
#   Add-Content $PROFILE '. C:\path\to\agents\env\opencode-env.ps1'
# (POSIX shells: source opencode-env.sh from ~/.zshrc or ~/.bashrc instead.)
# Safe to source repeatedly; quiet; never exits.
#
# Variables read (all optional):
#   OC_VPN_PROBE         PowerShell command whose success means "VPN is on", e.g.
#                          $env:OC_VPN_PROBE = 'Resolve-DnsName intranet.example.com -ErrorAction Stop'
#                        Success = no error and (for a native program) exit
#                        code 0. Without a probe the proxy bypass below is not
#                        touched.
#   OC_NO_PROXY_EXTRA    comma list of extra hosts to bypass the proxy for while
#                        the VPN is off (set your own enterprise domains here).
#   OC_NO_PROXY_TOGGLE   set to 0 to disable the NO_PROXY handling entirely.
#   OC_NO_PROXY_BASE     (internal) the first source saves your original NO_PROXY here;
#                        editing NO_PROXY by hand later in the same shell is overwritten
#                        on the next source. Unset OC_NO_PROXY_BASE to re-capture.
#
# Not set on purpose (set them yourself if you want them):
#   OPENCODE_DISABLE_LSP_DOWNLOAD     stops OpenCode fetching language servers.
#   OPENCODE_DISABLE_MODELS_FETCH     uses the bundled model list only; it goes stale.
#   OPENCODE_DISABLE_DEFAULT_PLUGINS  would also drop the default plugins, which
#                                     include provider auth such as the Copilot login.

# websearch only works on OpenCode's own providers unless this is truthy
# (https://opencode.ai/docs/tools/); the researcher subagent needs it elsewhere.
if (-not $env:OPENCODE_ENABLE_EXA) { $env:OPENCODE_ENABLE_EXA = "1" }

# No self-updates behind our back (https://opencode.ai/docs/config/).
if (-not $env:OPENCODE_DISABLE_AUTOUPDATE) { $env:OPENCODE_DISABLE_AUTOUPDATE = "1" }

# --- VPN-aware NO_PROXY ---------------------------------------------------
# Behind a corporate HTTP proxy, streaming to Copilot hangs when the VPN is
# off; bypassing the proxy for Copilot hosts fixes that, but with the VPN on
# the bypass breaks things. So bypass only while the VPN is off.
& {
    if ($env:OC_NO_PROXY_TOGGLE -eq "0") { return }
    if (-not ($env:HTTPS_PROXY -or $env:https_proxy -or $env:HTTP_PROXY -or $env:http_proxy)) { return }
    if (-not $env:OC_VPN_PROBE) { return }

    $vpnOn = $false
    try {
        $global:LASTEXITCODE = 0
        $null = & ([scriptblock]::Create($env:OC_VPN_PROBE)) 2>$null
        $vpnOn = $? -and ($global:LASTEXITCODE -eq 0)
    } catch { $vpnOn = $false }

    # Remember the original value the first time, so re-sourcing after a VPN
    # switch rebuilds from it instead of accumulating. (Windows environment
    # variable names are case-insensitive: NO_PROXY and no_proxy are one.)
    # Stored with a leading "=" because an empty value would delete the variable.
    if ($null -eq $env:OC_NO_PROXY_BASE) {
        $env:OC_NO_PROXY_BASE = "=" + [string]$env:NO_PROXY
    }
    $base = ([string]$env:OC_NO_PROXY_BASE).Substring(1)
    if ($vpnOn) {
        $env:NO_PROXY = $base
        $env:no_proxy = $base
        return
    }
    $add = "localhost,127.0.0.1,.githubcopilot.com,api.github.com,models.dev," + [string]$env:OC_NO_PROXY_EXTRA
    $items = New-Object System.Collections.Generic.List[string]
    foreach ($i in (($base + "," + $add) -split ",")) {
        if ($i -and -not $items.Contains($i)) { $items.Add($i) }
    }
    $merged = $items -join ","
    $env:NO_PROXY = $merged
    $env:no_proxy = $merged
}
