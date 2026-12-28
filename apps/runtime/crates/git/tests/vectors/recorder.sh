#!/bin/sh
# A `git`, and an `ssh`, that writes down how it was started and answers with the next of the case's answers: for the
# vectors of both runtimes (packages/runtime/tests/kit/git/vectors/gitStage.ts, tests/git/vectors/stage.rs). Nothing is
# read of `ssh`'s input, which the TypeScript leaves open to it.
PATH=/usr/bin:/bin
stage="$ALTHAR_STAGE"
n=1
while [ -d "$stage/ran/$n" ] || ! mkdir "$stage/ran/$n" 2>/dev/null; do n=$((n + 1)); done
at="$stage/ran/$n"
printf '%s\0' "${0##*/}" "$@" > "$at/args"
pwd -P > "$at/cwd"
env > "$at/env"
[ "${0##*/}" = ssh ] || cat > "$at/input"
said="$stage/said/$n"
if [ -f "$stage/said/by-last" ]; then
  for last do :; done
  said="$stage/said/$(printf '%s' "$last" | tr -c 'A-Za-z0-9' _)"
fi
[ -s "$said/out" ] && cat "$said/out"
[ -s "$said/err" ] && cat "$said/err" >&2
[ -f "$said/signal" ] && kill -s "$(cat "$said/signal")" $$
[ -f "$said/code" ] && exit "$(cat "$said/code")"
exit 0
