#!/usr/bin/env bash
# `make release`: the next unfinished step of a release, and `make release-status`: where it
# stands (docs/release.md, "Cutting one"; ADR 0235's second note of 2026-12-21).
#
#   bash tools/release-next.sh [<x.y.z>]    a version is needed for 1.0.0, and to give one up
#   bash tools/release-next.sh --status
#
# It keeps no state: each run reads origin and GitHub again, so it is safe to run at any point,
# from any checkout. The version is the first heading of CHANGELOG.md on origin's main.
#
#   that version has no tag       its release pull request is merged: check that the full gate is
#                                 green on that pull request's commit, tag that commit (not main's
#                                 tip), push the tag
#   it is tagged, not released    follow release.yml's run on the tag, which builds and publishes
#   it is released                with fragments waiting, write CHANGELOG.md and the version files
#                                 on a branch release/v<x.y.z> and open the pull request; with
#                                 none, check the release from outside (tools/release-verify.sh)
#
# A version whose gate, build or commit is no good stops it with what failed. It never decides by
# itself that the version is given up: only the next version, asked for by name, does that.
#
# Exit 0 done or nothing to do, 1 a step failed, 3 waiting (for the pull request, for the full
# gate, for a run). `--status` writes nothing, exits 0 when no release is under way, 3 when one
# is unfinished, 1 when an answer cannot be read. make turns any of those but 0 into its own
# exit 2, after printing "Error 3" or "Error 1".
set -euo pipefail
cd "$(dirname "$0")/.."
export GH_REPO="${GH_REPO:-NSchatz/chorus}"
poll="${CHORUS_RELEASE_POLL_SECONDS:-30}"
polls="${CHORUS_RELEASE_POLLS:-240}"

failed() {
    echo "release: FAILED: $*" >&2
    exit 1
}
waiting() {
    echo "release: WAITING: $*"
    exit 3
}

status=0
asked=""
case "${1:-}" in
    --status) status=1 ;;
    *) asked="${1:-}" ;;
esac

# --- what origin and GitHub have ---------------------------------------------

git fetch -q origin +refs/heads/main:refs/remotes/origin/main || failed "could not fetch main from origin"
tags="$(git ls-remote --tags origin)" || failed "could not read origin's tags"
if [ "$status" = 0 ]; then
    [ -z "$(git status --porcelain)" ] || failed "this checkout is not clean; commit or remove what git status shows"
    git merge-base --is-ancestor HEAD origin/main || failed "this checkout ($(git rev-parse --short HEAD)) is not on origin's main; release from a commit that is"
fi

work="$(mktemp -d)"
# shellcheck disable=SC2329 # the trap calls it
cleanup() {
    [ ! -e "$work/tree" ] || git worktree remove --force "$work/tree"
    rm -rf "$work"
}
trap cleanup EXIT

# version_at <commit>: the newest version of its CHANGELOG.md, or nothing.
version_at() {
    { git show "$1:CHANGELOG.md" 2> /dev/null || true; } | awk '/^## / && !n++' |
        sed -n -E 's/^## v([0-9]+\.[0-9]+\.[0-9]+) \([0-9]{4}-[0-9]{2}-[0-9]{2}\)$/\1/p'
}
ver="$(version_at origin/main)"
[ -n "$ver" ] || failed "CHANGELOG.md on main does not start with '## vX.Y.Z (YYYY-MM-DD)'"
newest="$(awk '{print $2}' <<< "$tags" | sed -n -E 's|^refs/tags/v([0-9]+\.[0-9]+\.[0-9]+)$|\1|p' | sort -V | tail -n 1)"
[ -z "$newest" ] || [ "$(printf '%s\n' "$ver" "$newest" | sort -V | tail -n 1)" = "$ver" ] ||
    failed "origin has the tag v$newest, but CHANGELOG.md on main is at v$ver"
tagged=0
[ "$newest" != "$ver" ] || tagged=1

# release_state <x.y.z>: published, draft or absent.
release_state() {
    if gh release view "v$1" --json isDraft > "$work/release.json" 2> "$work/err"; then
        jq -er 'if .isDraft then "draft" else "published" end' "$work/release.json" || return 1
    elif grep -q -x 'release not found' "$work/err"; then
        echo absent
    else
        cat "$work/err" >&2
        return 1
    fi
}
state=absent
[ "$tagged" = 0 ] || state="$(release_state "$ver")" || failed "could not tell whether GitHub has the release v$ver"

# "<id> <status> <conclusion>" of the newest run of release.yml on the tag, or nothing.
latest_run() {
    gh run list --workflow release.yml --branch "v$ver" --limit 1 \
        --json databaseId,status,conclusion > "$work/run.json" &&
        jq -r '.[] | "\(.databaseId) \(.status) \(if .conclusion == "" then "none" else .conclusion end)"' "$work/run.json"
}
# "<number> <branch> <url>" of the open release pull request, or nothing.
open_pr() {
    gh pr list --state open --base main --limit 200 --json number,headRefName,url,isCrossRepository > "$work/prs.json" &&
        jq -r '[.[] | select((.isCrossRepository | not) and (.headRefName | test("^release/v[0-9]")))][0] // empty
            | "\(.number) \(.headRefName) \(.url)"' "$work/prs.json"
}
# fragments <commit>: how many it holds.
fragments() { git ls-tree --name-only "$1" changes/ | grep -c -v -x changes/README.md || true; }

# stale <branch>: merged now, that release branch would leave a fragment behind: it holds one, or
# main's are no longer the ones it was written from.
stale() {
    local from
    git fetch -q origin "refs/heads/$1" || failed "could not fetch $1"
    from="$(git merge-base origin/main FETCH_HEAD)" || failed "$1 has nothing in common with main"
    [ "$(fragments FETCH_HEAD)" != 0 ] || [ "$(git ls-tree "$from" changes/ | grep -v 'changes/README.md$')" != "$(git ls-tree origin/main changes/ | grep -v 'changes/README.md$')" ]
}

# The versions that the CHANGELOG.md on stdin calls never released.
never_released() { sed -n -E 's/^v([0-9.]+) was never released; its changes are here\.$/\1/p'; }
# still_never_released <commit> <what to do>: no version that its CHANGELOG.md calls never
# released has been published since.
still_never_released() {
    local v now
    while read -r v; do
        now="$(release_state "$v")" || failed "could not tell whether GitHub has the release v$v"
        [ "$now" != published ] || failed "v$v is published, but CHANGELOG.md for v$(version_at "$1") calls it never released. $2"
    done < <(git show "$1:CHANGELOG.md" | never_released)
}

# next_version: the version main's fragments make, or the next patch when none waits.
next_version() {
    [ -e "$work/tree" ] || git worktree add -q --detach "$work/tree" origin/main || return 1
    if [ "$(fragments origin/main)" = 0 ]; then
        echo "${ver%.*}.$((${ver##*.} + 1))"
    else
        bash "$work/tree/tools/changes.sh" next "$ver"
    fi
}
# stuck <what failed> [<how to try again>]: the ways on are the owner's to choose.
stuck() {
    local after
    after="$(next_version)" || after="<the next version>"
    failed "v$ver: $1.${2:+ To try again: $2.} To give v$ver up for a new version: make release VERSION=$after"
}

# What the version on main is, when it is not published: $commit, the commit its merged pull
# request left main at, as GitHub names it (the squash or merge commit, or the last of a rebase),
# and $why, when that commit cannot be tagged.
commit=""
why=""
find_commit() {
    local peeled
    gh pr list --state merged --base main --head "release/v$ver" --json mergeCommit,isCrossRepository > "$work/merged.json" ||
        failed "could not read the merged release pull request of v$ver"
    commit="$(jq -r '[.[] | select(.isCrossRepository | not)][0].mergeCommit.oid // empty' "$work/merged.json")" ||
        failed "GitHub's answer about the merged release pull request of v$ver does not read"
    if [ -z "$commit" ]; then
        why="no merged pull request of release/v$ver put it on main"
    elif ! git merge-base --is-ancestor "$commit" origin/main 2> /dev/null || [ "$(version_at "$commit")" != "$ver" ]; then
        why="${commit:0:12}, where its pull request was merged, is not v$ver on main"
    elif [ "$(fragments "$commit")" != 0 ]; then
        why="its commit ${commit:0:12} still holds fragments, which its notes and maybe its version lack"
    fi
    [ "$tagged" = 1 ] || return 0
    peeled="$(awk -v r="refs/tags/v$ver^{}" '$2 == r {print $1}' <<< "$tags")"
    if [ -z "$peeled" ]; then
        why="v$ver on origin is not an annotated tag, and a tag is never moved"
    elif [ "$peeled" != "$commit" ]; then
        why="v$ver on origin is ${peeled:0:12}, not the release commit ${commit:0:12}, and a tag is never moved"
    fi
}

# How to run the full gate on the release commit, which main may have left behind.
gate_how() {
    if [ "$commit" = "$(git rev-parse origin/main)" ]; then
        echo "gh workflow run nightly.yml --ref main"
    else
        echo "git push origin $commit:refs/heads/gate/v$ver && gh workflow run nightly.yml --ref gate/v$ver (main has moved on; delete that branch afterwards)"
    fi
}

pr="$(open_pr)" || failed "could not list the open pull requests"
if [ -n "$pr" ]; then
    read -r num branch url <<< "$pr"
    again="Close it (gh pr close $num --delete-branch), then run make release again: $url"
    git fetch -q origin "refs/heads/$branch" || failed "could not fetch $branch"
    still_never_released FETCH_HEAD "$again"
fi

# --- where it stands ---------------------------------------------------------

if [ "$status" = 1 ]; then
    line() { printf '  %-8s %s\n' "$1" "$2"; }
    unfinished() {
        echo "release-status: v$ver is UNFINISHED; missing: $1"
        exit 3
    }
    echo "release-status: the newest version is v$ver"
    line "done" "release pull request merged: CHANGELOG.md on main"
    if [ "$state" = published ]; then
        line "done" "tag v$ver"
        line "done" "GitHub release v$ver (its images were pushed before it; make release-verify VERSION=$ver checks both)"
    else
        find_commit
    fi
    if [ -n "$pr" ]; then
        [ "$state" = published ] || line missing "GitHub release v$ver; #$num would give it up"
        line missing "release pull request of v${branch#release/v} merged: #$num is open, $url"
        ver="${branch#release/v}"
        unfinished "the merge of #$num"
    fi
    if [ "$state" = published ]; then
        echo "release-status: no release is under way; $(fragments origin/main) fragment(s) wait for the next one"
        exit 0
    fi
    if [ -n "$why" ]; then
        line missing "GitHub release v$ver: $why"
        unfinished "a commit that can be tagged (make release says the ways on)"
    fi
    if [ "$tagged" = 0 ]; then
        rc=0
        bash tools/full-gate-green.sh "$commit" > "$work/gate" 2>&1 || rc=$?
        [ "$rc" != 2 ] || failed "$(tail -n 1 "$work/gate")"
        case "$rc" in
            0) line "done" "full gate green on ${commit:0:12}" ;;
            *) line missing "full gate green on ${commit:0:12}: $(tail -n 1 "$work/gate")" ;;
        esac
        line missing "tag v$ver"
        line missing "release.yml's run on the tag"
        line missing "GitHub release v$ver"
        case "$rc" in
            0) unfinished "the tag v$ver (make release)" ;;
            *) unfinished "a green full gate on $commit" ;;
        esac
    fi
    line "done" "tag v$ver on ${commit:0:12}"
    run="$(latest_run)" || failed "could not read release.yml's runs"
    read -r id now conclusion <<< "$run" || true
    line missing "release.yml's run on the tag: ${id:-none}${now:+ $now $conclusion}"
    line missing "GitHub release v$ver ($state)"
    unfinished "a finished run of release.yml on v$ver (make release follows it)"
fi

# --- the next step -----------------------------------------------------------

if [ -n "$pr" ]; then
    [ -z "$asked" ] || [ "release/v$asked" = "$branch" ] || failed "#$num, $branch, is open; VERSION=$asked is not it"
    ! stale "$branch" || waiting "on you: fragments reached main after the release pull request #$num was written. $again"
    waiting "for the release pull request #$num to merge: $url"
fi

giving_up=0
if [ "$state" != published ]; then
    find_commit
    if [ -n "$asked" ] && [ "$asked" != "$ver" ]; then
        giving_up=1
        if [ "$tagged" = 1 ]; then
            running="$(gh run list --workflow release.yml --branch "v$ver" --limit 100 --json status |
                jq -e '[.[] | select(.status != "completed")] | length')" ||
                failed "could not read release.yml's runs, so v$ver is not given up"
            [ "$running" = 0 ] || failed "release.yml is still running on v$ver, so it is not given up; wait for it, or cancel it"
            state="$(release_state "$ver")" || failed "could not tell whether GitHub has the release v$ver, so it is not given up"
            [ "$state" != published ] || failed "v$ver is published now, so it is not given up; run make release again"
        fi
    fi
fi

if [ "$state" != published ] && [ "$giving_up" = 0 ]; then
    [ -z "$why" ] || stuck "$why"
    if [ "$tagged" = 0 ]; then
        echo "release: v$ver, merged as $commit"
        still_never_released "$commit" "Give v$ver up too, which corrects it: make release VERSION=<the next version>"
        rc=0
        bash tools/full-gate-green.sh "$commit" || rc=$?
        case "$rc" in
            0) ;;
            2) failed "the full gate's answer could not be read; run again" ;;
            3) waiting "for a green full gate on the release commit. If none runs: $(gate_how)" ;;
            *) stuck "the full gate is not green on its commit $commit" "$(gate_how)" ;;
        esac
        if git rev-parse -q --verify "refs/tags/v$ver" > /dev/null; then
            # Left by a run whose push failed.
            [ "$(git cat-file -t "v$ver")" = tag ] && [ "$(git rev-parse "v$ver^{commit}")" = "$commit" ] ||
                failed "this checkout has another v$ver, which origin does not; delete it (git tag -d v$ver) and run again"
        else
            git tag -a "v$ver" -m "chorus v$ver" "$commit" || failed "v$ver was not created"
        fi
        git push -q origin "refs/tags/v$ver" || failed "the tag v$ver was not pushed; run again"
        echo "release: pushed the tag v$ver on $commit"
    fi

    now=""
    for ((i = 0; i < polls; i++)); do
        [ "$i" = 0 ] || sleep "$poll"
        run="$(latest_run)" || failed "could not read release.yml's runs; run again"
        if [ -z "$run" ]; then
            [ "$i" -lt 10 ] || waiting "no run of release.yml has started on v$ver. To start one: gh workflow run release.yml --ref v$ver -f dry-run=false"
            continue
        fi
        read -r id now conclusion <<< "$run"
        [ "$i" != 0 ] || echo "release: following run $id of release.yml ($now)"
        [ "$now" != completed ] || break
    done
    [ "$now" = completed ] || waiting "run $id of release.yml is still going; run make release again to follow it"
    [ "$conclusion" = success ] ||
        stuck "run $id of release.yml ended as $conclusion (gh run view $id --log-failed)" "gh run rerun $id --failed, then make release"
    state="$(release_state "$ver")" || failed "could not tell whether GitHub has the release v$ver"
    [ "$state" = published ] ||
        failed "run $id of release.yml is green but the release v$ver is $state (a dry run?). To publish: gh workflow run release.yml --ref v$ver -f dry-run=false"
    bash tools/release-verify.sh "$ver" || failed "v$ver is published, but does not check out from outside"
    echo "release: v$ver is done"
    exit 0
fi

if [ "$giving_up" = 0 ] && [ "$(fragments origin/main)" = 0 ]; then
    [ -z "$asked" ] || failed "no fragment waits in changes/, so there is nothing to release as $asked"
    bash tools/release-verify.sh "$ver" || failed "v$ver is published, but does not check out from outside"
    echo "release: nothing to do: v$ver is released and no fragment waits"
    exit 0
fi

next="$(next_version)" || failed "main's fragments give no version"
if [ -n "$asked" ] && [ "$asked" != "$next" ]; then
    [ "$asked" = 1.0.0 ] && [ "${ver%%.*}" = 0 ] ||
        failed "the next version is v$next, not VERSION=$asked; only 1.0.0 can be asked for instead (the build that publishes nothing is make release-dry)"
    next="$asked"
fi
branch="release/v$next"
heads="$(git ls-remote --heads origin "refs/heads/$branch")" || failed "could not read origin's branches"
if [ -n "$heads" ]; then
    # Pushed by a run that could not open the pull request, or whose pull request was closed.
    again="Delete the branch (git push origin :refs/heads/$branch) and run again"
    ! stale "$branch" || failed "$branch is on origin from before main's fragments changed. $again"
    [ "$(version_at FETCH_HEAD)" = "$next" ] || failed "$branch on origin is not the release of v$next. $again"
    still_never_released FETCH_HEAD "$again"
    echo "release: $branch is on origin already"
else
    fold=()
    [ "$giving_up" = 0 ] || fold=("fold")
    bash "$work/tree/tools/changes.sh" assemble "$next" "$(date -u +%F)" ${fold[@]+"${fold[@]}"}
    bash "$work/tree/tools/changes.sh" bump
    # A version called never released by the one given up now, and published all the same.
    mapfile -t gone < <(never_released < "$work/tree/CHANGELOG.md")
    for v in ${gone[@]+"${gone[@]}"}; do
        now="$(release_state "$v")" || failed "could not tell whether GitHub has the release v$v"
        [ "$now" != published ] || sed -i "s/^v$v was never released; its changes are here\.\$/v$v was released after all; its changes are here too./" "$work/tree/CHANGELOG.md"
    done
    git -C "$work/tree" add -A
    git -C "$work/tree" commit -q -m "release: v$next" || failed "the release commit was not made"
    git -C "$work/tree" push -q origin "HEAD:refs/heads/$branch" || failed "$branch was not pushed; run again"
fi
url="$(gh pr create --base main --head "$branch" --title "release: v$next" --body "The release of v$next: CHANGELOG.md from the fragments in changes/, and the version files (tools/release-next.sh). Its wording may be edited here. Once it is merged and the full gate is green on its commit, \`make release\` tags that commit (docs/release.md).")" ||
    failed "$branch is pushed, but its pull request was not opened; run again"
[ "$giving_up" = 0 ] ||
    echo "release: merging it gives v$ver up: its changes ship in v$next, and its number is not used again. To undo that before the merge: gh pr close $url --delete-branch; make release then goes on with v$ver. After the merge it cannot be undone"
waiting "opened the release pull request of v$next: $url. Once it is merged, run make release again"
