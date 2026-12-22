#!/usr/bin/env bash
# Rule "One version": CHANGELOG.md's newest heading is chorus's version, and Cargo.toml,
# Cargo.lock and the firmware's own name for itself say the same (tools/changes.sh agree).
. "$(dirname "$0")/lib.sh"
bash tools/changes.sh agree ||
    { fail "One version" "the version files disagree; CHANGELOG.md's first heading is the source: bash tools/changes.sh bump writes it into the others"; exit 1; }
