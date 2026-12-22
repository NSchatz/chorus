#!/usr/bin/env bash
# The change fragments of changes/ and the CHANGELOG.md they become (changes/README.md has the
# rules, docs/release.md the release). It reads and writes this checkout alone.
#
#   bash tools/changes.sh check                     every fragment is well-formed
#   bash tools/changes.sh name <branch>             a branch's part of its fragment's file name
#   bash tools/changes.sh newest                    CHANGELOG.md's newest version, x.y.z
#   bash tools/changes.sh section <x.y.z>           that version's part of CHANGELOG.md
#   bash tools/changes.sh next <x.y.z>              the version the fragments make after that one
#   bash tools/changes.sh assemble <x.y.z> <date>   the fragments into CHANGELOG.md, then removed
#
# Exit 0, or 1 with the reason.
set -euo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.."

refuse() {
    echo "changes: REFUSED: $*" >&2
    exit 1
}
is_version() { [[ "$1" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] || refuse "'$1' is not a version x.y.z"; }

# Everything in changes/ but its README, sorted, NUL-separated: a file nobody meant is refused
# by its name, not passed over.
entries() { find changes -mindepth 1 -maxdepth 1 ! -name README.md -print0 | sort -z; }

check() {
    local f n=0 rc=0 lines
    local name='^changes/[A-Za-z0-9_][A-Za-z0-9_-]*\.(fix|feature|major)\.md$'
    while IFS= read -r -d '' f; do
        n=$((n + 1))
        if ! [[ "$f" =~ $name ]]; then
            printf 'changes: %q: not named changes/<branch>.<fix|feature|major>.md, the branch in letters, digits, - and _\n' "$f"
            rc=1
        elif [ ! -f "$f" ] || [ -L "$f" ]; then
            echo "changes: $f: not a regular file"
            rc=1
        elif [ ! -s "$f" ]; then
            echo "changes: $f: empty; write one '- ' line per change"
            rc=1
        elif lines="$(grep -n -v -E '^- [^[:space:]]' "$f")" || lines="$(grep -n $'\r' "$f")"; then
            printf "changes: %s: every line is one change, '- ' and its text (no blank line, no carriage return):\n%s\n" "$f" "$lines"
            rc=1
        fi
    done < <(entries)
    [ "$rc" = 0 ] && echo "changes: $n waiting, all well-formed"
    return "$rc"
}

newest() {
    local v
    v="$(awk '/^## / && !n++' CHANGELOG.md |
        sed -n -E 's/^## v([0-9]+\.[0-9]+\.[0-9]+) \([0-9]{4}-[0-9]{2}-[0-9]{2}\)$/\1/p')"
    [ -n "$v" ] || refuse "CHANGELOG.md's first '## ' heading is not '## vX.Y.Z (YYYY-MM-DD)'"
    echo "$v"
}

# Without the blank lines around it.
section() {
    local text
    text="$(awk -v h="## v$1 (" '/^## / {on = index($0, h) == 1; next} on' CHANGELOG.md | sed '/./,$!d')"
    [ -n "$text" ] || refuse "CHANGELOG.md has nothing under v$1"
    printf '%s\n' "$text"
}

# fix raises z, feature y; major x, but y while x is 0: 1.0.0 is only ever asked for by name.
next() {
    local x y z kinds
    IFS=. read -r x y z <<< "$1"
    kinds="$(entries | tr '\0' '\n' | sed -E 's/.*\.([a-z]+)\.md$/\1/')"
    [ -n "$kinds" ] || refuse "no fragment waits in changes/"
    if grep -qx major <<< "$kinds" && [ "$x" -gt 0 ]; then
        echo "$((x + 1)).0.0"
    elif grep -qx -e major -e feature <<< "$kinds"; then
        echo "$x.$((y + 1)).0"
    else
        echo "$x.$y.$((z + 1))"
    fi
}

assemble() {
    local ver="$1" date="$2" kind files f out
    out="$(mktemp)"
    {
        awk '/^## / {exit} {print}' CHANGELOG.md
        echo "## v$ver ($date)"
        for kind in major feature fix; do
            mapfile -d '' -t files < <(entries | grep -z "\.$kind\.md\$" || true)
            [ "${#files[@]}" -gt 0 ] || continue
            case "$kind" in
                major) printf '\n### Major changes\n\n' ;;
                feature) printf '\n### Features\n\n' ;;
                fix) printf '\n### Fixes\n\n' ;;
            esac
            # awk ends a last line that has no newline.
            awk 1 "${files[@]}"
        done
        echo
        awk '/^## / {on = 1} on' CHANGELOG.md
    } > "$out"
    cat "$out" > CHANGELOG.md
    rm -f "$out"
    while IFS= read -r -d '' f; do rm -- "$f"; done < <(entries)
}

case "${1:-}" in
    check) check ;;
    name) printf '%s\n' "${2:?a branch}" | sed -e 's/[^A-Za-z0-9_-]/-/g' -e 's/^-*//' -e 's/^$/change/' ;;
    newest) newest ;;
    section) is_version "${2:-}" && section "$2" ;;
    next) is_version "${2:-}" && check > /dev/null && next "$2" ;;
    assemble)
        is_version "${2:-}"
        [[ "${3:-}" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || refuse "'${3:-}' is not a date YYYY-MM-DD"
        next 0.0.0 > /dev/null
        check > /dev/null || refuse "a fragment is malformed (tools/changes.sh check)"
        newest > /dev/null
        assemble "$2" "$3"
        ;;
    *) refuse "usage: tools/changes.sh check | name <branch> | newest | section <x.y.z> | next <x.y.z> | assemble <x.y.z> <date>" ;;
esac
