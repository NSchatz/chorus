#!/usr/bin/env bash
# Open this branch's pull request with its paperwork right the first time.
#
#   bash tools/open-pr.sh "<area>: <summary>" <body-file> [gh pr create options, e.g. --label full-gate]
#
# A decision record carries the number of the pull request that adds it (docs/conventions.md rule
# 15), which nobody knows before it is open, so a pull request with a new record used to fail its
# first CI run. This runs the quick text checks, pushes, opens the pull request, gives the drafted
# docs/decisions/0000-<slug>.md its number (its name, its heading, its row in the index, and what
# the branch calls ADR 0000), and pushes that at once: ci.yml cancels the first run for the second.
# Stopped half way, it is run again: a pull request already open is used, not opened twice.
# The record is numbered in a throwaway worktree and this one is only fast-forwarded to the result,
# so work done here meanwhile is neither lost nor published. It adds no rule and relaxes none: CI runs every check
# whatever happened here. The repository is public, so addresses and secrets are looked for before
# the push (check-identity.sh); its private term list is not on every machine, and where it is
# missing that part is left to CI, after the push, and the output says so.
set -euo pipefail

cd "$(dirname "$0")/.."

die() {
    echo "open-pr: $1" >&2
    exit 1
}

[ "$#" -ge 2 ] || die 'usage: bash tools/open-pr.sh "<area>: <summary>" <body-file> [gh pr create options]'
title="$1"
body="$2"
shift 2

[ -f "$body" ] || die "no body file $body"
branch="$(git symbolic-ref --quiet --short HEAD)" || die "not on a branch"
[ "$branch" != main ] || die "on main; a pull request has its own branch"
[ -z "$(git status --porcelain)" ] || die "the worktree has uncommitted changes"
# A run stopped after it pushed the numbered record left it at origin only: take it from there.
if git fetch -q origin "refs/heads/$branch" 2> /dev/null && git merge-base --is-ancestor HEAD FETCH_HEAD; then
    git merge -q --ff-only FETCH_HEAD
fi
# What is checked is what is pushed, whatever is committed here meanwhile.
head="$(git rev-parse HEAD)"
git fetch -q origin main
base="$(git merge-base origin/main "$head")"
[ -n "$(git rev-list "$base..$head")" ] || die "nothing committed since origin/main"

# The title becomes the squash merge's subject, which no check reads before it is on main.
dash="$(printf '\342\200\224')"
subject='^[a-z0-9][a-z0-9/._-]*(,\ ?[a-z0-9][a-z0-9/._-]*)*:\ [^[:space:]]'
[[ "$title" =~ $subject ]] || die "the title is not '<area>: <summary>': $title"
[ "${#title}" -le 100 ] || die "the title is ${#title} characters (limit 100)"
! grep -q -F "$dash" <<< "$title" || die "the title holds an em dash"
! grep -q -F "$dash" "$body" || die "the body holds an em dash"

drafts=()
mapfile -t drafts < <(git ls-files 'docs/decisions/0000-*.md')
[ "${#drafts[@]}" -le 1 ] || die "${#drafts[@]} records are numbered 0000; one pull request adds one: ${drafts[*]}"

# The text checks that most often fail a pull request, and the identity one, together: about 10 s.
logs="$(mktemp -d)"
clean() {
    [ ! -d "$logs/numbered" ] || git worktree remove --force "$logs/numbered"
    rm -rf "$logs"
}
trap clean EXIT
trap 'exit 130' INT TERM HUP
checks=(adrs commits provenance em-dash conventions claude-md)
pids=()
for c in "${checks[@]}"; do
    CHORUS_GATE_BRANCH_DRAFT=1 bash "tools/conventions/check-$c.sh" > "$logs/$c" 2>&1 &
    pids+=("$!")
done
terms="${CHORUS_IDENTITY_TERMS:-/cache/chorus-private/identity-terms.txt}"
if [ -r "$terms" ]; then
    bash tools/conventions/check-identity.sh > "$logs/identity" 2>&1 &
else
    # CI=true is how that check is told to run without the list.
    CI=true bash tools/conventions/check-identity.sh > "$logs/identity" 2>&1 &
    echo "open-pr: the private term list is not here; only CI looks for its terms, after the push"
fi
checks+=(identity)
pids+=("$!")
red=()
for i in "${!checks[@]}"; do
    wait "${pids[$i]}" || red+=("${checks[$i]}")
done
if [ "${#red[@]}" -gt 0 ]; then
    for c in "${red[@]}"; do cat "$logs/$c" >&2; done
    die "nothing was pushed; failed: ${red[*]}"
fi

git push -q origin "$head:refs/heads/$branch"
git branch -q --set-upstream-to="origin/$branch"
pr="$(gh pr list --head "$branch" --state open --json number,isCrossRepository \
    --jq '[.[] | select(.isCrossRepository | not)][0].number // empty')"
if [ -z "$pr" ]; then
    url="$(gh pr create --head "$branch" --title "$title" --body-file "$body" "$@")"
    pr="${url##*/}"
fi
[[ "$pr" =~ ^[0-9]+$ ]] || die "could not read the pull request's number from '$pr'"

if [ "${#drafts[@]}" = 1 ]; then
    old="$(basename "${drafts[0]}" .md)"
    num="$(printf '%04d' "$pr")"
    new="$num-${old#0000-}"
    [[ "$old" =~ ^0000-[a-z0-9.-]+$ ]] || die "#$pr is open, but ${drafts[0]} is not named 0000-<slug>.md; number it by hand"
    here="$PWD"
    git worktree add -q --detach "$logs/numbered" "$head"
    cd "$logs/numbered"
    git mv "docs/decisions/$old.md" "docs/decisions/$new.md"
    # Regular text files only, read NUL-separated: no symlink is followed or replaced.
    texts() { while IFS= read -r -d '' f; do if [ -f "$f" ] && [ ! -L "$f" ]; then printf '%s\0' "$f"; fi; done; }
    sed -i "1s/^# 0000: /# $num: /" "docs/decisions/$new.md"
    sed -i "/($old\.md)/s/^| 0000 |/| $num |/" docs/decisions/README.md
    # Its file name anywhere; "ADR 0000" only in what this branch changed, and never in this script
    # or its test, which say it for a living.
    { git grep -z -I -l -F -e "$old.md" || true; } | texts |
        xargs -0 -r sed -i -E "s/(^|[^0-9A-Za-z-])${old//./\\.}\.md/\1$new.md/g"
    git diff -z --name-only --diff-filter=d "$base" -- . ':!tools/open-pr.sh' ':!tools/open-pr-test.sh' | texts |
        xargs -0 -r sed -i -E "s/\b(ADR|adr|Adr)([ -])0000\b/\1\2$num/g"
    git commit -q -a -m "docs: the decision record takes its pull request's number, $num"
    CHORUS_GATE_PR="$pr" CHORUS_GATE_BASE="$base" bash tools/conventions/check-adrs.sh > "$logs/adrs" 2>&1 || {
        cat "$logs/adrs" >&2
        die "#$pr is open, but its record is not right; fix it and run this again"
    }
    git push -q origin "HEAD:refs/heads/$branch"
    numbered="$(git rev-parse HEAD)"
    cd "$here"
    echo "open-pr: the record is docs/decisions/$new.md"
    { [ "$(git symbolic-ref --quiet --short HEAD)" = "$branch" ] && git merge -q --ff-only "$numbered"; } ||
        die "#$pr is open and its record numbered, but this worktree changed meanwhile: git merge origin/$branch"
fi
echo "open-pr: #$pr is open"
