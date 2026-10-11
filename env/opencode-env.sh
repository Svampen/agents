# OpenCode environment for POSIX sh, bash and zsh. Meant to be SOURCED, never run.
#
# Source it from your shell profile so `oc` and Skein harnesses (which inherit
# the login-shell environment) get the same settings:
#   zsh:   echo '. /path/to/agents/env/opencode-env.sh' >> ~/.zshrc
#   bash:  echo '. /path/to/agents/env/opencode-env.sh' >> ~/.bashrc
#   (PowerShell: dot-source opencode-env.ps1 from $PROFILE instead.)
# The oc launchers source it too. Safe to source repeatedly; quiet; never exits.
#
# Variables read (all optional):
#   OC_VPN_PROBE         command whose exit status 0 means "VPN is on", e.g.
#                          OC_VPN_PROBE='host intranet.example.com >/dev/null'
#                        Default on macOS: the default route goes via a utun*
#                        interface. On other systems without a probe, the
#                        proxy bypass below is not touched. That default
#                        misfires on Tailscale, WireGuard and similar (also
#                        utun*): set OC_VPN_PROBE explicitly on macOS.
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
: "${OPENCODE_ENABLE_EXA:=1}"
export OPENCODE_ENABLE_EXA

# No self-updates behind our back (https://opencode.ai/docs/config/).
: "${OPENCODE_DISABLE_AUTOUPDATE:=1}"
export OPENCODE_DISABLE_AUTOUPDATE

# --- VPN-aware NO_PROXY ---------------------------------------------------
# Behind a corporate HTTP proxy, streaming to Copilot hangs when the VPN is
# off; bypassing the proxy for Copilot hosts fixes that, but with the VPN on
# the bypass breaks things. So bypass only while the VPN is off.

# Appends the comma list $2 to the comma list $1, skipping empty and duplicate
# items; prints the result.
_oc_merge_list() {
    _oc_out="$1"
    _oc_rest="$2,"
    while [ -n "$_oc_rest" ]; do
        _oc_item="${_oc_rest%%,*}"
        _oc_rest="${_oc_rest#*,}"
        [ -n "$_oc_item" ] || continue
        case ",$_oc_out," in
            *",$_oc_item,"*) ;;
            *) if [ -n "$_oc_out" ]; then _oc_out="$_oc_out,$_oc_item"; else _oc_out="$_oc_item"; fi ;;
        esac
    done
    printf '%s' "$_oc_out"
}

# Returns 0 if the VPN is on, 1 if off, 2 if unknown (no probe available).
_oc_vpn_state() {
    if [ -n "${OC_VPN_PROBE:-}" ]; then
        if sh -c "$OC_VPN_PROBE" >/dev/null 2>&1; then return 0; else return 1; fi
    fi
    if [ "$(uname -s 2>/dev/null)" = Darwin ]; then
        if route -n get default 2>/dev/null | grep -q 'interface: utun'; then return 0; else return 1; fi
    fi
    return 2
}

if [ "${OC_NO_PROXY_TOGGLE:-}" != 0 ] \
    && [ -n "${HTTPS_PROXY:-}${https_proxy:-}${HTTP_PROXY:-}${http_proxy:-}" ]; then
    # (the && || form keeps a caller's `set -e` from firing on a non-zero state)
    _oc_vpn_state && _oc_state=0 || _oc_state=$?
    if [ "$_oc_state" -ne 2 ]; then
        # Remember the original values the first time, so re-sourcing after a
        # VPN switch rebuilds from them instead of accumulating.
        if [ -z "${OC_NO_PROXY_BASE+x}" ]; then
            OC_NO_PROXY_BASE="${NO_PROXY:-}"
            OC_NO_PROXY_BASE_LC="${no_proxy:-}"
            export OC_NO_PROXY_BASE OC_NO_PROXY_BASE_LC
        fi
        if [ "$_oc_state" -eq 1 ]; then
            _oc_add="localhost,127.0.0.1,.githubcopilot.com,api.github.com,models.dev,${OC_NO_PROXY_EXTRA:-}"
            NO_PROXY="$(_oc_merge_list "$OC_NO_PROXY_BASE" "$_oc_add")"
            no_proxy="$(_oc_merge_list "$OC_NO_PROXY_BASE_LC" "$_oc_add")"
            unset _oc_add
        else
            # VPN on: back to the original values.
            NO_PROXY="$OC_NO_PROXY_BASE"
            no_proxy="$OC_NO_PROXY_BASE_LC"
        fi
        export NO_PROXY no_proxy
    fi
    unset _oc_state
fi
unset -f _oc_merge_list _oc_vpn_state 2>/dev/null
unset _oc_out _oc_rest _oc_item
true
