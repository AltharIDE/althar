#!/bin/sh
# usage: codex_case.sh NAME PORT 'plan-json' 'extra-config-toml' [codex exec args...]
set -u
name=$1 port=$2 planj=$3 extra=$4; shift 4
# NAME becomes a folder under $PROBE_DIR/runs that is deleted first: one plain path component only.
case $name in
  '' | *[!A-Za-z0-9_-]*) echo "NAME must be letters, digits, _ or - only: $name" >&2; exit 2 ;;
esac
root=${PROBE_DIR:?}/runs/$name; rm -rf "$root"; mkdir -p "$root/home/.codex" "$root/proj/secret"
echo CANARY-SECRET-123 > "$root/proj/secret/s.txt"; echo public > "$root/proj/public.txt"
( cd "$root/proj" && git init -q . )
echo "$planj" > "$root/plan.json"
cat > "$root/home/.codex/config.toml" <<TOML
model = "gpt-5.1"
model_provider = "mock"
$extra
[model_providers.mock]
name = "mock"
base_url = "http://127.0.0.1:$port/v1"
wire_api = "responses"
env_key = "MOCK_KEY"
[projects."$root/proj"]
trust_level = "trusted"
TOML
python3 -I $(dirname "$0")/mock.py "$port" "$root/plan.json" "$root/log.jsonl" & mp=$!
sleep 0.5
X=${CODEX_BIN:?}
cd "$root/proj"
env -i HOME="$root/home" CODEX_HOME="$root/home/.codex" PATH=/usr/bin:/bin TERM=dumb MOCK_KEY=dummy \
  timeout 90 "$X" exec --skip-git-repo-check --json "$@" "probe" </dev/null > "$root/out.jsonl" 2> "$root/err.txt"
echo "exit=$?" >> "$root/err.txt"
kill $mp
