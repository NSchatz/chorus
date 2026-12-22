#!/usr/bin/env bash
# tools/changes.sh and tools/conventions/check-changes.sh, in throwaway repositories: fragments
# with odd names and contents, the next version, the assembled CHANGELOG.md, and which pull
# requests are asked for a fragment. Needs no network and changes nothing here.
#
#   bash tools/changes-test.sh
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT="$(pwd)"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
fails=0
pass() { echo "ok   $1"; }
fail() {
    echo "FAIL $1: $2" >&2
    fails=$((fails + 1))
}
unset CHORUS_GATE_PR CHORUS_GATE_BASE CHORUS_GATE_BRANCH
# The checks need no pinned tool here (tools/conventions/lib.sh).
export CHORUS_CONVENTIONS_TOOLS=1 GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.invalid GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.invalid

# expect <case> <code> <text> <command...>: the exit code, and the text in what it printed.
expect() {
    local name="$1" code="$2" text="$3" got=0
    shift 3
    "$@" > "$T/out" 2>&1 || got=$?
    if [ "$got" != "$code" ]; then
        fail "$name" "exit $got, not $code: $(cat "$T/out")"
    elif ! grep -q -F -- "$text" "$T/out"; then
        fail "$name" "did not print '$text': $(cat "$T/out")"
    else
        pass "$name"
    fi
}
# tree: a fresh repository in $R with the scripts, a changelog at v0.2.0 and the version files.
tree() {
    R="$(mktemp -d "$T/r.XXXX")"
    mkdir -p "$R/tools/conventions" "$R/changes" "$R/firmware/src" "$R/crates/a/src"
    cp tools/changes.sh "$R/tools/"
    cp tools/conventions/lib.sh tools/conventions/check-changes.sh "$R/tools/conventions/"
    echo "the rules" > "$R/changes/README.md"
    printf '# Changelog\n\nAbout.\n\n## v0.2.0 (2026-10-06)\n\n- Two.\n\n## v0.1.0 (2026-09-30)\n\n- One.\n' > "$R/CHANGELOG.md"
    printf '[workspace.package]\nversion = "0.2.0"\n\n[workspace.dependencies]\nother = { version = "0.2.0" }\n' > "$R/Cargo.toml"
    printf '[[package]]\nname = "chorus-a"\nversion = "0.2.0"\n\n[[package]]\nname = "other"\nversion = "0.2.0"\nsource = "registry"\n' > "$R/Cargo.lock"
    echo '#define CHORUS_SESSION_SOFTWARE "chorus-endpoint 0.2.0"' > "$R/firmware/src/session.c"
    echo code > "$R/crates/a/src/lib.rs"
    git -C "$R" init -q -b main
    commit base
    BASE="$(git -C "$R" rev-parse HEAD)"
}
commit() { git -C "$R" add -A && git -C "$R" commit -q --allow-empty -m "$1"; }
changes() { bash "$R/tools/changes.sh" "$@"; }
frag() { printf -- '- %s\n' "$2" > "$R/changes/$1"; }

# --- the form of a fragment --------------------------------------------------

tree
expect no_fragment_is_well_formed 0 "0 waiting" changes check
frag task-290.fix.md "A fix."
frag A_b-9.feature.md "A feature."
frag x.major.md "A major."
expect three_kinds_are_well_formed 0 "3 waiting" changes check
while IFS= read -r odd; do
    tree
    frag "$odd" "Text."
    expect "odd_name_is_refused: $odd" 1 "not named changes/<branch>" changes check
done <<'NAMES'
task-1.minor.md
task-1.md
task-1.fix.txt
task-1.fix.md.orig
task 1.fix.md
task.1.fix.md
.fix.md
.hidden.fix.md
-x.fix.md
täsk.fix.md
$(id).fix.md
README.fix.MD
NAMES
tree
printf -- '- x\n' > "$R/changes/a"$'\n'"b.fix.md"
expect a_newline_in_a_name_is_refused 1 "not named changes/<branch>" changes check
tree
mkdir "$R/changes/task"
frag task/1.fix.md "Text."
expect a_folder_is_refused 1 "not named changes/<branch>" changes check
tree
mkdir "$R/changes/task.fix.md"
expect a_folder_named_as_a_fragment_is_refused 1 "not a regular file" changes check
tree
: > "$R/changes/a.fix.md"
expect an_empty_fragment_is_refused 1 "empty" changes check
for bad in 'No dash.' '-No space.' '- ' '## v9.9.9 (2026-01-01)' '* A star.' ''; do
    tree
    printf -- '- Good.\n%s\n' "$bad" > "$R/changes/a.fix.md"
    expect "a_bad_line_is_refused: '$bad'" 1 "every line is one change" changes check
done
# shellcheck disable=SC2016 # a fragment's own text
for html in '<!-- hidden' 'a <details> b' '`<!--`' '</p>' '<?x'; do
    tree
    frag a.fix.md "$html"
    expect "raw_html_is_refused: $html" 1 "raw HTML can hide" changes check
done
tree
frag a.fix.md 'Below 5 < 6, and x<5.'
expect a_less_than_sign_is_no_html 0 "1 waiting" changes check
tree
printf -- '- Text.\r\n' > "$R/changes/a.fix.md"
expect a_carriage_return_is_refused 1 "every line is one change" changes check

n=a_branch_becomes_a_name
got="$(for b in task/290 a.b/c 'x y' ä/z /; do changes name "$b"; done | paste -sd' ' -)"
if [ "$got" = "task-290 a-b-c x-y z change" ]; then pass "$n"; else fail "$n" "$got"; fi

# --- the next version --------------------------------------------------------

while read -r from kinds want; do
    tree
    for k in ${kinds//,/ }; do frag "a.$k.md" "Text."; done
    n="next_${from}_${kinds}_is_$want"
    got="$(changes next "$from" 2>&1)" || true
    if [ "$got" = "$want" ]; then pass "$n"; else fail "$n" "$got"; fi
done <<'TABLE'
0.2.0 fix 0.2.1
0.2.9 fix 0.2.10
0.2.3 feature 0.3.0
0.9.1 feature,fix 0.10.0
0.2.3 major 0.3.0
0.9.9 major,feature,fix 0.10.0
1.2.3 fix 1.2.4
1.2.3 feature 1.3.0
1.2.3 major,fix 2.0.0
TABLE
tree
expect next_without_a_fragment_is_refused 1 "no fragment waits" changes next 0.2.0
frag a.fix.md x
for v in 0.2 v0.2.0 0.02.0 '' 0.2.0-rc1; do
    expect "next_after_'$v'_is_refused" 1 "is not a version" changes next "$v"
done

# --- the assembled changelog -------------------------------------------------

tree
frag b.fix.md "Fix b."
printf -- '- Fix a.' > "$R/changes/a.fix.md"
frag c.major.md "Major c."
changes assemble 0.3.0 2026-12-21
n=assemble_writes_the_section_and_removes_the_fragments
want='# Changelog

About.

## v0.3.0 (2026-12-21)

### Major changes

- Major c.

### Fixes

- Fix a.
- Fix b.

## v0.2.0 (2026-10-06)

- Two.

## v0.1.0 (2026-09-30)

- One.'
if [ "$(cat "$R/CHANGELOG.md")" = "$want" ] && [ "$(ls "$R/changes")" = README.md ]; then
    pass "$n"
else
    fail "$n" "$(cat "$R/CHANGELOG.md"; ls "$R/changes")"
fi
n=sections_are_read_back
if [ "$(changes newest)" = 0.3.0 ] && [ "$(changes section 0.2.0)" = "- Two." ] && [ "$(changes section 0.1.0)" = "- One." ]; then
    pass "$n"
else
    fail "$n" "$(changes newest) '$(changes section 0.2.0)' '$(changes section 0.1.0)'"
fi
expect an_absent_section_is_refused 1 "nothing under v0.1" changes section 0.1.1
expect assembling_nothing_is_refused 1 "no fragment waits" changes assemble 0.4.0 2026-12-21
sed -i 's/^## v0.3.0 .*/## 0.3.0/' "$R/CHANGELOG.md"
expect a_heading_of_another_form_is_refused 1 "first '## ' heading" changes newest

# --- the files that state the version ----------------------------------------

tree
expect the_version_files_agree 0 "version: 0.2.0 in" changes agree
for f in Cargo.toml Cargo.lock firmware/src/session.c; do
    tree
    sed -i '0,/0\.2\.0/ s/0\.2\.0/0.2.1/' "$R/$f"
    expect "a_version_that_differs_is_named: $f" 1 "says '0.2.1', CHANGELOG.md says 0.2.0" changes agree
done
tree
sed -i 's/^## v0.2.0/## v0.3.0/' "$R/CHANGELOG.md"
expect the_changelog_ahead_is_refused 1 "firmware/src/session.c says '0.2.0'" changes agree
n=bump_writes_them_all_and_no_dependency
if changes bump > /dev/null && [ "$(grep -c 0.3.0 "$R/Cargo.toml" "$R/Cargo.lock" | paste -sd' ' -)" = "$R/Cargo.toml:1 $R/Cargo.lock:1" ] &&
    grep -A1 '"other"' "$R/Cargo.lock" | grep -q '"0.2.0"' && grep -q 'other = { version = "0.2.0"' "$R/Cargo.toml"; then
    pass "$n"
else
    fail "$n" "$(cat "$R/Cargo.toml" "$R/Cargo.lock")"
fi
tree
: > "$R/firmware/src/session.c"
expect a_file_that_states_none_is_refused 1 "firmware/src/session.c says ''" changes agree

# --- which pull requests are asked for a fragment ----------------------------

check() {
    (cd "$R" && env CHORUS_GATE_PR="${PR:-400}" CHORUS_GATE_BASE="$BASE" CHORUS_GATE_BRANCH=task/400 \
        bash tools/conventions/check-changes.sh)
}
touch_file() { mkdir -p "$R/$(dirname "$1")" && echo changed >> "$R/$1"; }

for f in crates/a/src/lib.rs crates/a/Cargo.toml Cargo.lock web/src/x.js web/dist/x.js firmware/src/x.c \
    firmware/boards/x.conf deploy/compose.yaml config/sync.conf third_party/opus/x.c newthing/x \
    deploy/THIRD-PARTY-NOTICES.md deploy/soloist/THIRD-PARTY-NOTICES.md docs/control-page.md \
    integrations/homeassistant/custom_components/chorus/x.py; do
    tree
    touch_file "$f"
    commit "a: b"
    expect "asked: $f" 1 "Add the file changes/task-400.fix.md" check
done
for f in docs/x.md README.md web/README.md crates/a/tests/x.rs crates/a/examples/x.rs firmware/tests/x.c \
    web/test/x.js web/live/x.js fixtures/x/y .github/workflows/ci.yml tools/x.sh tools/bench/x.sh Makefile \
    .config/nextest.toml integrations/homeassistant/uv.lock; do
    tree
    touch_file "$f"
    commit "a: b"
    expect "not_asked: $f" 0 "none needed" check
done

tree
touch_file crates/a/src/lib.rs
frag task-400.fix.md "A fix."
commit "a: b"
expect a_fragment_answers 0 "brings one" check
frag task-400.minor.md "A fix."
expect a_malformed_one_is_refused 1 "not a well-formed fragment" check
tree
git -C "$R" rm -q crates/a/src/lib.rs
commit "a: b"
expect a_removed_file_is_asked_too 1 "Add the file" check
tree
touch_file crates/a/src/lib.rs
commit "a: b

No-user-change: a refactor"
expect a_commit_can_say_none_is_needed 0 "a refactor" check
tree
touch_file crates/a/src/lib.rs
commit "a: b

No-user-change:"
expect a_commit_must_say_why 1 "Add the file" check
for p in 292 293 295 296 297; do
    tree
    touch_file crates/a/src/lib.rs
    commit "a: b"
    PR=$p expect "not_asked_as_it_was_open: #$p" 0 "was open before this rule" check
done
for p in 294 298; do PR=$p expect "asked: #$p" 1 "Add the file" check; done
BASE=nothing expect an_unknown_base_is_refused 1 "is not a commit" check
n=outside_a_pull_request_only_the_form_is_checked
expect "$n" 0 "asked on its CI run" bash -c "cd '$R' && bash tools/conventions/check-changes.sh"

tree
echo "- Sneaked." >> "$R/CHANGELOG.md"
commit "a: b"
expect an_edit_of_the_changelog_is_refused 1 "release's own pull request alone" check

# waiting_tree: another pull request's fragment waits on main.
waiting_tree() {
    tree
    frag other.fix.md "Another's."
    commit fragment
    BASE="$(git -C "$R" rev-parse HEAD)"
}
waiting_tree
git -C "$R" rm -q changes/other.fix.md
touch_file docs/x.md
commit "docs: x"
expect a_docs_change_cannot_remove_a_fragment 1 "a fragment on main waits for the next release" check
waiting_tree
git -C "$R" mv changes/other.fix.md changes/mine.fix.md
touch_file crates/a/src/lib.rs
commit "a: b"
expect a_renamed_fragment_is_not_a_new_one 1 "removed or renamed: changes/other.fix.md" check
waiting_tree
git -C "$R" rm -q changes/other.fix.md
touch_file crates/a/src/lib.rs
commit "a: b

No-user-change: reverts #5, which was never released"
expect a_revert_can_remove_its_fragment 0 "reverts #5" check

# release_tree: v0.3.0 assembled from one fragment that was on main.
release_tree() {
    tree
    frag a.feature.md "A feature."
    commit fragment
    BASE="$(git -C "$R" rev-parse HEAD)"
    changes assemble 0.3.0 2026-12-21
}
release_tree
touch_file Cargo.toml
commit "release: v0.3.0"
expect a_release_is_not_asked 0 "this is the release of v0.3.0" check
release_tree
touch_file crates/a/src/lib.rs
commit "release: v0.3.0"
expect a_release_with_another_change_is_refused 1 "changes only the version and the changelog" check
release_tree
sed -i 's/^- One\.$/- Another one./' "$R/CHANGELOG.md"
commit "release: v0.3.0"
expect a_release_keeps_the_older_sections 1 "release's own pull request alone" check

release_tree
frag late.major.md "Late."
commit "release: v0.3.0"
expect a_release_that_leaves_a_fragment_is_refused 1 "these fragments reached main after this release was written" check

# v0.2.0 folded into v0.3.0, as when v0.2.0 could never be released.
tree
changes assemble 0.3.0 2026-12-21 fold
commit "release: v0.3.0"
expect a_release_may_fold_the_newest_in 0 "this is the release of v0.3.0" check
sed -i '/was never released/d' "$R/CHANGELOG.md"
commit "release: v0.3.0"
expect a_release_must_say_what_it_folded 1 "release's own pull request alone" check
tree
changes assemble 0.3.0 2026-12-21 fold
sed -i 's/^- One\.$/- Another one./' "$R/CHANGELOG.md"
commit "release: v0.3.0"
expect a_fold_keeps_the_sections_before 1 "release's own pull request alone" check
tree
sed -i '/^## v0.2.0/,/^- Two/d' "$R/CHANGELOG.md"
commit "a: revert"
expect a_reverted_release_is_told_what_to_do 1 "give it up for the next one" check
tree
sed -i 's/^- Two\.$/### Notes\n\n- Two./' "$R/CHANGELOG.md"
expect a_fold_of_an_unknown_heading_is_refused 1 "that no kind of change writes" changes assemble 0.3.0 2026-12-21 fold

release_tree
sed -i 's/^### Features$/### New/' "$R/CHANGELOG.md"
commit "release: v0.3.0"
expect a_release_heading_that_cannot_be_folded_is_refused 1 "could not take this heading over" check
# v0.3.0, which had v0.2.0 folded in, folded into v0.3.1: both stay named.
tree
changes assemble 0.3.0 2026-12-21 fold
commit "release: v0.3.0"
BASE="$(git -C "$R" rev-parse HEAD)"
changes assemble 0.3.1 2026-12-21 fold
commit "release: v0.3.1"
expect a_second_fold_names_both 0 "this is the release of v0.3.1" check
sed -i '/^v0.2.0 was/d' "$R/CHANGELOG.md"
commit "release: v0.3.1"
expect a_second_fold_that_forgets_the_first_is_refused 1 "release's own pull request alone" check

n=ci_passes_the_branch
# shellcheck disable=SC2016 # the workflow's own text
if [ "$(grep -c 'CHORUS_GATE_BRANCH: ${{ github.head_ref }}' "$ROOT/.github/workflows/ci.yml")" = 2 ]; then
    pass "$n"
else
    fail "$n" "ci.yml's two gate steps do not both pass the branch"
fi

if [ "$fails" -ne 0 ]; then
    echo "changes: $fails failed" >&2
    exit 1
fi
