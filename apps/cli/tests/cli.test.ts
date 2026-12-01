import type { ThreadSnapshot, WatchEvent } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'

import { parseLine } from '../src/input'
import { defaultProfile, defaultWorktrees, parseOptions } from '../src/options'
import { printer } from '../src/printer'

describe('the command line', () => {
  const defaults = { profile: '/profile', worktrees: '/worktrees' }

  it('reads the folder, the task and the agent', () => {
    assert.deepStrictEqual(
      parseOptions(['~/work/app', '--task', ' Retry checkout ', '--agent', 'codex', '--model', 'gpt-6-sol'], defaults),
      {
        options: {
          folder: '~/work/app',
          task: 'Retry checkout',
          agent: 'codex',
          model: 'gpt-6-sol',
          profile: '/profile',
          worktrees: '/worktrees',
        },
      },
    )
    assert.deepStrictEqual(parseOptions(['.', '--task', 'x', '--profile', '/p', '--worktrees', '/w'], defaults), {
      options: { folder: '.', task: 'x', agent: 'claude-code', profile: '/p', worktrees: '/w' },
    })
  })

  it('finds where task folders go for the profile chosen, once it is chosen, and takes --worktrees over it', () => {
    const forProfile = (profile: string) => `${profile}/its-chosen-folder`
    const by = { profile: '/default-profile', worktrees: forProfile }
    const optionsOf = (args: ReadonlyArray<string>) => {
      const parsed = parseOptions(args, by)
      if ('error' in parsed) throw new Error(parsed.error)
      return parsed.options
    }
    assert.strictEqual(optionsOf(['.', '--task', 'x']).worktrees, '/default-profile/its-chosen-folder')
    assert.strictEqual(optionsOf(['.', '--task', 'x', '--profile', '/other']).worktrees, '/other/its-chosen-folder')
    assert.strictEqual(optionsOf(['.', '--task', 'x', '--profile', '/other', '--worktrees', '/w']).worktrees, '/w')
  })

  it.each([
    [[], 'Name the folder to open.'],
    [['.'], 'Give the task a title with --task.'],
    [['.', '--task'], '--task needs a value.'],
    [['.', '--task', '--agent'], '--task needs a value.'],
    [['.', '--task', 'x', '--colour', 'red'], 'There is no --colour option.'],
    [['a', 'b', '--task', 'x'], 'One folder at a time; also got b.'],
  ])('says what is wrong with %j', (args, error) => {
    assert.deepStrictEqual(parseOptions(args, defaults), { error })
  })

  it('keeps the profile where the platform keeps app data, unless told otherwise', () => {
    const absent = () => false
    assert.strictEqual(defaultProfile({}, 'darwin', '/Users/ada', absent), join('/Users/ada', 'Library', 'Application Support', 'Althar'))
    assert.strictEqual(defaultProfile({}, 'linux', '/home/ada', absent), join('/home/ada', '.local', 'share', 'althar'))
    assert.strictEqual(defaultProfile({ XDG_DATA_HOME: '/data' }, 'linux', '/home/ada', absent), join('/data', 'althar'))
    assert.strictEqual(defaultProfile({ ALTHAR_PROFILE: '/p' }, 'darwin', '/Users/ada'), '/p')
    assert.strictEqual(defaultWorktrees({}, '/Users/ada', absent), join('/Users/ada', 'Althar'))
    assert.strictEqual(defaultWorktrees({ ALTHAR_WORKTREES: '/w' }, '/Users/ada'), '/w')
  })
})

describe('input', () => {
  it.each([
    ['fix the test', { _tag: 'Say', text: 'fix the test' }],
    ['   ', { _tag: 'Nothing' }],
    ['/interrupt use the helper', { _tag: 'Interrupt', text: 'use the helper' }],
    ['/i stop', { _tag: 'Interrupt', text: 'stop' }],
    ['/interrupt', { _tag: 'Unknown', message: 'Say what to do instead: /interrupt <text>' }],
    ['/model opus', { _tag: 'Model', model: 'opus' }],
    ['/model', { _tag: 'Unknown', message: 'Name one model: /model <id>' }],
    ['/agent opencode', { _tag: 'Agent', agent: 'opencode' }],
    ['/agent codex gpt-6-sol', { _tag: 'Agent', agent: 'codex', model: 'gpt-6-sol' }],
    ['/agent', { _tag: 'Unknown', message: 'Name the agent: /agent <id> [model]' }],
    ['/allow', { _tag: 'Answer', decision: 'allow' }],
    ['/reject not on main', { _tag: 'Answer', decision: 'reject', reason: 'not on main' }],
    ['/stop', { _tag: 'Stop' }],
    ['/quit', { _tag: 'Quit' }],
    ['/exit', { _tag: 'Quit' }],
    ['/help', { _tag: 'Help' }],
    ['/?', { _tag: 'Help' }],
    ['/dance', { _tag: 'Unknown', message: 'There is no /dance. Type /help for the commands.' }],
  ])('reads %j', (line, action) => {
    assert.deepStrictEqual(parseLine(line), action)
  })
})

describe('the printer', () => {
  /** The thread as the API reads it, with only what the printer looks at. */
  const thread = (given: { readonly session?: unknown; readonly attention?: unknown; readonly items?: unknown } = {}) =>
    ({ threadId: 't', session: null, attention: [], items: [], ...given }) as unknown as ThreadSnapshot
  const session = (more: Record<string, unknown> = {}) => ({ id: 's', agentId: 'codex', model: 'gpt-6-sol', turnEndedAt: null, ...more })
  const streaming = (itemId: string, text: string, more: Record<string, unknown> = {}) =>
    ({ _tag: 'Streaming', threadId: 't', itemId, sequence: 1, kind: 'agent_message', agentId: 'codex', text, ...more }) as WatchEvent
  const thinking = (itemId: string, text: string) => streaming(itemId, text, { kind: 'agent_thought' })
  const message = (id: string, text: string) => ({ id, kind: 'agent_message', content: { text } })
  const tool = (id: string, title: string, status: string, declined = false) => ({
    id,
    kind: 'tool_call',
    content: { title, status, declined },
  })
  const notice = (id: string, title: string, source: 'agent' | 'runtime', severity: 'info' | 'warning' | 'error') => ({
    id,
    kind: 'notice',
    content: { source, severity, title, description: null },
  })
  const background = (left: ReadonlyArray<Record<string, unknown>>) =>
    ({ _tag: 'Background', threadId: 't', background: left }) as WatchEvent

  it('streams the message, and gives everything else a line of its own', () => {
    const out = printer('t')
    const plan = {
      id: 'p',
      kind: 'plan',
      content: {
        entries: [
          { content: 'Write it', status: 'completed' },
          { content: 'Test it', status: 'pending' },
        ],
      },
    }
    const done = [
      { id: 'th', kind: 'agent_thought', content: { text: 'Hmm more' } },
      message('m', 'Hello'),
      tool('c', 'bun test', 'completed'),
      tool('d', 'make deploy', 'failed', true),
      plan,
      notice('n1', 'Context is filling up', 'agent', 'warning'),
      notice('n2', 'Out of quota', 'agent', 'error'),
      notice('n3', 'The agent moved to its plan mode.', 'runtime', 'info'),
      { id: 'u', kind: 'user_message', content: { text: 'go on' } },
    ]
    const said = [
      out.read(thread({ session: session() })),
      out.heard(thinking('th', 'Hmm')),
      out.heard(thinking('th', ' more')),
      out.heard(streaming('m', 'Hel')),
      out.heard(streaming('m', 'lo', { offset: 3 })),
      out.read(thread({ session: session(), items: [message('m', 'Hel'), tool('c', 'bun test', 'in_progress')] })),
      out.read(thread({ session: session(), items: done })),
      out.read(thread({ session: session(), items: done })),
      out.read(thread({ session: session({ turnEndedAt: '2024-05-01T10:00:00.000Z' }), items: done })),
      out.heard({ _tag: 'Changed', threadId: 't' } as WatchEvent),
      out.heard({ _tag: 'PlanUsage' } as WatchEvent),
      out.heard(streaming('elsewhere', 'Not here', { threadId: 'other' })),
      out.heard(streaming('x', 'Not known', { kind: 'unknown' })),
      out.heard(background([{ id: 'b', command: 'bun dev', url: null, startedAt: 'x', ended: null }])),
      out.heard(background([{ id: 'b', command: 'bun dev', url: 'http://localhost:5173/', startedAt: 'x', ended: null }])),
      out.heard(background([{ id: 'b', command: 'bun dev', url: 'http://localhost:5173/', startedAt: 'x', ended: null }])),
      out.heard(background([{ id: 'b', command: 'bun dev', url: 'http://localhost:5173/', startedAt: 'x', ended: { at: 'y', code: 1 } }])),
      out.heard(background([{ id: 'c', command: 'bun run seed', url: null, startedAt: 'x', ended: { at: 'y', code: null } }])),
      out.read(thread({ items: done })),
      out.read({ ...thread({ session: session({ id: 'other' }) }), threadId: 'other' }),
    ]
    assert.strictEqual(
      said.join(''),
      [
        '● codex (gpt-6-sol) started.',
        '· thinking',
        'Hello',
        '→ bun test',
        '  ✓ bun test',
        '→ make deploy',
        '  rejected',
        '  ✗ make deploy',
        'Plan:\n  ✓ Write it\n  · Test it',
        '! Context is filling up',
        '! Out of quota',
        '● The agent moved to its plan mode.',
        '— turn ended',
        '● bun dev answers at http://localhost:5173/',
        '● bun dev exited 1',
        '● bun run seed ended',
        '● The session ended.',
        '',
      ].join('\n'),
    )
  })

  it('writes each part of a message once, however it comes, and says another session taking over', () => {
    const out = printer('t')
    assert.strictEqual(out.read(thread({ items: [message('m', 'Hello world')] })), 'Hello world')
    assert.strictEqual(out.heard(streaming('m', ' world')), '')
    assert.strictEqual(out.heard(streaming('m', ' world!', { offset: 5 })), '!')
    assert.strictEqual(out.read(thread({ session: session() })), '\n● codex (gpt-6-sol) started.\n')
    assert.strictEqual(
      out.read(thread({ session: session({ id: 'next', agentId: 'claude-code', model: null }) })),
      '● The session ended.\n● claude-code started.\n',
    )
  })

  it('says a session started here once, on the agent and model asked for', () => {
    const out = printer('t')
    assert.strictEqual(out.started('', 'codex'), '')
    assert.strictEqual(out.started('s', 'codex', 'gpt-6-sol'), '● codex (gpt-6-sol) started.\n')
    assert.strictEqual(out.read(thread({ session: session({ model: 'gpt-6-sol-2026' }) })), '')
    assert.strictEqual(out.started('s', 'codex'), '')
  })

  it('remembers the question waiting, until it is answered or withdrawn', () => {
    const out = printer('t')
    const asked = { id: 'a', kind: 'permission', title: 'make deploy', reason: 'Deploying or publishing always asks.' }
    assert.strictEqual(
      out.read(thread({ attention: [asked] })),
      '? make deploy\n  Deploying or publishing always asks. Answer with /allow or /reject [reason].\n',
    )
    assert.strictEqual(out.waiting, 'a')
    assert.strictEqual(out.read(thread({ attention: [asked] })), '')
    assert.strictEqual(out.waiting, 'a')
    assert.strictEqual(out.read(thread()), '? The question was withdrawn.\n')
    assert.isUndefined(out.waiting)
    out.read(thread({ attention: [{ ...asked, id: 'c' }] }))
    assert.strictEqual(out.answered('c', 'allow'), '  allowed\n')
    assert.strictEqual(out.read(thread()), '')
    assert.isUndefined(out.waiting)
    out.read(thread({ attention: [{ ...asked, id: 'd' }] }))
    assert.strictEqual(out.answered('d', 'reject'), '')
    assert.strictEqual(out.read(thread()), '')
  })

  it('tracks unanswered calls when several arrive in the same thread', () => {
    const out = printer('t')
    const ask = (id: string) => ({ id, kind: 'permission', title: `Check ${id}`, reason: 'This action asks.' })
    out.read(thread({ attention: [ask('first'), ask('second'), ask('third')] }))
    out.read(thread({ attention: [ask('first'), ask('third')] }))
    assert.strictEqual(out.waiting, 'third')
    out.answered('third', 'allow')
    assert.include(out.read(thread({ attention: [ask('first')] })), 'Check first')
    assert.strictEqual(out.waiting, 'first')
    out.answered('first', 'allow')
    out.read(thread())
    assert.isUndefined(out.waiting)
  })

  it('starts a line after a streamed message, and says the session started without a model', () => {
    const out = printer('t')
    out.heard(streaming('m', 'Done'))
    assert.strictEqual(out.heard(thinking('th', 'Hmm')), '\n· thinking')
    assert.strictEqual(out.heard(streaming('m2', 'Ok')), '\nOk')
    assert.strictEqual(out.read(thread({ session: session({ model: null }) })), '\n● codex started.\n')
    assert.strictEqual(out.heard(thinking('th2', 'Hmm')), '· thinking')
    assert.strictEqual(out.read(thread({ session: session({ model: null }), items: [tool('x', 'ls', 'pending')] })), '\n→ ls\n')
  })
})
import { join } from 'node:path'
