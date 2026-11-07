#!/usr/bin/env bash
# Installs the OpenCode roster as global opencode agent files.
#  - agents/*.md are merged into ${XDG_CONFIG_HOME:-$HOME/.config}/opencode/agents.
#    Files that are not ours (not in a previous install's manifest, or edited
#    since -- tracked by a checksum in the manifest) are backed up to
#    <name>.bak-<timestamp> before being overwritten; files a previous install
#    shipped but this bundle no longer does are removed if unmodified.
#  - bin/oc goes to ${XDG_DATA_HOME:-$HOME/.local/share}/opencode-agents/bin/oc
#    and ~/.local/bin/oc is symlinked to it. bin/opencode-env.sh is installed
#    next to it (same directory, removed with it on uninstall).
#  - global.json (share off, autoupdate off, Hindsight MCP) is merged into
#    ${XDG_CONFIG_HOME:-$HOME/.config}/opencode/opencode.json with your existing
#    values winning, after a backup (opencode.json.bak.<UTC timestamp>); skipped
#    with --no-global-config, and never done to an opencode.jsonc. A symlinked
#    opencode.json is written through, so the link survives.
#  - a question-guard.js plugin left in ${XDG_CONFIG_HOME:-$HOME/.config}/opencode/plugins
#    by an earlier bundle install is removed (the plugin was dropped in v5.30).
# `./install.sh --uninstall` removes only manifest-tracked, unmodified agent
# files plus the launcher and its symlink.
# Bash 3.2 / BSD-tool compatible.

if [ -z "${BASH_VERSION:-}" ]; then
    echo "run with bash: ./install.sh" >&2
    exit 2
fi

set -euo pipefail

usage() {
    echo "usage: $0 [--uninstall] [--no-global-config]" >&2
}

mode="install"
do_global=true
for arg in "$@"; do
    case "$arg" in
        --uninstall) mode="uninstall" ;;
        --no-global-config) do_global=false ;;
        *) usage; exit 2 ;;
    esac
done

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
src="$here/agents"
target="${XDG_CONFIG_HOME:-$HOME/.config}/opencode/agents"
manifest="$target/.opencode-agents-manifest"
skills_src="$here/skills/illustrate"
skills_target="${XDG_CONFIG_HOME:-$HOME/.config}/opencode/skills/illustrate"
pdir="${XDG_CONFIG_HOME:-$HOME/.config}/opencode/plugins"
dest="${XDG_DATA_HOME:-$HOME/.local/share}/opencode-agents"
bindir="$HOME/.local/bin"
link="$bindir/oc"
marker=".opencode-agents-install"
launcher="$dest/bin/oc"
ts="$(date +%Y%m%d-%H%M%S)"
TAB="$(printf '\t')"

list_contains() {
    printf '%s\n' "$2" | grep -Fxq -- "$1"
}

manifest_cksum() {
    case "$1" in
        *"$TAB"*) printf '%s\n' "${1%%"$TAB"*}" ;;
        *) printf '\n' ;;
    esac
}

manifest_rel() {
    case "$1" in
        *"$TAB"*) printf '%s\n' "${1#*"$TAB"}" ;;
        *) printf '%s\n' "$1" ;;
    esac
}

# Prints "<crc> <size>" for file $1 (POSIX cksum, same on macOS and Linux).
file_cksum() {
    local file="$1"
    set -- $(cksum "$file")
    printf '%s %s\n' "$1" "$2"
}

# A backup path for $1 that does not exist yet.
unique_bak() {
    local base="$1.bak-$ts"
    if [ ! -e "$base" ] && [ ! -L "$base" ]; then
        printf '%s\n' "$base"
        return
    fi
    local withpid="$base-$$"
    if [ ! -e "$withpid" ] && [ ! -L "$withpid" ]; then
        printf '%s\n' "$withpid"
        return
    fi
    local n=2
    while [ -e "$withpid-$n" ] || [ -L "$withpid-$n" ]; do
        n=$((n + 1))
    done
    printf '%s\n' "$withpid-$n"
}

# Checksum field recorded for rel $1 in $prev_list (empty if none).
prev_cksum_for() {
    printf '%s\n' "$prev_list" | while IFS= read -r line; do
        [ -z "$line" ] && continue
        if [ "$(manifest_rel "$line")" = "$1" ]; then
            manifest_cksum "$line"
            return
        fi
    done
}

# True if $1 is a plain top-level "<name>.md" -- the only shape we write --
# so a bad manifest line can't point outside $target.
is_valid_rel() {
    case "$1" in
        ""|/*|.*|*/*) return 1 ;;
        *.md) return 0 ;;
        *) return 1 ;;
    esac
}

# Physical path of $1's parent directory joined with its basename, so two
# spellings of one location compare equal. Empty if the parent is missing.
canon() {
    local d
    d="$(cd -P "$(dirname "$1")" 2>/dev/null && pwd -P)" || return 0
    d="${d%/}/$(basename "$1")"
    # Git Bash/MSYS: pwd -P keeps /tmp and /c/Users spellings apart; cygpath unifies them.
    if command -v cygpath >/dev/null 2>&1; then
        d="$(cygpath -m "$d")"
    fi
    printf "%s" "$d"
}

is_ours() {
    [ -L "$link" ] || return 1
    local t
    t="$(readlink "$link")"
    case "$t" in
        /*) ;;
        *) t="$(dirname "$link")/$t" ;;
    esac
    local a b
    a="$(canon "$t")"
    b="$(canon "$launcher")"
    [ -n "$a" ] && [ -n "$b" ] && [ "$a" = "$b" ]
}

refuse_symlinked_dest() {
    if [ -L "$dest" ]; then
        echo "refusing to touch $dest: it is a symlink; remove it yourself if you want it gone" >&2
        exit 1
    fi
}

# The bundled skill (skills/illustrate) lives in a folder of its own, marked
# so a re-install replaces only what this bundle put there: a folder without
# the marker is the user's and is moved aside as a backup first. Other
# skills are never touched.
skill_marker=".agents-roster-install"

skill_install() {
    [ -d "$skills_src" ] || return 0
    if [ -e "$HOME/.claude/skills/illustrate" ]; then
        echo "skipped skill illustrate: $HOME/.claude/skills/illustrate exists (OpenCode reads ~/.claude/skills too)"
        return 0
    fi
    if [ -L "$skills_target" ]; then
        echo "kept (is a symlink, not touching): $skills_target" >&2
        return 0
    fi
    if [ -e "$skills_target" ]; then
        if [ -f "$skills_target/$skill_marker" ]; then
            rm -rf "$skills_target"
        else
            # Back up outside the scanned skills dir: <skills>.bak-<ts>/illustrate
            local sbak
            sbak="$(unique_bak "$(dirname "$skills_target")")"
            mkdir -p "$sbak"
            mv "$skills_target" "$sbak/illustrate"
            echo "backed up existing skill folder to $sbak/illustrate"
        fi
    fi
    mkdir -p "$skills_target"
    cp -R "$skills_src/." "$skills_target/"
    date -u +"installed %Y-%m-%dT%H:%M:%SZ" > "$skills_target/$skill_marker"
    echo "installed skill illustrate ($skills_target)"
}

skill_uninstall() {
    if [ -L "$skills_target" ]; then
        echo "kept (is a symlink): $skills_target"
    elif [ -f "$skills_target/$skill_marker" ]; then
        rm -rf "$skills_target"
        echo "removed skill illustrate ($skills_target)"
    elif [ -e "$skills_target" ]; then
        echo "kept (not installed by this bundle): $skills_target"
    fi
}

if [ -L "$target" ]; then
    echo "error: $target is a symlink to $(readlink "$target")" >&2
    echo "installing here would write into that location; remove the symlink or copy this bundle's agents there manually" >&2
    exit 1
fi
refuse_symlinked_dest

if [ "$mode" = "uninstall" ]; then
    skill_uninstall
    removed=0
    kept=0
    if [ -f "$manifest" ]; then
        prev_list="$(cat "$manifest")"
        while IFS= read -r line; do
            [ -z "$line" ] && continue
            rel="$(manifest_rel "$line")"
            if ! is_valid_rel "$rel"; then
                echo "warning: skipping unsafe manifest entry: $line" >&2
                continue
            fi
            cksum_field="$(manifest_cksum "$line")"
            f="$target/$rel"
            if [ -e "$f" ] || [ -L "$f" ]; then
                edited=false
                if [ -L "$f" ]; then
                    edited=true
                elif [ -n "$cksum_field" ]; then
                    [ "$(file_cksum "$f")" = "$cksum_field" ] || edited=true
                else
                    edited=true
                fi
                if [ "$edited" = true ]; then
                    kept=$((kept + 1))
                    echo "kept (edited since install): $rel"
                else
                    rm -f "$f"
                    removed=$((removed + 1))
                    echo "removed: $rel"
                fi
            fi
        done <<<"$prev_list"
        rm -f "$manifest"
    else
        echo "no agent manifest found at $manifest; no agent files to remove"
    fi

    if is_ours; then
        rm "$link"
        echo "removed $link"
    fi
    if [ -d "$dest" ]; then
        if [ -f "$dest/$marker" ]; then
            rm -rf "$dest"
            echo "removed $dest"
        else
            echo "not removing $dest: no $marker file, not installed by this bundle" >&2
            exit 1
        fi
    fi
    # Backups (*.bak-*) are the user's files; leave them.
    echo "note: the global opencode.json was not reverted (its keys may be yours); backups are ${XDG_CONFIG_HOME:-$HOME/.config}/opencode/opencode.json.bak.<UTC timestamp>"
    echo "uninstalled: removed $removed agent file(s), kept $kept edited file(s) in $target"
    exit 0
fi

# --- install / merge ---

if [ ! -d "$src" ] || [ ! -f "$here/bin/oc" ] || [ ! -f "$here/bin/opencode-env.sh" ]; then
    echo "bundle is incomplete: need agents/, bin/oc and bin/opencode-env.sh next to install.sh" >&2
    exit 1
fi

bundle_files="$(cd "$src" && find . -maxdepth 1 -type f -name '*.md' | sed 's#^\./##' | sort)"
if [ -z "$bundle_files" ]; then
    echo "bundle is incomplete: no agents/*.md" >&2
    exit 1
fi

# Launcher first (it has its own refusals), then agents.
if [ -e "$dest" ] || [ -L "$dest" ]; then
    if [ ! -f "$dest/$marker" ]; then
        echo "refusing to replace $dest: it has no $marker file from a previous install" >&2
        exit 1
    fi
    rm -rf "$dest"
fi
mkdir -p "$dest/bin"
cp "$here/bin/oc" "$launcher"
chmod +x "$launcher"
# Sourced by the launcher and, from your shell profile, by your shells.
cp "$here/bin/opencode-env.sh" "$dest/bin/opencode-env.sh"
date -u +"installed %Y-%m-%dT%H:%M:%SZ" > "$dest/$marker"
echo "installed launcher to $dest"

mkdir -p "$bindir"
if [ -e "$link" ] || [ -L "$link" ]; then
    if is_ours; then
        rm "$link"
    else
        bak="$link.bak-$(date +%Y%m%d%H%M%S)"
        mv "$link" "$bak"
        echo "existing $link was not ours; backed it up to $bak"
    fi
fi
ln -s "$launcher" "$link"
echo "linked $link -> $launcher"

mkdir -p "$target"
prev_list=""
if [ -f "$manifest" ]; then
    prev_list="$(cat "$manifest")"
fi
prev_rels=""
if [ -n "$prev_list" ]; then
    prev_rels="$(printf '%s\n' "$prev_list" | while IFS= read -r line; do
        [ -z "$line" ] && continue
        manifest_rel "$line"
    done)"
fi

is_darwin=false
if [ "$(uname -s)" = "Darwin" ]; then
    is_darwin=true
fi

# Manifest is built incrementally and moved into place on EXIT, so an abort
# partway still tracks every file written; entries from the previous manifest
# for bundle files not reached yet are carried over.
manifest_tmp="$target/.opencode-agents-manifest.tmp.$$"
: > "$manifest_tmp"

finalize_manifest() {
    [ -f "$manifest_tmp" ] || return 0
    new_rels="$(while IFS= read -r line; do
        [ -z "$line" ] && continue
        manifest_rel "$line"
    done < "$manifest_tmp")"
    {
        cat "$manifest_tmp"
        if [ -n "$prev_list" ]; then
            printf '%s\n' "$prev_list" | while IFS= read -r line; do
                [ -z "$line" ] && continue
                r="$(manifest_rel "$line")"
                is_valid_rel "$r" || continue
                list_contains "$r" "$bundle_files" || continue
                list_contains "$r" "$new_rels" && continue
                { [ -e "$target/$r" ] || [ -L "$target/$r" ]; } || continue
                printf '%s\n' "$line"
            done
        fi
    } > "$manifest_tmp.merged"
    mv -f "$manifest_tmp.merged" "$manifest"
    rm -f "$manifest_tmp"
}
trap finalize_manifest EXIT

installed=0
backed_up=0
while IFS= read -r rel; do
    [ -z "$rel" ] && continue
    f="$target/$rel"

    if [ -e "$f" ] || [ -L "$f" ]; then
        do_backup=false
        if [ -L "$f" ]; then
            do_backup=true
        elif list_contains "$rel" "$prev_rels"; then
            pcksum="$(prev_cksum_for "$rel")"
            if [ -n "$pcksum" ]; then
                [ "$(file_cksum "$f")" = "$pcksum" ] || do_backup=true
            else
                cmp -s "$f" "$src/$rel" || do_backup=true
            fi
        else
            do_backup=true
        fi
        if [ "$do_backup" = true ]; then
            bak="$(unique_bak "$f")"
            if [ -L "$f" ]; then
                mv "$f" "$bak"
            else
                cp -p "$f" "$bak"
            fi
            backed_up=$((backed_up + 1))
            echo "backed up existing $rel to $(basename "$bak")"
        fi
    fi

    cp "$src/$rel" "$f"
    printf '%s\t%s\n' "$(file_cksum "$f")" "$rel" >> "$manifest_tmp"
    installed=$((installed + 1))
    if [ "$is_darwin" = true ]; then
        xattr -dr com.apple.quarantine "$f" 2>/dev/null || true
    fi
done <<<"$bundle_files"

removed=0
while IFS= read -r line; do
    [ -z "$line" ] && continue
    rel="$(manifest_rel "$line")"
    if ! is_valid_rel "$rel"; then
        echo "warning: skipping unsafe manifest entry: $line" >&2
        continue
    fi
    list_contains "$rel" "$bundle_files" && continue
    f="$target/$rel"
    [ -e "$f" ] || [ -L "$f" ] || continue
    cksum_field="$(manifest_cksum "$line")"
    if [ -L "$f" ] || [ -z "$cksum_field" ] || [ "$(file_cksum "$f")" != "$cksum_field" ]; then
        echo "kept (edited, no longer in this bundle): $rel"
    else
        rm -f "$f"
        removed=$((removed + 1))
        echo "removed: $rel (no longer in this bundle)"
    fi
done <<<"$prev_list"

merge_global_config() {
    local snippet="$here/global.json"
    local cdir="${XDG_CONFIG_HOME:-$HOME/.config}/opencode"
    local cfg="$cdir/opencode.json"
    [ -f "$snippet" ] || { echo "global.json missing from the bundle; skipping global config"; return 0; }
    if [ -f "$cdir/opencode.jsonc" ]; then
        echo "global config: $cdir/opencode.jsonc exists and has comments; not touching it."
        echo "  merge $snippet into it by hand (your existing values should win)."
        return 0
    fi
    if [ ! -e "$cfg" ]; then
        mkdir -p "$cdir"
        cp "$snippet" "$cfg"
        echo "global config: wrote $cfg"
        return 0
    fi
    if ! command -v jq >/dev/null 2>&1; then
        echo "global config: jq not found; merge $snippet into $cfg by hand (your existing values should win)."
        return 0
    fi
    if ! jq -e 'type == "object"' "$cfg" >/dev/null 2>&1; then
        echo "global config: $cfg is not a JSON object; not touching it. Merge $snippet by hand."
        return 0
    fi
    local tmp_snip="$cdir/.global.snippet.$$" tmp="$cdir/.opencode.json.tmp.$$"
    local snip_filter="." has_perm has_hs
    local fail_msg="global config: jq failed; $cfg left unchanged. Merge $snippet by hand."
    has_perm="$(jq -r 'has("permission") and (.permission | type != "object")' "$cfg")" \
        || { echo "$fail_msg"; return 0; }
    if [ "$has_perm" = "true" ]; then
        echo "global config: 'permission' in $cfg is not an object; leaving it alone (add \"hindsight_*\": \"deny\" yourself)."
        snip_filter="$snip_filter | del(.permission)"
    fi
    # mcp.hindsight is atomic: an existing entry (any shape) is kept as is.
    has_hs="$(jq -r '(.mcp | type) == "object" and (.mcp | has("hindsight"))' "$cfg")" \
        || { echo "$fail_msg"; return 0; }
    if [ "$has_hs" = "true" ]; then
        snip_filter="$snip_filter | del(.mcp.hindsight)"
    fi
    if ! jq "$snip_filter" "$snippet" > "$tmp_snip" \
        || ! jq -s '.[0] * .[1]' "$tmp_snip" "$cfg" > "$tmp"; then
        rm -f "$tmp" "$tmp_snip"
        echo "$fail_msg"
        return 0
    fi
    rm -f "$tmp_snip"
    local same added
    if ! same="$([ "$(jq -S . "$tmp")" = "$(jq -S . "$cfg")" ] && echo yes || echo no)" \
        || ! added="$(jq -r -n --slurpfile a "$cfg" --slurpfile b "$tmp" '($b[0] | keys) - ($a[0] | keys) | join(", ")')"; then
        rm -f "$tmp"
        echo "$fail_msg"
        return 0
    fi
    if [ "$same" = yes ]; then
        rm -f "$tmp"
        echo "global config already up to date ($cfg)"
        return 0
    fi
    local gbak="$cfg.bak.$(date -u +%Y%m%dT%H%M%SZ)"
    if ! cp -pL "$cfg" "$gbak"; then
        rm -f "$tmp"
        echo "global config: backup failed; $cfg left unchanged."
        return 0
    fi
    if [ -L "$cfg" ]; then
        # Write through the link so a dotfiles symlink survives.
        cat "$tmp" > "$cfg" || echo "global config: writing through $cfg failed; restore from $(basename "$gbak")"
        rm -f "$tmp"
    else
        mv -f "$tmp" "$cfg"
    fi
    echo "global config: merged into $cfg (backup $(basename "$gbak"))"
    echo "  top-level keys added: ${added:-none (existing keys extended)}"
}

if [ "$do_global" = true ]; then
    merge_global_config
else
    echo "global config: skipped (--no-global-config)"
fi

pf="$pdir/question-guard.js"
if { [ -f "$pf" ] && [ ! -L "$pf" ] && grep -q 'export const QuestionGuard' "$pf"; } || { [ -L "$pf" ] && [ ! -e "$pf" ]; }; then
    rm -f "$pf"
    echo "removed old question-guard plugin: $pf"
elif [ -e "$pf" ] || [ -L "$pf" ]; then
    echo "kept (not ours): $pf"
fi

skill_install
echo "installed $installed agent(s), backed up $backed_up, removed $removed ($target)"

case ":$PATH:" in
    *":$bindir:"*) ;;
    *) echo "warning: $bindir is not on your PATH; add it to your shell profile, e.g. export PATH=\"\$HOME/.local/bin:\$PATH\"" >&2 ;;
esac

echo "to share the OpenCode environment with your shells, add this line to ~/.zshrc or ~/.bashrc:"
echo "    . \"$dest/bin/opencode-env.sh\""
echo "done. Run 'oc', then /connect and choose GitHub Copilot (first time only)."
