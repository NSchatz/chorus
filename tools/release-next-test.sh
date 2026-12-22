#!/usr/bin/env bash
# `make release`, `make release-status` and `make release-verify` (tools/release-next.sh,
# tools/release-verify.sh) against a bare git origin in a temporary directory, a stub `gh` and a
# stub registry: every exit code, a run at each step and again after each failure, and a main
# that moves. The full gate's answer is a stub too (tools/full-gate-green-test.sh has the real
# one). Publishes nothing and needs no network.
#
#   bash tools/release-next-test.sh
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
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.invalid GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.invalid
export CHORUS_RELEASE_POLL_SECONDS=0 CHORUS_RELEASE_POLLS=20 GH_REPO=o/r
unset MAKEFLAGS MAKELEVEL VERSION

# --- stubs -------------------------------------------------------------------

mkdir "$T/bin"
# $GH holds: published and draft (the tags that have such a release), runs (one "<id> <status>
# <conclusion>" a line, one per question, the last one staying; one ending in "publishes" publishes),
# pr (the open pull request's branch), log (every call that writes), and no-<verb> for a failure.
cat > "$T/bin/gh" <<'STUB'
#!/usr/bin/env bash
case "$1 $2" in
    "release view")
        [ ! -e "$GH/no-view" ] || { echo "HTTP 502: Bad Gateway" >&2; exit 1; }
        if grep -q -x "$3" "$GH/published" 2> /dev/null; then draft=false
        elif grep -q -x "$3" "$GH/draft" 2> /dev/null; then draft=true
        else echo "release not found" >&2; exit 1; fi
        if [ -e "$GH/release.json" ]; then cat "$GH/release.json"; else echo "{\"isDraft\": $draft}"; fi
        ;;
    "release download") cp "$GH"/files/* "$5" ;;
    "run list")
        [ ! -e "$GH/no-runs" ] || { echo "HTTP 502: Bad Gateway" >&2; exit 1; }
        line="$(head -n 1 "$GH/runs" 2> /dev/null)"
        [ "$(wc -l < "$GH/runs" 2> /dev/null || echo 0)" -le 1 ] || sed -i 1d "$GH/runs"
        [[ "$line" != *publishes ]] || echo "$6" >> "$GH/published"
        read -r id status conclusion _ <<< "$line"
        jq -n --arg i "$id" --arg s "$status" --arg c "$conclusion" 'if $i == "" then [] else
            [{databaseId: ($i | tonumber), status: $s, conclusion: (if $c == "none" then "" else $c end)}] end'
        ;;
    "pr list")
        if [[ " $* " == *" --state merged "* ]]; then
            [ ! -e "$GH/no-merged" ] || exit 1
            # $GH/merged holds "<branch> <commit>" lines.
            while read -r b c; do
                [[ " $* " != *" --head $b "* ]] || jq -n --arg c "$c" '{isCrossRepository: false, mergeCommit: {oid: $c}}'
            done < <(cat "$GH/merged" 2> /dev/null) | jq -s .
            exit 0
        fi
        jq -n --arg b "$(cat "$GH/pr" 2> /dev/null)" '[{number: 5, headRefName: "task/1", url: "u5", isCrossRepository: false},
            {number: 6, headRefName: "release/v9.9.9", url: "u6", isCrossRepository: true}]
            + (if $b == "" then [] else [{number: 7, headRefName: $b, url: "u7", isCrossRepository: false}] end)'
        ;;
    "pr create")
        [ ! -e "$GH/no-create" ] || exit 1
        while [ $# -gt 0 ]; do
            [ "$1" != --head ] || { echo "$2" > "$GH/pr"; echo "pr $2" >> "$GH/log"; }
            shift
        done
        echo https://example.invalid/pull/7
        ;;
    *) echo "unexpected: gh $*" >&2; exit 64 ;;
esac
STUB
# `mise exec <crane> -- crane digest <ref>`: $GH/registry holds "<name>:<tag> <digest>" lines.
cat > "$T/bin/mise" <<'STUB'
#!/usr/bin/env bash
while [ "$1" != -- ]; do shift; done
[ "$2 $3" = "crane digest" ] || exit 64
grep "^${4##*/} " "$GH/registry" | cut -d' ' -f2 | grep .
STUB
chmod +x "$T/bin/gh" "$T/bin/mise"
PATH="$T/bin:$PATH"

commit() { git -C "$R" add -A && git -C "$R" commit -q --allow-empty -m "$1"; }
push() { git -C "$R" push -q origin main; }
on_origin() { git -C "$R" ls-remote origin "$1" | cut -f1; }
# world: an origin whose main is at v0.2.0, tagged and released, and a clone of it in $R.
world() {
    W="$(mktemp -d "$T/w.XXXX")"
    R="$W/clone"
    GH="$W/gh"
    export GH
    mkdir "$GH"
    git init -q --bare -b main "$W/origin.git"
    git clone -q "$W/origin.git" "$R" 2> /dev/null
    git -C "$R" checkout -q -B main
    mkdir -p "$R/tools" "$R/changes" "$R/firmware/src"
    cp tools/changes.sh tools/release-next.sh "$R/tools/"
    # The stubs answer from $GH/gate (green unless it holds another exit code) and $GH/no-verify.
    # shellcheck disable=SC2016 # the stub's own text
    printf '#!/usr/bin/env bash\necho "gate? $1" >> "$GH/asked"\nexit "$(cat "$GH/gate" 2> /dev/null || echo 0)"\n' > "$R/tools/full-gate-green.sh"
    # shellcheck disable=SC2016 # the stub's own text
    printf '#!/usr/bin/env bash\necho "verify $1" >> "$GH/log"\n[ ! -e "$GH/no-verify" ]\n' > "$R/tools/release-verify.sh"
    echo "the rules" > "$R/changes/README.md"
    printf '# Changelog\n\n## v0.2.0 (2026-10-06)\n\n- Two.\n' > "$R/CHANGELOG.md"
    printf '[workspace.package]\nversion = "0.2.0"\n' > "$R/Cargo.toml"
    printf '[[package]]\nname = "chorus-a"\nversion = "0.2.0"\n' > "$R/Cargo.lock"
    echo '#define CHORUS_SESSION_SOFTWARE "chorus-endpoint 0.2.0"' > "$R/firmware/src/session.c"
    commit "release: v0.2.0"
    git -C "$R" tag -a v0.2.0 -m v0.2.0
    push
    git -C "$R" push -q origin v0.2.0
    echo v0.2.0 > "$GH/published"
}
frag() {
    printf -- '- %s\n' "$2" > "$R/changes/$1"
    commit "a: $1"
    push
}
# merge_release: the open release pull request squash-merged, as GitHub does it; $C is its commit.
merge_release() {
    git -C "$R" fetch -q origin
    git -C "$R" merge -q --squash "origin/$(cat "$GH/pr")" > /dev/null 2>&1
    commit "release (#7)"
    push
    merged_at_head
}
merged_at_head() {
    C="$(git -C "$R" rev-parse HEAD)"
    echo "$(cat "$GH/pr") $C" >> "$GH/merged"
    rm -f "$GH/pr"
}
# to_merged: v0.3.0's release pull request is merged and untagged.
to_merged() {
    world
    frag a.feature.md "A feature."
    # shellcheck disable=SC2119
    next > /dev/null || true
    merge_release
    rm -f "$GH/log"
}
# shellcheck disable=SC2120 # most calls pass no argument
next() { (cd "$R" && bash tools/release-next.sh "$@"); }
ok=1
# step <code> <text> <command...>: one step of case $n.
step() {
    local code="$1" text="$2" got=0
    shift 2
    "$@" > "$T/out" 2>&1 || got=$?
    if [ "$got" != "$code" ] || ! grep -q -F -- "$text" "$T/out"; then
        fail "$n" "exit $got, not $code with '$text': $(cat "$T/out")"
        ok=0
    fi
}
is() { [ "$1" = "$2" ] || { fail "$n" "'$1' is not '$2'"; ok=0; }; }
begin() {
    n="$1"
    ok=1
}
end() { [ "$ok" = 0 ] || pass "$n"; }

# --- a release from its start to its end ------------------------------------

begin nothing_waits
world
step 0 "nothing to do" next
is "$(cat "$GH/log")" "verify 0.2.0"
step 0 "no release is under way; 0 fragment(s) wait" next --status
touch "$GH/no-verify"
step 1 "does not check out from outside" next
end

begin a_whole_release
world
frag a.fix.md "A fix."
frag b.feature.md "A feature."
step 0 "2 fragment(s) wait" next --status
step 3 "opened the release pull request of v0.3.0" next
is "$(cat "$GH/log")" "pr release/v0.3.0"
is "$(git -C "$W/origin.git" show release/v0.3.0:CHANGELOG.md)" "# Changelog

## v0.3.0 ($(date -u +%F))

### Features

- A feature.

### Fixes

- A fix.

## v0.2.0 (2026-10-06)

- Two."
is "$(git -C "$W/origin.git" show release/v0.3.0:Cargo.toml | tail -n 1)" 'version = "0.3.0"'
is "$(git -C "$W/origin.git" show release/v0.3.0:firmware/src/session.c)" '#define CHORUS_SESSION_SOFTWARE "chorus-endpoint 0.3.0"'
is "$(git -C "$W/origin.git" ls-tree --name-only release/v0.3.0 changes/)" changes/README.md
is "$(git -C "$W/origin.git" log -1 --format=%s release/v0.3.0)" "release: v0.3.0"
is "$(git -C "$R" worktree list | wc -l)" 1
# Again while it is open: nothing new.
step 3 "for the release pull request #7 to merge: u7" next
step 3 "missing: the merge of #7" next --status
is "$(cat "$GH/log")" "pr release/v0.3.0"
merge_release
step 3 "missing: the tag v0.3.0" next --status
is "$(on_origin refs/tags/v0.3.0)" ""
printf '%s\n' "90 queued none" "90 in_progress none" "90 completed success publishes" > "$GH/runs"
step 0 "v0.3.0 is done" next
is "$(on_origin 'refs/tags/v0.3.0^{}')" "$C"
is "$(git -C "$R" cat-file -t v0.3.0)" tag
is "$(cat "$GH/log")" "pr release/v0.3.0
verify 0.3.0"
step 0 "nothing to do" next
step 0 "no release is under way" next --status
end

begin a_moved_main_does_not_move_the_tag
to_merged
frag later.fix.md "Later."
echo x >> "$R/CHANGELOG.md"
commit "a: touches the changelog"
push
echo 3 > "$GH/gate"
step 3 "git push origin $C:refs/heads/gate/v0.3.0" next
is "$(tail -n 1 "$GH/asked")" "gate? $C"
echo 0 > "$GH/gate"
echo "90 completed success publishes" > "$GH/runs"
step 0 "v0.3.0 is done" next
is "$(on_origin 'refs/tags/v0.3.0^{}')" "$C"
[ "$(on_origin refs/heads/main)" != "$C" ] || is main moved
# What landed after the release starts the next one.
step 3 "opened the release pull request of v0.3.1" next
end

# --- a failure at each step, and again ---------------------------------------

begin the_full_gate_is_asked_first
to_merged
echo 3 > "$GH/gate"
step 3 "WAITING: for a green full gate on the release commit. If none runs: gh workflow run nightly.yml --ref main" next
step 3 "missing: a green full gate" next --status
echo 1 > "$GH/gate"
step 1 "the full gate is not green on its commit $C" next
is "$(on_origin refs/tags/v0.3.0)" ""
end

begin a_branch_that_was_not_pushed
world
frag a.fix.md x
printf '#!/bin/sh\nexit 1\n' > "$W/origin.git/hooks/pre-receive"
chmod +x "$W/origin.git/hooks/pre-receive"
step 1 "release/v0.2.1 was not pushed" next
is "$(git -C "$R" worktree list | wc -l)" 1
rm "$W/origin.git/hooks/pre-receive"
step 3 "opened the release pull request of v0.2.1" next
end

begin a_pull_request_that_was_not_opened
world
frag a.fix.md x
touch "$GH/no-create"
step 1 "its pull request was not opened; run again" next
rm "$GH/no-create"
step 3 "release/v0.2.1 is on origin already" next
is "$(cat "$GH/log")" "pr release/v0.2.1"
# With another fragment on main since, the branch is not the release any more.
rm "$GH/pr"
frag b.fix.md y
step 1 "release/v0.2.1 is on origin from before main's fragments changed. Delete the branch" next
git -C "$R" push -q origin :refs/heads/release/v0.2.1
step 3 "opened the release pull request of v0.2.1" next
end

begin a_tag_that_was_not_pushed
to_merged
printf '#!/bin/sh\nexit 1\n' > "$W/origin.git/hooks/pre-receive"
chmod +x "$W/origin.git/hooks/pre-receive"
step 1 "the tag v0.3.0 was not pushed; run again" next
rm "$W/origin.git/hooks/pre-receive"
echo "90 completed success publishes" > "$GH/runs"
step 0 "v0.3.0 is done" next
end

begin a_local_tag_elsewhere_is_refused
to_merged
git -C "$R" tag -a v0.3.0 -m x HEAD~1
step 1 "this checkout has another v0.3.0" next
is "$(on_origin refs/tags/v0.3.0)" ""
end

begin a_failed_run
to_merged
printf '%s\n' "90 in_progress none" "90 completed failure" > "$GH/runs"
step 1 "run 90 of release.yml ended as failure" next
frag fix.fix.md "The fix."
# Again, with a fragment waiting: the same answer, and the two ways on.
step 1 "To try again: gh run rerun 90 --failed, then make release. To give v0.3.0 up for a new version: make release VERSION=0.3.1" next
step 3 "missing: a finished run of release.yml" next --status
is "$(cat "$GH/log" 2> /dev/null)" ""
printf '%s\n' "90 in_progress none" "90 completed success publishes" > "$GH/runs"
step 0 "v0.3.0 is done" next
end

begin a_run_that_never_starts_or_never_ends
to_merged
step 3 "no run of release.yml has started on v0.3.0" next
echo "90 in_progress none" > "$GH/runs"
step 3 "run 90 of release.yml is still going" next
end

begin a_green_run_that_published_nothing
to_merged
echo "90 completed success" > "$GH/runs"
step 1 "is green but the release v0.3.0 is absent" next
echo v0.3.0 > "$GH/draft"
step 1 "is green but the release v0.3.0 is draft" next
end

begin a_release_that_does_not_check_out
to_merged
echo "90 completed success publishes" > "$GH/runs"
touch "$GH/no-verify"
step 1 "is published, but does not check out" next
step 1 "is published, but does not check out" next
end

begin github_or_origin_not_answering
world
touch "$GH/no-view"
step 1 "could not tell whether GitHub has the release" next
step 1 "could not tell whether GitHub has the release" next --status
rm "$GH/no-view"
git -C "$R" remote set-url origin "$W/absent.git"
step 1 "could not fetch main" next
step 1 "could not fetch main" next --status
to_merged
touch "$GH/no-runs"
step 1 "could not read release.yml's runs" next
step 1 "could not read release.yml's runs" next --status
to_merged
echo 2 > "$GH/gate"
step 1 "the full gate's answer could not be read; run again" next
! grep -q VERSION= "$T/out" || is "an unreadable answer" "offers to give up"
step 1 "release: FAILED" next --status
touch "$GH/no-merged"
step 1 "could not read the merged release pull request" next --status
end

# --- giving a version up ------------------------------------------------------

# origin_changelog <branch>: its CHANGELOG.md, without the title and the dates.
origin_changelog() { git -C "$W/origin.git" show "$1:CHANGELOG.md" | sed -n -e '/^## /,$ { s/ (.*)$//; /./p }'; }
# to_given_up: v0.3.0's gate is red, and the release pull request of v0.3.1 is open.
to_given_up() {
    to_merged
    echo 1 > "$GH/gate"
    frag fix.fix.md "The fix."
    step 3 "opened the release pull request of v0.3.1" next 0.3.1
    echo 0 > "$GH/gate"
}

begin a_red_gate_gives_nothing_up_by_itself
to_merged
echo 1 > "$GH/gate"
step 1 "To try again: gh workflow run nightly.yml --ref main. To give v0.3.0 up for a new version: make release VERSION=0.3.1" next
frag fix.feature.md "More."
step 1 "make release VERSION=0.4.0" next
step 3 "missing: a green full gate" next --status
is "$(git -C "$R" ls-remote --heads origin 'refs/heads/release/v0.[34].[01]' | grep -c -v 'v0.3.0$')" 0
end

begin a_version_given_up_by_name
to_given_up
grep -q "To undo that before the merge: gh pr close https://example.invalid/pull/7 --delete-branch" "$T/out" || is "$(cat "$T/out")" undo
is "$(origin_changelog release/v0.3.1)" "## v0.3.1
v0.3.0 was never released; its changes are here.
### Features
- A feature.
### Fixes
- The fix.
## v0.2.0
- Two."
step 3 "GitHub release v0.3.0; #7 would give it up" next --status
step 3 "for the release pull request #7 to merge" next
merge_release
echo "91 completed success publishes" > "$GH/runs"
step 0 "v0.3.1 is done" next
is "$(on_origin 'refs/tags/v0.3.1^{}')" "$C"
is "$(on_origin refs/tags/v0.3.0)" ""
end

begin giving_up_is_undone_by_closing_its_pull_request
to_given_up
rm "$GH/pr"
git -C "$R" push -q origin :refs/heads/release/v0.3.1
echo "90 completed success publishes" > "$GH/runs"
step 0 "v0.3.0 is done" next
end

begin only_the_next_version_gives_one_up
to_merged
step 1 "the next version is v0.3.1, not VERSION=0.5.0" next 0.5.0
step 3 "opened the release pull request of v0.3.1" next 0.3.1
is "$(origin_changelog release/v0.3.1)" "## v0.3.1
v0.3.0 was never released; its changes are here.
### Features
- A feature.
## v0.2.0
- Two."
to_merged
step 3 "opened the release pull request of v1.0.0" next 1.0.0
end

begin a_tagged_version_given_up_keeps_its_tag
to_merged
echo "90 completed failure" > "$GH/runs"
step 1 "ended as failure" next
TAG="$(on_origin refs/tags/v0.3.0)"
step 3 "opened the release pull request of v0.3.1" next 0.3.1
is "$(on_origin refs/tags/v0.3.0)" "$TAG"
end

begin what_is_running_published_or_unread_is_not_given_up
to_merged
echo "90 completed failure" > "$GH/runs"
step 1 "ended as failure" next
echo "90 in_progress none" > "$GH/runs"
step 1 "still running on v0.3.0, so it is not given up" next 0.3.1
touch "$GH/no-runs"
step 1 "could not read release.yml's runs, so v0.3.0 is not given up" next 0.3.1
rm "$GH/no-runs"
touch "$GH/no-view"
step 1 "could not tell whether GitHub has the release v0.3.0" next 0.3.1
rm "$GH/no-view"
# Published while the run was being asked about, then before.
echo "90 completed success publishes" > "$GH/runs"
step 1 "v0.3.0 is published now, so it is not given up" next 0.3.1
step 1 "nothing to release as 0.3.1" next 0.3.1
is "$(on_origin refs/heads/release/v0.3.1)" ""
end

begin a_version_published_after_all_stops_the_open_release
to_given_up
touch "$GH/no-view"
step 1 "could not tell whether GitHub has the release v0.3.0" next
rm "$GH/no-view"
echo v0.3.0 >> "$GH/published"
step 1 "v0.3.0 is published, but CHANGELOG.md for v0.3.1 calls it never released. Close it (gh pr close 7 --delete-branch)" next
step 1 "calls it never released. Close it (gh pr close 7 --delete-branch)" next --status
# Closed with its branch kept: the branch is not used.
rm "$GH/pr"
git -C "$R" tag -a v0.3.0 -m x "$C"
git -C "$R" push -q origin v0.3.0
step 1 "calls it never released. Delete the branch" next
git -C "$R" push -q origin :refs/heads/release/v0.3.1
step 3 "opened the release pull request of v0.3.1" next
is "$(origin_changelog release/v0.3.1 | head -n 3)" "## v0.3.1
### Fixes
- The fix."
end

begin a_version_published_after_all_stops_the_tag
to_given_up
merge_release
echo v0.3.0 >> "$GH/published"
step 1 "v0.3.0 is published, but CHANGELOG.md for v0.3.1 calls it never released. Give v0.3.1 up too" next
is "$(on_origin refs/tags/v0.3.1)" ""
step 3 "opened the release pull request of v0.3.2" next 0.3.2
is "$(origin_changelog release/v0.3.2 | head -n 3)" "## v0.3.2
v0.3.0 was released after all; its changes are here too.
v0.3.1 was never released; its changes are here."
end

begin a_fragment_that_lands_beside_an_open_release
world
frag a.fix.md "A fix."
step 3 "opened the release pull request of v0.2.1" next
frag big.major.md "A major change."
step 3 "gh pr close 7 --delete-branch" next
# Merged all the same: never tagged, and the version that takes over counts it.
merge_release
step 3 "still holds fragments" next --status
step 1 "make release VERSION=0.3.0" next
is "$(on_origin refs/tags/v0.2.1)" ""
step 3 "opened the release pull request of v0.3.0" next 0.3.0
is "$(origin_changelog release/v0.3.0)" "## v0.3.0
v0.2.1 was never released; its changes are here.
### Major changes
- A major change.
### Fixes
- A fix.
## v0.2.0
- Two."
end

begin an_open_release_updated_from_main_still_holds_the_fragment
world
frag a.fix.md x
step 3 "opened" next
frag b.fix.md y
git -C "$R" fetch -q origin
git -C "$R" checkout -q --detach origin/release/v0.2.1
git -C "$R" merge -q -m "a: update" origin/main > /dev/null
git -C "$R" push -q origin HEAD:refs/heads/release/v0.2.1
git -C "$R" checkout -q main
step 3 "gh pr close 7 --delete-branch" next
end

begin a_rebase_merge_is_tagged_at_its_last_commit
world
frag a.fix.md x
step 3 "opened" next
git -C "$R" fetch -q origin
git -C "$R" merge -q --ff-only origin/release/v0.2.1
FIRST="$(git -C "$R" rev-parse HEAD)"
sed -i 's/^- x$/- Better words./' "$R/CHANGELOG.md"
commit "release: better words"
push
merged_at_head
frag later.fix.md "Later."
echo "90 completed success publishes" > "$GH/runs"
step 0 "v0.2.1 is done" next
is "$(on_origin 'refs/tags/v0.2.1^{}')" "$C"
[ "$FIRST" != "$C" ] || is one-commit two
end

begin a_version_no_release_pull_request_made
to_merged
: > "$GH/merged"
step 1 "no merged pull request of release/v0.3.0 put it on main" next
echo "release/v0.3.0 $(git -C "$R" rev-parse HEAD~1)" > "$GH/merged"
step 1 "is not v0.3.0 on main" next
touch "$GH/no-merged"
step 1 "could not read the merged release pull request" next
is "$(on_origin refs/tags/v0.3.0)" ""
end

# --- what is refused ---------------------------------------------------------

begin a_dirty_or_unmerged_checkout_is_refused
world
frag a.fix.md x
echo x > "$R/stray"
step 1 "not clean" next
step 0 "1 fragment(s) wait" next --status
commit "a: not pushed"
step 1 "is not on origin's main" next
is "$(on_origin refs/heads/release/v0.2.1)" ""
end

begin a_checkout_behind_main_is_enough
world
frag a.fix.md x
git -C "$R" checkout -q HEAD~1
step 3 "opened the release pull request of v0.2.1" next
end

begin a_foreign_tag_is_refused
to_merged
git -C "$R" push -q origin "$C:refs/tags/v0.3.0"
step 1 "is not an annotated tag" next
is "$(on_origin refs/tags/v0.3.0)" "$C"
to_merged
git -C "$R" tag -a v0.3.0 -m x HEAD~1
git -C "$R" push -q origin v0.3.0
step 1 "not the release commit" next
step 3 "not the release commit" next --status
end

begin a_changelog_behind_the_tags_is_refused
world
git -C "$R" tag -a v0.10.0 -m x
git -C "$R" push -q origin v0.10.0
step 1 "origin has the tag v0.10.0, but CHANGELOG.md on main is at v0.2.0" next
end

begin a_malformed_fragment_stops_it
world
frag "odd name.fix.md" x
step 1 "main's fragments give no version" next
is "$(git -C "$R" worktree list | wc -l)" 1
end

begin one_point_zero_only_when_asked
world
frag a.major.md x
step 1 "the next version is v0.3.0, not VERSION=0.4.0" next 0.4.0
step 3 "opened the release pull request of v1.0.0" next 1.0.0
step 1 "VERSION=0.3.0 is not it" next 0.3.0
world
frag a.major.md x
step 3 "opened the release pull request of v0.3.0" next
world
step 1 "nothing to release as 1.0.0" next 1.0.0
end

begin make_passes_the_step_on
world
frag a.fix.md x
cp Makefile "$R/"
commit "a: makefile"
push
step 2 "Error 3" make -C "$R" -o tools-executable release
step 2 "Error 3" make -C "$R" -o tools-executable release-status
end

# --- tools/release-verify.sh -------------------------------------------------

D="sha256:$(printf 'd%.0s' {1..64})"
# verified <x.y.z>: a published release of that version, right in everything.
verified() {
    local ver="$1" name
    world
    V="$ver"
    echo "v$ver" >> "$GH/published"
    git -C "$R" tag -f -a "v$ver" -m x > /dev/null
    git -C "$R" push -q -f origin "v$ver"
    C="$(git -C "$R" rev-parse HEAD)"
    mkdir "$GH/files"
    : > "$GH/registry"
    jq -n --arg d "$D" '{manifests: [{digest: $d}]}' > "$W/index.json"
    for name in chorus-server chorus-soloist; do
        tar -cf "$GH/files/$name-v$ver-oci.tar" -C "$W" index.json
        echo "$name:$ver $D" >> "$GH/registry"
    done
    echo x > "$GH/files/chorus.bin"
    (cd "$GH/files" && sha256sum -- * > "$W/sums" && mv "$W/sums" SHA256SUMS)
    {
        echo "chorus v$ver, built from \`$C\` by a script."
        echo "Going back: pin the previous one."
        cat "$GH/files/SHA256SUMS"
        for name in chorus-server chorus-soloist; do echo "- \`ghcr.io/nschatz/$name:$ver@$D\`"; done
    } > "$GH/notes"
    describe
}
describe() {
    find "$GH/files" -type f -printf '%f\n' | jq -R '{name: .}' |
        jq -s --rawfile b "$GH/notes" '{isDraft: false, body: $b, assets: .}' > "$GH/release.json"
}
# The script reads its own checkout's origin, so it runs from a copy in the clone.
verify() {
    cp "$ROOT/tools/release-verify.sh" "$R/tools/"
    (cd "$R" && bash tools/release-verify.sh "$V")
}

begin verify_passes_a_right_release
verified 0.3.0
step 0 "v0.3.0 checks out" verify
is "$(grep -c '^  ok ' "$T/out")" 11
end

while IFS='|' read -r name text damage; do
    begin "verify_refuses_$name"
    verified 0.3.0
    eval "$damage"
    step 1 "$text" verify
    end
done <<'DAMAGE'
a_missing_tag|origin has no tag|git -C "$R" push -q origin :refs/tags/v0.3.0
a_lightweight_tag|not annotated|git -C "$R" push -q -f origin "$C:refs/tags/v0.3.0"
a_tag_on_another_commit|built from the tag's commit|commit x; git -C "$R" tag -f -a v0.3.0 -m x > /dev/null; git -C "$R" push -q -f origin v0.3.0
a_missing_release|GitHub gives no release|rm "$GH/published"
a_draft|a draft|sed -i 's/"isDraft": false/"isDraft": true/' "$GH/release.json"
an_extra_file|not the expected ones|echo x > "$GH/files/extra"; describe
a_missing_file|not the expected ones|rm "$GH/files/chorus.bin"; describe
a_changed_file|does not match|echo y > "$GH/files/chorus.bin"
no_sums|no SHA256SUMS|rm "$GH/files/SHA256SUMS"
sums_the_notes_do_not_repeat|do not repeat SHA256SUMS|sed -i '/chorus.bin/d' "$GH/notes"; describe
notes_without_going_back|no 'Going back' line|sed -i '/^Going back/d' "$GH/notes"; describe
notes_without_an_image|the notes do not name|sed -i '/nschatz.chorus-soloist/d' "$GH/notes"; describe
another_digest_in_the_registry|not the tarball's|sed -i 's/^\(chorus-server:.* sha256:\)d/\1e/' "$GH/registry"
an_image_that_is_not_there|cannot be read without a login|sed -i '/^chorus-soloist/d' "$GH/registry"
DAMAGE

begin verify_says_where_the_notes_of_v0_2_0_are_wrong
verified 0.2.0
# shellcheck disable=SC2016 # Markdown backquotes
sed -i 's/ghcr.io.nschatz.*@\(.*\)`$/\1`/' "$GH/notes"
describe
step 1 "note  chorus-soloist: the notes say it is in no registry; that is wrong" verify
grep -q 'they are wrong there' "$ROOT/CHANGELOG.md" || is CHANGELOG.md silent
end

begin verify_refuses_what_is_no_version
V=v0.3.0
step 1 "is not a version" verify
V=""
step 1 "is not a version" verify
end

if [ "$fails" -ne 0 ]; then
    echo "release next: $fails failed" >&2
    exit 1
fi
