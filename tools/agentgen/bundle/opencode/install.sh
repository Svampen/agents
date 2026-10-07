#!/usr/bin/env bash
# Installs the OpenCode roster (GitHub Copilot profile) to
# ${XDG_DATA_HOME:-$HOME/.local/share}/opencode-agents and symlinks
# ~/.local/bin/oc to its launcher. `./install.sh --uninstall` removes
# exactly that. Never touches ~/.config/opencode. Bash 3.2 compatible.

if [ -z "${BASH_VERSION:-}" ]; then
    echo "run with bash: ./install.sh" >&2
    exit 2
fi

set -euo pipefail

mode="install"
if [ "$#" -gt 1 ]; then
    echo "usage: $0 [--uninstall]" >&2
    exit 2
fi
if [ "$#" -eq 1 ]; then
    case "$1" in
        --uninstall) mode="uninstall" ;;
        *) echo "usage: $0 [--uninstall]" >&2; exit 2 ;;
    esac
fi

src="$(cd "$(dirname "$0")" && pwd)"
dest="${XDG_DATA_HOME:-$HOME/.local/share}/opencode-agents"
bindir="$HOME/.local/bin"
link="$bindir/oc"
marker=".opencode-agents-install"
target="$dest/bin/oc"

# Physical path of $1's parent directory joined with its basename, so two
# spellings of one location (/tmp vs /c/Users/.../Temp, /var vs /private/var)
# compare equal. Empty output if the parent does not exist.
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
    b="$(canon "$target")"
    [ -n "$a" ] && [ -n "$b" ] && [ "$a" = "$b" ]
}

refuse_symlinked_dest() {
    if [ -L "$dest" ]; then
        echo "refusing to remove $dest: it is a symlink; remove it yourself if you want it gone" >&2
        exit 1
    fi
}

if [ "$mode" = "uninstall" ]; then
    refuse_symlinked_dest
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
    # Backups (oc.bak-*) are the user's files; leave them.
    echo "uninstalled"
    exit 0
fi

for f in bin/oc profiles/copilot.jsonc prompts; do
    if [ ! -e "$src/$f" ]; then
        echo "bundle is incomplete: missing $f" >&2
        exit 1
    fi
done

refuse_symlinked_dest
if [ -e "$dest" ] || [ -L "$dest" ]; then
    if [ ! -f "$dest/$marker" ]; then
        echo "refusing to replace $dest: it has no $marker file from a previous install" >&2
        exit 1
    fi
    rm -rf "$dest"
fi

mkdir -p "$dest"
cp -R "$src/bin" "$src/profiles" "$src/prompts" "$dest/"
chmod +x "$dest/bin/oc"
date -u +"installed %Y-%m-%dT%H:%M:%SZ" > "$dest/$marker"
echo "installed to $dest"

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
ln -s "$target" "$link"
echo "linked $link -> $target"

case ":$PATH:" in
    *":$bindir:"*) ;;
    *) echo "warning: $bindir is not on your PATH; add it to your shell profile, e.g. export PATH=\"\$HOME/.local/bin:\$PATH\"" >&2 ;;
esac

echo "done. Run 'oc', then /connect and choose GitHub Copilot (first time only)."
