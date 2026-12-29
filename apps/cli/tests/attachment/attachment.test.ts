import { PassThrough, Readable, Writable } from 'node:stream'

import { ApiError, type ThreadSnapshot } from '@althar/contracts'
import { until } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Effect, Fiber, Stream } from 'effect'

import { attachedSession, attachmentFailure, startCommand, type AttachedApi } from '../../src/attachment/attachment'
import { parseAttachmentOptions } from '../../src/attachment/attachmentOptions'
import { attachmentLines } from '../../src/attachment/attachmentInput'
import { attachmentPrinter, terminalText } from '../../src/attachment/attachmentPrinter'
import { messageOf, startFailure } from '../../src/local/local'
import { exitWhenWritten, terminalWrite } from '../../src/terminal/terminalWrite'

const workspaceId = `home_${'1'.repeat(32)}`
const threadId = `thr_${'2'.repeat(32)}`
const projectId = `proj_${'3'.repeat(32)}`
const commandId = `cmd_${'4'.repeat(32)}`
const snapshot = (overrides: Partial<ThreadSnapshot> = {}): ThreadSnapshot =>
  ({
    threadId,
    cursor: 0,
    positions: {
      workspaceId,
      logs: [
        { log: workspaceId, sequence: 0, checkpoint: null },
        { log: projectId, sequence: 2, checkpoint: '2'.repeat(32) },
      ],
    },
    conversationVersion: 1,
    session: null,
    attention: [],
    items: [],
    ...overrides,
  }) as ThreadSnapshot
const textItem = (text: string) => ({ id: 'item', kind: 'agent_message' as const, content: { text } })
const fixture = (changes: Readonly<Record<string, unknown>> = {}) => {
  const calls: Array<{ method: string; payload: unknown }> = []
  const command = (method: string) => (payload: unknown) =>
    Effect.sync(() => {
      calls.push({ method, payload })
    })
  const api = {
    CreateTask: (payload: unknown) => Effect.as(command('CreateTask')(payload), { threadId }),
    StartSession: command('StartSession'),
    Send: command('Send'),
    SetModel: command('SetModel'),
    SwitchAgent: command('SwitchAgent'),
    StopSession: command('StopSession'),
    GetThread: () => Effect.succeed(snapshot()),
    WatchFrom: () => Stream.never,
    ...changes,
  } as unknown as AttachedApi
  const input = new PassThrough()
  let output = ''
  const io = {
    input,
    write: (text: string) =>
      Effect.sync(() => {
        output += text
      }),
  }
  return { api, calls, input, io, output: () => output }
}

describe('attached CLI', () => {
  it('requires an explicit target, pinned remote workspace and one task selection', () => {
    const remote = ['--ssh', 'fixture', '--workspace', workspaceId]
    assert.deepStrictEqual(parseAttachmentOptions(['attach', ...remote, '--thread', threadId]), {
      command: 'attach',
      target: { kind: 'ssh', ssh: { target: 'fixture' }, workspaceId },
      selection: { threadId },
    })
    const local = parseAttachmentOptions([
      'attach',
      '--profile',
      '/profile',
      '--project',
      projectId,
      '--task',
      ' Do it ',
      '--agent',
      'codex',
      '--model',
      'm',
      '--command-id',
      commandId,
    ])
    assert.deepStrictEqual(local, {
      command: 'attach',
      target: { kind: 'local', profile: '/profile' },
      selection: { projectId, title: 'Do it', agentId: 'codex', model: 'm', commandId },
    })
    assert.deepStrictEqual(
      parseAttachmentOptions([
        'inspect',
        ...remote,
        '--json',
        '--ssh-config',
        '/config',
        '--ssh-port',
        '2222',
        '--remote-launcher',
        '/launcher',
        '--remote-profile',
        '/p',
      ]).target,
      { kind: 'ssh', workspaceId, ssh: { target: 'fixture', configFile: '/config', port: 2222, launcher: '/launcher', profile: '/p' } },
    )
    assert.strictEqual(
      parseAttachmentOptions(['attach', '--profile', '/profile', '--workspace', workspaceId, '--project', projectId, '--task', 'x'])
        .command,
      'attach',
    )
    // --home, its name before 0.13, as a script of then gives it; given beside --workspace, it is one too many.
    assert.deepStrictEqual(parseAttachmentOptions(['attach', '--ssh', 'fixture', '--home', workspaceId, '--thread', threadId]).target, {
      kind: 'ssh',
      ssh: { target: 'fixture' },
      workspaceId,
    })
    assert.throws(() => parseAttachmentOptions(['inspect', ...remote, '--home', workspaceId]), /--home is its old name/)
    // A task's folder's id, which was --workspace then: pointed at --folder.
    assert.throws(
      () => parseAttachmentOptions(['inspect', '--ssh', 'h', '--workspace', `ws_${'3'.repeat(32)}`]),
      /A ws_ id is a task’s folder: give it with --folder\./,
    )
    for (const args of [
      [],
      ['wrong'],
      ['inspect'],
      ['inspect', '--profile', 'relative'],
      ['inspect', '--ssh', 'h', '--profile', '/p'],
      ['inspect', '--ssh', 'h', '--ssh', 'h'],
      ['inspect', '--ssh'],
      ['inspect', '--ssh', '--json'],
      ['inspect', '--ssh', 'h', '--json', '--json'],
      ['inspect', '--ssh', 'h', '--unknown', 'x'],
      ['inspect', 'oops'],
      ['inspect', '--profile', '/p', '--ssh-config', '/c'],
      ['inspect', '--ssh', 'h', '--workspace', 'wrong'],
      ['inspect', '--ssh', 'h', '--task', 'x'],
      ['attach', '--ssh', 'h', '--thread', threadId],
      ['attach', ...remote, '--json', '--thread', threadId],
      ['attach', ...remote, '--thread', 'wrong'],
      ['attach', ...remote, '--thread', threadId, '--model', 'x'],
      ['attach', ...remote, '--project', 'wrong', '--task', 'x'],
      ['attach', ...remote, '--project', projectId],
      ['attach', ...remote, '--project', projectId, '--task', 'x', '--command-id', 'bad'],
    ])
      assert.throws(() => parseAttachmentOptions(args))
  })
  it.live('creates with stable receipt ids, sends commands once, refuses approval and disconnects without stopping', () =>
    Effect.gen(function* () {
      const at = fixture()
      at.input.end('hello\n/interrupt now\n/model m\n/agent codex m\n/agent codex\n/allow\n/reject\n/help\n/wrong\n\n/quit\n/stop\n')
      yield* attachedSession(at.api, workspaceId, { projectId, title: 'Work', agentId: 'codex', model: 'm', commandId }, at.io)
      assert.deepStrictEqual(
        at.calls.map((call) => call.method),
        ['CreateTask', 'StartSession', 'Send', 'Send', 'SetModel', 'SwitchAgent', 'SwitchAgent'],
      )
      assert.deepStrictEqual(at.calls[0]?.payload, { commandId, projectId, title: 'Work' })
      assert.deepStrictEqual(at.calls[1]?.payload, { commandId: startCommand(commandId), threadId, agentId: 'codex', model: 'm' })
      assert.include(at.output(), 'can’t answer permissions')
      assert.include(at.output(), commandId)
      assert.isTrue(at.input.destroyed)
      const generated = fixture()
      generated.input.end('/quit\n')
      yield* attachedSession(generated.api, workspaceId, { projectId, title: 'Work', agentId: 'codex' }, generated.io)
      assert.match((generated.calls[0]!.payload as { commandId: string }).commandId, /^cmd_[a-f0-9]{32}$/)
    }),
  )
  it('says an API error by its reason and this release’s words for its code, else by the workspace’s words', () => {
    // A workspace of another release said it its own way: the terminal says what this release says of the code.
    const merged = new ApiError({ reason: 'TaskRefused', message: 'Task merged', code: { _tag: 'TaskRefused', why: 'merged' } })
    assert.strictEqual(attachmentFailure(merged), 'TaskRefused: The task is merged.')
    assert.strictEqual(messageOf(Cause.fail(merged)), 'TaskRefused: The task is merged.')
    const unknown = new ApiError({ reason: 'PollClosed', message: 'That poll is closed.', code: { _tag: 'Unknown' } })
    assert.strictEqual(attachmentFailure(unknown), 'PollClosed: That poll is closed.')
    assert.strictEqual(messageOf(Cause.fail(new ApiError({ reason: 'Rejected', message: 'Try again' }))), 'Rejected: Try again')
  })
  it('says how to join Althar’s work where it has the profile open, rather than its store’s tag', () => {
    const profile = '/Users/ada/Library/Application Support/Althar'
    assert.strictEqual(
      // As the store refuses a second runtime on its file (`DatabaseInUse`, @althar/persistence-sqlite).
      startFailure(Cause.fail({ _tag: 'DatabaseInUse', filename: `${profile}/althar.db` }), profile),
      `Althar is open on this profile. Join its work instead: althar inspect --profile "${profile}" lists its projects, and althar attach --profile "${profile}" joins one. Or use another --profile for a session of its own.`,
    )
    assert.strictEqual(startFailure(Cause.fail(new ApiError({ reason: 'Rejected', message: 'Try again' })), profile), 'Rejected: Try again')
  })
  it.live('joins without starting an agent; /stop alone stops it, EOF only disconnects and command failures stay visible', () =>
    Effect.gen(function* () {
      const at = fixture({ Send: () => Effect.fail(new ApiError({ reason: 'Rejected', message: 'Try again' })) })
      at.input.end('hello\n/stop\n')
      yield* attachedSession(at.api, workspaceId, { threadId }, at.io)
      assert.deepStrictEqual(
        at.calls.map((call) => call.method),
        ['StopSession'],
      )
      assert.include(at.output(), 'Rejected: Try again')
      assert.strictEqual(attachmentFailure(0), 'The attached client failed.')
      assert.strictEqual(attachmentFailure(new Error('x')), 'x')
    }),
  )
  it.live('resnapshots divergent history once and fails a disconnected feed without hanging on stdin', () =>
    Effect.scoped(
      Effect.gen(function* () {
        let watches = 0
        const at = fixture({
          WatchFrom: () => {
            watches++
            return Stream.fail(new ApiError({ reason: 'SnapshotRequired', message: 'restored' }))
          },
        })
        const result = yield* Effect.flip(attachedSession(at.api, workspaceId, { threadId }, at.io))
        assert.strictEqual((result as ApiError).reason, 'SnapshotRequired')
        assert.strictEqual(watches, 2)
        const closed = fixture({ WatchFrom: () => Stream.empty })
        assert.strictEqual(
          ((yield* Effect.flip(attachedSession(closed.api, workspaceId, { threadId }, closed.io))) as ApiError).reason,
          'ConnectionClosed',
        )
        const wrong = fixture({
          GetThread: () =>
            Effect.succeed(
              snapshot({
                positions: {
                  workspaceId: `home_${'9'.repeat(32)}`,
                  logs: [{ log: `home_${'9'.repeat(32)}`, sequence: 0, checkpoint: null }],
                },
              }),
            ),
        })
        assert.strictEqual(
          ((yield* Effect.flip(attachedSession(wrong.api, workspaceId, { threadId }, wrong.io))) as ApiError).reason,
          'HomeMismatch',
        )
      }),
    ),
  )
  it.live('streams cumulative text, refreshes durable changes, and cancels cleanly while input is pending', () =>
    Effect.scoped(
      Effect.gen(function* () {
        let read = 0
        const at = fixture({
          GetThread: () =>
            Effect.sync(() => {
              read++
              return snapshot()
            }),
          WatchFrom: () =>
            Stream.concat(
              Stream.fromIterable([
                {
                  _tag: 'Streaming' as const,
                  threadId,
                  itemId: 'item',
                  sequence: 1,
                  kind: 'agent_message' as const,
                  agentId: 'codex',
                  text: 'hello',
                },
                {
                  _tag: 'Streaming' as const,
                  threadId: 'other',
                  itemId: 'other',
                  sequence: 1,
                  kind: 'agent_message' as const,
                  agentId: 'codex',
                  text: 'hidden',
                },
                {
                  _tag: 'Changed' as const,
                  cursor: 1,
                  log: workspaceId,
                  sequence: 1,
                  checkpoint: 'a'.repeat(32),
                  threadId,
                  projectId: null,
                  aggregateType: 'thread',
                  aggregateId: threadId,
                },
                {
                  _tag: 'Changed' as const,
                  cursor: 2,
                  log: workspaceId,
                  sequence: 2,
                  checkpoint: 'b'.repeat(32),
                  threadId: null,
                  projectId: null,
                  aggregateType: 'other',
                  aggregateId: 'other',
                },
              ]),
              Stream.never,
            ),
        })
        const running = yield* Effect.forkScoped(attachedSession(at.api, workspaceId, { threadId }, at.io))
        yield* until(
          Effect.sync(() => read),
          (count) => count === 2,
        )
        yield* Fiber.interrupt(running)
        assert.include(at.output(), 'hello')
        assert.notInclude(at.output(), 'hidden')
        assert.isTrue(at.input.destroyed)
      }),
    ),
  )
  it.live('watches each log from its own place, and reads the thread again for a log the workspace can’t go on with or that skipped', () =>
    Effect.scoped(
      Effect.gen(function* () {
        let read = 0
        const watched: Array<unknown> = []
        const other = { threadId: null, projectId: null, aggregateType: 'other', aggregateId: 'other' }
        const at = fixture({
          GetThread: () =>
            Effect.sync(() => {
              read++
              return snapshot()
            }),
          WatchFrom: (payload: unknown) => {
            watched.push(payload)
            return Stream.concat(
              Stream.fromIterable([
                // The project's log, read again from its fifth change; then the workspace's next, and one past the one after.
                {
                  _tag: 'SnapshotRequired' as const,
                  log: projectId,
                  why: 'too_old' as const,
                  position: { log: projectId, sequence: 5, checkpoint: '5'.repeat(32) },
                },
                { _tag: 'Changed' as const, cursor: 6, log: workspaceId, sequence: 1, checkpoint: '6'.repeat(32), ...other },
                { _tag: 'Changed' as const, cursor: 8, log: workspaceId, sequence: 3, checkpoint: '8'.repeat(32), ...other },
              ]),
              Stream.never,
            )
          },
        })
        const running = yield* Effect.forkScoped(attachedSession(at.api, workspaceId, { threadId }, at.io))
        yield* until(
          Effect.sync(() => read),
          (count) => count === 3,
        )
        yield* Fiber.interrupt(running)
        assert.deepStrictEqual(watched, [{ positions: snapshot().positions }])
      }),
    ),
  )
  it('handles cumulative text, stale projections, revisions, conversation resets and terminal control bytes', () => {
    const out = attachmentPrinter()
    const stream = (text: string) =>
      out.streaming({ _tag: 'Streaming', threadId, itemId: 'item', sequence: 1, kind: 'agent_message', agentId: 'codex', text })
    assert.strictEqual(stream('hel'), '\nhel')
    assert.strictEqual(stream('hello'), 'lo')
    assert.strictEqual(stream('hel'), '')
    assert.strictEqual(stream('revised'), '\n[revised] revised')
    const item = textItem('revised') as unknown as ThreadSnapshot['items'][number]
    const snap = snapshot({ items: [item] })
    assert.include(out.snapshot(snap), 'No agent is running')
    assert.strictEqual(out.snapshot(snap), '')
    assert.include(out.snapshot({ ...snap, conversationVersion: 2 }), 'Conversation changed')
    assert.strictEqual(terminalText('a\x1b]52;c;secret\x07\r\nb\t\x9bc'), 'a]52;c;secret\nb\tc')
  })
  it('shows tool status, notices, user text and pending questions without replaying them on each refresh', () => {
    const out = attachmentPrinter()
    const snap = snapshot({
      session: { agentName: 'Fixture', state: 'running' } as NonNullable<ThreadSnapshot['session']>,
      items: [
        { id: 'user', kind: 'user_message', content: { text: 'Do it' } },
        { id: 'thought', kind: 'agent_thought', content: { text: 'Thinking' } },
        { id: 'tool', kind: 'tool_call', content: { title: 'git diff', status: 'pending' } },
        { id: 'notice', kind: 'notice', content: { title: 'Waiting', description: 'Details' } },
        { id: 'short-notice', kind: 'notice', content: { title: 'Info', description: null } },
      ] as unknown as ThreadSnapshot['items'],
      attention: [{ id: 'attention', title: 'Deploy?', reason: 'Needs approval' }] as unknown as ThreadSnapshot['attention'],
    })
    const initial = out.snapshot(snap)
    for (const word of [
      'Fixture: running',
      'You: Do it',
      '· Thinking',
      'pending: git diff',
      'Waiting\nDetails',
      'Info',
      'Deploy?',
      'Answer it in the Althar window',
    ])
      assert.include(initial, word)
    assert.strictEqual(out.snapshot(snap), '')
    assert.include(
      out.snapshot({
        ...snap,
        items: [
          { id: 'tool', kind: 'tool_call', content: { title: 'git diff', status: 'completed' } },
        ] as unknown as ThreadSnapshot['items'],
      }),
      'completed: git diff',
    )
    const stream = (id: string, text: string, kind: 'agent_message' | 'agent_thought' = 'agent_message') =>
      out.streaming({ _tag: 'Streaming', threadId, itemId: id, sequence: 1, kind, agentId: 'codex', text })
    assert.include(stream('a', 'one', 'agent_thought'), '· one')
    stream('b', 'two')
    assert.strictEqual(stream('a', 'one more'), '\n[continued]  more')
    assert.include(stream('large', 'x'.repeat(100_000)), 'Item truncated')
    assert.strictEqual(stream('large', 'x'.repeat(200_000)), '')
    for (let i = 0; i < 501; i++) stream(`item-${i}`, String(i))
    assert.include(stream('item-0', '0'), '\n0')
  })
  it('bounds input lines and handles split UTF-8 and output closure with backpressure', async () => {
    const bytes = Buffer.from('one\r\né\nlast')
    const lines: string[] = []
    for await (const line of attachmentLines(Readable.from([bytes.subarray(0, 6), bytes.subarray(6)]))) lines.push(line)
    assert.deepStrictEqual(lines, ['one', 'é', 'last'])
    for (const content of ['x'.repeat(1024 * 1024 + 1), `${'é'.repeat(1024 * 1024)}\n`]) {
      let rejected = false
      try {
        for await (const _line of attachmentLines(Readable.from([Buffer.from(content)]))) {
          /* Consume. */
        }
      } catch {
        rejected = true
      }
      assert.isTrue(rejected)
    }
    let text = ''
    const output = new Writable({
      write: (bytes, _encoding, done) => {
        text += String(bytes)
        done()
      },
    })
    await Effect.runPromise(terminalWrite(output, 'hello'))
    assert.strictEqual(text, 'hello')
    output.destroy()
    assert.include((await Effect.runPromise(Effect.flip(terminalWrite(output, 'ignored')))).message, 'closed')
    const broken = new Writable({ write: (_bytes, _encoding, done) => done(new Error('private output failure')) })
    assert.strictEqual((await Effect.runPromise(Effect.flip(terminalWrite(broken, 'hello')))).message, 'Terminal output closed.')
  })

  it('leaves once what was written has gone out', async () => {
    // An output whose writes go out only when the test says, as a pipe nobody has read yet holds them.
    const waiting: Array<() => void> = []
    const output = new Writable({ write: (_bytes, _encoding, done) => void waiting.push(() => done()) })
    output.write('the last line\n')
    const left: Array<number> = []
    const leaving = exitWhenWritten(1, [output], (code) => void left.push(code))
    await new Promise((resolve) => setTimeout(resolve, 10))
    assert.deepStrictEqual(left, [])
    while (waiting.length > 0) waiting.shift()?.()
    await leaving
    assert.deepStrictEqual(left, [1])
  })
})
