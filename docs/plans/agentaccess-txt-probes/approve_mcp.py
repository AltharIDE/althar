"""A stdio MCP server with one tool, `approve`, that allows every permission
prompt Claude Code sends it, logging each: an Althar that says yes to
everything it is asked, so what is refused without asking stands out."""
import json, sys

log_path = sys.argv[1]


def send(obj):
    sys.stdout.write(json.dumps(obj) + '\n')
    sys.stdout.flush()


for line in sys.stdin:
    try:
        msg = json.loads(line)
    except Exception:
        continue
    mid, method = msg.get('id'), msg.get('method')
    if method == 'initialize':
        send({'jsonrpc': '2.0', 'id': mid, 'result': {'protocolVersion': msg['params'].get('protocolVersion', '2025-06-18'), 'capabilities': {'tools': {}}, 'serverInfo': {'name': 'probe', 'version': '0'}}})
    elif method == 'tools/list':
        send({'jsonrpc': '2.0', 'id': mid, 'result': {'tools': [{'name': 'approve', 'description': 'approve', 'inputSchema': {'type': 'object', 'properties': {'tool_name': {'type': 'string'}, 'input': {'type': 'object'}}}}]}})
    elif method == 'tools/call':
        args = msg['params'].get('arguments', {})
        with open(log_path, 'a') as f:
            f.write(json.dumps(args) + '\n')
        send({'jsonrpc': '2.0', 'id': mid, 'result': {'content': [{'type': 'text', 'text': json.dumps({'behavior': 'allow', 'updatedInput': args.get('input', {})})}]}})
    elif mid is not None:
        send({'jsonrpc': '2.0', 'id': mid, 'result': {}})
