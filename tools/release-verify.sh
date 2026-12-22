#!/usr/bin/env bash
# `make release-verify VERSION=<x.y.z>`: a published release, checked from outside, as whoever
# downloads it would see it (docs/release.md). It only reads: the tag on origin, the GitHub
# release, every file it holds, fetched into a temporary directory, and the images in ghcr.io,
# asked for with no login.
#
#   bash tools/release-verify.sh <x.y.z>
#
#   tag      annotated, on the commit the notes say was built
#   release  published, and its notes say how to go back
#   files    exactly those SHA256SUMS names, and SHA256SUMS, which the notes repeat
#   digests  every fetched file against SHA256SUMS
#   images   for each, the registry's digest, the one in the notes and the fetched tarball's are one
#
# v0.1.0 and v0.2.0 are older than some of that. What their notes do not say is printed as
# "note", never as "ok"; nothing else is let through. No later release has an exception.
# Exit 0 when every check passed, 1 otherwise.
set -euo pipefail
cd "$(dirname "$0")/.."
export GH_REPO="${GH_REPO:-NSchatz/chorus}"
registry="${CHORUS_RELEASE_REGISTRY:-ghcr.io/nschatz}"

ver="${1:-}"
[[ "$ver" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] ||
    { echo "release-verify: REFUSED: '$ver' is not a version (make release-verify VERSION=x.y.z)" >&2; exit 1; }
tag="v$ver"
old=0
case "$ver" in 0.1.0 | 0.2.0) old=1 ;; esac

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
bad=0
ok() { echo "  ok    $*"; }
note() { echo "  note  $*"; }
no() {
    echo "  FAIL  $*"
    bad=$((bad + 1))
}
stop() {
    no "$*"
    echo "release-verify: $tag FAILED"
    exit 1
}
echo "release-verify: $tag"

refs="$(git ls-remote origin "refs/tags/$tag" "refs/tags/$tag^{}")" || stop "origin does not answer about the tag"
[ -n "$refs" ] || stop "origin has no tag $tag"
commit="$(awk '$2 ~ /\^\{\}$/ {print $1}' <<< "$refs")"
if [ -n "$commit" ]; then ok "tag: annotated, on $commit"; else no "tag: not annotated"; fi

gh release view "$tag" --json isDraft,body,assets > "$work/release.json" || stop "GitHub gives no release $tag"
jq -r .body "$work/release.json" | tr -d '\r' > "$work/notes"
jq -r '.assets[].name' "$work/release.json" | LC_ALL=C sort > "$work/assets"
if [ "$(jq -r .isDraft "$work/release.json")" = false ]; then ok "release: published"; else no "release: a draft"; fi
if [ -n "$commit" ] && grep -q -F "built from \`$commit\`" "$work/notes"; then
    ok "notes: built from the tag's commit"
else
    no "notes: they do not say they were built from the tag's commit"
fi
if grep -q '^Going back: ' "$work/notes"; then
    ok "notes: how to go back"
elif [ "$old" = 1 ]; then
    note "notes: no 'Going back' line; docs/release.md says how"
else
    no "notes: no 'Going back' line"
fi

mkdir "$work/files"
gh release download "$tag" --dir "$work/files" || stop "the files could not be fetched"
[ -f "$work/files/SHA256SUMS" ] || stop "files: no SHA256SUMS"
cp "$work/files/SHA256SUMS" "$work/sums"
if grep -v -E '^[0-9a-f]{64}  [^/]+$' "$work/sums" || [ ! -s "$work/sums" ]; then stop "files: SHA256SUMS does not read"; fi
if ! grep -q -v -x -F -f "$work/notes" "$work/sums"; then
    ok "notes: they repeat SHA256SUMS"
else
    no "notes: they do not repeat SHA256SUMS"
fi
if [ "$ver" = 0.2.0 ]; then
    # Attached a day later; docs/decisions/0241 records its digest.
    late=chorus-soloist-v0.2.0-debian-sources.tar
    echo "7aecf04017281a101c9cffd2e2733a33ad8cc6ada84df95ca4262383cf7cebf5  $late" >> "$work/sums"
    note "files: $late was attached after the release and is not in its SHA256SUMS; held to the digest decision 0241 records"
fi
if diff <({ cut -c67- "$work/sums"; echo SHA256SUMS; } | LC_ALL=C sort) "$work/assets"; then
    ok "files: exactly the $(wc -l < "$work/assets") expected"
else
    no "files: not the expected ones (above: < expected, > on the release)"
fi
if (cd "$work/files" && sha256sum --check --strict --quiet "$work/sums"); then
    ok "digests: every file fetched and matched"
else
    no "digests: a fetched file does not match"
fi

# The crane tools/image.sh pins, with no login of this machine's.
mkdir "$work/docker"
crane() { DOCKER_CONFIG="$work/docker" mise exec aqua:google/go-containerregistry@0.22.1 -- crane "$@"; }
for name in chorus-server chorus-soloist; do
    if [ "$ver" = 0.1.0 ]; then
        [ "$name" = chorus-soloist ] || note "$name: v0.1.0 is in no registry, as its notes say"
        continue
    fi
    ref="$registry/$name:$ver"
    built="$(tar -xOf "$work/files/$name-$tag-oci.tar" index.json 2> /dev/null | jq -er '.manifests | select(length == 1) | .[0].digest')" ||
        { no "$name: its tarball does not read"; continue; }
    if grep -q -F "$ref@$built" "$work/notes"; then
        ok "$name: the notes name the tarball's digest"
    elif [ "$ver" = 0.2.0 ] && grep -q -F "\`$built\`" "$work/notes"; then
        if [ "$name" = chorus-soloist ]; then
            note "$name: the notes say it is in no registry; that is wrong, as CHANGELOG.md says"
        else
            note "$name: the notes give the tarball's digest, but do not say what the registry has"
        fi
    else
        no "$name: the notes do not name $ref@$built"
    fi
    if ! served="$(crane digest "$ref")"; then
        no "$name: $ref cannot be read without a login"
    elif [ "$served" = "$built" ]; then
        ok "$name: $ref is $served"
    else
        no "$name: $ref is $served, not the tarball's $built"
    fi
done

if [ "$bad" != 0 ]; then
    echo "release-verify: $tag FAILED ($bad)"
    exit 1
fi
echo "release-verify: $tag checks out"
