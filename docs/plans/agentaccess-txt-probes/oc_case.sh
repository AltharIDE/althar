#!/bin/sh
# usage: oc_case.sh NAME PORT 'plan-json' 'permission-json'
set -u
name=$1 port=$2 planj=$3 perm=$4
# NAME becomes a folder under $PROBE_DIR/runs that is deleted first: one plain path component only.
case $name in
  '' | *[!A-Za-z0-9_-]*) echo "NAME must be letters, digits, _ or - only: $name" >&2; exit 2 ;;
esac
root=${PROBE_DIR:?}/runs/$name; rm -rf "$root"; mkdir -p "$root/home" "$root/proj/secret"
echo CANARY-SECRET-123 > "$root/proj/secret/s.txt"; echo public > "$root/proj/public.txt"
( cd "$root/proj" && git init -q . )
echo "$planj" > "$root/plan.json"
cfg=$(printf '{"model":"mock/mock","autoupdate":false,"share":"disabled","provider":{"mock":{"npm":"@ai-sdk/openai-compatible","name":"mock","options":{"baseURL":"http://127.0.0.1:%s/v1","apiKey":"x"},"models":{"mock":{"name":"mock","tool_call":true}}}},"permission":%s}' "$port" "$perm")
python3 -I $(dirname "$0")/mock.py "$port" "$root/plan.json" "$root/log.jsonl" & mp=$!
sleep 0.5
cd "$root/proj"
env -i HOME="$root/home" XDG_CONFIG_HOME="$root/home/.config" XDG_DATA_HOME="$root/home/.local/share" XDG_CACHE_HOME="$root/home/.cache" XDG_STATE_HOME="$root/home/.local/state" \
  PATH=/usr/bin:/bin TERM=dumb OPENCODE_CONFIG_CONTENT="$cfg" OPENCODE_DISABLE_AUTOUPDATE=1 \
  timeout 120 ${OPENCODE_BIN:?} run --print-logs --model mock/mock "probe" </dev/null > "$root/out.txt" 2> "$root/err.txt"
echo "exit=$?" >> "$root/err.txt"
kill $mp
