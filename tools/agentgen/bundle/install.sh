#!/usr/bin/env bash
# Installs/merges this bundle's agents into ~/.claude/agents. Existing
# files that are not ours (not listed in a previous install's manifest,
# or listed but edited since — tracked by a checksum in the manifest)
# are backed up to <name>.bak-<timestamp> before being overwritten;
# files this bundle previously installed but no longer ships are
# removed; anything else already there is left alone. Re-running is
# safe. `./install.sh --uninstall` reverses a merge using the manifest
# it wrote, keeping (as a .bak-<timestamp>) any file edited since
# install rather than deleting it. Bash 3.2 / BSD-tool compatible: no
# associative arrays, no mapfile, no GNU-only flags.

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
        *)
            usage
            exit 2
            ;;
    esac
elif [ "$#" -gt 1 ]; then
    usage
    exit 2
fi

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
src="$here/agents"
claude_dir="$HOME/.claude"
target="$claude_dir/agents"
manifest="$target/.claude-agents-manifest"
skills_src="$here/skills/illustrate"
skills_target="$claude_dir/skills/illustrate"
ts="$(date +%Y%m%d-%H%M%S)"
TAB="$(printf '\t')"

# True (grep match) if $1 appears as a whole line in the newline-separated
# list $2.
list_contains() {
    printf '%s\n' "$2" | grep -Fxq -- "$1"
}

# Prints the frontmatter `name:` value of $1, or nothing if it has none.
get_agent_name() {
    awk '
        /^---$/ { count++; next }
        count == 1 && /^name:[ \t]*/ {
            sub(/^name:[ \t]*/, "")
            print
            exit
        }
        count >= 2 { exit }
    ' "$1" 2>/dev/null || true
}

# Manifest lines are "<checksum fields>\t<rel>", or a bare "<rel>" for
# older manifests written before checksums were recorded. These two
# helpers split a line back into its parts; manifest_cksum prints an
# empty line when there is none.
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

# Prints "<crc> <size>" for file $1, using POSIX cksum (drops its
# trailing filename field, which we store separately anyway).
file_cksum() {
    local file="$1"
    set -- $(cksum "$file")
    printf '%s %s\n' "$1" "$2"
}

# Prints a backup path for $1 (a full "<dest>" path, without the
# ".bak-<ts>" suffix) that does not already exist, so a second backup in
# the same run -- or a second install/uninstall in the same second --
# never overwrites one made earlier: "$1.bak-$ts", then that with our
# pid appended, then that with a counter appended.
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

# Prints the checksum field recorded for rel $1 in $prev_list, or an
# empty string if none is recorded. Also empty if $1 isn't in $prev_list
# at all -- callers that need to tell the two apart check prev_rels
# first.
prev_cksum_for() {
    # printf | while reads from a pipe, so bash runs the loop body in a
    # subshell; the `return` below only ends that subshell once a match
    # is found, it doesn't return from prev_cksum_for itself. That's
    # fine here: the match was already printed to stdout before the
    # return, and stdout -- captured by every caller via
    # $(prev_cksum_for ...) -- is all that matters; the subshell's exit
    # status is discarded.
    printf '%s\n' "$prev_list" | while IFS= read -r line; do
        [ -z "$line" ] && continue
        if [ "$(manifest_rel "$line")" = "$1" ]; then
            manifest_cksum "$line"
            return
        fi
    done
}

# True if $1 is safe to build "$target/$1" from and matches one of the
# only two shapes this installer itself ever writes: a top-level
# "<name>.md", or "bin/<name>". Used to sanitize every path read back
# out of a manifest before it's used with rm/mv, so a stray or
# maliciously edited manifest line (empty, absolute, or containing a
# ".." segment) can't point us outside $target.
is_valid_rel() {
    case "$1" in
        ""|/*) return 1 ;;
        ..|../*|*/../*|*/..) return 1 ;;
    esac
    case "$1" in
        *.md)
            case "$1" in
                */*) return 1 ;;
            esac
            return 0
            ;;
        bin/*)
            case "$1" in
                bin/*/*|bin/) return 1 ;;
            esac
            return 0
            ;;
        *)
            return 1 ;;
    esac
}

# The bundled skill (skills/illustrate) lives in a folder of its own, marked
# so a re-install replaces only what this bundle put there: a folder without
# the marker is the user's and is moved aside as a backup first. Other
# skills are never touched.
skill_marker=".agents-roster-install"

skill_install() {
    [ -d "$skills_src" ] || return 0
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
    link_target="$(readlink "$target")"
    echo "error: $target is a symlink to $link_target" >&2
    echo "installing here would write into that location; remove the symlink or copy this bundle's files there manually" >&2
    exit 1
fi

if [ "$mode" = "uninstall" ]; then
    skill_uninstall
    if [ ! -f "$manifest" ]; then
        echo "no install manifest found at $manifest; nothing to uninstall"
        exit 0
    fi
    prev_list="$(cat "$manifest")"

    removed=0
    kept=0
    while IFS= read -r line; do
        [ -z "$line" ] && continue
        rel="$(manifest_rel "$line")"
        if ! is_valid_rel "$rel"; then
            echo "warning: skipping unsafe manifest entry: $line" >&2
            continue
        fi
        cksum_field="$(manifest_cksum "$line")"
        dest="$target/$rel"
        if [ -e "$dest" ] || [ -L "$dest" ]; then
            edited=false
            if [ -L "$dest" ]; then
                # A symlink here was put there by the user (we never
                # install one), so it's always "edited" -- and we must
                # never read through it to decide otherwise.
                edited=true
            elif [ -n "$cksum_field" ]; then
                [ "$(file_cksum "$dest")" = "$cksum_field" ] || edited=true
            elif [ -f "$src/$rel" ]; then
                cmp -s "$dest" "$src/$rel" || edited=true
            fi
            if [ "$edited" = true ]; then
                bak="$(unique_bak "$dest")"
                # mv, never cp: for a symlink this renames the link
                # itself and never dereferences it.
                mv "$dest" "$bak"
                kept=$((kept + 1))
                if [ -L "$bak" ]; then
                    echo "kept (replaced with a symlink since install): $rel -> $(basename "$bak")"
                else
                    echo "kept (edited since install): $rel -> $(basename "$bak")"
                fi
            else
                rm -f "$dest"
                removed=$((removed + 1))
                echo "removed: $rel"
            fi
        fi
    done <<<"$prev_list"

    rm -f "$manifest"
    rmdir "$target/bin" 2>/dev/null || true

    baks="$(find "$target" \( -name '*.bak-*' \) \( -type f -o -type l \) 2>/dev/null || true)"
    if [ -n "$baks" ]; then
        echo "backups left in place, restore manually if wanted:"
        printf '%s\n' "$baks"
    fi

    echo "uninstalled $removed file(s), kept $kept edited file(s) as backups, from $target"
    echo "left in place: anything not installed by this bundle"
    exit 0
fi

# --- install / merge ---

mkdir -p "$target/bin"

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

bundle_files="$(cd "$src" && find . -type f | sed 's#^\./##' | sort)"

is_darwin=false
if [ "$(uname -s)" = "Darwin" ]; then
    is_darwin=true
fi

# The manifest for this run is built incrementally: one line appended
# right after each file's copy succeeds, below. That way, if `set -e`
# aborts the loop partway (a bad permission, a full disk, ...), every
# file this run actually wrote is still tracked. On EXIT (success or
# abort) we merge those lines with whatever the previous manifest still
# accounts for -- files this run never reached, but that are still on
# disk under that old entry -- and move the result over the real
# manifest in one step, so a crash never leaves a half-written manifest.
manifest_tmp="$target/.claude-agents-manifest.tmp.$$"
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
    dest="$target/$rel"
    mkdir -p "$(dirname "$dest")"

    if [ -e "$dest" ] || [ -L "$dest" ]; then
        do_backup=false
        if [ -L "$dest" ]; then
            # A symlink here was put there by the user (we never install
            # one), so it's always backed up -- and we must never read
            # through it to compare checksums/content.
            do_backup=true
        elif list_contains "$rel" "$prev_rels"; then
            pcksum="$(prev_cksum_for "$rel")"
            if [ -n "$pcksum" ]; then
                [ "$(file_cksum "$dest")" = "$pcksum" ] || do_backup=true
            else
                cmp -s "$dest" "$src/$rel" || do_backup=true
            fi
        else
            do_backup=true
        fi
        if [ "$do_backup" = true ]; then
            bak="$(unique_bak "$dest")"
            if [ -L "$dest" ]; then
                # Move the link itself out of the way -- never dereference
                # it -- so the outside file it points at is untouched.
                mv "$dest" "$bak"
            else
                cp -p "$dest" "$bak"
            fi
            backed_up=$((backed_up + 1))
            echo "backed up existing $rel to $(basename "$bak")"
        fi
    fi

    # $dest is never a symlink at this point: either it never was one, or
    # the do_backup block above just moved the link itself out of the way.
    cp "$src/$rel" "$dest"
    printf '%s\t%s\n' "$(file_cksum "$dest")" "$rel" >> "$manifest_tmp"
    installed=$((installed + 1))
    if [ "$is_darwin" = true ]; then
        xattr -dr com.apple.quarantine "$dest" 2>/dev/null || true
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
    if ! list_contains "$rel" "$bundle_files"; then
        dest="$target/$rel"
        if [ -L "$dest" ]; then
            # A symlink here was put there by the user, replacing a file
            # this bundle used to ship; leave it -- move the link itself
            # aside as a backup rather than deleting or following it.
            bak="$(unique_bak "$dest")"
            mv "$dest" "$bak"
            echo "kept (replaced with a symlink, no longer in this bundle): $rel -> $(basename "$bak")"
        elif [ -e "$dest" ]; then
            rm -f "$dest"
            removed=$((removed + 1))
            echo "removed: $rel (no longer in this bundle)"
        fi
    fi
done <<<"$prev_list"

chmod +x "$target"/bin/* 2>/dev/null || true

# The manifest itself is written by finalize_manifest above, on EXIT.

# Warn about user .md files whose frontmatter `name:` collides with one
# of ours: Claude Code identifies agents by `name:`, not file name.
bundle_agent_names="$(printf '%s\n' "$bundle_files" | grep '\.md$' | sed 's/\.md$//')"
for existing in "$target"/*.md; do
    [ -e "$existing" ] || continue
    rel="$(basename "$existing")"
    case "$rel" in
        *.bak-*) continue ;;
    esac
    if list_contains "$rel" "$bundle_files"; then
        continue
    fi
    name="$(get_agent_name "$existing")"
    [ -z "$name" ] && continue
    if list_contains "$name" "$bundle_agent_names"; then
        echo "warning: $rel has name: $name, which collides with our agent '$name'; Claude Code identifies agents by name:, so this file may shadow it" >&2
    fi
done

skill_install
echo "installed $installed, backed up $backed_up, removed $removed ($target)"
echo "start with:  claude --agent orchestrator"
