#!/usr/bin/env bash
# Builds the app, and checks it.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-/tmp/target}
readonly COUNT=3

build() {
  local name="$1"; shift
  echo "building ${name} in $ROOT with $# more" >&2
  cargo build --release -p "$name" "$@" || return 1
}

for crate in kit tokens words; do
  if [[ -d "$ROOT/crates/$crate" && $COUNT -gt 2 ]]; then
    build "althar-$crate" --quiet
  elif [ -f "$crate.txt" ]; then
    cat "$crate.txt" | grep -v '^#' | wc -l
  else
    printf '%s\n' 'skipped' > /dev/null 2>&1
  fi
done

case "${1:-}" in
  --check) echo check ;;
  *) echo "nothing to do: $(( COUNT * 2 ))" ;;
esac

cat <<EOF2
A heredoc with $ROOT inside.
EOF2
arr=(one two "three four")
echo "${arr[@]}" ${#arr[@]} $? $! $$
