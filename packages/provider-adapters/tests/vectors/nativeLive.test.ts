import { mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import { join } from 'node:path'

import { afterAll, assert, beforeAll, describe, it } from 'vitest'

import type { PermissionDecision } from '../../src/connection/agentConnection'
import { clients, type NativeQuestion } from './bothClients'
import type { Step } from './heardCases'
import { mcpServer } from './mcpServer'
import { answer, chunked, type Heard, type Played, playedServer, type PlayedServer } from './playedServer'
import { program } from './rustClient'
import { laidOut, type Tree, treeOf } from './stagedTree'

/*
 * The two clients of Althar's own agent, each a program with the whole of it in: the agent, the connection to it, and
 * Copilot's models, played by one server that is also the proxy they go by. The same conversation is had with each, in the
 * same folder laid out anew, and what they hear, the raw requests they make, the processes they record and the folder they
 * leave are the same.
 */

type Protocol = 'chat' | 'responses' | 'messages'

const PATHS = { chat: '/chat/completions', responses: '/responses', messages: '/v1/messages' }
const model = (protocol: Protocol, id = `one-${protocol}`, more: Record<string, unknown> = {}, limits: Record<string, unknown> = {}) => ({
  id,
  name: `One by ${protocol}`,
  supported_endpoints: [PATHS[protocol]],
  capabilities: {
    supports: { tool_calls: true, vision: true, adaptive_thinking: true, reasoning_effort: ['low', 'high'], ...more },
    limits: { max_context_window_tokens: 128_000, max_output_tokens: 4096, ...limits },
  },
})
const models = (...all: ReadonlyArray<unknown>): Played => ({ bytes: answer(200, JSON.stringify({ data: all })) })

interface Call {
  readonly id: string
  readonly name: string
  readonly input: unknown
}
const event = (value: unknown) => `data: ${JSON.stringify(value)}\n\n`
const pieces = (text: string) => [text.slice(0, 2), text.slice(2)].filter((piece) => piece !== '')

/** An answer as each kind of model streams it: its words in pieces, then its calls. */
const streamed: Record<Protocol, (text: string, calls: ReadonlyArray<Call>) => ReadonlyArray<string>> = {
  chat: (text, calls) => [
    ...pieces(text).map((content) => event({ choices: [{ delta: { content } }] })),
    ...calls.map(({ id, name, input }, index) =>
      event({ choices: [{ delta: { tool_calls: [{ index, id, function: { name, arguments: JSON.stringify(input) } }] } }] }),
    ),
    event({ choices: [{ delta: {}, finish_reason: 'stop' }], usage: { prompt_tokens: 100, completion_tokens: 20 } }),
    'data: [DONE]\n\n',
  ],
  responses: (text, calls) => [
    ...pieces(text).map((delta) => event({ type: 'response.output_text.delta', delta })),
    event({
      type: 'response.completed',
      response: {
        status: 'completed',
        output: [
          { type: 'reasoning', encrypted_content: 'kept' },
          ...(text === '' ? [] : [{ type: 'message', role: 'assistant', content: [{ type: 'output_text', text }] }]),
          ...calls.map(({ id, name, input }) => ({ type: 'function_call', call_id: id, name, arguments: JSON.stringify(input) })),
        ],
        usage: { input_tokens: 100, output_tokens: 20 },
      },
    }),
  ],
  messages: (text, calls) => [
    event({ type: 'message_start', message: { usage: { input_tokens: 100 } } }),
    event({ type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } }),
    ...pieces(text).map((text) => event({ type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text } })),
    ...calls.flatMap(({ id, name, input }, at) => [
      event({ type: 'content_block_start', index: at + 1, content_block: { type: 'tool_use', id, name, input: {} } }),
      event({ type: 'content_block_delta', index: at + 1, delta: { type: 'input_json_delta', partial_json: JSON.stringify(input) } }),
    ]),
    event({ type: 'message_delta', delta: {}, usage: { output_tokens: 20 } }),
    event({ type: 'message_stop' }),
  ],
}
const says = (text: string, calls: ReadonlyArray<Call> = [], protocol: Protocol = 'chat'): Played => ({
  bytes: chunked(streamed[protocol](text, calls)),
})
const call = (name: string, input: unknown, id = name): Call => ({ id, name, input })
const DONE = says('Done.')

const prompt = (text: string, more: Omit<Extract<Step, { readonly do: 'prompt' }>, 'do' | 'text'> = {}): Step => ({
  do: 'prompt',
  text,
  ...more,
})
const NATIVE = { rejectAndContinue: ['reject'], rejectAndStop: [], allowScopes: { allow: 'once' }, reasonInBand: true } as const
const allow: PermissionDecision = { decision: 'allow' }

/** Each random id, by the order it is first said in. */
const settled = (value: unknown): unknown => {
  const ids: string[] = []
  const text = JSON.stringify(value).replaceAll(/[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}/g, (id) => {
    if (!ids.includes(id)) ids.push(id)
    return `<id ${ids.indexOf(id)}>`
  })
  return JSON.parse(text)
}

/** What was asked, each tunnel once: whether a connection an answer broke off on is used again is a race in either. */
const tunnelledOnce = (heard: ReadonlyArray<Heard>) =>
  heard.filter(({ through, line }, at) => through !== null || heard.findIndex((other) => other.line === line) === at)

interface Had {
  readonly answers: ReadonlyArray<Played>
  readonly steps?: ReadonlyArray<Step>
  readonly tree?: Tree
  readonly decide?: PermissionDecision | 'never'
  readonly mode?: string
  readonly options?: (folder: string) => NativeQuestion['options']
  readonly servers?: (folder: string) => NonNullable<NativeQuestion['case']['session']['mcpServers']>
  /** Where in the folder it works. */
  readonly under?: string
}

describe.skipIf(program === undefined)('the Rust client and the TypeScript one, as Althar’s own agent', () => {
  let both: ReturnType<typeof clients>
  let server: PlayedServer
  beforeAll(async () => {
    both = clients()
    server = await playedServer(['api.githubcopilot.com'])
  })
  afterAll(async () => {
    await server.close()
    rmSync(both.folder, { recursive: true, force: true })
  })

  /** Has the same conversation with each, and gives what each heard, sent, recorded and left. */
  const each = async (had: Had) => {
    const top = mkdtempSync(join(both.folder, 'work-'))
    const folder = join(top, 'here')
    const options = had.options?.(folder)
    const mcpServers = had.servers?.(top)
    const native: NativeQuestion = {
      ...(options === undefined ? {} : { options }),
      case: {
        name: 'native',
        permissions: NATIVE,
        session: { cwd: join(folder, had.under ?? '.'), mode: had.mode ?? 'ask', ...(mcpServers === undefined ? {} : { mcpServers }) },
        decide: had.decide ?? allow,
        steps: had.steps ?? [prompt('Do it.')],
      },
    }
    const answers = []
    for (const client of [both.typescript, both.rust]) {
      mkdirSync(folder)
      laidOut(folder, { '.git': { folder: true }, ...had.tree })
      server.play(...had.answers)
      const said = await client({ native }, { ...server.env, NO_PROXY: '127.0.0.1' })
      answers.push(settled({ said, sent: tunnelledOnce(server.heard()), left: treeOf(folder) }))
      rmSync(folder, { recursive: true, force: true })
    }
    return answers as [Answered, Answered]
  }
  interface Answered {
    readonly said: { readonly heard: { readonly steps: ReadonlyArray<unknown> }; readonly recorded: ReadonlyArray<unknown> }
    readonly sent: ReadonlyArray<Heard>
    readonly left: Tree
  }

  const same = async (had: Had): Promise<Answered> => {
    const [typescript, rust] = await each(had)
    assert.deepStrictEqual(rust, typescript)
    assert.strictEqual(JSON.stringify(rust.sent), JSON.stringify(typescript.sent))
    assert.notInclude(JSON.stringify([typescript.said, typescript.left]), 'made-up-for-a-test')
    return typescript
  }

  for (const protocol of ['chat', 'responses', 'messages'] as const)
    it(`works, and carries what was said on, asked by ${protocol}`, async () => {
      // The command waits once it has said what went wrong: the TypeScript reads no more of that once the command has ended.
      const { sent, left, said } = await same({
        answers: [
          models(model(protocol), model('chat', 'other')),
          says(
            'I’ll write it.',
            [call('write_file', { path: 'new/deep.txt', content: 'Olá 🙂\n' }), call('read_file', { path: 'a.txt' })],
            protocol,
          ),
          says('', [call('edit_file', { path: 'a.txt', old_text: 'two', new_text: '2' }), call('list_directory', { path: '.' })], protocol),
          says('', [call('run_command', { command: 'cat a.txt; echo oh >&2; sleep 0.3; exit 3' })], protocol),
          says('Written.', [], protocol),
          says('That.', [], protocol),
        ],
        tree: { 'a.txt': { text: 'one two three\n', mode: '640' }, 'AGENTS.md': 'Be kind.' },
        steps: [{ do: 'setOption', id: 'effort', value: 'high' }, prompt('Write it.'), prompt('What did you do?')],
      })
      assert.deepInclude(left, { 'new/deep.txt': { text: 'Olá 🙂\n', mode: '644' }, 'a.txt': { text: 'one 2 three\n', mode: '640' } })
      const asked = sent.filter(({ line }) => !line.startsWith('CONNECT'))
      assert.lengthOf(asked, 6)
      assert.include(asked[1]?.headers.join('\n'), 'authorization: Bearer made-up-for-a-test')
      assert.include(asked[4]?.body, 'oh')
      assert.include(JSON.stringify(said.recorded), '["stopped","child-1",false]')
    })

  it('tells the model what was refused, and why', async () => {
    const { left } = await same({
      answers: [models(model('chat')), says('', [call('write_file', { path: 'no.txt', content: 'No' })]), DONE],
      decide: { decision: 'reject', reason: 'This is read only.', decidedBy: 'rules' },
    })
    assert.notProperty(left, 'no.txt')
  })

  it('offers no writing where it only reads', async () => {
    await same({
      answers: [
        models(model('chat')),
        says('', [call('write_file', { path: 'no.txt', content: 'No' }), call('read_file', { path: 'a.txt' })]),
        DONE,
      ],
      mode: 'read-only',
      tree: { 'a.txt': 'here' },
    })
  })

  it('goes on after a turn stopped while it asked', async () => {
    const { said } = await same({
      answers: [
        models(model('chat')),
        says('', [call('write_file', { path: 'no.txt', content: 'No' }), call('read_file', { path: 'b' })]),
        DONE,
      ],
      decide: 'never',
      steps: [prompt('Write.', { when: { heard: 'asked', next: 'cancel' } }), prompt('Go on.')],
    })
    assert.include(JSON.stringify(said.heard.steps[0]), 'cancelled')
  })

  it('goes on after a turn stopped halfway through an answer', async () => {
    const [first = ''] = streamed.chat('Hello', [])
    const { said } = await same({
      answers: [models(model('chat')), { bytes: chunked([first], { whole: false }) }, DONE],
      steps: [prompt('Say it.', { when: { heard: 'message', next: 'cancel' } }), prompt('Go on.')],
    })
    assert.include(JSON.stringify(said.heard.steps[0]), 'cancelled')
  })

  const whole = chunked(streamed.chat('Olá – 🙂', []))
  const spoken = streamed.chat('Hello', [])
  const played: Record<string, Played> = {
    'an answer split at every byte': { bytes: whole, by: 1 },
    'a stream cut off': { bytes: chunked(spoken.slice(0, 2), { whole: false }), after: 'cut' },
    'a stream that ends too soon': { bytes: chunked(spoken.slice(0, 2)) },
    'an error in the middle of a stream': {
      bytes: chunked([...spoken.slice(0, 1), event({ error: { message: 'never said' } }), ...spoken.slice(1)]),
    },
    'what isn’t JSON in a stream': { bytes: chunked(['data: [1,2]\n\n', ...spoken]) },
    'no answer but the connection cut': { bytes: '', after: 'cut' },
    'a refused sign-in': { bytes: answer(401, '{"error":{"message":"never said"}}') },
    'no right to it': { bytes: answer(403) },
    'being asked to wait a while': { bytes: answer(429, '', { 'retry-after': '3600' }) },
    'being asked to wait, never said how long': { bytes: answer(429) },
    'a limit reached': { bytes: answer(402, 'pay') },
    'a conversation that is too long': { bytes: answer(400, '{"error":{"code":"context_length_exceeded"}}') },
    'a request it can’t take': { bytes: answer(400, 'bad') },
    'a fault of its own': { bytes: answer(500, 'oops') },
    'an answer with no body': { bytes: 'HTTP/1.1 204 No Content\r\ncontent-type: text/event-stream\r\n\r\n' },
    'an answer not streamed': {
      bytes: answer(200, JSON.stringify({ choices: [{ message: { content: 'Whole.' }, finish_reason: 'length' }] })),
    },
  }
  for (const [name, one] of Object.entries(played))
    it(`make the same of ${name}`, async () => {
      const { said } = await same({ answers: [models(model('chat')), one, DONE], steps: [prompt('Hello'), prompt('Again')] })
      assert.notInclude(JSON.stringify(said), 'never said')
    })

  it('are sent elsewhere by the TypeScript alone: the Rust says nothing to where Copilot isn’t', async () => {
    const elsewhere: Played = { bytes: answer(307, '', { location: 'https://example.com/' }) }
    const [typescript, rust] = await each({ answers: [models(model('chat')), elsewhere], steps: [prompt('Hello')] })
    assert.include(JSON.stringify(typescript.sent), 'CONNECT example.com')
    assert.notInclude(JSON.stringify(rust.sent), 'example.com')
    assert.include(JSON.stringify(rust.said), 'HTTP 307')
  })

  const listings: Record<string, Played> = {
    'none it can use': models(),
    'a refused sign-in': { bytes: answer(401) },
    'being asked to wait': { bytes: answer(429) },
    'a listing split at every byte': { ...models(model('chat')), by: 1 },
  }
  for (const [name, one] of Object.entries(listings))
    it(`start, or don’t, with the same words given ${name}`, async () => {
      await same({ answers: [one, DONE], steps: [prompt('Hello')] })
    })

  it('sum a conversation up when they are asked, and when it is too long', async () => {
    const small = model('chat', 'small', {}, { max_context_window_tokens: 1000 })
    const long = says('x'.repeat(1200))
    await same({
      answers: [models(small), long, says('So far: x.'), says('ok'), long, long, says('So far: more.'), DONE],
      steps: ['One.', '  /compact ', 'Two.', 'Three.', 'Four.', 'Five.'].map((text) => prompt(text)),
    })
    await same({ answers: [models(small), DONE, says(' ')], steps: [prompt('/compact'), prompt('One.'), prompt('/compact')] })
  })

  it('send images, resources and links as they are attached', async () => {
    const image = { data: 'aW1hZ2U=', mimeType: 'image/png' }
    await same({
      answers: [models(model('chat'), model('responses'), model('messages'), model('chat', 'blind', { vision: false })), DONE, DONE],
      steps: [
        prompt('See.', { parts: [image] }),
        { do: 'setOption', id: 'model', value: 'blind' },
        prompt('Still?'),
        prompt('And this?', { parts: [image] }),
        { do: 'setOption', id: 'model', value: 'nowhere' },
      ],
    })
  })

  it('read what a project, a task and its skills say first', async () => {
    const tree: Tree = {
      '../never.txt': 'above the repository',
      'AGENTS.md': `Root – ${'é'.repeat(40_000)}`,
      'in/AGENTS.md': { bytes: '/2E=' },
      'in/here/a.txt': '',
      'work.md': 'The task.',
      'skills/b/SKILL.md': `Skill 🙂! ${'🙂'.repeat(1000)}`,
      'skills/a/SKILL.md': 'First.',
      'skills/none/other.md': 'no',
      'skills/file': 'no',
      'skills/linked': { link: '<root>/skills/a' },
    }
    const options = (folder: string) => ({ env: { ALTHAR_WORK: join(folder, 'work.md') }, skills: join(folder, 'skills') })
    const answers = [models(model('chat')), DONE]
    const { sent } = await same({ answers, tree, options, under: 'in/here' })
    assert.include(sent.at(-1)?.body, 'The task.')
    const untrusted = (folder: string) => ({ ...options(folder), untrusted: true, offline: true })
    const kept = await same({ answers, tree, options: untrusted, under: 'in/here' })
    assert.notInclude(kept.sent.at(-1)?.body, 'Root –')
    assert.notInclude(kept.sent.at(-1)?.body, 'run_command')
    await same({ answers, options: (folder) => ({ skills: join(folder, 'nowhere') }) })
    await same({ answers, tree: { 'AGENTS.md': { folder: true } } })
  })

  it('answer every odd thing asked of files alike, and leave the same folder', async () => {
    const tree: Tree = {
      'a.txt': { text: 'one two one', mode: '600' },
      'run.sh': { text: '#!/bin/sh\n', mode: '755' },
      'shared.txt': { text: 'shared', mode: '664' },
      'mark.txt': '\uFEFFmarked',
      binary: { bytes: 'AAEC/w==' },
      'latin.txt': { bytes: '6Q==' },
      'folder/z.txt': 'z',
      'folder/B.txt': 'B',
      'folder/é.txt': 'é',
      'to-file': { link: 'a.txt' },
      'to-folder': { link: 'folder' },
      'to-nowhere': { link: 'nowhere/at/all' },
      'to-itself': { link: 'to-itself' },
      'closed.txt': { text: 'read only', mode: '444' },
    }
    const asked: ReadonlyArray<readonly [string, unknown]> = [
      ['read_file', {}],
      ['read_file', { path: 7 }],
      ['read_file', { path: 'nowhere.txt' }],
      ['read_file', { path: 'nowhere/at/all.txt' }],
      ['read_file', { path: 'a.txt/under' }],
      ['read_file', { path: 'folder' }],
      ['read_file', { path: 'to-file' }],
      ['read_file', { path: 'to-itself' }],
      ['read_file', { path: 'folder/../a.txt/' }],
      ['read_file', { path: 'a.txt', offset: 4, length: 3 }],
      ['read_file', { path: 'a.txt', offset: -4, length: 0 }],
      ['read_file', { path: 'a.txt', offset: 1.5, length: '3' }],
      ['read_file', { path: 'a.txt', offset: 400 }],
      ['read_file', { path: 'mark.txt' }],
      ['read_file', { path: 'binary' }],
      ['read_file', { path: 'latin.txt' }],
      ['read_file', { path: '/dev/null' }],
      ['list_directory', { path: 'to-folder' }],
      ['list_directory', { path: 'a.txt' }],
      ['list_directory', { path: 'nowhere' }],
      ['list_directory', { path: '' }],
      ['write_file', { path: 'a.txt' }],
      ['write_file', { path: 'to-file', content: 'through a link' }],
      ['write_file', { path: 'to-nowhere', content: 'in the link’s place' }],
      ['write_file', { path: 'to-folder/deep/er.txt', content: '' }],
      ['write_file', { path: 'run.sh', content: '#!/bin/sh\necho\n' }],
      ['write_file', { path: 'shared.txt', content: 'still' }],
      ['write_file', { path: 'closed.txt', content: 'written all the same' }],
      ['write_file', { path: 'folder', content: 'no' }],
      ['edit_file', { path: 'mark.txt', old_text: 'marked', new_text: 'still marked' }],
      ['edit_file', { path: 'folder/z.txt', old_text: 'z', new_text: '$& $1' }],
      ['edit_file', { path: 'folder/B.txt', old_text: 'b', new_text: 'c' }],
      ['edit_file', { path: 'folder/B.txt', old_text: '', new_text: 'c' }],
      ['edit_file', { path: 'folder/B.txt', old_text: 'B' }],
      ['edit_file', { path: 'folder/B.txt', new_text: 'B' }],
      ['edit_file', { path: 'nowhere.txt', old_text: 'B', new_text: 'b' }],
      ['edit_file', { path: 'folder', old_text: 'B', new_text: 'b' }],
      ['nothing', { path: 'a.txt' }],
    ]
    const calls = asked.map(([name, input], at) => call(name, input, `call-${at}`))
    const { left } = await same({ answers: [models(model('chat')), says('', calls), DONE], tree })
    assert.isEmpty(Object.keys(left).filter((path) => path.includes('.tmp')))
    assert.deepInclude(left, { 'to-file': { link: 'a.txt' }, 'a.txt': { text: 'through a link', mode: '600' } })
  })

  it('leave what isn’t text as it is, which the TypeScript would write back as something else', async () => {
    const [typescript, rust] = await each({
      answers: [models(model('chat')), says('', [call('edit_file', { path: 'latin.txt', old_text: 'a', new_text: 'b' })]), DONE],
      tree: { 'latin.txt': { bytes: '6WE=' } },
    })
    assert.deepInclude(typescript.left, { 'latin.txt': { text: '\uFFFDb', mode: '644' } })
    assert.deepInclude(rust.left, { 'latin.txt': { bytes: '6WE=', mode: '644' } })
  })

  const commands: Record<string, string> = {
    'says nothing': 'true',
    'says a lot': 'yes é | head -c 200001; exit 2',
    'says exactly as much as it may': 'printf %064000d 7',
    'is killed': 'kill -9 $$',
    'reads what isn’t there': 'cat; echo read',
    'says what isn’t text': "printf '\\351 \\360\\237\\231\\202 \\360'",
    'leaves a program behind': 'sleep 300 >/dev/null 2>&1 & echo left',
    'knows where it is': 'pwd; echo "$OWN $HTTPS_PROXY"',
    'doesn’t exist': 'no-such-command-althar 2>/dev/null',
  }
  it('run commands to the same end', async () => {
    const calls = Object.values(commands).map((command, at) => call('run_command', { command }, `call-${at}`))
    const { said } = await same({
      answers: [models(model('chat')), says('', [...calls, call('run_command', { command: 7 }, 'odd')]), DONE],
      options: () => ({ env: { OWN: 'its own' } }),
    })
    assert.lengthOf(said.recorded, Object.keys(commands).length * 3)
  })

  it('use a server of the person’s that they start', async () => {
    const { said, sent } = await same({
      answers: [models(model('messages')), ...mcpServer.calls((calls) => says('', calls, 'messages')), says('Done.', [], 'messages')],
      options: () => ({ env: { ALTHAR_WORK: '/dev/null', ALTHAR_WORKER: 'worker-1', OWN: 'never told' } }),
      servers: (folder) => [mcpServer.stdio(folder)],
    })
    assert.include(JSON.stringify(sent), 'worker-1')
    assert.notInclude(JSON.stringify(sent), 'never told')
    assert.deepStrictEqual(said.recorded.at(-1), ['stopped', 'child-1', false])
  })

  it('use a server of the person’s over HTTP, signed in to it alone', async () => {
    const http = await mcpServer.http()
    try {
      const { sent } = await same({
        answers: [models(model('chat')), ...mcpServer.calls((calls) => says('', calls)), DONE],
        servers: () => [{ type: 'http', name: 'fixture', url: http.url, headers: { authorization: 'Bearer kept-for-the-server' } }],
      })
      assert.notInclude(JSON.stringify(sent), 'kept-for-the-server')
      const [typescript, rust] = http.heard()
      assert.deepStrictEqual(rust, typescript)
      assert.include(JSON.stringify(rust), 'Bearer kept-for-the-server')
    } finally {
      await http.close()
    }
  })

  const unusable: Record<string, NonNullable<Had['servers']>> = {
    'isn’t there': () => [{ type: 'stdio', name: 'gone', command: '/no/such/server', args: [], env: {} }],
    'goes at once': () => [{ type: 'stdio', name: 'gone', command: '/bin/sh', args: ['-c', 'exit 1'], env: {} }],
    'has no address': () => [{ type: 'http', name: 'gone', url: 'nowhere', headers: {} }],
    'refuses to start': (folder) => [mcpServer.stdio(folder, 'refuses')],
  }
  for (const [name, servers] of Object.entries(unusable))
    it(`don’t start with a server that ${name}`, async () => {
      const { said } = await same({ answers: [models(model('chat'))], servers })
      assert.property(said.heard, 'failed')
    })
})
