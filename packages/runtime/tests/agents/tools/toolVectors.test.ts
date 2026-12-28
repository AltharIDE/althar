import { patternOf } from '@althar/contracts'
import { describe, expect, it } from '@effect/vitest'
import { vectors } from '@althar/testing/vectors'
import { ConnectorFailed } from '@althar/connectors'
import { Effect, Result, Schema } from 'effect'

import { ToolServer, type ToolAccess } from '../../../src/agents/tools/toolServer'
import { ToolRefused } from '../../../src/kit/errors/toolErrors'
import type { Tool } from '../../../src/store/tools/toolDefinition'
import { refusalWords } from '../../../src/store/tools/toolRefusal'
import { words as wordsOf } from '../../../src/store/words/words'
import { inputsOf } from '../../support/toolInputs'
import { inEachSession, NO_SESSION } from '../../support/toolSessions'
import { takesOf } from '../../support/toolTakes'

/*
 * What the tools answer before any of them runs, kept for the Rust to answer the same (apps/runtime/crates/tools): inputs
 * right and wrong, each read or refused in the words its agent is told; and what a session is told of each tool it isn't
 * offered.
 */

const FOLDER = '../../../../../apps/runtime/crates/tools/tests/vectors/'

/** Nobody: a call of theirs whose input is refused is refused before it is made. */
const NOBODY: ToolAccess = { role: 'reviewer', projectId: 'none', threadId: 'none', sessionId: NO_SESSION, taskId: null }

/** An input as a tool reads it: what its call would be given, or the words it is refused in, said by the tool itself. */
const answerTo = (tool: Tool, input: unknown) =>
  Effect.gen(function* () {
    const { decode } = tool.worded
    if (decode === undefined) return { read: null }
    const read = yield* Effect.result<unknown, unknown, never>(
      Schema.isSchema(decode) ? Schema.decodeUnknownEffect(decode)(input) : decode(input),
    )
    if (Result.isSuccess(read)) return { read: read.success ?? null }
    const called: Effect.Effect<unknown, unknown> = tool.kind === 'asked-for' ? tool.action(input, NOBODY) : tool.call(input, NOBODY)
    const refused = yield* Effect.flip(called)
    expect(refused).toBeInstanceOf(ToolRefused)
    return { refused: (refused as ToolRefused).message }
  })

/** Inputs worth asking that chance won't make: each reading's edges. A long text is written short, as `{ $long: 201 }`. */
const long = (length: number) => ({ $long: length })
const EDGES: Readonly<Record<string, ReadonlyArray<Record<string, unknown>>>> = {
  propose_automation: ['[a-z', 'a{2,1}', '(?<=a)b', '^fix'].map((value) => ({
    name: 'Fixes',
    prompt: 'Fix it',
    when: { on: 'checksFailed', only: [{ field: 'title', match: 'matches', value }] },
    lead: {},
    ends_in: 'draft',
  })),
  add_part: ['workspace', 'folder', 'nope', null].map((part) => ({ part })),
  report_goal: [
    { status: 'progress', detail: ' Halfway. ', turn: 7 },
    { status: 'complete', detail: long(4_000), turn: 'turn' },
    { status: 'complete', detail: long(4_001), turn: 'turn' },
    { status: 'done', detail: 'x', turn: 'turn' },
    { status: 'blocked', detail: 'x' },
  ],
  run_it: [{ how: 'safe' }, { how: 'full' }, { how: 'fully' }, {}],
  screenshot: [
    'localhost:5173',
    'HTTPS://Example.com:443/a/../b?q=ü#x',
    'ftp://example.com',
    'file:///etc/hosts',
    'http://',
    'http://[::1',
    'a b',
    'mailto:x@example.com',
    'javascript:alert(1)',
    '//example.com',
    ' 0x7f.1:80/x ',
    'x+y://z',
    'http://exa mple.com',
    '例え.jp',
    '1:2',
  ]
    .map((url): Record<string, unknown> => ({ url }))
    .concat([
      { url: 'x', width: 1, height: 1e9, full_page: 'yes', selector: ' #a ' },
      { url: 'x', width: 640.5, height: 480.49, full_page: true, selector: ' ' },
      { url: 'x', width: '640' },
    ]),
  page_open: [{ url: long(8_193) }, { url: '\u0000' }, { url: ' localhost ' }, { url: 7 }],
  page_logs: [{ since: -0.5 }, { since: 2.5 }, { since: 1e300 }, { kind: 'network' }, { kind: 'none' }],
  page_click: [
    ...['[ref=e12]', 'ref=E3', ' e4] ', 'e', 'e1234567890', '[e12]', 'ẞ', '#save'].map((ref) => ({ ref })),
    ...[
      { ref: ' ', selector: ' #a ' },
      { ref: 'e1', selector: 'b' },
      { ref: long(101) },
      { selector: long(4_001) },
      { ref: 'e1', button: 7 },
    ],
  ],
  page_type: [{ ref: 'e1', text: long(20_001) }, { ref: 'e1', text: '' }, { text: 'x' }, { ref: 'e1', text: 'x', replace: 'no' }],
  page_press: [{ key: 'a\u007fb' }, { key: ' Enter ' }, { key: long(61) }, { key: '\n' }, { key: 'a\tb' }],
  page_scroll: [{ to: 'top', by: 3 }, { by: 250_000 }, { by: -7.5 }, { by: '3' }, { ref: 'e1' }, {}],
  page_select: [
    { ref: 'e1', values: ['a', ''] },
    { ref: 'e1', values: Array.from({ length: 51 }, () => 'a') },
    { ref: 'e1', values: ['a', 'b'] },
  ],
  page_wait: [{ text: '' }, { gone: 'x', seconds: 100 }, { text: 'x', seconds: 0 }, { seconds: 3 }, { text: long(501) }],
  page_evaluate: [{ script: ' ' }, { script: long(20_001) }, { script: 'document.title' }],
  computer: [
    { op: 7 },
    { op: { a: 1 } },
    { op: ['status', null] },
    { op: 'constructor' },
    { op: null },
    { op: 'status' },
    {
      op: 'status',
      more: 1,
    },
    { op: 'request' },
    {
      op: 'request',
      reason: '',
    },
    {
      op: 'request',
      reason: long(361),
    },
    {
      op: 'request',
      reason: 'a\0b',
    },
    {
      op: 'click',
      target: 'desktop',
      observation: '0f0f0f0f-0f0f-4f0f-8f0f-0f0f0f0f0f0f',
      at: {
        x: 1,
        y: 4e4,
      },
    },
    {
      op: 'click',
      target: 'none',
      observation: 'none',
      at: { element: 'four' },
      button: 'top',
      'a"b': 1,
      more: { x: 1 },
    },
    {
      op: 'scroll',
      target: 'desktop',
      observation: 'none',
      at: { element: 'e4' },
      direction: 'in',
    },
    {
      op: 'key',
      target: 'desktop',
      observation: '0f0f0f0f-0f0f-4f0f-8f0f-0f0f0f0f0f0f',
      keys: ['cmd', 7, 'not a key'],
    },
    {
      op: 'key',
      target: 'desktop',
      observation: '0f0f0f0f-0f0f-4f0f-8f0f-0f0f0f0f0f0f',
      keys: [],
    },
    {
      op: 'drag',
      target: 'desktop',
      observation: '0f0f0f0f-0f0f-4f0f-8f0f-0f0f0f0f0f0f',
      from: { x: 0.5 },
      to: 'there',
    },
  ],
}

/** The input as it is sent: each `{ $long: n }` that many letters. */
const sent = (value: unknown): unknown =>
  Array.isArray(value)
    ? value.map(sent)
    : typeof value !== 'object' || value === null
      ? value
      : '$long' in value
        ? 'x'.repeat(value.$long as number)
        : Object.fromEntries(Object.entries(value).map(([name, one]) => [name, sent(one)]))

/** An answer as it is kept, with a long text written short again. */
const kept = (answer: unknown) =>
  JSON.parse(JSON.stringify(answer).replace(/"(x{202,})"/g, (_, all: string) => `{"$long":${all.length}}`)) as unknown

/** What can go wrong in a tool: an error Althar has words for, and those it has none for, with a message and without. */
const FAILURES: ReadonlyArray<readonly [string, unknown]> = [
  ['a code host that is not there', new ConnectorFailed({ product: 'github', reason: 'unreachable', message: 'No answer.' })],
  [
    'words with a credential',
    Object.assign(new Error('It is at https://name:made-up-for-a-test@example.com/x.'), { _tag: 'BranchRefused' }),
  ],
  ['an error', new Error('  It broke\nhere; password=made-up-for-a-test ')],
  ['a sentence', new Error('It broke!')],
  ['an error that says nothing', new Error('')],
  ['a blank', new Error('  ')],
  ['no error at all', {}],
]

describe('what the tools answer before they run, kept for the Rust to answer the same', () => {
  it.live('an input is read, or refused in words, and a tool not offered says why', () =>
    Effect.gen(function* () {
      const inputs = vectors(new URL(`${FOLDER}inputs.json`, import.meta.url))
      const offers = vectors(new URL(`${FOLDER}guards.json`, import.meta.url))
      const all = new Set<Tool>()
      let hears: Array<Tool> = []
      let first = true
      const seen: Array<ToolAccess> = []
      const names = new Map<string, ReadonlyArray<string>>()

      /** Asks a session's server something, and answers with what it said. */
      const ask = (access: ToolAccess, calls: ReadonlyArray<{ readonly method: string; readonly params: unknown }>) =>
        Effect.gen(function* () {
          const { server, revoke } = yield* (yield* ToolServer).grant(access)
          if (server.type !== 'http') return yield* Effect.die('Althar’s tools are served over HTTP.')
          const answers: Array<{ readonly isError?: boolean; readonly content?: ReadonlyArray<{ readonly text: string }> }> = []
          for (const call of calls) {
            const text = yield* Effect.promise(() =>
              fetch(server.url, {
                method: 'POST',
                headers: { ...server.headers, 'content-type': 'application/json', accept: 'application/json, text/event-stream' },
                body: JSON.stringify({ jsonrpc: '2.0', id: 1, ...call }),
              }).then((answer) => answer.text()),
            )
            const data = text.split('\n').find((line) => line.startsWith('data: ')) ?? 'data: {}'
            answers.push((JSON.parse(data.slice(6)) as { readonly result: (typeof answers)[number] }).result)
          }
          yield* revoke
          return answers
        })

      /** What a session is told of each of its role's tools it isn't offered. Those it is are never called. */
      const told = (access: ToolAccess) =>
        Effect.gen(function* () {
          hears = []
          yield* ask(access, [{ method: 'tools/list', params: {} }])
          const offered = new Set(hears.map((tool) => tool.name))
          const refused = (names.get(access.role) ?? []).filter((name) => !offered.has(name))
          const answers = yield* ask(
            access,
            refused.map((name) => ({ method: 'tools/call', params: { name, arguments: {} } })),
          )
          expect(answers.every((answer) => answer.isError === true)).toBe(true)
          return refused.map((name, at) => [name, answers[at]?.content?.[0]?.text])
        })

      yield* inEachSession((who, access) =>
        Effect.gen(function* () {
          if (first)
            yield* (yield* ToolServer).guard(['coordinator', 'lead', 'reviewer'], (tool, { sessionId }) =>
              Effect.sync(() => {
                if (sessionId === NO_SESSION) hears.push(tool)
                return null
              }),
            )
          first = false
          hears = []
          yield* ask(access, [{ method: 'tools/list', params: {} }])
          if (!names.has(access.role)) {
            names.set(
              access.role,
              hears.map((tool) => tool.name),
            )
            for (const tool of hears) all.add(tool)
          }
          seen.push(access)
          offers.vector(who, null, yield* told(access))
          if (seen.length < 6) return
          // Two reasons at once, to say which is told: a helper of a review's lead, a review and a helper with no project.
          const [, lead, review, , helper, chat] = seen as [ToolAccess, ToolAccess, ToolAccess, ToolAccess, ToolAccess, ToolAccess]
          for (const [both, made] of [
            ['A helper in a review', { ...review, threadId: helper.threadId }],
            ['A review with no project', { ...review, projectId: chat.projectId }],
            ['A helper with no project', { ...helper, projectId: chat.projectId }],
            ['A lead with a helper at work, with no project', { ...lead, projectId: chat.projectId }],
            ['A lead with a helper at work', lead],
            ['A lead of no task', { ...lead, taskId: null }],
            ['A lead of no task, with no project', { ...lead, taskId: null, projectId: chat.projectId }],
            ['A helper of no task', { ...helper, taskId: null }],
          ] as const)
            offers.vector(both, null, yield* told(made))
        }),
      )

      let seed = 1
      const keyed = [...all].map((tool) => {
        const twice = [...all].filter((one) => one.name === tool.name).length > 1
        return [twice ? `${tool.name} (${tool.roles[0]})` : tool.name, tool] as const
      })
      for (const [key, tool] of keyed.toSorted(([a], [b]) => (a < b ? -1 : 1))) {
        const { decode } = tool.worded
        if (decode === undefined) continue
        const takes = Schema.isSchema(decode) ? takesOf(decode.ast) : 'its own'
        const made = inputsOf(seed++)
        const edges = EDGES[tool.name] ?? []
        const right = Array.from({ length: 3 }, () => made.right(takes, tool.input))
        const wrong = Array.from({ length: 12 }, () => made.wrong(made.right(takes, tool.input)))
        for (const [at, input] of [{}, ...right, ...wrong, ...edges].entries())
          inputs.vector(`${key} ${at}`, input, kept(yield* answerTo(tool, sent(input))))
      }
      inputs.kept()
      offers.kept()

      // A failure of each tool that words one its own way, and of one that doesn't.
      const failures = vectors(new URL(`${FOLDER}failures.json`, import.meta.url))
      for (const [key, tool] of keyed.toSorted(([a], [b]) => (a < b ? -1 : 1))) {
        const { failed } = tool.worded
        if (failed === undefined && key !== 'list_notes') continue
        for (const [kind, error] of FAILURES) {
          const { reason, message: words } = wordsOf(error, (agentId) => agentId)
          const said = typeof failed === 'function' ? failed(error) : refusalWords(error, failed)
          const known = reason === 'Unknown' ? {} : { words }
          const own = error instanceof Error ? { message: error.message } : {}
          failures.vector(`${key}: ${kind}`, { tool: key, ...known, ...own }, refusalWords(new ToolRefused({ message: said })))
        }
      }
      failures.kept()
    }),
  )

  it('a text is a regular expression or isn’t', () => {
    const patterns = vectors(new URL(`${FOLDER}patterns.json`, import.meta.url))
    const parts = [
      'a',
      'b',
      '1',
      '-',
      ',',
      '^',
      '$',
      '.',
      '|',
      '|',
      '(',
      '(',
      ')',
      ')',
      '[',
      '[',
      ']',
      ']',
      '{',
      '}',
      '*',
      '+',
      '?',
      '\\',
      '\\',
      '👋',
      'é',
      '(?:',
      '(?=',
      '(?!',
      '(?<=',
      '(?<!',
      '(?<a>',
      '(?<b>',
      '(?<',
      '(?i:',
      '(?i-s:',
      '(?-:',
      '(?ii:',
      '\\k<a>',
      '\\k',
      '\\1',
      '\\b',
      '\\B',
      '\\d',
      '\\w-',
      '\\x41',
      '\\u0061',
      '\\u{61}',
      '\\cA',
      '\\c',
      '\\0',
      '\\8',
      '\\p{L}',
      '{2}',
      '{2,}',
      '{1,2}',
      '{3,2}',
      '{,2}',
      '[^',
      'z-a',
      'a-z',
    ]
    const { next, pick } = inputsOf(20_261_228)
    const made = new Set([
      ...[
        '',
        '(?<a>x)|(?<a>y)',
        '(?<a>x)(?<a>y)',
        '(?<a>x|(?<a>y))',
        '(?:(?<a>x)|y)(?<a>z)',
        '(?<ünï>x)\\k<ünï>',
        '(?<\\u0061>x)\\k<a>',
        '(?<1a>x)',
      ],
      ...[
        '(?<\\u{1F44B}>x)',
        '(?<𝒜>x)\\k<𝒜>',
        '(?<a\\ud835\\udc9c>x)',
        'x{99999999999,1}',
        'x{1,99999999999}',
        'x{99999999999,99999999998}',
        '[👋-👌]',
      ],
      ...[
        '[\\u0061-\\x41]',
        '[\\cA-\\cB]',
        '[\\c-a]',
        '[\\12-\\1]',
        '[\\377-\\400]',
        '[\\b-a]',
        '[\\k](?<a>x)',
        '[\\d-a]',
        '[a-\\d]',
        '[]',
        '[^]',
        '[]a]',
      ],
      ...[
        '\\',
        'a\\',
        '(?',
        '(?<',
        '(?<a',
        '(?<>x)',
        '\\k<a>',
        '\\k<a>(?<a>x)',
        '\\k<b>(?<a>x)',
        '\\k(?<a>x)',
        '(?=a)*',
        '(?<=a)*',
        '^*',
        '\\b+',
        'a**',
      ],
      ...[
        'a??',
        'a???',
        'a{2}{3}',
        'a{2}?',
        '{',
        '{2',
        '{2}',
        'x{',
        'x{2',
        'x{a}',
        '(?ims:x)',
        '(?i-i:x)',
        '(?i-:x)',
        '(?x:x)',
        '(?-i:x)',
        '(?i-m-s:x)',
      ],
      ...Array.from({ length: 2_000 }, () => Array.from({ length: 1 + Math.floor(next() * 7) }, () => pick(parts)).join('')),
    ])
    // A group's own flags, and one name for groups in two alternatives, came with Node 24: which Node runs this isn't asked.
    const newer = (text: string) =>
      /\(\?[a-z]*-?[a-z]*:/.test(text.replaceAll('(?:', '')) || text.split('(?<a>').length > 2 || text.split('(?<b>').length > 2
    const answers = [...made].filter((text) => !newer(text)).map((text) => [text, patternOf(text) !== null] as const)
    // Both answers often enough to hold each: chance makes most of them wrong.
    expect(answers.filter(([, reads]) => reads).length).toBeGreaterThan(200)
    patterns.vector('patterns', null, answers)
    patterns.kept()
  })
})
