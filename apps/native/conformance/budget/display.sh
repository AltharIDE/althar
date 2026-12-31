# Sourced with a rate: what opens next is on a display of that rate, or this fails. A Mac's runner has one of 60 Hz, and
# another is made for it (display.m) and kept until this is sourced again.
if [ -n "${ALTHAR_DISPLAY:-}" ]; then
  kill "$ALTHAR_DISPLAY" 2>/dev/null || true
  wait "$ALTHAR_DISPLAY" 2>/dev/null || true
  unset ALTHAR_DISPLAY
  sleep 2
fi
if [ "$1" != 60 ]; then
  if [ "$(uname)" != Darwin ]; then
    echo "Only a Mac is given a display of $1 Hz"
    return 1
  fi
  made=${RUNNER_TEMP:-/tmp}/display
  clang -fobjc-arc -framework AppKit -framework QuartzCore conformance/budget/display.m -o "$made" || return 1
  "$made" "$1" >"$made.txt" 2>&1 &
  ALTHAR_DISPLAY=$!
  for _ in $(seq 20); do
    grep -q 'times a second' "$made.txt" && break
    kill -0 "$ALTHAR_DISPLAY" 2>/dev/null || break
    sleep 1
  done
  cat "$made.txt"
  grep -q 'times a second' "$made.txt" || return 1
fi
