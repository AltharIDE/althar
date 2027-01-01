import type { ThreadSnapshot, WatchEvent } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'

import { parseLine } from '../src/terminal/input'
import { defaultProfile, defaultWorktrees, parseOptions } from '../src/local/options'
import { printer } from '../src/terminal/printer'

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
  /** The thread as the API reads it, with only what the printer looks at: each item where it is on the page, unless said. */
  const thread = (
    given: {
      readonly session?: unknown
      readonly attention?: unknown
      readonly items?: ReadonlyArray<object>
      readonly turns?: unknown
      readonly retryable?: boolean
    } = {},
  ) =>
    ({
      threadId: 't',
      session: null,
      attention: [],
      ...given,
      items: (given.items ?? []).map((one, at) => ({ sequence: at, ...one })),
    }) as unknown as ThreadSnapshot
  const session = (more: Record<string, unknown> = {}) => ({
    id: 's',
    agentId: 'codex',
    model: 'gpt-6-sol',
    turnRunning: false,
    held: true,
    ...more,
  })
  /** Turns that ended, by id, as the thread lists those whose times it kept. */
  const turns = (...ids: ReadonlyArray<string>) => ids.map((id) => ({ id }))
  const streaming = (itemId: string, text: string, more: Record<string, unknown> = {}) =>
    ({ _tag: 'Streaming', threadId: 't', itemId, sequence: 1, kind: 'agent_message', agentId: 'codex', text, ...more }) as WatchEvent
  const thinking = (itemId: string, text: string) => streaming(itemId, text, { kind: 'agent_thought' })
  const message = (id: string, text: string) => ({ id, kind: 'agent_message', content: { text } })
  const tool = (id: string, title: string, status: string, declined = false, more: Record<string, unknown> = {}) => ({
    id,
    kind: 'tool_call',
    content: { title, status, declined, ...more },
  })
  const notice = (
    id: string,
    title: string,
    source: 'agent' | 'runtime',
    severity: 'info' | 'warning' | 'error',
    more: Record<string, unknown> = {},
  ) => ({
    id,
    kind: 'notice',
    content: { source, severity, title, description: null },
    ...more,
  })
  const failing = (id: string, failure: string, turn?: string) => ({
    ...notice(id, `${id} failed`, 'agent', 'error', turn === undefined ? {} : { turn }),
    content: { source: 'agent', severity: 'error', title: `${id} failed`, description: null, failure },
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
      tool('e', 'bun run lint', 'completed', false, { allowedBy: { pattern: 'bun run lint', match: 'exact' } }),
      plan,
      notice('n1', 'Context is filling up', 'agent', 'warning'),
      {
        ...failing('n2', 'usage_limit', 'turn'),
        content: { source: 'agent', severity: 'error', title: 'Out of quota', failure: 'usage_limit' },
      },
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
      out.read(thread({ session: session(), items: done, turns: turns('turn') })),
      out.read(thread({ session: session(), items: done, turns: turns('turn') })),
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
        '→ bun run lint',
        '  allowed',
        '  ✓ bun run lint',
        'Plan:\n  ✓ Write it\n  · Test it',
        '! Context is filling up',
        '! Out of quota',
        '● The agent moved to its plan mode.',
        '— failed (usage_limit)',
        '● bun dev answers at http://localhost:5173/',
        '● bun dev exited 1',
        '● bun run seed ended',
        '● The session ended: completed.',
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
      '● The session ended: superseded.\n● claude-code started.\n',
    )
  })

  it('says how each turn ended, once, oldest first, as far as the thread tells it', () => {
    const out = printer('t')
    out.read(thread({ session: session() }))
    const said = (given: Parameters<typeof thread>[0], settle?: boolean) => out.read(thread({ session: session(), ...given }), settle)
    // Two turns ended since the thread was last read: the one whose items came first ended first, before the next said more.
    // The next waits for the thread to say how it went, until it is read to settle it.
    const first = [message('a', 'One'), message('b', 'Two')].map((one, at) => ({ ...one, sequence: at, turn: at === 0 ? 'u1' : 'u2' }))
    assert.strictEqual(said({ items: first, turns: turns('u2', 'u1') }), 'One\n— completed\nTwo')
    assert.strictEqual(said({ items: first, turns: turns('u2', 'u1') }, true), '\n— completed\n')
    assert.strictEqual(said({ items: first, turns: turns('u2', 'u1') }, true), '')
    // Stopped by the person in the window, its notice says so; a failure says why.
    const stoppedByYou = {
      ...notice('i', 'Interrupted by you.', 'runtime', 'info', { turn: 'u3' }),
      content: { source: 'runtime', severity: 'info', title: 'Interrupted by you.', description: null, role: 'interrupted' },
    }
    assert.strictEqual(said({ items: [stoppedByYou], turns: turns('u3') }), '● Interrupted by you.\n— interrupted\n')
    assert.strictEqual(said({ items: [failing('f', 'auth_required', 'u4')], turns: turns('u4') }), '! f failed\n— failed (auth_required)\n')
    // The last turn could be tried again, on the agent still on the thread: it failed, though no notice says why.
    assert.strictEqual(said({ turns: turns('u5'), retryable: true }, true), '— failed\n')
    // Asked here to stop, while a turn ran, its end says only that it ended, as no notice says the runtime stopped it: it may
    // have ended by itself as the person asked. Asked with none running, or where the ask failed, it says nothing.
    out.read(thread({ session: session({ turnRunning: true }) }))
    out.stopping(true)
    assert.strictEqual(said({ turns: turns('u6') }, true), '— ended\n')
    out.stopping(true)
    out.stopping(false)
    out.read(thread({ session: session({ turnRunning: true }) }))
    assert.strictEqual(said({ turns: turns('u7') }, true), '— completed\n')
    out.stopping(true)
    assert.strictEqual(said({ turns: turns('u8') }, true), '— completed\n')
    // The agent saying something is a turn running, read or not: the turn that holds what it said last was stopped, whichever
    // turn's end is read first.
    out.heard(streaming('m9', 'Done'))
    out.heard(streaming('m10', 'Working'))
    out.stopping(true)
    const both = [
      { ...message('m9', 'Done'), sequence: 9, turn: 'u9' },
      { ...message('m10', 'Working'), sequence: 10, turn: 'u10' },
    ]
    assert.strictEqual(said({ items: both, turns: turns('u9') }), '\n— completed\n')
    assert.strictEqual(said({ items: both, turns: turns('u9', 'u10') }, true), '— ended\n')
    out.heard(streaming('m11', 'More'))
    out.heard(streaming('m12', 'Again'))
    out.stopping(true)
    const after = [
      { ...message('m11', 'More'), sequence: 11, turn: 'u11' },
      { ...message('m12', 'Again'), sequence: 12, turn: 'u12' },
    ]
    assert.strictEqual(said({ items: after, turns: turns('u12', 'u11') }), '\n— completed\n')
    assert.strictEqual(said({ items: after, turns: turns('u12', 'u11') }, true), '— ended\n')
  })

  it('holds a turn’s end until the thread says how it went, or it is read to settle it', () => {
    const out = printer('t')
    out.read(thread({ session: session() }))
    const said = (given: Parameters<typeof thread>[0], settle?: ReadonlyArray<string>) =>
      out.read(thread({ session: session(), ...given }), settle)
    // The runtime keeps a turn's end a moment before the notice that says it failed: read in between, the end waits for it.
    const done = { ...message('a', 'Done'), sequence: 1, turn: 'u1' }
    assert.strictEqual(said({ items: [done], turns: turns('u1') }), 'Done')
    assert.deepStrictEqual(out.holding, ['u1'])
    const failed = { ...failing('f', 'usage_limit', 'u1'), sequence: 2 }
    assert.strictEqual(said({ items: [done, failed], turns: turns('u1') }), '\n! f failed\n— failed (usage_limit)\n')
    assert.deepStrictEqual(out.holding, [])
    // With nothing more to say of it, a read to settle it says it as the thread tells it then.
    const more = { ...message('b', 'More'), sequence: 3, turn: 'u2' }
    assert.strictEqual(said({ items: [more], turns: turns('u2') }), 'More')
    assert.strictEqual(said({ items: [more], turns: turns('u2') }, ['u2']), '\n— completed\n')
    // What a later turn says waits for a read that settles the end before it; the turn's own words don't.
    const next = { ...message('c', 'Next'), sequence: 4, turn: 'u3' }
    assert.strictEqual(said({ items: [next], turns: turns('u3') }), 'Next')
    assert.isTrue(out.holds(streaming('d', 'After', { sequence: 5 })))
    assert.isFalse(out.holds(streaming('c', 'Next', { sequence: 4 })))
    assert.isFalse(out.holds(streaming('d', 'Elsewhere', { sequence: 5, threadId: 'other' })))
    // The first of a message no read has had waits for one, whatever it follows; what it has written of one doesn't.
    said({ items: [next], turns: turns('u3') }, ['u3'])
    assert.isTrue(out.holds(streaming('e', 'New', { sequence: 6 })))
    out.heard(streaming('e', 'New', { sequence: 6 }))
    assert.isFalse(out.holds(streaming('e', ' words', { sequence: 6, offset: 3 })))
  })

  it('says a turn’s end before the next turn’s message, read in the same page as it', () => {
    const out = printer('t')
    out.read(thread({ session: session() }))
    // The end of the turn that said "A says done." is read only once the next turn has begun its message.
    const said = [
      out.heard(streaming('a', 'A says done.')),
      out.read(
        thread({
          session: session(),
          items: [
            { ...message('a', 'A says done.'), sequence: 1, turn: 'u1' },
            { ...message('b', 'B starts'), sequence: 2, turn: 'u2' },
          ],
          turns: turns('u1'),
        }),
      ),
      out.heard(streaming('b', ' and goes on.', { sequence: 2, offset: 8 })),
    ]
    assert.strictEqual(said.join(''), 'A says done.\n— completed\nB starts and goes on.')
  })

  it('says a session that went on its own ended lost, and one stopped completed', () => {
    const out = printer('t')
    out.read(thread({ session: session() }))
    assert.strictEqual(out.read(thread({ items: [failing('gone', 'agent_exited')] })), '! gone failed\n● The session ended: lost.\n')
    out.read(thread({ session: session({ id: 'again' }) }))
    // A failure of a turn is no session going.
    assert.strictEqual(
      out.read(thread({ items: [failing('turned', 'agent_exited', 'u1')], turns: turns('u1') })),
      '! turned failed\n— failed (agent_exited)\n● The session ended: completed.\n',
    )
    // A stop asked of a session that ends with no turn running is no stop of the next one's turn.
    out.read(thread({ session: session({ id: 'third', turnRunning: true }) }))
    out.stopping(true)
    assert.strictEqual(out.read(thread()), '● The session ended: completed.\n')
    assert.strictEqual(
      out.read(thread({ session: session({ id: 'fourth' }), turns: turns('u2') }), true),
      '● codex (gpt-6-sol) started.\n— completed\n',
    )
  })

  it('starts a new message on a line of its own, while another streams', () => {
    const out = printer('t')
    assert.strictEqual(
      [out.heard(streaming('m1', 'First')), out.heard(streaming('m1', ' part', { offset: 5 })), out.heard(streaming('m2', 'Second'))].join(
        '',
      ),
      'First part\nSecond',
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
    // Answered here, it isn't withdrawn, though the thread is read without it before the answer comes back.
    out.answering('c', true)
    assert.strictEqual(out.read(thread()), '')
    assert.strictEqual(out.answered('allow'), '  allowed\n')
    assert.isUndefined(out.waiting)
    out.read(thread({ attention: [{ ...asked, id: 'd' }] }))
    out.answering('d', true)
    assert.strictEqual(out.answered('reject'), '')
    assert.strictEqual(out.read(thread()), '')
    // An answer that failed leaves it as it was: gone, it was withdrawn.
    out.read(thread({ attention: [{ ...asked, id: 'e' }] }))
    out.answering('e', true)
    out.answering('e', false)
    assert.strictEqual(out.read(thread()), '? The question was withdrawn.\n')
    // Allowed while the thread was being read, it is said before what that read brings of it, and once.
    out.read(thread({ attention: [{ ...asked, id: 'f' }] }))
    out.answering('f', true, 'allow')
    assert.match(out.read(thread({ attention: [{ ...asked, id: 'g' }] })), /^ {2}allowed\n\? make deploy\n/)
    assert.strictEqual(out.answered('allow'), '')
    assert.strictEqual(out.answered('allow'), '  allowed\n')
  })

  it('says a call only the window answers in its words, and offers /allow for a permission alone', () => {
    const out = printer('t')
    const call = (id: string, more: Record<string, unknown>) => ({ id, title: '', reason: '', stuck: null, ...more })
    const permission = call('p', { kind: 'permission', title: 'make deploy', reason: 'Deploying always asks.' })
    const stuck = (id: string, why: string, detail: string | null) => call(id, { kind: 'stuck', stuck: { step: 'implement', why, detail } })
    const calls = [
      permission,
      call('q', {
        kind: 'question',
        title: 'Which database?',
        question: { message: 'Which database?', fields: [], why: 'It sets up the store.' },
      }),
      call('c', { kind: 'checkout', title: 'meridian has uncommitted changes' }),
      stuck('s', 'stalled', 'Codex has gone quiet.'),
      stuck('l', 'usage_limit', null),
      stuck('w', 'waiting_on_person', 'Which port should it listen on?'),
    ]
    const elsewhere = 'Answer it in the Althar window: this terminal can’t.'
    assert.strictEqual(
      out.read(thread({ attention: calls })),
      [
        '? make deploy',
        '  Deploying always asks. Answer with /allow or /reject [reason].',
        '? Question: Which database?',
        `  It sets up the store. ${elsewhere}`,
        '? Local: meridian has uncommitted changes',
        `  ${elsewhere}`,
        '? Stuck: Codex has gone quiet.',
        `  ${elsewhere}`,
        '? Out of usage',
        `  ${elsewhere}`,
        '? Waiting on you: Which port should it listen on?',
        `  ${elsewhere}`,
        '',
      ].join('\n'),
    )
    // /allow answers the permission, though the calls after it came later.
    assert.strictEqual(out.waiting, 'p')
    // The question goes as its item says; a stuck step or a checkout that goes was answered in the window, or put right
    // there, and isn't said to be withdrawn.
    const withdrawn = { id: 'q-item', kind: 'question', content: { attentionId: 'q', state: 'withdrawn' } }
    assert.strictEqual(out.read(thread({ attention: [permission], items: [withdrawn] })), '? The question was withdrawn.\n')
    assert.strictEqual(out.read(thread()), '? The question was withdrawn.\n')
    assert.isUndefined(out.waiting)
    out.read(thread({ attention: [calls[2]] }))
    assert.isUndefined(out.waiting)
  })

  it('says an agent’s question went as its item says: withdrawn, or answered elsewhere', () => {
    const out = printer('t')
    const ask = (id: string) => ({ id, kind: 'question', title: 'Which database?', reason: 'The agent asks.' })
    const item = (attentionId: string, state: string) => ({ id: `q-${attentionId}`, kind: 'question', content: { attentionId, state } })
    out.read(thread({ attention: [ask('a'), ask('b')] }))
    assert.strictEqual(out.read(thread({ attention: [ask('b')], items: [item('a', 'answered')] })), '')
    assert.strictEqual(out.read(thread({ items: [item('a', 'answered'), item('b', 'withdrawn')] })), '? The question was withdrawn.\n')
  })

  it('tracks unanswered calls when several arrive in the same thread', () => {
    const out = printer('t')
    const ask = (id: string) => ({ id, kind: 'permission', title: `Check ${id}`, reason: 'This action asks.' })
    out.read(thread({ attention: [ask('first'), ask('second'), ask('third')] }))
    out.read(thread({ attention: [ask('first'), ask('third')] }))
    assert.strictEqual(out.waiting, 'third')
    out.answering('third', true)
    // Answered here, it isn't asked again: /allow now answers the one before it.
    assert.strictEqual(out.waiting, 'first')
    assert.include(out.read(thread({ attention: [ask('first')] })), 'Check first')
    assert.strictEqual(out.waiting, 'first')
    out.answering('first', true)
    out.read(thread())
    assert.isUndefined(out.waiting)
  })

  it('doesn’t ask again for a permission answered here, when the one after it goes first', () => {
    const out = printer('t')
    const ask = (id: string) => ({ id, kind: 'permission', title: `Check ${id}`, reason: 'This action asks.' })
    out.read(thread({ attention: [ask('p0'), ask('p1')] }))
    out.answering('p1', true)
    out.answering('p0', true)
    // Read once p1's answer is in and before p0's: p0 isn't asked again, and nothing waits for /allow.
    assert.strictEqual(out.read(thread({ attention: [ask('p0')] })), '')
    assert.isUndefined(out.waiting)
    assert.strictEqual(out.read(thread()), '')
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
