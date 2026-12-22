#!/usr/bin/env bash
# Does the release tag on origin still name the commit that was built? Asked just before the
# images are pushed and again just before the release is published (tools/push-images.sh,
# tools/publish-release.sh; ADR 0235's note of 2026-12-21). Exit 0 only for yes: a tag that is
# gone or moved, and an answer that is an error or does not read, each refuse by name. So does a
# version given up since: main's CHANGELOG.md then says it was never released, and a run of it
# started again by hand must not make that false.
#
#   bash tools/release-tag-check.sh v<x.y.z> <40-hex commit>
set -euo pipefail

refuse() {
    echo "release-tag: REFUSED: $*" >&2
    [ -z "${GITHUB_ACTIONS:-}" ] || echo "::error::release-tag: $*"
    exit 1
}
tag="${1:-}"
want="${2:-}"
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || refuse "'$tag' is not a release tag v<x.y.z>"
[[ "$want" =~ ^[0-9a-f]{40}$ ]] || refuse "'$want' is not the full SHA of the built commit"

# An annotated tag is listed twice: the tag object, and under `^{}` the commit it peels to.
refs="$(git ls-remote origin "refs/tags/$tag" "refs/tags/$tag^{}")" ||
    refuse "could not read $tag from origin"
got="$(awk -v r="refs/tags/$tag" '$2 == r {t = $1} $2 == r "^{}" {p = $1} END {print (p != "" ? p : t)}' <<< "$refs")"
[ -n "$got" ] || refuse "origin has no tag $tag"
[[ "$got" =~ ^[0-9a-f]{40}$ ]] || refuse "origin's answer about $tag does not read: '$got'"
[ "$got" = "$want" ] || refuse "$tag on origin is $got, but $want was built"
git fetch -q origin refs/heads/main || refuse "could not read origin's main"
log="$(git show FETCH_HEAD:CHANGELOG.md)" || refuse "could not read CHANGELOG.md on origin's main"
! grep -q -x -F "$tag was never released; its changes are here." <<< "$log" ||
    refuse "$tag was given up: CHANGELOG.md on main says it was never released"
echo "release-tag: $tag on origin is the built commit $want"
