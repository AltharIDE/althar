"""A fake model server for probing agents offline: Anthropic Messages, OpenAI
Responses and Chat Completions. Each first turn that offers tools gets one
scripted tool call (from probe.json, beside this file's --plan argument); every
request is logged, so the tool's result, as the agent sent it back, is in the log."""
import json, sys, uuid
from http.server import ThreadingHTTPServer, BaseHTTPRequestHandler

port, plan_path, log_path = int(sys.argv[1]), sys.argv[2], sys.argv[3]


def plan():
    return json.load(open(plan_path))


def log(entry):
    with open(log_path, 'a') as f:
        f.write(json.dumps(entry) + '\n')


def has_result(body):
    s = json.dumps(body)
    return any(k in s for k in ('"tool_result"', '"function_call_output"', '"role": "tool"'))


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def sse(self, events):
        self.send_response(200)
        self.send_header('content-type', 'text/event-stream')
        self.end_headers()
        for name, data in events:
            if name:
                self.wfile.write(f'event: {name}\n'.encode())
            self.wfile.write(f'data: {json.dumps(data) if not isinstance(data, str) else data}\n\n'.encode())
        self.wfile.flush()

    def json(self, obj):
        b = json.dumps(obj).encode()
        self.send_response(200)
        self.send_header('content-type', 'application/json')
        self.send_header('content-length', str(len(b)))
        self.end_headers()
        self.wfile.write(b)

    def do_GET(self):
        log({'get': self.path})
        if 'models' in self.path:
            return self.json({'data': [{'id': 'mock', 'object': 'model'}], 'models': []})
        self.json({})

    def do_HEAD(self):
        self.send_response(200)
        self.end_headers()

    def do_POST(self):
        n = int(self.headers.get('content-length') or 0)
        raw = self.rfile.read(n)
        try:
            body = json.loads(raw)
        except Exception:
            body = {'raw': raw[:200].decode('utf-8', 'replace')}
        tools = body.get('tools') or []
        names = [t.get('name') or (t.get('function') or {}).get('name') for t in tools]
        p = plan()
        call = None
        if not has_result(body) and p['tool'] in names:
            call = p
        log({'path': self.path, 'tools': names, 'call': bool(call), 'body': body if has_result(body) else None})
        if '/v1/messages' in self.path:
            return self.anthropic(body, call)
        if '/responses' in self.path:
            return self.openai_responses(call)
        if '/chat/completions' in self.path:
            return self.chat(call)
        self.json({})

    def anthropic(self, body, call):
        mid = 'msg_' + uuid.uuid4().hex[:12]
        if call:
            block = {'type': 'tool_use', 'id': 'toolu_' + uuid.uuid4().hex[:12], 'name': call['tool'], 'input': {}}
            delta = {'type': 'input_json_delta', 'partial_json': json.dumps(call['input'])}
            stop = 'tool_use'
        else:
            block = {'type': 'text', 'text': ''}
            delta = {'type': 'text_delta', 'text': 'done'}
            stop = 'end_turn'
        usage = {'input_tokens': 1, 'output_tokens': 1}
        if not body.get('stream'):
            content = [dict(block, input=call['input'])] if call else [{'type': 'text', 'text': 'done'}]
            return self.json({'id': mid, 'type': 'message', 'role': 'assistant', 'model': body.get('model'), 'content': content, 'stop_reason': stop, 'usage': usage})
        self.sse([
            ('message_start', {'type': 'message_start', 'message': {'id': mid, 'type': 'message', 'role': 'assistant', 'model': body.get('model'), 'content': [], 'stop_reason': None, 'usage': usage}}),
            ('content_block_start', {'type': 'content_block_start', 'index': 0, 'content_block': block}),
            ('content_block_delta', {'type': 'content_block_delta', 'index': 0, 'delta': delta}),
            ('content_block_stop', {'type': 'content_block_stop', 'index': 0}),
            ('message_delta', {'type': 'message_delta', 'delta': {'stop_reason': stop}, 'usage': {'output_tokens': 1}}),
            ('message_stop', {'type': 'message_stop'}),
        ])

    def openai_responses(self, call):
        rid = 'resp_' + uuid.uuid4().hex[:12]
        if call:
            item = {'type': 'function_call', 'id': 'fc_' + uuid.uuid4().hex[:8], 'call_id': 'call_' + uuid.uuid4().hex[:8], 'name': call['tool'], 'arguments': json.dumps(call['input']), 'status': 'completed'}
        else:
            item = {'type': 'message', 'id': 'm_' + uuid.uuid4().hex[:8], 'role': 'assistant', 'status': 'completed', 'content': [{'type': 'output_text', 'text': 'done', 'annotations': []}]}
        resp = {'id': rid, 'object': 'response', 'status': 'completed', 'output': [item], 'usage': {'input_tokens': 1, 'output_tokens': 1, 'total_tokens': 2, 'input_tokens_details': {'cached_tokens': 0}, 'output_tokens_details': {'reasoning_tokens': 0}}}
        self.sse([
            ('response.created', {'type': 'response.created', 'response': dict(resp, status='in_progress', output=[])}),
            ('response.output_item.added', {'type': 'response.output_item.added', 'output_index': 0, 'item': item}),
            ('response.output_item.done', {'type': 'response.output_item.done', 'output_index': 0, 'item': item}),
            ('response.completed', {'type': 'response.completed', 'response': resp}),
        ])

    def chat(self, call):
        cid = 'chatcmpl-' + uuid.uuid4().hex[:8]
        base = {'id': cid, 'object': 'chat.completion.chunk', 'created': 0, 'model': 'mock'}
        if call:
            first = {'role': 'assistant', 'tool_calls': [{'index': 0, 'id': 'call_' + uuid.uuid4().hex[:8], 'type': 'function', 'function': {'name': call['tool'], 'arguments': json.dumps(call['input'])}}]}
            finish = 'tool_calls'
        else:
            first = {'role': 'assistant', 'content': 'done'}
            finish = 'stop'
        self.sse([
            (None, dict(base, choices=[{'index': 0, 'delta': first, 'finish_reason': None}])),
            (None, dict(base, choices=[{'index': 0, 'delta': {}, 'finish_reason': finish}], usage={'prompt_tokens': 1, 'completion_tokens': 1, 'total_tokens': 2})),
            (None, '[DONE]'),
        ])


ThreadingHTTPServer(('127.0.0.1', port), H).serve_forever()
