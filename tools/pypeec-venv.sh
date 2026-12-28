#!/usr/bin/env bash
# Prepare the PyPEEC validation venv: keep a cache-restored tree that passes
# validation, else install clean.
#
#   PYPEEC_VERSION=5.8.0 [CACHE_HIT=true] ./tools/pypeec-venv.sh
#
# The venv is always /tmp/pypeec-venv, the path the workflow's cache steps and
# every gate's `/tmp/pypeec-venv/bin/python` call use. It is deliberately not
# configurable: a tree that fails validation is deleted recursively, so no
# caller gets to name the target.
#
# PYPEEC_VERSION is required: it is the workflow's one pin, and the stamp check, the install and the post-install check below
# all read it, so they cannot drift apart.
# CACHE_HIT is what actions/cache/restore reported for the exact key; it only
# decides whether a failed restore is reported as a warning.
#
# A restored venv is used only if it passes the same check a fresh one has to
# pass; anything else is thrown away and installed clean, so a bad cache entry
# costs a slow run, never a broken gate. It has to be checked: actions/cache
# writes its entry in a post step that runs even when the job failed, so a
# half-installed venv can outlive a failed install and be restored on a later
# run.
#
# Exits 0 with the venv ready and non-zero otherwise, and fails closed: the
# stamp is written last, after a *complete* install -- a tree without it is
# partial by definition, whatever else it happens to contain. Usage errors
# exit 2.

set -euo pipefail

usage() {
    sed -n '2,27p' "${BASH_SOURCE[0]}"
}

case "$#:${1-}" in
    0:) ;;
    1:-h | 1:--help)
        usage
        exit 0
        ;;
    *)
        echo "error: unexpected arguments: $*" >&2
        usage >&2
        exit 2
        ;;
esac

if [ -z "${PYPEEC_VERSION:-}" ]; then
    echo "error: PYPEEC_VERSION must be set (the workflow's one pin for the validation venv)" >&2
    exit 2
fi

venv=/tmp/pypeec-venv
stamp="$venv/.ci-install-complete"
venv_ok() {
    [ -x "$venv/bin/python" ] || return 1
    [ -f "$stamp" ] && [ "$(cat "$stamp")" = "$PYPEEC_VERSION" ] || return 1
    "$venv/bin/python" -c 'import sys, importlib.metadata as md; import pypeec; sys.exit(0 if md.version("pypeec") == sys.argv[1] else 1)' "$PYPEEC_VERSION"
}
if venv_ok; then
    echo "pypeec venv: restored from cache in ${SECONDS}s (pypeec $PYPEEC_VERSION)"
    exit 0
fi
if [ "${CACHE_HIT:-}" = 'true' ]; then
    echo "::warning::cached pypeec venv failed validation -- installing clean. The bad entry stays until its key expires; bump the salt in 'pypeec venv cache key' to evict it now."
fi
rm -rf "$venv"
python3 -m venv "$venv"
"$venv/bin/pip" install -q "pypeec==$PYPEEC_VERSION"
"$venv/bin/python" -c 'import sys, importlib.metadata as md; import pypeec; sys.exit(0 if md.version("pypeec") == sys.argv[1] else 1)' "$PYPEEC_VERSION"
printf '%s' "$PYPEEC_VERSION" > "$stamp"
echo "pypeec venv: clean install in ${SECONDS}s (pypeec $PYPEEC_VERSION)"
