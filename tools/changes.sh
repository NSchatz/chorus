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
#   bash tools/changes.sh assemble <x.y.z> <date> fold
#                                                   the same, with the newest section, of a version that
#                                                   was never released, folded into the new one
#   bash tools/changes.sh foldable <x.y.z>          that section has only headings that fold reads
#   bash tools/changes.sh agree                     every file that states the version says the newest
#   bash tools/changes.sh bump                      write the newest version into those files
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
        elif lines="$(grep -n '<[A-Za-z/!?]' "$f")"; then
            printf "changes: %s: raw HTML can hide the notes after it; write it without the '<', in code too:\n%s\n" "$f" "$lines"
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

foldable() {
    ! section "$1" | grep '^#' | grep -v -x -e '### Major changes' -e '### Features' -e '### Fixes' ||
        refuse "v$1 has a heading in CHANGELOG.md that no kind of change writes (above); use ### Major changes, ### Features or ### Fixes"
}

assemble() {
    local ver="$1" date="$2" fold="${3:-}" kind title files f out was="" text=""
    if [ -n "$fold" ]; then
        was="$(newest)"
        text="$(section "$was")"
        foldable "$was"
    fi
    out="$(mktemp)"
    {
        awk '/^## / {exit} {print}' CHANGELOG.md
        echo "## v$ver ($date)"
        if [ -n "$fold" ]; then
            echo
            awk '/^###/ {exit} NF' <<< "$text"
            echo "v$was was never released; its changes are here."
        fi
        for kind in major feature fix; do
            case "$kind" in
                major) title='### Major changes' ;;
                feature) title='### Features' ;;
                fix) title='### Fixes' ;;
            esac
            mapfile -d '' -t files < <(entries | grep -z "\.$kind\.md\$" || true)
            [ "${#files[@]}" -gt 0 ] || grep -q -x -F "$title" <<< "$text" || continue
            printf '\n%s\n\n' "$title"
            awk -v h="$title" '/^###/ {on = $0 == h; next} on && NF' <<< "$text"
            # awk ends a last line that has no newline.
            [ "${#files[@]}" -eq 0 ] || awk 1 "${files[@]}"
        done
        echo
        awk -v skip="${fold:+1}" '/^## / && n++ >= skip + 0 {on = 1} on' CHANGELOG.md
    } > "$out"
    cat "$out" > CHANGELOG.md
    rm -f "$out"
    while IFS= read -r -d '' f; do rm -- "$f"; done < <(entries)
}

# The files that state chorus's version: the workspace in Cargo.toml (every crate takes it from
# there), the workspace's crates in Cargo.lock (the packages with no source), and what the
# firmware calls itself in its hello.
agree() {
    local want got rc=0 name crates=0
    want="$(newest)"
    # say <file> <version it states>
    say() {
        [ "$2" = "$want" ] && return 0
        echo "version: $1 says '$2', CHANGELOG.md says $want"
        rc=1
    }
    got="$(sed -n '/^\[workspace\.package\]$/,/^\[/ s/^version = "\(.*\)"$/\1/p' Cargo.toml)"
    say Cargo.toml "$got"
    while read -r name got; do
        crates=$((crates + 1))
        say "Cargo.lock's $name" "$got"
    done < <(awk -F'"' 'function out() {if (name != "" && !src) print name, ver; name = ""; src = 0}
        /^\[\[package\]\]/ {out()} /^name = / {name = $2} /^version = / {ver = $2} /^source = / {src = 1} END {out()}' Cargo.lock)
    [ "$crates" -gt 0 ] || say Cargo.lock "no crate of this workspace"
    got="$(sed -n 's/^#define CHORUS_SESSION_SOFTWARE "chorus-endpoint \(.*\)"$/\1/p' firmware/src/session.c)"
    say firmware/src/session.c "$got"
    [ "$rc" = 0 ] && echo "version: $want in CHANGELOG.md, Cargo.toml, Cargo.lock ($crates crates) and firmware/src/session.c"
    return "$rc"
}

bump() {
    local want
    want="$(newest)"
    sed -i '/^\[workspace\.package\]$/,/^\[/ s/^version = ".*"$/version = "'"$want"'"/' Cargo.toml
    awk -v v="$want" 'function out(  i) {for (i = 1; i <= n; i++) {if (!src && l[i] ~ /^version = /) l[i] = "version = \"" v "\""; print l[i]} n = 0; src = 0}
        /^\[\[package\]\]/ {out(); pkg = 1} !pkg {print; next} /^source = / {src = 1} {l[++n] = $0} END {out()}' Cargo.lock > Cargo.lock.new
    mv Cargo.lock.new Cargo.lock
    sed -i 's/^\(#define CHORUS_SESSION_SOFTWARE "chorus-endpoint \).*"$/\1'"$want"'"/' firmware/src/session.c
    agree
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
        [ "${4:-}" = fold ] || [ -z "${4:-}" ] || refuse "'$4' is not fold"
        [ "${4:-}" = fold ] || next 0.0.0 > /dev/null
        check > /dev/null || refuse "a fragment is malformed (tools/changes.sh check)"
        newest > /dev/null
        assemble "$2" "$3" "${4:-}"
        ;;
    foldable) is_version "${2:-}" && foldable "$2" ;;
    agree) agree ;;
    bump) bump ;;
    *) refuse "usage: tools/changes.sh check | foldable <x.y.z> | agree | bump | name <branch> | newest | section <x.y.z> | next <x.y.z> | assemble <x.y.z> <date> [fold]" ;;
esac
