#!/usr/bin/env bash
# Rule "Change fragments": every file in changes/ is a well-formed fragment (tools/changes.sh),
# and a pull request that touches anything a user gets adds or edits one, or says in a commit
# message why it needs none (`No-user-change: <why>`); changes/README.md says it for people.
# A fragment already on main is removed by a release alone, or with that line (a revert).
# CHANGELOG.md is edited by the release's own pull request alone (tools/release-next.sh), known
# by what it does: a newer version on top, the older sections as they were (or the newest of
# them folded in, as never released), and no fragment left.
# On a pull request CI exports CHORUS_GATE_PR and CHORUS_GATE_BASE, as for check-adrs.sh, and
# CHORUS_GATE_BRANCH; without them only the fragments' form is checked.
. "$(dirname "$0")/lib.sh"
rule="Change fragments"
bash tools/changes.sh check || { fail "$rule" "a file in changes/ is not a well-formed fragment"; exit 1; }
if [ -z "${CHORUS_GATE_PR:-}" ]; then
    echo "change fragments: whether a pull request brings one is asked on its CI run"
    exit 0
fi
# Open when this rule was written, and so not asked for a fragment. A closed list.
case "$CHORUS_GATE_PR" in
    292 | 293 | 295 | 296 | 297)
        echo "change fragments: #$CHORUS_GATE_PR was open before this rule; none is asked of it"
        exit 0
        ;;
esac
base="${CHORUS_GATE_BASE:-}"
git cat-file -e "$base^{commit}" 2> /dev/null ||
    { fail "$rule" "CHORUS_GATE_BASE '$base' is not a commit; what this pull request changes is unknown"; exit 1; }

# Paths that change nothing for a user: docs, tests, and tools, CI and conventions.
no_user() {
    case "$1" in
        # In an image, and a page the server serves (crates/server/src/control/mod.rs).
        deploy/*THIRD-PARTY-NOTICES.md | docs/control-page.md) return 1 ;;
        docs/* | *.md) ;;
        crates/*/tests/* | crates/*/examples/* | crates/soloist-fake/* | fixtures/*) ;;
        firmware/tests/* | firmware/check/* | web/test/* | web/live/* | web/smoke/* | web/playwright.config.js) ;;
        config/sim-* | config/measure.conf | config/verification.conf | audio-path.conf | real-time-acquisitions.conf) ;;
        integrations/homeassistant/custom_components/*) return 1 ;;
        integrations/homeassistant/*) ;;
        tools/* | .github/* | .config/* | Makefile | mise.toml | mise.lock | deny.toml) ;;
        .clang-format | .gitignore | .gitleaks.toml | .shellcheckrc | .yamllint | .yamllintignore) ;;
        *) return 1 ;;
    esac
}
changed() { git diff --no-renames --name-only -z "$@" "$base"...HEAD --; }

release=0
if ! git diff --quiet "$base"...HEAD -- CHANGELOG.md && git cat-file -e "$base:CHANGELOG.md" 2> /dev/null; then
    old="$(git show "$base:CHANGELOG.md" | awk '/^## / {on = 1} on')"
    older="$(awk '/^## / && n++ {on = 1} on' <<< "$old")"
    new="$(awk '/^## / {on = 1} on' CHANGELOG.md)"
    was="$(head -n 1 <<< "$old" | sed -E 's/^## v([0-9.]+) .*/\1/')"
    now="$(bash tools/changes.sh newest)" || { fail "$rule" "CHANGELOG.md has no version on top"; exit 1; }
    top="$(printf '%s\n' "$was" "$now" | sort -V | tail -n 1)"
    kept=0
    if [[ "$new" == *$'\n'"$old" ]]; then
        removed="$(changed --diff-filter=D | tr '\0' '\n' | grep -c '^changes/' || true)"
        [ "$removed" = 0 ] || kept=1
    elif bash tools/changes.sh section "$now" | grep -q -x -F "v$was was never released; its changes are here." &&
        [[ "$new" == *$'\n'"$older" ]]; then
        kept=1
        # The versions it had folded in itself stay named: release-tag-check.sh reads that.
        while read -r v; do
            bash tools/changes.sh section "$now" | grep -q "^$v was " || kept=0
        done < <(git show "$base:CHANGELOG.md" | awk '/^## / {n++} n == 1' | grep -o -E '^v[0-9.]+ was ' | cut -d' ' -f1)
    fi
    if [ "$now" = "$was" ] || [ "$top" != "$now" ] || [ "$kept" = 0 ]; then
        fail "$rule" "CHANGELOG.md is written by the release's own pull request alone (make release); undo the edit and put the change in a file in changes/. A release that cannot be finished is not reverted: give it up for the next one (docs/release.md)"
        exit 1
    fi
    bash tools/changes.sh foldable "$now" ||
        { fail "$rule" "should v$now have to be given up, the next release could not take this heading over"; exit 1; }
    left="$(git ls-tree --name-only HEAD changes/ | grep -v -x changes/README.md || true)"
    if [ -n "$left" ]; then
        printf '%s\n' "$left"
        fail "$rule" "these fragments reached main after this release was written, so its notes and maybe its version lack them; close this pull request, delete its branch and run make release again"
        exit 1
    fi
    release=1
fi

why="$(git log --no-merges --format=%B "$base..HEAD" | grep -m 1 -E '^No-user-change: +[^ ]' || true)"
gone="$(changed --diff-filter=D | tr '\0' '\n' | grep '^changes/.*\.\(fix\|feature\|major\)\.md$' || true)"
if [ "$release" = 0 ] && [ -n "$gone" ] && [ -z "$why" ]; then
    printf 'removed or renamed: %s\n' "$gone"
    fail "$rule" "a fragment on main waits for the next release; put it back under its name. If its change is reverted here, put the line 'No-user-change: <why>' in a commit message (changes/README.md)"
    exit 1
fi

user=()
while IFS= read -r -d '' f; do
    no_user "$f" && continue
    if [ "$release" = 1 ]; then
        case "$f" in Cargo.toml | Cargo.lock | firmware/src/session.c) continue ;; esac
    fi
    user+=("$f")
done < <(changed)
if [ "$release" = 1 ]; then
    [ "${#user[@]}" -eq 0 ] ||
        { fail "$rule" "a release's pull request changes only the version and the changelog, not ${user[*]}"; exit 1; }
    echo "change fragments: this is the release of v$now"
elif [ "${#user[@]}" -eq 0 ]; then
    echo "change fragments: nothing here changes what a user gets; none needed"
elif changed --diff-filter=AM | tr '\0' '\n' | grep -q '^changes/.*\.\(fix\|feature\|major\)\.md$'; then
    echo "change fragments: this pull request brings one"
elif [ -n "$why" ]; then
    echo "change fragments: none, $why"
else
    name="<branch>"
    [ -z "${CHORUS_GATE_BRANCH:-}" ] || name="$(bash tools/changes.sh name "$CHORUS_GATE_BRANCH")"
    printf 'changed: %s\n' "${user[@]}" | head -n 10
    fail "$rule" "this pull request changes what a user gets and has no fragment. Add the file changes/$name.fix.md (or .feature.md, or .major.md when a user must act), one line per change, '- ' and what it means for a user. If a user gets nothing new, put the line 'No-user-change: <why>' in a commit message instead (changes/README.md)"
    exit 1
fi
