#!/usr/bin/env bash
# The release path (ADR 0235's note of 2026-12-21), with a stub registry and a stub `gh`: what
# tools/push-images.sh and tools/publish-release.sh do in each state a run can find, the
# shape of the workflows that call them, and tools/release.sh's refusal without an ESP-IDF
# environment. Builds nothing, publishes nothing, needs no network.
#
#   bash tools/release-path-test.sh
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
unset GITHUB_ACTIONS GITHUB_STEP_SUMMARY IMAGES_OUT REGISTRY_TOKEN RELEASE_COMMIT

# --- stubs -------------------------------------------------------------------

mkdir -p "$T/bin"
# `mise exec <crane> -- crane <args>`: a registry in $REG, one file per name:tag holding its
# digest. $REG/broken-<name> holds the error reading that name gives, $REG/nopush-<name> makes its push
# fail, and $REG/mangled-<name> holds the digest it is served with once pushed.
cat > "$T/bin/mise" <<'STUB'
#!/usr/bin/env bash
while [ "$1" != -- ]; do shift; done
shift 2
key() { local r="${1##*/}"; echo "${r/:/@}"; }
case "$1" in
    digest)
        k="$(key "$2")"
        if [ -e "$REG/broken-${k%@*}" ]; then echo "Error: GET $2: $(cat "$REG/broken-${k%@*}")" >&2; exit 1; fi
        if [ -e "$REG/$k" ]; then cat "$REG/$k"; exit 0; fi
        echo "Error: GET $2: MANIFEST_UNKNOWN: manifest unknown" >&2
        exit 1
        ;;
    push)
        k="$(key "$3")"
        [ ! -e "$REG/nopush-${k%@*}" ] || { echo "Error: broken pipe" >&2; exit 1; }
        jq -r '.manifests[0].digest' "$2/index.json" > "$REG/$k"
        [ ! -e "$REG/mangled-${k%@*}" ] || cp "$REG/mangled-${k%@*}" "$REG/$k"
        echo "push $k" >> "$REG/log"
        ;;
    *) exit 64 ;;
esac
STUB
# `gh release view|create|upload|edit`: one release in $REL (state, files/, body).
cat > "$T/bin/gh" <<'STUB'
#!/usr/bin/env bash
[ "$1" = release ] || exit 64
verb="$2"
shift 3
[ ! -e "$REL/broken" ] || { echo "HTTP 502: Bad Gateway" >&2; exit 1; }
echo "$verb $*" >> "$REL/log"
case "$verb" in
    view)
        [ -e "$REL/state" ] || { echo "release not found" >&2; exit 1; }
        for f in "$REL"/files/*; do
            [ -e "$f" ] || continue
            jq -n --arg n "${f##*/}" --arg d "sha256:$(sha256sum < "$f" | cut -d' ' -f1)" '{name: $n, digest: $d}'
        done | jq -s --arg s "$(cat "$REL/state")" '{isDraft: ($s == "draft"), assets: .}'
        ;;
    create)
        [[ " $* " == *" --draft "* && " $* " == *" --verify-tag "* ]] || exit 65
        mkdir -p "$REL/files"
        echo draft > "$REL/state"
        ;;
    upload)
        for f in "$@"; do
            case "$f" in --*) continue ;; esac
            if [ "${f##*/}" = "$(cat "$REL/noupload" 2> /dev/null)" ]; then echo "HTTP 500" >&2; exit 1; fi
            cp "$f" "$REL/files/"
        done
        [ ! -e "$REL/after-upload" ] || bash "$REL/after-upload"
        ;;
    edit)
        while [ $# -gt 0 ]; do
            [ "$1" != --notes-file ] || cp "$2" "$REL/body"
            shift
        done
        echo published > "$REL/state"
        ;;
    *) exit 64 ;;
esac
STUB
chmod +x "$T/bin/mise" "$T/bin/gh"
PATH="$T/bin:$PATH"

A="sha256:$(printf 'a%.0s' {1..64})"
B="sha256:$(printf 'b%.0s' {1..64})"
C="sha256:$(printf 'c%.0s' {1..64})"
# layout <tar> <digest>...: an OCI layout tarball whose index lists those manifests.
layout() {
    local out="$1" d
    shift
    mkdir -p "$T/layout"
    for d in "$@"; do jq -n --arg d "$d" '{digest: $d}'; done | jq -s '{manifests: .}' > "$T/layout/index.json"
    tar -cf "$out" -C "$T/layout" index.json
}
layout "$T/server.tar" "$A"
layout "$T/soloist.tar" "$B"
layout "$T/two.tar" "$A" "$B"

# expect <case> <0|1> <text> <command...>: the exit code, and the text in what it printed.
expect() {
    local name="$1" code="$2" text="$3" got=0
    shift 3
    "$@" > "$T/out" 2>&1 || got=$?
    if [ "$got" != "$code" ]; then
        fail "$name" "exit $got, not $code: $(cat "$T/out")"
        return 1
    elif ! grep -q -F -- "$text" "$T/out"; then
        fail "$name" "did not print '$text': $(cat "$T/out")"
        return 1
    fi
}
# same <case> <file> <expected>: the file holds exactly this ('' also when it is absent).
same() {
    local got
    got="$(cat "$2" 2> /dev/null || true)"
    [ "$got" = "$3" ] || { fail "$1" "$2 holds '$got', not '$3'"; return 1; }
}

# --- tools/push-images.sh ----------------------------------------------------

registry() { REG="$(mktemp -d "$T/reg.XXXX")"; export REG; }
push() {
    bash tools/push-images.sh ghcr.io/o 1.2.3 \
        "chorus-server=${SERVER:-$T/server.tar}=${WANT:-}" "chorus-soloist=$T/soloist.tar"
}
both="push chorus-server@1.2.3
push chorus-soloist@1.2.3"

n=push_absent_pushes_both
registry
expect "$n" 0 "ghcr.io/o/chorus-soloist:1.2.3@$B" env IMAGES_OUT="$T/images.md" bash tools/push-images.sh \
    ghcr.io/o 1.2.3 "chorus-server=$T/server.tar=$A" "chorus-soloist=$T/soloist.tar" &&
    same "$n" "$REG/log" "$both" &&
    same "$n" "$T/images.md" "- \`ghcr.io/o/chorus-server:1.2.3@$A\`
- \`ghcr.io/o/chorus-soloist:1.2.3@$B\`" && pass "$n"

n=push_again_pushes_nothing
: > "$REG/log"
expect "$n" 0 "is there already" push && same "$n" "$REG/log" "" && pass "$n"

n=push_resumes_after_a_failed_push
registry
touch "$REG/nopush-chorus-soloist"
expect "$n" 1 "the push failed" push && rm "$REG/nopush-chorus-soloist" &&
    expect "$n" 0 "pushed" push && same "$n" "$REG/log" "$both" && pass "$n"

n=push_refuses_another_digest_before_any_push
registry
echo "$C" > "$REG/chorus-soloist@1.2.3"
expect "$n" 1 "is not replaced" push && same "$n" "$REG/log" "" && pass "$n"

n=push_refuses_an_unreadable_registry
ok=1
# ghcr.io answers DENIED for a package it does not show, which may still exist.
for err in 'UNAUTHORIZED: authentication required' 'DENIED: requested access to the resource is denied' \
    'TOOMANYREQUESTS: retry later'; do
    registry
    echo "$err" > "$REG/broken-chorus-soloist"
    expect "$n" 1 "could not tell" push && same "$n" "$REG/log" "" || ok=0
done
[ "$ok" = 0 ] || pass "$n"

n=push_refuses_another_digest_served_after_the_push
registry
echo "$C" > "$REG/mangled-chorus-server"
expect "$n" 1 "is served as $C, not $A" push && same "$n" "$REG/log" "push chorus-server@1.2.3" && pass "$n"

n=push_by_hand_refuses_a_release_version
ok=1
for v in 0.3.0 v0.3.0 10.20.30; do
    expect "$n" 1 "'$v' is a release's version; only release.yml" bash tools/push-images.sh --check-by-hand-tag "$v" || ok=0
done
expect "$n" 1 "is not a registry tag" bash tools/push-images.sh --check-by-hand-tag "a b" || ok=0
expect "$n" 0 "no release's version" bash tools/push-images.sh --check-by-hand-tag g17-a835a5f || ok=0
[ "$ok" = 0 ] || pass "$n"

n=push_refuses_an_unexpected_build
registry
WANT="$C" expect "$n" 1 "expected $C" push && same "$n" "$REG/log" "" && pass "$n"

n=push_refuses_two_manifests
registry
SERVER="$T/two.tar" expect "$n" 1 "exactly one manifest" push && same "$n" "$REG/log" "" && pass "$n"

# --- tools/release-tag-check.sh, alone and before a push ---------------------

# A real origin: v1.2.3 annotated and v1.2.4 lightweight, both on $BUILT; $MOVED is a later commit.
g() { git -C "$T/clone" -c user.name=t -c user.email=t@example.invalid -c commit.gpgsign=false -c tag.gpgsign=false "$@"; }
git init -q --bare "$T/origin.git"
git init -q "$T/clone"
g remote add origin "$T/origin.git"
g commit -q --allow-empty -m built
BUILT="$(g rev-parse HEAD)"
g tag -a v1.2.3 -m v1.2.3
g tag v1.2.4
log_says() { printf '# Changelog\n\n## v1.3.0 (2026-01-02)\n\n%s\n' "$1" > "$T/clone/CHANGELOG.md" && g add CHANGELOG.md && g commit -q -m later && g push -q origin HEAD:refs/heads/main; }
log_says "- x"
MOVED="$(g rev-parse HEAD)"
g push -q origin v1.2.3 v1.2.4
# tag_to <commit>: v1.2.3 on origin, annotated, moved there.
tag_to() { g tag -f -a v1.2.3 -m v1.2.3 "$1" > /dev/null && g push -q -f origin v1.2.3; }
# in_clone <script> <argument>...: a tool of this tree, run where origin is the one above.
in_clone() {
    local s="$1"
    shift
    (cd "${CLONE:-$T/clone}" && bash "$ROOT/tools/$s" "$@")
}
push_release() {
    in_clone push-images.sh ghcr.io/o 1.2.3 "chorus-server=$T/server.tar" "chorus-soloist=$T/soloist.tar"
}

n=tag_check_peels_and_compares
ok=1
expect "$n" 0 "is the built commit $BUILT" in_clone release-tag-check.sh v1.2.3 "$BUILT" || ok=0
expect "$n" 0 "is the built commit $BUILT" in_clone release-tag-check.sh v1.2.4 "$BUILT" || ok=0
expect "$n" 1 "is $BUILT, but $MOVED was built" in_clone release-tag-check.sh v1.2.3 "$MOVED" || ok=0
expect "$n" 1 "origin has no tag v9.9.9" in_clone release-tag-check.sh v9.9.9 "$BUILT" || ok=0
expect "$n" 1 "is not the full SHA" in_clone release-tag-check.sh v1.2.3 "" || ok=0
[ "$ok" = 0 ] || pass "$n"

n=tag_check_refuses_an_unreadable_origin
git clone -q "$T/clone" "$T/lost" 2> /dev/null
git -C "$T/lost" remote set-url origin "$T/no-such.git"
CLONE="$T/lost" expect "$n" 1 "could not read v1.2.3 from origin" in_clone release-tag-check.sh v1.2.3 "$BUILT" && pass "$n"

n=tag_check_refuses_a_version_given_up
ok=1
log_says "v1.2.3 was never released; its changes are here."
expect "$n" 1 "v1.2.3 was given up" in_clone release-tag-check.sh v1.2.3 "$BUILT" || ok=0
expect "$n" 0 "is the built commit" in_clone release-tag-check.sh v1.2.4 "$BUILT" || ok=0
# As the workflow has it: checked out at the built commit, which is older than main.
git clone -q "$T/origin.git" "$T/built" 2> /dev/null
git -C "$T/built" checkout -q --detach "$BUILT"
CLONE="$T/built" expect "$n" 1 "v1.2.3 was given up" in_clone release-tag-check.sh v1.2.3 "$BUILT" || ok=0
CLONE="$T/built" expect "$n" 0 "is the built commit" in_clone release-tag-check.sh v1.2.4 "$BUILT" || ok=0
# So a run of its workflow started again by hand pushes no image, and publishes no draft.
registry
RELEASE_COMMIT="$BUILT" expect "$n" 1 "nothing pushed" push_release && same "$n" "$REG/log" "" || ok=0
g rm -q CHANGELOG.md && g commit -q -m gone && g push -q origin HEAD:refs/heads/main
expect "$n" 1 "could not read CHANGELOG.md on origin's main" in_clone release-tag-check.sh v1.2.3 "$BUILT" || ok=0
log_says "- x"
[ "$ok" = 0 ] || pass "$n"

n=push_of_a_release_needs_its_tag
registry
RELEASE_COMMIT="$MOVED" expect "$n" 1 "nothing pushed" push_release && same "$n" "$REG/log" "" &&
    RELEASE_COMMIT="" expect "$n" 1 "nothing pushed" push_release && same "$n" "$REG/log" "" &&
    RELEASE_COMMIT="$BUILT" expect "$n" 0 "pushed" push_release && same "$n" "$REG/log" "$both" && pass "$n"

# --- tools/publish-release.sh ------------------------------------------------

mkdir "$T/dist"
echo "the notes" > "$T/dist/NOTES.md"
echo one > "$T/dist/one.bin"
echo two > "$T/dist/two.bin"
release() { REL="$(mktemp -d "$T/rel.XXXX")"; export REL; }
publish() { in_clone publish-release.sh v1.2.3 "$T/dist" "$T/images.md" "$BUILT"; }

n=release_is_created_with_the_images_in_its_notes
release
expect "$n" 0 "published v1.2.3: 2 assets" publish && same "$n" "$REL/state" published &&
    same "$n" "$REL/body" "the notes

Images in the registry, by digest:
$(cat "$T/images.md")" && pass "$n"

n=release_again_changes_nothing
: > "$REL/log"
expect "$n" 0 "published already" publish && same "$n" "$REL/log" "view --json isDraft,assets" && pass "$n"

n=release_published_with_other_files_is_refused
echo other > "$REL/files/two.bin"
: > "$REL/log"
expect "$n" 1 "a release is not changed" publish && same "$n" "$REL/log" "view --json isDraft,assets" && pass "$n"

n=release_stays_a_draft_until_whole_and_resumes
release
echo two.bin > "$REL/noupload"
expect "$n" 1 "still a draft" publish && same "$n" "$REL/state" draft && rm "$REL/noupload" &&
    expect "$n" 0 "published v1.2.3: 2 assets" publish && same "$n" "$REL/state" published && pass "$n"

n=release_draft_with_a_foreign_file_is_refused
release
mkdir "$REL/files"
echo draft > "$REL/state"
echo x > "$REL/files/foreign.bin"
expect "$n" 1 "does not hold exactly" publish && same "$n" "$REL/state" draft && pass "$n"

n=release_unreadable_is_refused
release
touch "$REL/broken"
expect "$n" 1 "could not tell" publish && pass "$n"

n=release_without_pushed_images_is_refused
release
expect "$n" 1 "no pushed chorus-server image" in_clone publish-release.sh v1.2.3 "$T/dist" /dev/null "$BUILT" &&
    same "$n" "$REL/log" "" && pass "$n"

n=release_stays_a_draft_when_the_tag_moved_meanwhile
release
declare -f g tag_to > "$REL/after-upload"
printf 'T=%q\ntag_to %q\n' "$T" "$MOVED" >> "$REL/after-upload"
expect "$n" 1 "is $MOVED, but $BUILT was built" publish && same "$n" "$REL/state" draft && pass "$n"
tag_to "$BUILT"

n=release_of_a_version_given_up_stays_a_draft
release
log_says "v1.2.3 was never released; its changes are here."
expect "$n" 1 "v1.2.3 was given up" publish && same "$n" "$REL/state" draft && pass "$n"

# --- tools/release.sh: the ESP-IDF environment -------------------------------

# In a directory that is no repository, so whatever gets past the refusal stops at once.
mkdir -p "$T/tree/tools"
cp tools/release.sh "$T/tree/tools/"
cp Makefile "$T/tree/"
echo 'version = "1.2.3"' > "$T/tree/Cargo.toml"
# release_in <VAR=value>...: make release-dry there, with only these ESP-IDF variables set.
release_in() {
    env -u IDF_PATH -u CHORUS_IDF_ENV -u MAKEFLAGS -u MAKELEVEL GIT_CEILING_DIRECTORIES="$T" "$@" \
        make -s -C "$T/tree" -o tools-executable release-dry VERSION=1.2.3
}

n=release_refuses_without_an_idf_environment
expect "$n" 2 "set CHORUS_IDF_ENV" release_in && pass "$n"

n=release_refuses_an_idf_environment_that_is_no_file
expect "$n" 2 "CHORUS_IDF_ENV=$T/absent.sh is not a file" release_in CHORUS_IDF_ENV="$T/absent.sh" && pass "$n"

n=release_takes_the_idf_environment_it_is_given
bad=()
: > "$T/idf.sh"
for v in CHORUS_IDF_ENV="$T/idf.sh" IDF_PATH="$T"; do
    release_in "$v" > "$T/out" 2>&1 || true
    ! grep -q 'IDF' "$T/out" && grep -q 'not a git repository' "$T/out" || bad+=("$v: $(cat "$T/out")")
done
if [ "${#bad[@]}" -eq 0 ]; then pass "$n"; else fail "$n" "${bad[*]}"; fi

# The notes, from the script's own text: the version's section of CHANGELOG.md, then the generated
# parts, the commit and the line on going back.
n=release_notes_start_with_the_changelog
# shellcheck disable=SC2016 # the script's own text
notes="$(sed -n '/^cat > "$OUT\/NOTES.md" <<EOF$/,/^EOF$/p' tools/release.sh)"
# shellcheck disable=SC2016 # the script's own text
order="$(grep -n -x -E '\$CHANGES|chorus v\$VER, built from .*|Artifacts:|Going back: .*|SHA256SUMS:' <<< "$notes" | sed -E 's/^[0-9]+:(.{6}).*/\1/' | paste -sd'|' -)"
# shellcheck disable=SC2016 # the script's own text
if [ "$order" = 'chorus|$CHANG|Artifa|Going |SHA256' ] &&
    grep -q '^CHANGES="$(bash tools/changes.sh section "$VER")" ||' tools/release.sh; then
    pass "$n"
else
    fail "$n" "tools/release.sh's notes are, in order: $order"
fi

n=release_without_a_changelog_section_is_refused
mkdir "$T/unlisted"
g clone -q "$T/origin.git" "$T/unlisted/repo" 2> /dev/null
(
    cd "$T/unlisted/repo"
    git checkout -q -B main "$BUILT"
    mkdir tools
    cp "$ROOT"/tools/{release,changes}.sh tools/
    echo 'version = "1.2.3"' > Cargo.toml
    printf '# Changelog\n\n## v1.2.2 (2026-01-01)\n\n- x\n' > CHANGELOG.md
    git add -A
    git -c user.name=t -c user.email=t@example.invalid -c commit.gpgsign=false commit -q -m x
    git push -q -f origin main
)
expect "$n" 2 "CHANGELOG.md has no section for v1.2.3" env IDF_PATH="$T" bash "$T/unlisted/repo/tools/release.sh" && pass "$n"

n=release_yml_sets_the_idf_environment
# shellcheck disable=SC2016 # the workflow's own text
if grep -q 'echo "CHORUS_IDF_ENV=$HOME/idf-env.sh" >> "$GITHUB_ENV"' .github/workflows/release.yml; then
    pass "$n"
else
    fail "$n" "release.yml's build does not set CHORUS_IDF_ENV"
fi

# --- the workflows -----------------------------------------------------------

rel=.github/workflows/release.yml
# job <workflow> <id>: that job's block.
job() { awk -v id="  $2:" '$0 == id {on = 1; print; next} on && /^  [a-z]/ {exit} on' "$1"; }

n=only_release_yml_starts_on_a_tag
tagged="$(grep -l -E '^    tags:' .github/workflows/*.yml | paste -sd' ' -)"
if [ "$tagged" = "$rel" ]; then pass "$n"; else fail "$n" "started by a tag: $tagged"; fi

n=release_jobs_run_in_order
bad=()
grep -qx '    needs: build' <<< "$(job "$rel" images)" || bad+=("images does not need build")
grep -qx '    needs: \[build, images\]' <<< "$(job "$rel" release)" || bad+=("release does not need build and images")
# A status function in a job's `if` would run it after a failure.
if grep -n -E 'always\(\)|failure\(\)|cancelled\(\)|continue-on-error' "$rel" > "$T/out"; then
    bad+=("a job can run after a failed one: $(cat "$T/out")")
fi
for j in images release; do
    grep -qx "    if: github.event_name == 'push' || !inputs.dry-run" <<< "$(job "$rel" "$j")" || bad+=("$j runs in a dry run")
done
if [ "${#bad[@]}" -eq 0 ]; then pass "$n"; else fail "$n" "${bad[*]}"; fi

n=release_yml_hands_on_the_built_commit
bad=()
# shellcheck disable=SC2016 # the workflow's own text
grep -qxF '          echo "commit=$(git rev-parse HEAD)" >> "$GITHUB_OUTPUT"' <<< "$(job "$rel" build)" || bad+=("build does not give its commit")
# shellcheck disable=SC2016
grep -qxF '          RELEASE_COMMIT: ${{ needs.build.outputs.commit }}' <<< "$(job "$rel" images)" || bad+=("images does not check the tag")
# shellcheck disable=SC2016
grep -qxF '          COMMIT: ${{ needs.build.outputs.commit }}' <<< "$(job "$rel" release)" || bad+=("release does not check the tag")
if [ "${#bad[@]}" -eq 0 ]; then pass "$n"; else fail "$n" "${bad[*]}"; fi

n=publish_images_asks_about_its_tag_before_it_builds
order="$(grep -o -E 'check-by-hand-tag|git checkout|make image' <<< "$(job .github/workflows/publish-images.yml build | grep -v '^ *#')" | paste -sd' ' -)"
if [[ "$order" == "check-by-hand-tag git checkout make image"* ]]; then pass "$n"; else fail "$n" "publish-images.yml's build runs: $order"; fi

n=jobs_that_write_build_nothing
bad=()
for w in .github/workflows/*.yml; do
    while read -r j; do
        block="$(job "$w" "$j")"
        grep -q -E '^      [a-z-]+: write$' <<< "$block" || continue
        ! grep -q -E '\b(make|cargo) [a-z]' <<< "$(grep -v '^ *\(#\|- name:\|name:\)' <<< "$block")" || bad+=("$w $j")
    done < <(sed -n '/^jobs:$/,$ s/^  \([a-z][a-z0-9-]*\):$/\1/p' "$w")
done
if [ "${#bad[@]}" -eq 0 ]; then pass "$n"; else fail "$n" "a job with a write permission builds: ${bad[*]}"; fi

if [ "$fails" -ne 0 ]; then
    echo "release path: $fails failed" >&2
    exit 1
fi
