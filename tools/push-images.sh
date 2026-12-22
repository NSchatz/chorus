#!/usr/bin/env bash
# Pushes built OCI image tarballs to a registry, never replacing a version that is there
# (docs/release.md; ADR 0235's note of 2026-12-21). It builds nothing: release.yml hands it the
# images the release build tested, publish-images.yml those of the commit it was asked for.
#
#   bash tools/push-images.sh <registry>/<owner> <tag> <name>=<oci.tar>[=<expected digest>]...
#
#   REGISTRY_USER, REGISTRY_TOKEN  log in first when the token is set
#   IMAGES_OUT                     a file to write the pushed images to, one Markdown line
#                                  "- `<repo>/<name>:<tag>@<digest>`" each
#
# Every image is checked before any is pushed: the tarball holds one manifest, its digest is
# the expected one when one is given, and the registry's tag is absent (it is pushed) or has
# this digest (it is done). Another digest there, or any answer that is not a digest or "no
# such manifest", refuses with nothing pushed. After a push the registry must serve the digest.
# So a run repeated after a partial failure pushes only what is missing.
set -euo pipefail

refuse() {
    echo "push-images: REFUSED: $*" >&2
    [ -z "${GITHUB_ACTIONS:-}" ] || echo "::error::push-images: $*"
    exit 1
}
# The crane tools/image.sh pins.
crane() { mise exec aqua:google/go-containerregistry@0.22.1 -- crane "$@"; }

[ $# -ge 3 ] || refuse "usage: push-images.sh <registry>/<owner> <tag> <name>=<oci.tar>[=<digest>]..."
repo="$1"
tag="$2"
shift 2
[[ "$tag" =~ ^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$ ]] || refuse "'$tag' is not a registry tag"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# 1. What was built.
names=()
declare -A built
bad=()
for spec in "$@"; do
    IFS='=' read -r name tar want <<< "$spec"
    [ -f "$tar" ] || refuse "$name: no tarball at '$tar'"
    mkdir "$work/$name"
    tar -xf "$tar" -C "$work/$name" || refuse "$name: $tar does not unpack"
    digest="$(jq -er '.manifests | if length == 1 then .[0].digest else error("one manifest expected") end' \
        "$work/$name/index.json")" || refuse "$name: $tar does not hold exactly one manifest"
    echo "$name: built as $digest"
    [ -z "$want" ] || [ "$want" = "$digest" ] || bad+=("$name is built as $digest, expected $want")
    names+=("$name")
    built[$name]="$digest"
done
[ "${#bad[@]}" -eq 0 ] || refuse "$(printf '%s; ' "${bad[@]}")nothing pushed"

if [ -n "${REGISTRY_TOKEN:-}" ]; then
    printf '%s' "$REGISTRY_TOKEN" |
        crane auth login "${repo%%/*}" -u "${REGISTRY_USER:?}" --password-stdin
fi

# 2. What the registry has, for every image before any push.
missing=()
for name in "${names[@]}"; do
    ref="$repo/$name:$tag"
    if had="$(crane digest "$ref" 2> "$work/err")"; then
        [[ "$had" =~ ^sha256:[0-9a-f]{64}$ ]] || refuse "$ref: the registry answered '$had', not a digest; nothing pushed"
        [ "$had" = "${built[$name]}" ] ||
            refuse "$ref is $had already, not ${built[$name]}; a published version is not replaced; nothing pushed"
        echo "$name: $ref is there already with this digest"
    elif grep -q -E 'MANIFEST_UNKNOWN|NAME_UNKNOWN' "$work/err"; then
        missing+=("$name")
    else
        cat "$work/err" >&2
        refuse "$ref: could not tell whether the registry has it; nothing pushed"
    fi
done

# 3. Push what is missing.
for name in ${missing[@]+"${missing[@]}"}; do
    ref="$repo/$name:$tag"
    crane push "$work/$name" "$ref" || refuse "$ref: the push failed; run again to finish"
    got="$(crane digest "$ref")" || refuse "$ref: pushed, but not readable back; run again to check"
    [ "$got" = "${built[$name]}" ] || refuse "$ref is served as $got, not ${built[$name]}"
    echo "$name: pushed $ref@$got"
done

# shellcheck disable=SC2016 # the backquotes are Markdown
lines="$(for name in "${names[@]}"; do printf -- '- `%s/%s:%s@%s`\n' "$repo" "$name" "$tag" "${built[$name]}"; done)"
printf '%s\n' "$lines"
[ -z "${IMAGES_OUT:-}" ] || printf '%s\n' "$lines" > "$IMAGES_OUT"
[ -z "${GITHUB_STEP_SUMMARY:-}" ] || printf '%s\n' "$lines" >> "$GITHUB_STEP_SUMMARY"
