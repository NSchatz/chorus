#!/usr/bin/env bash
# tools/open-pr.sh against a local bare origin and a stand-in gh: nothing leaves this machine.
#
#   bash tools/open-pr-test.sh
set -euo pipefail

cd "$(dirname "$0")/.."

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
fails=0
pass() { echo "ok   $1"; }
fail() {
    echo "FAIL $1: $2" >&2
    fails=$((fails + 1))
}

# A gh that opens pull request 7001 once, and says how often it was asked to.
mkdir -p "$tmp/bin"
cat > "$tmp/bin/gh" << 'GH'
#!/usr/bin/env bash
case "$1 $2" in
"pr list") [ ! -f "$GH_STATE/open" ] || echo 7001 ;;
"pr create")
    echo x >> "$GH_STATE/open"
    printf '%s\n' "$@" > "$GH_STATE/args"
    echo "https://example.invalid/pull/7001" ;;
*) echo "gh stand-in: $*" >&2; exit 64 ;;
esac
GH
chmod +x "$tmp/bin/gh"
echo "What it does." > "$tmp/body"

# The conventions checks are stand-ins too, except check-adrs.sh, which judges the result.
setup() {
    rm -rf "$tmp/origin" "$tmp/repo" "$tmp/state"
    mkdir "$tmp/state"
    git init -q --bare -b main "$tmp/origin"
    git clone -q "$tmp/origin" "$tmp/repo" 2> /dev/null
    git -C "$tmp/repo" config user.name t
    git -C "$tmp/repo" config user.email t@example.invalid
    git -C "$tmp/repo" config commit.gpgsign false
    git -C "$tmp/repo" switch -q -c main 2> /dev/null || true
    mkdir -p "$tmp/repo/tools/conventions" "$tmp/repo/docs"
    cp tools/open-pr.sh "$tmp/repo/tools/"
    cp tools/conventions/{lib,check-adrs}.sh "$tmp/repo/tools/conventions/"
    cp -r docs/decisions "$tmp/repo/docs/"
    local c
    for c in commits provenance em-dash conventions claude-md; do
        printf '#!/usr/bin/env bash\n[ ! -f red-%s ] || { echo "%s is red"; exit 1; }\n' "$c" "$c" > "$tmp/repo/tools/conventions/check-$c.sh"
    done
    echo "ADR 0000 is how a draft is written." > "$tmp/repo/docs/untouched.md"
    git -C "$tmp/repo" add -A
    git -C "$tmp/repo" commit -qm "docs: start"
    git -C "$tmp/repo" push -q origin main
    git -C "$tmp/repo" switch -q -c task/x
}
draft() {
    printf '# 0000: a thing is so\n\n- Status: decided\n' > "$tmp/repo/docs/decisions/0000-a-thing.md"
    echo '| 0000 | [a thing is so](0000-a-thing.md) |' >> "$tmp/repo/docs/decisions/README.md"
    echo 'As ADR 0000 says (docs/decisions/0000-a-thing.md); 0000 alone and ADR 00001 stay.' > "$tmp/repo/docs/x.md"
    commit
}
commit() {
    git -C "$tmp/repo" add -A
    git -C "$tmp/repo" commit -qm "docs: a thing"
}
run() { (cd "$tmp/repo" && GH_STATE="$tmp/state" PATH="$tmp/bin:$PATH" bash tools/open-pr.sh "$@") > "$tmp/out" 2>&1; }
pushed() { git -C "$tmp/origin" show "task/x:$1" 2> /dev/null; }
opened() { if [ -f "$tmp/state/open" ]; then wc -l < "$tmp/state/open"; else echo 0; fi; }

test_a_draft_takes_the_number() {
    setup; draft
    run "docs: a thing" "$tmp/body" --label full-gate || { fail "${FUNCNAME[0]}" "$(cat "$tmp/out")"; return; }
    if pushed docs/decisions/7001-a-thing.md | grep -q '^# 7001: a thing is so$' &&
        ! pushed docs/decisions/0000-a-thing.md > /dev/null &&
        pushed docs/decisions/README.md | grep -q -F '| 7001 | [a thing is so](7001-a-thing.md) |' &&
        [ "$(pushed docs/x.md)" = 'As ADR 7001 says (docs/decisions/7001-a-thing.md); 0000 alone and ADR 00001 stay.' ] &&
        [ "$(pushed docs/untouched.md)" = "ADR 0000 is how a draft is written." ] &&
        grep -q '^full-gate$' "$tmp/state/args" && [ -z "$(git -C "$tmp/repo" status --porcelain)" ]; then
        pass "${FUNCNAME[0]}"
    else
        fail "${FUNCNAME[0]}" "the branch at origin does not hold the numbered record: $(cat "$tmp/out")"
    fi
}

test_no_record_is_one_push() {
    setup; echo y > "$tmp/repo/docs/y.md"; commit
    if run "docs: a thing" "$tmp/body" && [ "$(git -C "$tmp/origin" rev-list --count main..task/x)" = 1 ]; then
        pass "${FUNCNAME[0]}"
    else
        fail "${FUNCNAME[0]}" "$(cat "$tmp/out")"
    fi
}

# Stopped between opening and numbering, a second run finishes the same pull request.
test_a_second_run_finishes_the_first() {
    setup; draft; echo x > "$tmp/state/open"
    if run "docs: a thing" "$tmp/body" && [ "$(opened)" = 1 ] && pushed docs/decisions/7001-a-thing.md > /dev/null; then
        pass "${FUNCNAME[0]}"
    else
        fail "${FUNCNAME[0]}" "opened $(opened) times: $(cat "$tmp/out")"
    fi
}

# Each of these stops before anything is pushed or opened.
refused() {
    local name="$1" want="$2"
    shift 2
    if run "$@"; then
        fail "$name" "exit 0"
    elif ! grep -q -F -- "$want" "$tmp/out"; then
        fail "$name" "does not say '$want': $(cat "$tmp/out")"
    elif [ "$(opened)" != 0 ] || git -C "$tmp/origin" rev-parse -q --verify task/x > /dev/null; then
        fail "$name" "it was pushed or opened"
    else
        pass "$name"
    fi
}
test_refusals() {
    setup; draft
    refused "a long title" "characters (limit 100)" "docs: $(printf 'x%.0s' {1..100})" "$tmp/body"
    refused "a title with no area" "is not '<area>: <summary>'" "A thing" "$tmp/body"
    printf 'a \342\200\224 b\n' > "$tmp/dash"
    refused "an em dash in the body" "the body holds an em dash" "docs: a thing" "$tmp/dash"
    echo z > "$tmp/repo/docs/z.md"
    refused "uncommitted changes" "uncommitted changes" "docs: a thing" "$tmp/body"
    touch "$tmp/repo/red-commits"; commit
    refused "a red check" "commits is red" "docs: a thing" "$tmp/body"
    setup; draft; sed -i '$d' "$tmp/repo/docs/decisions/README.md"; commit
    refused "a record the index does not name" "is not listed in" "docs: a thing" "$tmp/body"
    setup; draft; cp "$tmp/repo/docs/decisions/0000-a-thing.md" "$tmp/repo/docs/decisions/0000-b.md"; commit
    refused "two drafts" "2 records are numbered 0000" "docs: a thing" "$tmp/body"
}

test_a_draft_takes_the_number
test_no_record_is_one_push
test_a_second_run_finishes_the_first
test_refusals

if [ "$fails" -ne 0 ]; then
    echo "open-pr: $fails failed" >&2
    exit 1
fi
echo "open-pr: all passed"
