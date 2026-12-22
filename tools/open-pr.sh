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
# It adds no rule and relaxes none: CI runs every check whatever happened here.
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
git fetch -q origin main
base="$(git merge-base origin/main HEAD)"
[ -n "$(git rev-list "$base..HEAD")" ] || die "nothing committed since origin/main"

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

# The text checks that most often fail a pull request, together: about 7 s.
logs="$(mktemp -d)"
trap 'rm -rf "$logs"' EXIT
checks=(adrs commits provenance em-dash conventions claude-md)
pids=()
for c in "${checks[@]}"; do
    CHORUS_GATE_BRANCH_DRAFT=1 bash "tools/conventions/check-$c.sh" > "$logs/$c" 2>&1 &
    pids+=("$!")
done
red=()
for i in "${!checks[@]}"; do
    wait "${pids[$i]}" || red+=("${checks[$i]}")
done
if [ "${#red[@]}" -gt 0 ]; then
    for c in "${red[@]}"; do cat "$logs/$c" >&2; done
    die "nothing was pushed; failed: ${red[*]}"
fi

git push -q -u origin "HEAD:refs/heads/$branch"
pr="$(gh pr list --head "$branch" --state open --json number --jq '.[0].number // empty')"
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
    git mv "docs/decisions/$old.md" "docs/decisions/$new.md"
    sed -i "1s/^# 0000: /# $num: /" "docs/decisions/$new.md"
    sed -i "/($old\.md)/s/^| 0000 |/| $num |/" docs/decisions/README.md
    # By name anywhere, and as "ADR 0000" only in what this branch changed.
    { git grep -l -F -e "$old" || true; } | while IFS= read -r f; do sed -i "s/${old//./\\.}/$new/g" "$f"; done
    git diff --name-only --diff-filter=d "$base" | while IFS= read -r f; do
        sed -i -E "s/\b(ADR|adr|Adr)([ -])0000\b/\1\2$num/g" "$f"
    done
    git commit -q -a -m "docs: the decision record takes its pull request's number, $num"
    CHORUS_GATE_PR="$pr" CHORUS_GATE_BASE="$base" bash tools/conventions/check-adrs.sh > "$logs/adrs" 2>&1 || {
        cat "$logs/adrs" >&2
        die "#$pr is open, but its record is not right; the renumbering is committed here and not pushed"
    }
    git push -q origin "HEAD:refs/heads/$branch"
    echo "open-pr: the record is docs/decisions/$new.md"
fi
echo "open-pr: #$pr is open"
