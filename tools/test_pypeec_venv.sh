#!/usr/bin/env bash
# Self-test for pypeec-venv.sh's argument guard: the installer deletes its venv
# recursively, so a caller must never be able to name that target.
#
#   ./tools/test_pypeec_venv.sh
#
# `rm`, `python3` and `cat` are stubbed to record and fail, so a regressed guard
# fails this test without deleting or installing anything.

set -euo pipefail

script="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/pypeec-venv.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir "$work/stubs" "$work/unrelated"
echo precious > "$work/unrelated/keep.txt"
for cmd in rm python3 cat; do
    printf '#!/bin/sh\necho "%s $*" >> "%s"\nexit 1\n' "$cmd" "$work/calls" > "$work/stubs/$cmd"
    chmod +x "$work/stubs/$cmd"
done

failures=0
expect_rejected() {
    local label="$1" status=0
    shift
    PATH="$work/stubs:$PATH" PYPEEC_VERSION=0.0.0 "$script" "$@" > /dev/null 2>&1 || status=$?
    if [ "$status" -eq 2 ] && [ ! -e "$work/calls" ] && [ -f "$work/unrelated/keep.txt" ]; then
        echo "ok: $label"
    else
        echo "FAIL: $label (exit $status, calls: $([ -e "$work/calls" ] && tr '\n' ';' < "$work/calls" || echo none))"
        failures=$((failures + 1))
    fi
    command rm -f "$work/calls"
}

expect_rejected "unrelated nonempty directory" "$work/unrelated"
expect_rejected "empty argument" ""
expect_rejected "extra arguments after --help" --help "$work/unrelated"

[ "$failures" -eq 0 ] || exit 1
