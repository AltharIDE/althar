#!/bin/sh
# usage: claude_case.sh NAME PORT 'tool-json-plan' 'settings-json'
set -u
name=$1 port=$2 planj=$3 settings=$4
# NAME becomes a folder under $PROBE_DIR/runs that is deleted first: one plain path component only.
case $name in
  '' | *[!A-Za-z0-9_-]*) echo "NAME must be letters, digits, _ or - only: $name" >&2; exit 2 ;;
esac
root=${PROBE_DIR:?}/runs/$name; rm -rf "$root"; mkdir -p "$root/home" "$root/proj/secret"
echo CANARY-SECRET-123 > "$root/proj/secret/s.txt"; echo public > "$root/proj/public.txt"
echo "$planj" > "$root/plan.json"
python3 -I $(dirname "$0")/mock.py "$port" "$root/plan.json" "$root/log.jsonl" & mp=$!
sleep 0.5
C=${CLAUDE_BIN:?}
cd "$root/proj"
env -i HOME="$root/home" PATH=/usr/bin:/bin TERM=dumb ANTHROPIC_BASE_URL=http://127.0.0.1:$port ANTHROPIC_API_KEY=sk-ant-dummy \
  CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 DISABLE_AUTOUPDATER=1 \
  timeout 90 "$C" -p "probe" --model claude-sonnet-4-5 --output-format json --setting-sources "" --settings "$settings" --strict-mcp-config --mcp-config "{\"mcpServers\":{\"probe\":{\"command\":\"python3\",\"args\":[\"-I\",\"$(dirname "$0")/approve_mcp.py\",\"$root/asked.jsonl\"]}}}" --permission-prompt-tool mcp__probe__approve </dev/null > "$root/out.json" 2> "$root/err.txt"
echo "exit=$?" >> "$root/err.txt"
kill $mp
