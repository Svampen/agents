#!/usr/bin/env bash
# Installs the OpenCode roster as global opencode agent files.
#  - agents/*.md are merged into ${XDG_CONFIG_HOME:-$HOME/.config}/opencode/agents.
#    Files that are not ours (not in a previous install's manifest, or edited
#    since -- tracked by a checksum in the manifest) are backed up to
#    <name>.bak-<timestamp> before being overwritten; files a previous install
#    shipped but this bundle no longer does are removed if unmodified.
#  - bin/oc goes to ${XDG_DATA_HOME:-$HOME/.local/share}/opencode-agents/bin/oc
#    and ~/.local/bin/oc is symlinked to it.
# `./install.sh --uninstall` removes only manifest-tracked, unmodified agent
# files plus the launcher and its symlink. Never touches opencode.json.
# Bash 3.2 / BSD-tool compatible.

if [ -z "${BASH_VERSION:-}" ]; then
    echo "run with bash: ./install.sh" >&2
    exit 2
fi

set -euo pipefail

usage() {
    echo "usage: $0 [--uninstall]" >&2
}

mode="install"
if [ "$#" -eq 1 ]; then
    case "$1" in
        --uninstall) mode="uninstall" ;;
        *) usage; exit 2 ;;
    esac
elif [ "$#" -gt 1 ]; then
    usage
    exit 2
fi

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
src="$here/agents"
target="${XDG_CONFIG_HOME:-$HOME/.config}/opencode/agents"
manifest="$target/.opencode-agents-manifest"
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

if [ -L "$target" ]; then
    echo "error: $target is a symlink to $(readlink "$target")" >&2
    echo "installing here would write into that location; remove the symlink or copy this bundle's agents there manually" >&2
    exit 1
fi
refuse_symlinked_dest

if [ "$mode" = "uninstall" ]; then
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
    echo "uninstalled: removed $removed agent file(s), kept $kept edited file(s) in $target"
    exit 0
fi

# --- install / merge ---

if [ ! -d "$src" ] || [ ! -f "$here/bin/oc" ]; then
    echo "bundle is incomplete: need agents/ and bin/oc next to install.sh" >&2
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

echo "installed $installed agent(s), backed up $backed_up, removed $removed ($target)"

case ":$PATH:" in
    *":$bindir:"*) ;;
    *) echo "warning: $bindir is not on your PATH; add it to your shell profile, e.g. export PATH=\"\$HOME/.local/bin:\$PATH\"" >&2 ;;
esac

echo "done. Run 'oc', then /connect and choose GitHub Copilot (first time only)."
