#!/usr/bin/env bash
# Creates the GitHub release of a tag, the last step of release.yml (docs/release.md; ADR
# 0235's note of 2026-12-21). It builds nothing and never creates or moves a tag.
#
#   GH_REPO=<owner>/<repo> bash tools/publish-release.sh v<x.y.z> <dist directory> <images file> \
#       <built commit>
#
# The images file is what tools/push-images.sh wrote (IMAGES_OUT); it goes under NOTES.md, the
# body. Every other file of the directory is attached. The release is a draft, which nobody else
# sees, until it holds exactly those files with their digests; only then, and only while the tag
# on origin is still the built commit (tools/release-tag-check.sh), is it published.
# Run again, it finishes a draft a failed run left, and is done when the published release
# already holds exactly these files. A published release that differs is refused, not changed.
set -euo pipefail

refuse() {
    echo "publish-release: REFUSED: $*" >&2
    [ -z "${GITHUB_ACTIONS:-}" ] || echo "::error::publish-release: $*"
    exit 1
}
[ $# -eq 4 ] || refuse "usage: publish-release.sh v<x.y.z> <dist directory> <images file> <built commit>"
tag="$1"
dist="$2"
images="$3"
commit="$4"
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || refuse "'$tag' is not a release tag v<x.y.z>"
[ -f "$dist/NOTES.md" ] || refuse "$dist holds no NOTES.md"
for name in chorus-server chorus-soloist; do
    grep -q -E "/$name:${tag#v}@sha256:[0-9a-f]{64}\`$" "$images" 2> /dev/null ||
        refuse "no pushed $name image of $tag in '$images'"
done

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
{
    cat "$dist/NOTES.md"
    printf '\nImages in the registry, by digest:\n'
    cat "$images"
} > "$work/notes.md"

# "<name> sha256:<digest>" of each file to attach.
while IFS= read -r f; do
    printf '%s sha256:%s\n' "$f" "$(sha256sum < "$dist/$f" | cut -d' ' -f1)"
done < <(find "$dist" -maxdepth 1 -type f ! -name NOTES.md -printf '%f\n') | LC_ALL=C sort > "$work/want"
[ -s "$work/want" ] || refuse "$dist holds nothing to attach"

# look: state is absent, draft or published; $work/have is what the release holds.
look() {
    if gh release view "$tag" --json isDraft,assets > "$work/release.json" 2> "$work/err"; then
        state="$(jq -er 'if .isDraft then "draft" else "published" end' "$work/release.json")" ||
            refuse "$tag: GitHub's answer about the release does not read"
        jq -r '.assets[] | "\(.name) \(.digest)"' "$work/release.json" | LC_ALL=C sort > "$work/have"
    elif grep -q -x 'release not found' "$work/err"; then
        state=absent
        : > "$work/have"
    else
        cat "$work/err" >&2
        refuse "$tag: could not tell whether the release exists"
    fi
}

look
if [ "$state" = published ]; then
    diff "$work/want" "$work/have" ||
        refuse "$tag is published already with other files (above: < built, > published); a release is not changed"
    echo "$tag is published already with exactly these files"
    exit 0
fi
if [ "$state" = absent ]; then
    gh release create "$tag" --draft --verify-tag --title "chorus $tag" --notes-file "$work/notes.md" ||
        refuse "$tag: the draft was not created; run again"
fi
mapfile -t upload < <(LC_ALL=C comm -23 "$work/want" "$work/have" | cut -d' ' -f1)
if [ "${#upload[@]}" -gt 0 ]; then
    # --clobber replaces only a draft's half-uploaded file.
    gh release upload "$tag" --clobber "${upload[@]/#/$dist/}" ||
        refuse "$tag: an upload failed; it is still a draft; run again to finish"
fi
look
[ "$state" = draft ] || refuse "$tag is $state after the upload, expected a draft"
diff "$work/want" "$work/have" || refuse "the draft of $tag does not hold exactly what was built (above: < built, > draft)"
bash "$(dirname "$0")/release-tag-check.sh" "$tag" "$commit" || refuse "$tag: not published; it is still a draft"
gh release edit "$tag" --draft=false --verify-tag --title "chorus $tag" --notes-file "$work/notes.md" ||
    refuse "$tag: the draft was not published; run again"
look
[ "$state" = published ] || refuse "$tag is still $state"
diff "$work/want" "$work/have" || refuse "the published $tag does not hold exactly what was built"
done_line="published $tag: $(wc -l < "$work/want") assets"
echo "$done_line"
[ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "$done_line" >> "$GITHUB_STEP_SUMMARY"
