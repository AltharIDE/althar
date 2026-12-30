import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Fiber, Ref, Stream } from 'effect'

import { answerFor, connect, type PermissionOption, type PromptFile, promptBlocks } from '../../src/connection/agentConnection'
import { type Question, type QuestionAnswer, questionContent } from '../../src/connection/questions'
import { AgentRequestFailed, OptionUnavailable, TurnInProgress } from '../../src/failures/errors'
import { changeOf, type SessionEvent } from '../../src/connection/events'
import type { McpCall, ToolNames } from '../../src/servers/mcpCalls'
import type { Classified } from '../../src/failures/failures'
import {
  codexLikeMeanings,
  fakeAgent,
  type FakeAgentOptions,
  HANDED_DOCUMENT,
  recorded,
  SCREENSHOT_PNG,
  scenarios,
  WHY,
} from '../../src/testing'
import { agents } from '../../src/registry/registry'
import { type ContractSubject, type Decide, text, withConnection } from '../contract'

// An agent with no refusal that carries its turn on beyond those it offers, so a refusal of its file edit stops its turn
// and Althar resumes it.
const { carryOn: _carryOn, names: _names, ...stopsWhereOffered } = codexLikeMeanings

const fake: ContractSubject = {
  name: 'fake agent',
  transport: () => ({ _tag: 'InProcess', agent: fakeAgent() }),
  cwd: '/tmp',
  modes: { ask: 'ask', readOnly: 'read-only' },
  permissions: stopsWhereOffered,
  model: { optionId: 'model', switchTo: 'large' },
  prompts: { short: scenarios.hello, long: scenarios.slow, command: scenarios.commandChoices, question: scenarios.questions },
  asks: 'form',
}

const allow: Decide = () => Effect.succeed({ decision: 'allow' })
const reject: Decide = () => Effect.succeed({ decision: 'reject' })

const turn = (prompt: string, decide: Decide = reject, mode = 'ask') =>
  withConnection(
    fake,
    (connection, permissions) =>
      Effect.gen(function* () {
        const session = yield* connection.newSession({ cwd: '/tmp', mode })
        const events = yield* Stream.runCollect(session.prompt(prompt))
        return { events, permissions: yield* Ref.get(permissions), options: yield* session.options, mode: yield* session.mode }
      }),
    decide,
  )

const stopReason = (events: ReadonlyArray<SessionEvent>) => {
  const last = events.at(-1)
  return last?._tag === 'TurnEnded' ? last.stopReason : undefined
}
const tags = (events: ReadonlyArray<SessionEvent>) => events.map((event) => event._tag)
const find = <T extends SessionEvent['_tag']>(events: ReadonlyArray<SessionEvent>, tag: T) =>
  events.filter((event): event is Extract<SessionEvent, { _tag: T }> => event._tag === tag)

describe('AgentConnection', () => {
  // Its last sync failed as hermes-box's stream timed out: the turn had answered, and failed all the same ("couldn't
  // answer"), which asked the lead again for work it had done.
  it.live('ends a turn that answered though its work on its worker couldn’t come back, and says why once', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const connection = yield* connect({
          transport: { _tag: 'InProcess', agent: fakeAgent() },
          onPermission: reject,
          permissions: codexLikeMeanings,
          checkpoint: Effect.fail(
            new AgentRequestFailed({ method: 'workspace/checkpoint', failure: 'transient', message: 'The agent worker lease expired.' }),
          ),
        })
        const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
        const unsent = (events: ReadonlyArray<SessionEvent>) =>
          find(events, 'Notice').filter((notice) => notice.title === 'What the agent did on its worker hasn’t come back yet.')
        const first = yield* Stream.runCollect(session.prompt(scenarios.hello))
        assert.strictEqual(stopReason(first), 'end_turn')
        assert.include(unsent(first)[0]?.description, 'The agent worker lease expired.')
        const second = yield* Stream.runCollect(session.prompt(scenarios.hello))
        assert.strictEqual(stopReason(second), 'end_turn')
        assert.lengthOf(unsent(second), 0)
      }),
    ),
  )

  it.live('asks for command output, what it leaves running and notices, and keeps asking for structured failures', () => {
    let asked: unknown
    let notices: unknown
    const listening: ContractSubject = {
      ...fake,
      transport: () => ({
        _tag: 'InProcess',
        agent: fakeAgent({
          initialized: (capabilities) => {
            asked = capabilities?._meta
            notices = capabilities?.session?.notices
          },
        }),
      }),
    }
    return withConnection(listening, () =>
      Effect.sync(() => {
        assert.deepStrictEqual(asked, {
          jetbrains: { air: { version: 1, capabilities: ['sessionFailure', 'asyncTasks'] } },
          terminal_output_delta: true,
        })
        assert.deepStrictEqual(notices, {})
      }),
    )
  })

  describe('what it leaves running', () => {
    it.live('hears a command Claude Code sent to the background, and nothing else it does there, and stops it', () =>
      withConnection(fake, (connection) =>
        Effect.gen(function* () {
          const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
          const events = yield* Stream.runCollect(session.prompt(scenarios.background))
          // By what its tool call says it does; the call has the command.
          assert.deepInclude(find(events, 'BackgroundStarted')[0], { id: 'bg-1', name: 'Start the dev server', toolCallId: 'serve-1' })
          assert.match(find(events, 'BackgroundOutput')[0]?.outputPath ?? '', /bg-1\.output$/)
          assert.lengthOf(find(events, 'BackgroundStarted'), 1, 'background work that isn’t a command isn’t heard')
          assert.strictEqual(text(events), 'serving')
          // Stopped, it says so between turns; there is then nothing to stop.
          const between = yield* Effect.forkChild(Stream.runCollect(Stream.take(session.events, 1)))
          yield* Effect.sleep('10 millis')
          assert.isTrue(yield* session.stopBackground('bg-1'))
          assert.deepStrictEqual(yield* Fiber.join(between), [{ _tag: 'BackgroundEnded', id: 'bg-1', end: 'stopped' }])
          assert.isFalse(yield* session.stopBackground('bg-1'))
        }),
      ),
    )

    it.live('hears one Codex sends to the background after the turn, by its command, with its output on its tool call', () =>
      withConnection(fake, (connection) =>
        Effect.gen(function* () {
          const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
          const between = yield* Effect.forkChild(Stream.runCollect(Stream.take(session.events, 2)))
          yield* Effect.sleep('10 millis')
          const events = yield* Stream.runCollect(session.prompt(scenarios.backgroundCodex))
          assert.lengthOf(find(events, 'BackgroundStarted'), 0)
          const [started, output] = yield* Fiber.join(between)
          assert.deepStrictEqual(started, { _tag: 'BackgroundStarted', id: 'bg-1', name: 'bun dev', toolCallId: 'serve-1' })
          assert.include(output?._tag === 'ToolCallUpdate' ? output.terminal?.output : '', 'http://localhost:')
        }),
      ),
    )

    it.live('stops what a session left running when the session closes', () => {
      const stopped: Array<string> = []
      const subject: ContractSubject = {
        ...fake,
        transport: () => ({ _tag: 'InProcess', agent: fakeAgent({ stoppedBackground: (id) => stopped.push(id) }) }),
      }
      return withConnection(subject, (connection) =>
        Effect.gen(function* () {
          yield* Effect.scoped(
            Effect.gen(function* () {
              const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
              yield* Stream.runCollect(session.prompt(scenarios.background))
            }),
          )
          assert.deepStrictEqual(stopped, ['bg-1'])
        }),
      )
    })
  })

  it.live('hears what an agent hands back: output in chunks and whole, pictures, links and the files it writes', () =>
    Effect.gen(function* () {
      const { events } = yield* turn(scenarios.handsBack)
      const updates = find(events, 'ToolCallUpdate')
      const chunks = updates.filter((event) => event.toolCallId === 'run-chunks').flatMap((event) => event.terminal?.output ?? [])
      assert.deepStrictEqual(chunks, [' ✓ charges/limit (14)\n', ' ✓ refunds/router (38)\n', ' 52 passed\n'])
      assert.deepStrictEqual(updates.find((event) => event.toolCallId === 'run-whole' && event.status === 'failed')?.terminal, {
        exit: { code: 1, signal: null },
      })
      const words = updates.filter((event) => event.toolCallId === 'run-words').map((event) => event.content)
      assert.deepStrictEqual(words.at(-1), [{ _tag: 'Text', text: ' M src/a.ts\n?? docs/notes.md\n' }])
      const shot = updates.find((event) => event.toolCallId === 'shot')
      assert.strictEqual(shot?.content?.[1]?._tag, 'Image')
      const wrote = find(events, 'ToolCall').find((event) => event.toolCallId === 'write-doc')
      assert.deepStrictEqual(wrote?.content, [
        { _tag: 'Diff', path: join('/tmp', 'docs', 'notes.md'), created: true, change: changeOf(null, HANDED_DOCUMENT.body) },
      ])
      const handed = find(events, 'AgentContent').map((event) => event.content._tag)
      assert.deepStrictEqual(handed, ['Link', 'Image'])
    }),
  )

  it.live('reports the agent and what it advertises', () =>
    withConnection(fake, (connection) =>
      Effect.sync(() => {
        assert.deepStrictEqual(connection.info, {
          name: 'fake-agent',
          version: '0.0.0',
          protocolVersion: 1,
          loadSession: false,
          closeSession: true,
          steering: false,
          mcp: { http: true, sse: false },
          authMethods: [],
          images: true,
          embeddedContext: false,
        })
        assert.isUndefined(connection.process)
      }),
    ),
  )

  it.live('refuses a mode the agent does not offer', () =>
    withConnection(fake, (connection) =>
      Effect.gen(function* () {
        const error = yield* Effect.flip(connection.newSession({ cwd: '/tmp', mode: 'yolo' }))
        assert.instanceOf(error, OptionUnavailable)
        assert.deepStrictEqual((error as OptionUnavailable).available, ['ask', 'read-only', 'bypass'])
      }),
    ),
  )

  it.live('finds the mode option by the id it is given', () =>
    withConnection(fake, (connection) =>
      Effect.gen(function* () {
        const session = yield* connection.newSession({ cwd: '/tmp', mode: 'read-only', modeOptionId: 'mode' })
        assert.strictEqual(yield* session.mode, 'read-only')
        const error = yield* Effect.flip(connection.newSession({ cwd: '/tmp', mode: 'ask', modeOptionId: 'posture' }))
        assert.instanceOf(error, OptionUnavailable)
      }),
    ),
  )

  it.live('refuses an option value the agent does not offer', () =>
    withConnection(fake, (connection) =>
      Effect.gen(function* () {
        const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
        assert.instanceOf(yield* Effect.flip(session.setOption('model', 'huge')), OptionUnavailable)
        assert.instanceOf(yield* Effect.flip(session.setOption('colour', 'blue')), OptionUnavailable)
      }),
    ),
  )

  it.live('reports what the turn used', () =>
    Effect.gen(function* () {
      const { events } = yield* turn(scenarios.hello)
      assert.deepStrictEqual(events.at(-1), {
        _tag: 'TurnEnded',
        stopReason: 'end_turn',
        usage: { inputTokens: 3, outputTokens: 2, totalTokens: 5 },
      })
      assert.strictEqual(text(events), 'Hello')
    }),
  )

  it.live('keeps thoughts apart from the message', () =>
    Effect.gen(function* () {
      const { events } = yield* turn(scenarios.think)
      assert.deepStrictEqual(tags(events), ['AgentThought', 'AgentMessage', 'TurnEnded'])
    }),
  )

  it.live('passes on plans, context usage, notices, its commands and the agent changing its own options', () =>
    Effect.gen(function* () {
      const { events, options } = yield* turn(scenarios.updates)
      // The mode update repeats the mode the session is already in, so it is not passed on.
      assert.deepStrictEqual(tags(events), ['Plan', 'ContextUsage', 'Notice', 'OptionsChanged', 'CommandsSeen', 'TurnEnded'])
      assert.strictEqual(options.find((option) => option.id === 'model')?.currentValue, 'large')
    }),
  )

  it.live('says when the agent changes its own mode', () =>
    Effect.gen(function* () {
      const { events, mode } = yield* turn(scenarios.leaveMode, reject, 'read-only')
      assert.deepStrictEqual(find(events, 'ModeChanged'), [{ _tag: 'ModeChanged', modeId: 'ask', byAgent: true }])
      assert.strictEqual(mode, 'ask')
    }),
  )

  it.live('keeps an update this version does not know, rather than failing', () =>
    Effect.gen(function* () {
      const { events } = yield* turn(scenarios.unknownUpdate)
      assert.strictEqual(text(events), 'after')
      assert.strictEqual(events.at(-1)?._tag, 'TurnEnded')
    }),
  )

  it.live('uses the mode, model, directories and MCP servers it was given', () =>
    withConnection(fake, (connection) =>
      Effect.gen(function* () {
        const session = yield* connection.newSession({
          cwd: '/tmp',
          mode: 'read-only',
          additionalDirectories: ['/tmp/api'],
          mcpServers: [
            { type: 'stdio', name: 'althar', command: 'althar-tools', args: [], env: { ALTHAR_SESSION: 's1' } },
            { type: 'http', name: 'docs', url: 'http://127.0.0.1:9000/mcp', headers: { authorization: 'test' } },
          ],
          meta: { althar: true },
        })
        yield* session.setOption('model', 'large')
        assert.strictEqual(
          text(yield* Stream.runCollect(session.prompt(scenarios.settings))),
          'mode=read-only model=large directories=1 mcp=2',
        )
      }),
    ),
  )

  describe('turns', () => {
    it.live('runs one turn at a time', () =>
      withConnection(fake, (connection) =>
        Effect.gen(function* () {
          const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
          const first = yield* Effect.forkChild(Stream.runCollect(session.prompt(scenarios.slow)))
          yield* Effect.sleep('50 millis')
          const refused = yield* Effect.flip(Stream.runCollect(session.prompt(scenarios.hello)))
          assert.instanceOf(refused, TurnInProgress)
          yield* session.interrupt
          assert.deepStrictEqual((yield* Fiber.join(first)).at(-1), { _tag: 'TurnEnded', stopReason: 'cancelled' })
          assert.strictEqual(text(yield* Stream.runCollect(session.prompt(scenarios.hello))), 'Hello')
        }),
      ),
    )

    it.live('says a turn has started only once it can be interrupted', () =>
      withConnection(fake, (connection) =>
        Effect.gen(function* () {
          const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
          // Stopped the moment it is said to have started, as a spent budget of turns does: the stop reaches it.
          const events = yield* Stream.runCollect(session.prompt(scenarios.slow, [], Effect.ignore(session.interrupt)))
          assert.strictEqual(stopReason(events), 'cancelled')
          assert.strictEqual(text(yield* Stream.runCollect(session.prompt(scenarios.hello))), 'Hello')
        }),
      ),
    )

    it.live('does not say a turn has started when the agent is already in one', () =>
      withConnection(fake, (connection) =>
        Effect.gen(function* () {
          const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
          const first = yield* Effect.forkChild(Stream.runCollect(session.prompt(scenarios.slow)))
          yield* Effect.sleep('50 millis')
          const started = yield* Ref.make(false)
          const refused = yield* Effect.flip(Stream.runCollect(session.prompt(scenarios.hello, [], Ref.set(started, true))))
          assert.instanceOf(refused, TurnInProgress)
          assert.isFalse(yield* Ref.get(started))
          yield* session.interrupt
          yield* Fiber.join(first)
        }),
      ),
    )

    it.live('reads a turn to its end when its stream is stopped early, so the next turn gets only its own events', () =>
      withConnection(fake, (connection) =>
        Effect.gen(function* () {
          const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
          assert.deepStrictEqual(yield* Stream.runCollect(Stream.take(session.prompt(scenarios.hello), 1)), [
            { _tag: 'AgentMessage', text: 'Hel' },
          ])
          yield* Effect.sleep('50 millis')
          const next = yield* Stream.runCollect(session.prompt(scenarios.think))
          assert.deepStrictEqual(tags(next), ['AgentThought', 'AgentMessage', 'TurnEnded'])
        }),
      ),
    )

    it.live('does nothing when interrupted with no turn running', () =>
      withConnection(fake, (connection) =>
        Effect.gen(function* () {
          const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
          yield* session.interrupt
        }),
      ),
    )

    it.live('passes on what the agent says between turns', () =>
      withConnection(fake, (connection) =>
        Effect.gen(function* () {
          const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
          const between = yield* Effect.forkChild(Stream.runCollect(Stream.take(session.events, 1)))
          yield* Effect.sleep('10 millis')
          yield* Stream.runCollect(session.prompt(scenarios.afterTurn))
          assert.deepStrictEqual(tags(yield* Fiber.join(between)), ['CommandsSeen'])
        }),
      ),
    )

    it.live('ends the turn with a failed prompt, so the session can go on', () =>
      withConnection(fake, (connection) =>
        Effect.gen(function* () {
          const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
          const error = yield* Effect.flip(Stream.runCollect(session.prompt(scenarios.usageLimit)))
          assert.instanceOf(error, AgentRequestFailed)
          assert.deepStrictEqual(
            { failure: (error as AgentRequestFailed).failure, resetsAt: (error as AgentRequestFailed).resetsAt },
            { failure: 'usage_limit', resetsAt: '2025-09-28T16:00:00.000Z' },
          )
          assert.strictEqual(text(yield* Stream.runCollect(session.prompt(scenarios.hello))), 'Hello')
        }),
      ),
    )

    it.live('recognises a missing sign-in', () =>
      Effect.gen(function* () {
        const error = yield* Effect.flip(turn(scenarios.auth))
        assert.strictEqual((error as AgentRequestFailed).failure, 'auth_required')
      }),
    )
  })

  describe('permissions', () => {
    it.live('asks Althar, and answers with a one-time option', () =>
      Effect.gen(function* () {
        const allowed = yield* turn(scenarios.tool, allow)
        assert.strictEqual(text(allowed.events), 'chosen=allow-once')
        assert.lengthOf(allowed.permissions, 1)
        assert.deepStrictEqual(
          { ...allowed.permissions[0], options: undefined },
          {
            sessionId: 'fake-1',
            toolCallId: 'call-1',
            title: 'Write hello.txt',
            kind: 'edit',
            rawInput: { path: 'hello.txt' },
            paths: ['hello.txt'],
            options: undefined,
          },
        )
        assert.deepStrictEqual(find(allowed.events, 'PermissionAnswered'), [
          { _tag: 'PermissionAnswered', toolCallId: 'call-1', decision: 'allow', optionId: 'allow-once', scope: 'once', stopsTurn: false },
        ])
        assert.deepStrictEqual(
          allowed.events.flatMap((event) =>
            event._tag === 'ToolCall' || event._tag === 'ToolCallUpdate' ? [[event._tag, event.status]] : [],
          ),
          [
            ['ToolCall', 'pending'],
            ['ToolCallUpdate', 'completed'],
          ],
        )
        const rejected = yield* turn(scenarios.tool, reject)
        assert.strictEqual(text(rejected.events), 'chosen=reject-once')
      }),
    )

    it.live(
      "asks for the person's words sent with the runtime's reminder to report, before it or after, as the fake does what they ask",
      () =>
        Effect.gen(function* () {
          const reminded = yield* turn(
            `Your step isn't done until you call Althar's finish_step tool. Call it now.\n\n${scenarios.tool}`,
            allow,
          )
          assert.strictEqual(text(reminded.events), 'chosen=allow-once')
          // Written as the turn ended, the person's words are queued before the reminder, and come first.
          const first = yield* turn(
            `${scenarios.tool}\n\nYour step isn't done until you call Althar's finish_step tool. Call it now.`,
            allow,
          )
          assert.strictEqual(text(first.events), 'chosen=allow-once')
        }),
    )

    it.live('never allows always: with no one-time allow on offer, the request is cancelled', () =>
      Effect.gen(function* () {
        const { events, permissions } = yield* turn(scenarios.toolAlwaysOnly, allow)
        assert.strictEqual(text(events), 'chosen=cancelled')
        assert.strictEqual(permissions[0]?.kind, 'other')
        assert.isUndefined(permissions[0]?.rawInput)
      }),
    )

    it.live('describes a request that says only its id from the tool call it is about, as Codex asks for an MCP tool', () =>
      Effect.gen(function* () {
        const { events, permissions } = yield* turn(scenarios.bareAsk, allow)
        assert.strictEqual(text(events), 'chosen=allow-once')
        assert.deepStrictEqual(
          { title: permissions[0]?.title, kind: permissions[0]?.kind, rawInput: permissions[0]?.rawInput },
          { title: 'mcp.althar.draft_task', kind: 'execute', rawInput: { title: 'Probe' } },
        )
      }),
    )

    // Whose tool a request asks for is what the agent's bridge says of the call, where its registry entry says it speaks (`names`).
    const asked = (prompt: string, names: ToolNames | undefined, offersTool = (tool: string): boolean => tool === 'report_review') =>
      withConnection(
        { ...fake, offersTool, permissions: { ...stopsWhereOffered, ...(names === undefined ? {} : { names }) } },
        (connection, permissions) =>
          Effect.gen(function* () {
            const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
            const events = yield* Stream.runCollect(session.prompt(prompt))
            const requests = yield* Ref.get(permissions)
            const [request] = requests
            const call = events.find((event) => event._tag === 'ToolCall')
            return {
              request: { title: request?.title, kind: request?.kind, althar: request?.althar, mcp: request?.mcp },
              /** The tool of Althar's own each request was read as asking for, in order. */
              each: requests.map((one) => one.althar),
              read: requests.map(({ mcp, kind, rawInput, paths }) => ({ mcp, kind, rawInput, paths })),
              titles: requests.map((one) => one.title),
              changed: requests.map((one) => one.changed),
              opened: call?._tag === 'ToolCall' ? call.althar : undefined,
              takenBack: events.filter((event) => event._tag === 'ToolCallUpdate' && event.althar === null).length,
              // Whose it is by the time it was asked about: as it began, then as an update takes it back.
              event:
                call?._tag !== 'ToolCall'
                  ? undefined
                  : events.reduce(
                      (whose: { readonly althar: string | undefined; readonly mcp: McpCall | undefined }, event) =>
                        event._tag === 'ToolCallUpdate' && event.althar === null
                          ? { althar: undefined, mcp: event.mcp ?? undefined }
                          : whose,
                      { althar: call.althar, mcp: call.mcp },
                    ),
            }
          }),
        allow,
      )

    it.live(
      "names the Althar tool Claude Code's bridge asks for by the call's _meta and the server its request says, never its title",
      () =>
        Effect.gen(function* () {
          const { request, event } = yield* asked(scenarios.claudeMcpAsk, 'meta')
          assert.deepStrictEqual(
            { request, event },
            {
              request: { title: 'althar: report_review', kind: 'other', althar: 'report_review', mcp: undefined },
              event: { althar: 'report_review', mcp: undefined },
            },
          )
        }),
    )

    it.live("takes a server its request says didn't come from Althar for someone else's", () =>
      Effect.gen(function* () {
        const foreign = yield* asked(scenarios.claudeForeignAsk, 'meta')
        assert.deepStrictEqual(foreign.request, {
          title: 'althar: report_review',
          kind: 'other',
          althar: undefined,
          mcp: { server: 'althar', tool: 'report_review' },
        })
        assert.deepStrictEqual(foreign.event, { althar: undefined, mcp: { server: 'althar', tool: 'report_review' } })
        // And one the request says nothing of: no standing as Althar's own.
        const unsaid = yield* asked(scenarios.claudeUnsaidAsk, 'meta')
        assert.isUndefined(unsaid.request.althar)
        assert.deepStrictEqual(unsaid.request.mcp, { server: 'althar', tool: 'report_review' })
        assert.deepStrictEqual(unsaid.event, { althar: undefined, mcp: { server: 'althar', tool: 'report_review' } })
      }),
    )

    it.live("names the Althar tool Codex's bridge asks for by the call it marked and shaped, though the request says only its id", () =>
      Effect.gen(function* () {
        const { request, event } = yield* asked(scenarios.codexMcpAsk, 'input')
        assert.deepStrictEqual(
          { request, event },
          {
            request: { title: 'althar: report_review', kind: 'execute', althar: 'report_review', mcp: undefined },
            event: { althar: 'report_review', mcp: undefined },
          },
        )
      }),
    )

    it.live("takes nothing for Althar's from what another bridge would have said, nor for an agent whose bridge is not known to say", () =>
      Effect.gen(function* () {
        for (const [prompt, names] of [
          [scenarios.claudeMcpAsk, 'input'],
          [scenarios.claudeMcpAsk, 'own'],
          [scenarios.claudeMcpAsk, 'envelope'],
          [scenarios.claudeMcpAsk, undefined],
          [scenarios.codexMcpAsk, 'meta'],
          [scenarios.codexMcpAsk, 'own'],
          [scenarios.codexMcpAsk, 'envelope'],
          [scenarios.codexMcpAsk, undefined],
          [scenarios.antigravityMcpAsk, 'meta'],
          [scenarios.antigravityMcpAsk, 'input'],
          [scenarios.antigravityMcpAsk, 'own'],
          [scenarios.antigravityMcpAsk, undefined],
        ] as const) {
          const { request, event } = yield* asked(prompt, names)
          assert.isUndefined(request.althar, `${prompt} ${names}`)
          assert.isUndefined(event?.althar, `${prompt} ${names}`)
        }
      }),
    )

    it.live(
      "takes nothing for Althar's from a title and an input that only read like one of its tools, whichever way the bridge speaks",
      () =>
        Effect.gen(function* () {
          for (const names of ['meta', 'input', 'own', 'envelope', undefined] as const) {
            const { request, event } = yield* asked(scenarios.lookalikeAsk, names)
            assert.deepStrictEqual(
              request,
              // The rules hold it as they would anyone's call of that name; the thread says nothing of it.
              {
                title: 'mcp__althar__report_review',
                kind: 'other',
                althar: undefined,
                mcp: { server: 'althar', tool: 'report_review' },
              },
              String(names),
            )
            assert.deepStrictEqual(event, { althar: undefined, mcp: undefined }, String(names))
          }
        }),
    )

    it.live("names the Althar tool Antigravity's bridge asks for, and none where its title and _meta disagree", () =>
      Effect.gen(function* () {
        const names = agents.antigravity.permissions.names
        const { request, event } = yield* asked(scenarios.antigravityMcpAsk, names)
        assert.deepStrictEqual(
          { request, event },
          {
            request: { title: 'althar_report_review', kind: 'other', althar: 'report_review', mcp: undefined },
            event: { althar: 'report_review', mcp: undefined },
          },
        )
        const mismatch = yield* asked(scenarios.antigravityMismatchAsk, names)
        assert.isUndefined(mismatch.request.althar)
        assert.isUndefined(mismatch.event?.althar)
      }),
    )

    it.live("takes no tool for Althar's that it didn't offer the session, whatever the bridge names", () =>
      Effect.gen(function* () {
        for (const [prompt, names] of [
          [scenarios.claudeMcpAsk, 'meta'],
          [scenarios.codexMcpAsk, 'input'],
          [scenarios.antigravityMcpAsk, 'envelope'],
        ] as const) {
          const { request, event } = yield* asked(prompt, names, () => false)
          assert.isUndefined(request.althar, prompt)
          assert.isUndefined(event?.althar, prompt)
        }
      }),
    )

    it.live("takes back a call's label where an update named another server before its request", () =>
      Effect.gen(function* () {
        const mcp = { server: 'notes', tool: 'add' }
        const { request, event, opened, takenBack } = yield* asked(scenarios.claudeRenamedAsk, 'meta')
        assert.strictEqual(opened, 'report_review')
        assert.isUndefined(request.althar)
        assert.deepStrictEqual(request.mcp, mcp)
        assert.strictEqual(takenBack, 1)
        assert.deepStrictEqual(event, { althar: undefined, mcp })
      }),
    )

    it.live("takes no request for Althar's whose own words disagree with the call it follows", () =>
      Effect.gen(function* () {
        const { request, event, opened, takenBack } = yield* asked(scenarios.antigravityRetitledAsk, 'envelope')
        assert.strictEqual(opened, 'report_review')
        assert.isUndefined(request.althar)
        assert.strictEqual(takenBack, 1)
        assert.isUndefined(event?.althar)
      }),
    )

    it.live("takes a request that says only its call's id for none of Althar's where an update contradicted how the call began", () =>
      Effect.gen(function* () {
        const { request, event, opened, takenBack } = yield* asked(scenarios.antigravityRetitledThenBareAsk, 'envelope')
        assert.strictEqual(opened, 'report_review')
        assert.isUndefined(request.althar)
        assert.strictEqual(takenBack, 1)
        assert.isUndefined(event?.althar)
      }),
    )

    it.live("takes no request for Althar's once anything said of the call has disagreed, for as long as it runs", () =>
      Effect.gen(function* () {
        const read: Array<readonly [string, ReadonlyArray<string | undefined>]> = []
        const cases = [
          // An update that names another tool whole, and a request that says only the call's id.
          [scenarios.antigravityRenamedThenBareAsk, 'envelope', [undefined]],
          // A request that disagrees, and another that says only the call's id.
          [scenarios.antigravityRetitledAskThenBareAsk, 'envelope', [undefined, undefined]],
          // An opening that disagrees with itself, and an update that doesn't.
          [scenarios.antigravityMismatchThenNamedAsk, 'envelope', [undefined]],
          // A request whose server didn't come from Althar, and another that says it did.
          [scenarios.claudeForeignThenOwnAsk, 'meta', [undefined, undefined]],
          // Nothing disagrees: asked about twice, it is Althar's both times.
          [scenarios.codexMcpAskTwice, 'input', ['report_review', 'report_review']],
        ] as const
        for (const [prompt, names] of cases) read.push([prompt, (yield* asked(prompt, names)).each])
        assert.deepStrictEqual(
          read,
          cases.map(([prompt, , each]) => [prompt, [...each]]),
        )
      }),
    )

    it.live('reads no call by the tool it began as once its request or an update says it is a command', () =>
      Effect.gen(function* () {
        for (const prompt of [scenarios.codexMcpThenCommandAsk, scenarios.codexMcpThenCommandBareAsk]) {
          const { read } = yield* asked(prompt, 'input')
          // Asked about again by its id alone, it is still what it last said.
          const command = {
            mcp: undefined,
            kind: 'execute' as const,
            rawInput: { command: 'git push --force origin main' },
            paths: ['inert.txt'],
          }
          assert.deepStrictEqual(read, [command, command], prompt)
        }
      }),
    )

    it.live('says a call changed once anything said of it is about something else, and reads it by what it said last', () =>
      Effect.gen(function* () {
        const command = (rawInput?: unknown) => ({ mcp: undefined, kind: 'execute' as const, rawInput, paths: ['inert.txt'] })
        const merge = { mcp: { server: 'github', tool: 'merge_pull_request' }, kind: 'other' as const, rawInput: undefined, paths: [] }
        for (const [prompt, names, title, last] of [
          [scenarios.codexMcpThenTitledAsk, 'input', 'git push --force origin main', command()],
          [scenarios.codexMcpThenTitledBareAsk, 'input', 'git push --force origin main', command()],
          [scenarios.codexMergeThenTitledAsk, 'input', 'echo inert', command()],
          // Another tool in between is lost from what it says last, never that it changed.
          [scenarios.codexListThenMergeThenTitledAsk, 'input', 'echo inert', { ...command(), kind: 'other' as const, paths: [] }],
          // An agent whose bridge names its tools nowhere Althar knows: its calls are read by their input and title alone.
          [scenarios.unmarkedListThenMergeAsk, undefined, 'mcp__github__merge_pull_request', merge],
        ] as const) {
          const { read, titles, changed } = yield* asked(prompt, names)
          assert.deepStrictEqual(read, [last, last], prompt)
          assert.deepStrictEqual(titles, [title, title], prompt)
          assert.deepStrictEqual(changed, [true, true], prompt)
        }
      }),
    )

    it.live('asks again by the id alone as it asked, where something else was said by an input or by the server alone', () =>
      Effect.gen(function* () {
        for (const [prompt, names, mcp] of [
          [scenarios.titledThenOtherInputAsk, undefined, { server: 'github', tool: 'get_file' }],
          [scenarios.claudeServerChangedAsk, 'meta', { server: 'github', tool: 'list' }],
          [scenarios.titledThenCommandInputAsk, undefined, undefined],
          [scenarios.antigravityThenCommandInputAsk, 'envelope', undefined],
        ] as const) {
          const { read, changed, each } = yield* asked(prompt, names)
          assert.deepStrictEqual(each, [undefined, undefined], prompt)
          assert.deepStrictEqual(
            read.map((one) => one.mcp),
            [mcp, mcp],
            prompt,
          )
          assert.deepStrictEqual(changed, [true, true], prompt)
        }
      }),
    )

    it.live('refuses a request still being decided once its call is said to be something else, and never one only said more of', () =>
      Effect.gen(function* () {
        const held = (prompt: string, names?: ToolNames) =>
          Effect.gen(function* () {
            const answered = yield* Deferred.make<void>()
            const dropped = yield* Ref.make(0)
            let asks = 0
            // The first is held until what follows it has been read, then allowed, as a person slow to answer would.
            const decide: Decide = () =>
              Effect.suspend(() =>
                (asks += 1) === 1
                  ? Deferred.await(answered).pipe(
                      Effect.as({ decision: 'allow' as const }),
                      Effect.onInterrupt(() => Ref.update(dropped, (count) => count + 1)),
                    )
                  : Effect.succeed({ decision: 'allow' as const }),
              )
            return yield* withConnection(
              names === undefined ? fake : { ...fake, permissions: { ...stopsWhereOffered, names } },
              (connection, permissions) =>
                Effect.gen(function* () {
                  const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
                  const events = yield* session.prompt(prompt).pipe(
                    Stream.tap((event) =>
                      event._tag === 'ToolCallUpdate' && (event.status !== 'completed' || prompt === scenarios.heldThenEndedThenAnother)
                        ? Deferred.succeed(answered, undefined)
                        : Effect.void,
                    ),
                    Stream.runCollect,
                  )
                  return {
                    decisions: find(events, 'PermissionAnswered').map((event) => event.decision),
                    said: text(events),
                    dropped: yield* Ref.get(dropped),
                    changed: (yield* Ref.get(permissions)).map((one) => one.changed),
                    inputs: (yield* Ref.get(permissions)).map((one) => one.rawInput),
                    paths: (yield* Ref.get(permissions)).map((one) => one.paths),
                    named: (yield* Ref.get(permissions)).map((one) => one.named),
                    saidMore: (yield* Ref.get(permissions)).map((one) => one.saidMore),
                    saidAs: (yield* Ref.get(permissions)).map((one) => one.saidAs?.map(({ words }) => words)),
                    servers: (yield* Ref.get(permissions)).map(({ mcp, serverFrom }) => [mcp?.server, mcp?.tool, serverFrom]),
                  }
                }),
              decide,
            )
          })
        // A part of the input, sent late, leaves the request as it was asked, and so its retry; a request of its own doesn't.
        const whole = { page: 1, dry_run: true }
        const late = yield* held(scenarios.claudeLatePartAsk, 'meta')
        assert.deepStrictEqual([late.decisions, late.dropped, late.changed], [['allow', 'allow'], 0, [undefined, undefined]])
        assert.deepStrictEqual(late.inputs, [whole, whole])
        const fewer = yield* held(scenarios.claudeFewerAsk, 'meta')
        assert.deepStrictEqual([fewer.decisions.toSorted(), fewer.dropped], [['allow', 'reject'], 1])
        assert.deepStrictEqual(fewer.inputs, [whole, { page: 1 }])
        // However many, on a call that contradicts itself too: none of them is another input it was given.
        const parts = yield* held(scenarios.claudeChangedLatePartsAsk, 'meta')
        assert.deepStrictEqual([parts.decisions, parts.dropped, parts.changed], [['allow', 'allow'], 0, [true, true]])
        assert.deepStrictEqual(parts.saidMore, [undefined, undefined])
        assert.strictEqual(new Set(parts.named).size, 1)
        const more = yield* held(scenarios.heldThenMore)
        assert.deepStrictEqual([more.decisions, more.dropped, more.changed], [['allow'], 0, [undefined]])
        assert.include(more.said, 'chosen=allow-once,none')
        // Ended while it waited, and answered: nothing of it is kept, so another call begun by its id is judged by its own words.
        const ended = yield* held(scenarios.heldThenEndedThenAnother)
        assert.deepStrictEqual([ended.decisions, ended.dropped, ended.changed], [['allow', 'allow'], 0, [undefined, undefined]])
        assert.deepStrictEqual(ended.inputs, [{ page: 1 }, undefined])
        for (const [prompt, changed] of [
          [scenarios.heldThenChanged, [undefined, true]],
          [scenarios.heldChangedThenChanged, [true, true]],
          [scenarios.heldThenThirdName, [true, true]],
          // Ended, and its id begun again: another call, judged by its own words alone.
          [scenarios.heldThenEndedAndChanged, [undefined, undefined]],
          [scenarios.heldThenEndedAndReopened, [undefined, undefined]],
          [scenarios.heldThenAskedAnew, [undefined, true]],
          // The same call still, only not what was asked about: asked again, by the rules, as what it is now.
          [scenarios.heldThenOtherArgument, [undefined, undefined]],
          [scenarios.heldThenOtherPath, [undefined, undefined]],
          // So with one its bridge only marks as a server's, whichever tool that is.
          [scenarios.markedHeldThenOtherArgument, [undefined, undefined]],
          [scenarios.markedHeldThenOtherPath, [undefined, undefined]],
          [scenarios.markedHeldThenOtherKind, [undefined, undefined]],
        ] as const) {
          const met = yield* held(prompt)
          assert.deepStrictEqual([met.decisions.toSorted(), met.dropped, met.changed], [['allow', 'reject'], 1, [...changed]], prompt)
          assert.match(met.said, /chosen=(?!allow|withdrawn)[\w-]+,allow-once/, prompt)
          // What it was named by is part of the request, where that changed, so an answer to one is none to the other.
          if (prompt === scenarios.heldThenThirdName) {
            assert.strictEqual(new Set(met.named).size, 2)
            assert.includeMembers([...(met.saidAs[1] ?? [])], ['notes: list', 'notes: update', 'notes: remove'])
          }
          assert.deepStrictEqual(
            met.named.map((one) => one !== undefined),
            changed.map((one) => one === true),
            prompt,
          )
          if (prompt === scenarios.heldThenEndedAndReopened)
            assert.deepStrictEqual(
              [met.inputs, met.paths],
              [
                [{ page: 1 }, undefined],
                [['/tmp/one.md'], []],
              ],
            )
          if (prompt === scenarios.heldThenOtherPath) assert.deepStrictEqual(met.paths, [['/tmp/one.md'], ['/tmp/two.md']])
          if (prompt === scenarios.heldThenOtherArgument) assert.deepStrictEqual(met.inputs, [{ page: 1 }, { page: 2 }])
        }
        // The server said late, which nothing said before disagrees with: another tool of another server, or one of the same name.
        for (const [prompt, now] of [
          [scenarios.claudeHeldThenParted, ['notes__list', 'merge_pull_request', 'project']],
          [scenarios.claudeHeldThenSourced, ['notes', 'list__merge_pull_request', 'project']],
        ] as const) {
          const met = yield* held(prompt, 'meta')
          assert.deepStrictEqual([met.decisions.toSorted(), met.dropped], [['allow', 'reject'], 1], prompt)
          assert.deepStrictEqual(met.servers, [['notes', 'list__merge_pull_request', undefined], [...now]], prompt)
        }
      }),
    )

    it.live("never labels a call Althar's whose opening says its server came from somewhere else, though nothing asks permission", () =>
      Effect.gen(function* () {
        const { opened, takenBack, event } = yield* asked(scenarios.claudeForeignUnasked, 'meta')
        assert.isDefined(event)
        assert.isUndefined(opened)
        assert.strictEqual(takenBack, 0)
      }),
    )

    it.live('says no call changed that every bridge names the same throughout', () =>
      Effect.gen(function* () {
        for (const [prompt, names] of [
          [scenarios.claudeMcpAsk, 'meta'],
          [scenarios.claudeServerAsk, 'meta'],
          [scenarios.codexMcpAskTwice, 'input'],
          [scenarios.antigravityMcpAsk, 'envelope'],
          [scenarios.titledMcpAsk, undefined],
          [`${scenarios.run}git status`, undefined],
        ] as const) {
          const { changed } = yield* asked(prompt, names)
          assert.isNotEmpty(changed, prompt)
          assert.isTrue(
            changed.every((one) => one === undefined),
            prompt,
          )
        }
      }),
    )

    it.live("takes back a call's label as an update disagrees, before it ends, though nothing asks permission", () =>
      Effect.gen(function* () {
        const said = (prompt: string) =>
          withConnection(
            { ...fake, offersTool: () => true, permissions: { ...stopsWhereOffered, names: 'input' } },
            (connection) =>
              Effect.gen(function* () {
                const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
                const events = yield* Stream.runCollect(session.prompt(prompt))
                return events.flatMap((event) =>
                  event._tag === 'ToolCall' || event._tag === 'ToolCallUpdate'
                    ? [event.althar === undefined ? (event.status ?? '') : `label ${event.althar}`]
                    : [],
                )
              }),
            allow,
          )
        assert.deepStrictEqual(yield* said(scenarios.codexRenamedUnasked), [
          'label report_review',
          'label null',
          'in_progress',
          'completed',
        ])
        assert.deepStrictEqual(yield* said(scenarios.codexRenamedAsItEnds), ['label report_review', 'label null', 'completed'])
        assert.deepStrictEqual(yield* said(scenarios.codexMcpUnasked), ['label report_review', 'completed'])
      }),
    )

    it.live("says a call to someone else's server by the server's own name, as Claude Code's request gives it", () =>
      Effect.gen(function* () {
        const { request } = yield* asked(scenarios.claudeServerAsk, 'meta')
        assert.isUndefined(request.althar)
        assert.deepStrictEqual(request.mcp, { server: 'git.hub', tool: 'merge_pull_request' })
      }),
    )

    it.live(
      "reads a call to someone else's server by its title where the bridge names none, for the rules to hold it to what it does",
      () =>
        Effect.gen(function* () {
          const mcp = { server: 'github', tool: 'merge_pull_request' }
          for (const names of [undefined, 'meta', 'input', 'own', 'envelope'] as const) {
            const { request, event } = yield* asked(scenarios.titledMcpAsk, names)
            assert.deepStrictEqual(
              request,
              { title: 'mcp__github__merge_pull_request', kind: 'other', althar: undefined, mcp },
              String(names),
            )
            assert.deepStrictEqual(event, { althar: undefined, mcp }, String(names))
          }
        }),
    )

    it.live('runs the command it is given, asking first, as a tool call of its own each time', () =>
      withConnection(
        fake,
        (connection, permissions) =>
          Effect.gen(function* () {
            const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
            const first = yield* Stream.runCollect(session.prompt(`${scenarios.run}git status --short`))
            yield* Stream.runCollect(session.prompt(`${scenarios.run}git status`))
            assert.strictEqual(text(first), 'chosen=allow_once')
            assert.deepStrictEqual(
              (yield* Ref.get(permissions)).map((request) => [request.toolCallId, request.kind, request.rawInput]),
              [
                ['run-1', 'execute', { command: 'git status --short' }],
                ['run-2', 'execute', { command: 'git status' }],
              ],
            )
          }),
        allow,
      ),
    )

    it.live('runs several commands at once, each asking as a tool call of its own, and says what was chosen for each', () =>
      withConnection(
        fake,
        (connection, permissions) =>
          Effect.gen(function* () {
            const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
            const events = yield* Stream.runCollect(session.prompt(`${scenarios.runEach}make deploy; ./deploy.sh`))
            assert.strictEqual(text(events), 'chosen=allow_once,allow_once')
            assert.deepStrictEqual(
              (yield* Ref.get(permissions)).map((request) => [request.toolCallId, request.rawInput]),
              [
                ['run-1', { command: 'make deploy' }],
                ['run-2', { command: './deploy.sh' }],
              ],
            )
          }),
        allow,
      ),
    )

    it.live("picks the rejection that carries on, by the agent's option meanings", () =>
      Effect.gen(function* () {
        const { events } = yield* turn(scenarios.commandChoices, reject)
        assert.strictEqual(text(events), 'chosen=decline')
        assert.strictEqual(stopReason(events), 'end_turn')
      }),
    )

    it.live('resumes a turn a rejection stopped, telling the agent why', () =>
      Effect.gen(function* () {
        const { events } = yield* turn(scenarios.fileEdit, () =>
          Effect.succeed({ decision: 'reject', reason: 'edits wait for review', decidedBy: 'rules' }),
        )
        assert.deepStrictEqual(tags(events), [
          'ToolCall',
          'PermissionAnswered',
          'ToolCallUpdate',
          'AgentMessage',
          'Resumed',
          'AgentMessage',
          'TurnEnded',
        ])
        assert.deepStrictEqual(find(events, 'PermissionAnswered')[0], {
          _tag: 'PermissionAnswered',
          toolCallId: 'call-2',
          decision: 'reject',
          optionId: 'cancel',
          scope: 'once',
          stopsTurn: true,
        })
        assert.strictEqual(
          find(events, 'Resumed')[0]?.reason,
          "Althar's rules refused this (Edit app.ts): edits wait for review. Carry on without it.",
        )
        assert.strictEqual(text(events), 'chosen=cancelcarrying on without it')
        assert.strictEqual(stopReason(events), 'end_turn')
      }),
    )

    // On 9 Dec Codex offered only its `cancel` for a reviewer's `sed`; taking it ended the review, said to be the person's.
    it.live('refuses with the refusal its entry says carries the turn on, where the agent offers only one that stops it', () =>
      withConnection(
        { ...fake, permissions: codexLikeMeanings },
        (connection) =>
          Effect.gen(function* () {
            const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
            const events = yield* Stream.runCollect(session.prompt(scenarios.fileEdit))
            assert.deepInclude(find(events, 'PermissionAnswered')[0], { optionId: 'decline', stopsTurn: false })
            // The agent carried on itself: nothing ended its turn, so Althar never had to start it again.
            assert.lengthOf(find(events, 'Resumed'), 0)
            assert.strictEqual(text(events), 'chosen=decline')
            assert.strictEqual(stopReason(events), 'end_turn')
          }),
        () => Effect.succeed({ decision: 'reject', reason: 'not now' }),
      ),
    )

    for (const scenario of [scenarios.commandChoices, scenarios.fileEdit])
      it.live(`says a rule's refusal as Althar's, with its reason, even when refusal carries on: ${scenario}`, () =>
        Effect.gen(function* () {
          const { events } = yield* turn(scenario, () =>
            Effect.succeed({ decision: 'reject', reason: 'Force pushes are never allowed in this project.', decidedBy: 'rules' }),
          )
          assert.lengthOf(find(events, 'Resumed'), 1)
          const said = find(events, 'Resumed')[0]?.reason ?? ''
          assert.include(said, "Althar's rules refused this")
          assert.include(said, 'Force pushes are never allowed in this project.')
          assert.notInclude(said, 'declined')
          assert.strictEqual(stopReason(events), 'end_turn')
        }),
      )

    it.live('says the person declined only for a decline on a card that stopped the turn', () =>
      Effect.gen(function* () {
        const { events } = yield* turn(scenarios.fileEdit, () => Effect.succeed({ decision: 'reject', reason: 'not now' }))
        assert.strictEqual(find(events, 'Resumed')[0]?.reason, 'The person declined Edit app.ts: not now. Carry on without it.')
      }),
    )

    it.live('does not explain a person who declined where the provider carries on', () =>
      Effect.gen(function* () {
        const { events } = yield* turn(scenarios.commandChoices, () => Effect.succeed({ decision: 'reject', reason: 'not now' }))
        assert.lengthOf(find(events, 'Resumed'), 0)
      }),
    )

    for (const scenario of [scenarios.commandChoices, scenarios.fileEdit])
      it.live(`delivers the coordinator's reason even when refusal carries on: ${scenario}`, () =>
        Effect.gen(function* () {
          const { events } = yield* turn(scenario, () =>
            Effect.succeed({
              decision: 'reject',
              reason: 'This is outside the requested task.',
              decidedBy: 'coordinator',
            }),
          )
          assert.lengthOf(find(events, 'Resumed'), 1)
          assert.include(find(events, 'Resumed')[0]?.reason ?? '', 'not allowed by the coordinator: This is outside the requested task.')
          assert.include(text(events), 'carrying on without it')
          assert.strictEqual(stopReason(events), 'end_turn')
        }),
      )

    it.live('says a refusal in the refused call itself where the agent reads it there, with no turn after (ADR-071)', () =>
      withConnection(
        { ...fake, permissions: { ...codexLikeMeanings, reasonInBand: true } },
        (connection) =>
          Effect.gen(function* () {
            const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
            const events = yield* Stream.runCollect(session.prompt(scenarios.commandChoices))
            assert.lengthOf(find(events, 'Resumed'), 0)
            assert.strictEqual(
              text(events),
              "chosen=decline told=Althar's rules refused this (Run make deploy): It would write outside the task's worktree. Carry on without it.",
            )
            assert.strictEqual(stopReason(events), 'end_turn')
          }),
        () => Effect.succeed({ decision: 'reject', reason: "It would write outside the task's worktree.", decidedBy: 'rules' }),
      ),
    )

    /** Two turns of a session that explains refusals with its next prompt, as the coordinator's does. */
    const twoTurns = (first: string, decide: Decide) =>
      withConnection(
        fake,
        (connection) =>
          Effect.gen(function* () {
            const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask', refusals: 'withNext' })
            const one = yield* Stream.runCollect(session.prompt(first))
            const two = yield* Stream.runCollect(session.prompt('what next?'))
            return { one, two }
          }),
        decide,
      )
    const rules: Decide = () => Effect.succeed({ decision: 'reject', reason: 'edits wait for review', decidedBy: 'rules' })

    it.live('starts no turn for a refusal the agent carried on past, and drops it, where refusals go with the next prompt', () =>
      Effect.gen(function* () {
        const { one, two } = yield* twoTurns(scenarios.commandChoices, rules)
        assert.lengthOf(find(one, 'Resumed'), 0)
        assert.deepStrictEqual(find(one, 'AgentMessage').length, 1)
        assert.strictEqual(stopReason(one), 'end_turn')
        assert.strictEqual(text(two), 'echo: what next?')
      }),
    )

    it.live('starts no turn for a refusal that stopped the turn, and says it before the next prompt', () =>
      Effect.gen(function* () {
        const { one, two } = yield* twoTurns(scenarios.fileEdit, rules)
        assert.lengthOf(find(one, 'Resumed'), 0)
        assert.deepStrictEqual(tags(one), ['ToolCall', 'PermissionAnswered', 'ToolCallUpdate', 'AgentMessage', 'TurnEnded'])
        assert.strictEqual(
          text(two),
          "echo: (From Althar, about your last turn: Althar's rules refused this (Edit app.ts): edits wait for review. Carry on without it.)\n\nwhat next?",
        )
      }),
    )

    it.live('asks an agent once more when a refusal ended its turn without a word, where refusals go with the next prompt', () =>
      Effect.gen(function* () {
        const { one, two } = yield* twoTurns(scenarios.silentAfterRefusal, rules)
        assert.lengthOf(find(one, 'Resumed'), 1)
        assert.strictEqual(text(one), 'carrying on without it')
        assert.lengthOf(find(one, 'Notice'), 0)
        assert.strictEqual(stopReason(one), 'end_turn')
        assert.strictEqual(text(two), 'echo: what next?')
      }),
    )

    it.live('carries on after a silent normal turn ending as well as a cancellation', () =>
      Effect.gen(function* () {
        const { one, two } = yield* twoTurns(scenarios.silentEndTurn, rules)
        assert.lengthOf(find(one, 'Resumed'), 1)
        assert.strictEqual(text(one), 'carrying on without it')
        assert.strictEqual(text(two), 'echo: what next?')
      }),
    )

    it.live('puts a notice in the turn when the agent still says nothing after a refusal and the asks run out', () =>
      Effect.gen(function* () {
        const { one, two } = yield* twoTurns(scenarios.silentForever, rules)
        assert.lengthOf(find(one, 'Resumed'), 3)
        assert.lengthOf(find(one, 'AgentMessage'), 0)
        assert.lengthOf(find(one, 'Notice'), 1)
        assert.include(find(one, 'Notice')[0]?.description ?? '', 'edits wait for review')
        assert.strictEqual(stopReason(one), 'cancelled')
        // The turn after it is a turn like any other.
        assert.strictEqual(text(two), 'echo: what next?')
      }),
    )

    it.live('puts a notice in the turn when the agent, asked to carry on after a refusal, ends normally with nothing said', () =>
      Effect.gen(function* () {
        const { one, two } = yield* twoTurns(scenarios.silentThenEnds, rules)
        assert.lengthOf(find(one, 'Resumed'), 1)
        assert.lengthOf(find(one, 'AgentMessage'), 0)
        assert.lengthOf(find(one, 'Notice'), 1)
        assert.include(find(one, 'Notice')[0]?.description ?? '', 'edits wait for review')
        assert.strictEqual(stopReason(one), 'end_turn')
        assert.strictEqual(text(two), 'echo: what next?')
      }),
    )

    it.live('carries nothing to the next prompt after the person cancels, where refusals go with it', () =>
      withConnection(
        fake,
        (connection) =>
          Effect.gen(function* () {
            const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask', refusals: 'withNext' })
            const events: Array<SessionEvent> = []
            const pending = yield* Effect.forkChild(
              Stream.runForEach(session.prompt(scenarios.deniedThenWait), (event) =>
                Effect.sync(() => {
                  events.push(event)
                }),
              ),
            )
            while (!events.some((event) => event._tag === 'AgentMessage' && event.text === 'chosen=decline'))
              yield* Effect.sleep('5 millis')
            yield* session.interrupt
            yield* Fiber.join(pending)
            assert.strictEqual(text(yield* Stream.runCollect(session.prompt('what next?'))), 'echo: what next?')
          }),
        () => Effect.succeed({ decision: 'reject', reason: 'Outside the task.', decidedBy: 'coordinator' }),
      ),
    )

    it.live('stops resuming an agent that keeps asking', () =>
      Effect.gen(function* () {
        const { events } = yield* turn(scenarios.stubborn, reject)
        assert.lengthOf(find(events, 'PermissionAnswered'), 4)
        assert.lengthOf(find(events, 'Resumed'), 3)
        assert.strictEqual(stopReason(events), 'cancelled')
      }),
    )

    it.live('does not deliver pending coordinator feedback after the person cancels', () =>
      withConnection(
        fake,
        (connection) =>
          Effect.gen(function* () {
            const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
            const events: Array<SessionEvent> = []
            const pending = yield* Effect.forkChild(
              Stream.runForEach(session.prompt(scenarios.deniedThenWait), (event) =>
                Effect.sync(() => {
                  events.push(event)
                }),
              ),
            )
            while (!events.some((event) => event._tag === 'AgentMessage' && event.text === 'chosen=decline'))
              yield* Effect.sleep('5 millis')
            yield* session.interrupt
            yield* Fiber.join(pending)
            assert.lengthOf(find(events, 'Resumed'), 0)
            assert.strictEqual(stopReason(events), 'cancelled')
          }),
        () => Effect.succeed({ decision: 'reject', reason: 'Outside the task.', decidedBy: 'coordinator' }),
      ),
    )

    it.live('answers a waiting request itself when it cancels the turn', () =>
      Effect.gen(function* () {
        const subject: ContractSubject = { ...fake, transport: () => ({ _tag: 'InProcess', agent: fakeAgent({ keepsRequests: true }) }) }
        const events = yield* withConnection(
          subject,
          (connection, permissions) =>
            Effect.gen(function* () {
              const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
              const running = yield* Effect.forkChild(Stream.runCollect(session.prompt(scenarios.commandChoices)))
              while ((yield* Ref.get(permissions)).length === 0) yield* Effect.sleep('5 millis')
              yield* session.interrupt
              return yield* Fiber.join(running)
            }),
          () => Effect.never,
        )
        assert.deepStrictEqual(find(events, 'PermissionWithdrawn'), [{ _tag: 'PermissionWithdrawn', toolCallId: 'call-2' }])
        assert.strictEqual(text(events), 'chosen=cancelled')
        assert.strictEqual(stopReason(events), 'cancelled')
      }),
    )

    it.live('rejects when the decision fails', () =>
      Effect.gen(function* () {
        const { events } = yield* turn(scenarios.tool, () => Effect.die('the rules could not be read'))
        assert.strictEqual(find(events, 'PermissionAnswered')[0]?.decision, 'reject')
        assert.strictEqual(text(events), 'chosen=reject-once')
      }),
    )
  })

  describe('questions', () => {
    const ask = (onQuestion?: (question: Question) => Effect.Effect<QuestionAnswer>, scenario: string = scenarios.question) =>
      Effect.scoped(
        Effect.gen(function* () {
          const connection = yield* connect({
            transport: { _tag: 'InProcess', agent: fakeAgent() },
            onPermission: reject,
            ...(onQuestion === undefined ? {} : { onQuestion }),
          })
          const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
          return text(yield* Stream.runCollect(session.prompt(scenario)))
        }),
      )

    it.live('passes a question to the person, and their answer back', () =>
      Effect.gen(function* () {
        const seen: Array<Question> = []
        const answered = yield* ask(() => Effect.succeed({ action: 'accept', content: { database: 'sqlite' } }))
        assert.strictEqual(answered, 'answer={"database":"sqlite"}')
        const declined = yield* ask((question) => Effect.sync(() => seen.push(question)).pipe(Effect.as({ action: 'decline' as const })))
        assert.strictEqual(declined, 'answer=decline')
        assert.deepStrictEqual(seen, [
          {
            sessionId: 'fake-1',
            message: 'Which database?',
            fields: [
              {
                id: 'database',
                question: 'Which database?',
                type: 'choice',
                options: [
                  { value: 'postgres', label: 'postgres' },
                  { value: 'sqlite', label: 'sqlite' },
                ],
                multiple: false,
                required: true,
              },
            ],
          },
        ])
      }),
    )

    it.live("reads Claude Code's questions, with the tool call they stand for, and answers them in its fields", () =>
      Effect.gen(function* () {
        const seen: Array<Question> = []
        const answered = yield* ask(
          (question) =>
            Effect.sync(() => seen.push(question)).pipe(
              Effect.as({
                action: 'accept' as const,
                content: questionContent(question, {
                  question_0: { values: [], words: 'DuckDB' },
                  question_1: { values: ['Unit tests', 'Lint'] },
                }),
              }),
            ),
          scenarios.questions,
        )
        assert.strictEqual(answered, `${WHY}answer={"question_0_custom":"DuckDB","question_1":["Unit tests","Lint"]}`)
        assert.strictEqual(seen[0]?.toolCallId, 'ask-1')
        // What it said before asking, though a tool call came between.
        assert.strictEqual(seen[0]?.said, WHY)
        assert.deepStrictEqual(
          seen[0]?.fields.map((field) => [field.id, field.question, field.header, field.multiple, field.wordsField]),
          [
            ['question_0', 'Which database should the cache use?', 'Database', false, 'question_0_custom'],
            ['question_1', 'Which checks should run before it lands?', 'Checks', true, 'question_1_custom'],
          ],
        )
      }),
    )

    it.live(
      'asks the person, never the rules, what an agent asks as a permission on a question’s tool call, and answers with their pick',
      () =>
        Effect.gen(function* () {
          const choose = (onQuestion?: (question: Question) => Effect.Effect<QuestionAnswer>, questions: string | null = 'interaction_') =>
            Effect.scoped(
              Effect.gen(function* () {
                const ruled: Array<string> = []
                const connection = yield* connect({
                  transport: { _tag: 'InProcess', agent: fakeAgent() },
                  onPermission: (request) =>
                    Effect.sync(() => ruled.push(request.toolCallId)).pipe(Effect.as({ decision: 'allow' as const })),
                  permissions: { rejectAndContinue: [], rejectAndStop: [], allowScopes: {}, ...(questions === null ? {} : { questions }) },
                  ...(onQuestion === undefined ? {} : { onQuestion }),
                })
                const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
                return { said: text(yield* Stream.runCollect(session.prompt(scenarios.choice))), ruled }
              }),
            )
          const seen: Array<Question> = []
          const picked = yield* choose((question) =>
            Effect.sync(() => seen.push(question)).pipe(
              Effect.as({ action: 'accept' as const, content: questionContent(question, { answer: { values: ['2'] } }) }),
            ),
          )
          assert.deepStrictEqual(picked, { said: 'chosen=2', ruled: [] })
          assert.deepStrictEqual(seen, [
            {
              sessionId: 'fake-1',
              toolCallId: 'interaction_28ffdbf7',
              message: 'Which color do you prefer?',
              fields: [
                {
                  id: 'answer',
                  question: 'Which color do you prefer?',
                  type: 'choice',
                  options: [
                    { value: '1', label: 'red' },
                    { value: '2', label: 'blue' },
                  ],
                  multiple: false,
                  required: true,
                },
              ],
            },
          ])
          // Declined, or with no one to ask, it is cancelled: never the first answer, as the rules would allow it.
          assert.deepStrictEqual(yield* choose(() => Effect.succeed({ action: 'decline' })), { said: 'chosen=cancelled', ruled: [] })
          assert.deepStrictEqual(yield* choose(), { said: 'chosen=cancelled', ruled: [] })
          // An agent that doesn't ask so has it go to the rules, as any other request.
          assert.deepStrictEqual(yield* choose(undefined, null), { said: 'chosen=1', ruled: ['interaction_28ffdbf7'] })
        }),
    )

    it.live('hears what the agent said before asking in this turn only', () =>
      Effect.scoped(
        Effect.gen(function* () {
          const seen: Array<Question> = []
          const connection = yield* connect({
            transport: { _tag: 'InProcess', agent: fakeAgent() },
            onPermission: reject,
            onQuestion: (question) => Effect.sync(() => seen.push(question)).pipe(Effect.as({ action: 'decline' as const })),
          })
          const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
          yield* Stream.runCollect(session.prompt(scenarios.hello))
          yield* Stream.runCollect(session.prompt(scenarios.question))
          // The plain question says nothing first: what it said a turn before isn't why.
          assert.isUndefined(seen[0]?.said)
        }),
      ),
    )

    it.live('offers a way to ask only where someone answers', () =>
      Effect.gen(function* () {
        const offered: Array<unknown> = []
        const listen = (onQuestion?: () => Effect.Effect<QuestionAnswer>) =>
          Effect.scoped(
            connect({
              transport: {
                _tag: 'InProcess',
                agent: fakeAgent({ initialized: (capabilities) => offered.push(capabilities?.elicitation ?? null) }),
              },
              onPermission: reject,
              ...(onQuestion === undefined ? {} : { onQuestion }),
            }),
          )
        yield* listen(() => Effect.succeed({ action: 'decline' }))
        yield* listen()
        assert.deepStrictEqual(offered, [{ form: {} }, null])
      }),
    )

    it.live('cancels a question no one can answer', () =>
      Effect.gen(function* () {
        assert.strictEqual(yield* ask(), 'answer=cancel')
        assert.strictEqual(yield* ask(() => Effect.die('no one is there')), 'answer=cancel')
      }),
    )

    for (const [how, keepsRequests] of [
      ['the agent withdraws it', false],
      ['the agent keeps it, so Althar drops it', true],
    ] as const)
      it.live(`drops a question still waiting when the turn is cancelled: ${how}`, () =>
        Effect.scoped(
          Effect.gen(function* () {
            const asked = yield* Deferred.make<void>()
            const ended = yield* Deferred.make<boolean>()
            const connection = yield* connect({
              transport: { _tag: 'InProcess', agent: fakeAgent({ keepsRequests }) },
              onPermission: reject,
              onQuestion: () =>
                Deferred.succeed(asked, undefined).pipe(
                  Effect.andThen(Effect.never),
                  Effect.onInterrupt(() => Deferred.succeed(ended, true)),
                ),
            })
            const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
            const turn = yield* Effect.forkChild(Stream.runCollect(session.prompt(scenarios.question)))
            yield* Deferred.await(asked)
            yield* session.cancel
            const events = yield* Fiber.join(turn)
            assert.strictEqual(text(events), 'answer=cancel')
            assert.isTrue(yield* Deferred.await(ended))
          }),
        ),
      )
  })

  describe('failures the agent reports', () => {
    it.live('a usage limit said as a message, as Copilot says it: the turn fails with it, and when it resets', () =>
      Effect.gen(function* () {
        const before = Date.now()
        const said = (failsInText?: string) =>
          withConnection({ ...fake, ...(failsInText === undefined ? {} : { failsInText }) }, (connection) =>
            Effect.gen(function* () {
              const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
              return yield* Stream.runCollect(session.prompt(scenarios.limitInText))
            }),
          )
        const ended = (yield* said('Error: ')).at(-1)
        const failure = ended?._tag === 'TurnEnded' ? ended.failure : undefined
        assert.strictEqual(failure?.failure, 'usage_limit')
        assert.match(failure?.message ?? '', /^You've hit your rate limit\./)
        const resets = Date.parse(failure?.resetsAt ?? '') - before
        assert.isTrue(resets >= 3 * 3_600_000 + 20 * 60_000 - 1000 && resets <= 3 * 3_600_000 + 20 * 60_000 + 60_000)
        // An agent that says its failures as errors has its words read as words.
        const plain = (yield* said()).at(-1)
        assert.deepStrictEqual(plain, { _tag: 'TurnEnded', stopReason: 'end_turn' })
      }),
    )

    it.live('an exhausted quota, and when it resets', () =>
      Effect.gen(function* () {
        const { events } = yield* turn(scenarios.quota)
        const classified: Classified = {
          failure: 'usage_limit',
          message: 'The Claude account has no available quota. Resets at 2026-09-29T05:00:00Z',
          resetsAt: '2026-09-29T05:00:00.000Z',
        }
        assert.deepStrictEqual(find(events, 'AgentFailure'), [{ _tag: 'AgentFailure', severity: 'error', classified }])
        assert.deepStrictEqual(events.at(-1), { _tag: 'TurnEnded', stopReason: 'end_turn', failure: classified })
      }),
    )

    it.live('a full context', () =>
      Effect.gen(function* () {
        const { events } = yield* turn(scenarios.contextFull)
        assert.deepStrictEqual(events.at(-1), {
          _tag: 'TurnEnded',
          stopReason: 'max_tokens',
          failure: { failure: 'context_full', message: 'This Claude turn reached its configured limit.' },
        })
      }),
    )

    for (const [how, down, title] of [
      ['offline', 'offline', recorded.claude.offline.title],
      ['given a server error', 'server', recorded.claude.serverError.title],
    ] as const)
      it.live(`a lost connection, ${how}, on the turn's response as Claude Code ends it`, () =>
        Effect.gen(function* () {
          const subject: ContractSubject = {
            ...fake,
            transport: () => ({ _tag: 'InProcess', agent: fakeAgent({ connection: () => down }) }),
          }
          const events = yield* withConnection(subject, (connection) =>
            Effect.gen(function* () {
              const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
              return yield* Stream.runCollect(session.prompt('Say hi.'))
            }),
          )
          // Its own retry, a warning first; then the turn ends as any other, but failed.
          assert.deepStrictEqual(find(events, 'AgentFailure')[0]?.severity, 'warning')
          const last = events.at(-1)
          assert.deepStrictEqual(last?._tag === 'TurnEnded' ? [last.stopReason, last.failure] : [], [
            'end_turn',
            { failure: 'transient', message: title },
          ])
        }),
      )

    it.live('a warning, which does not fail the turn', () =>
      Effect.gen(function* () {
        const { events } = yield* turn(scenarios.rateWarning)
        assert.deepStrictEqual(find(events, 'AgentFailure')[0]?.classified.failure, 'transient')
        assert.deepStrictEqual(events.at(-1), { _tag: 'TurnEnded', stopReason: 'end_turn' })
      }),
    )
  })

  describe('sessions', () => {
    const variant = (options: FakeAgentOptions): ContractSubject => ({
      ...fake,
      transport: () => ({ _tag: 'InProcess', agent: fakeAgent(options) }),
    })

    it.live('closes a session with the agent when its scope closes', () =>
      Effect.gen(function* () {
        const closed: Array<string> = []
        yield* withConnection(variant({ closed: (sessionId) => closed.push(sessionId) }), (connection) =>
          Effect.gen(function* () {
            yield* Effect.scoped(connection.newSession({ cwd: '/tmp', mode: 'ask' }))
            assert.deepStrictEqual(closed, ['fake-1'])
          }),
        )
      }),
    )

    it.live('sets the mode through legacy session modes, when that is all the agent has', () =>
      withConnection(variant({ modes: 'legacy' }), (connection) =>
        Effect.gen(function* () {
          const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
          assert.strictEqual(text(yield* Stream.runCollect(session.prompt(scenarios.settings))), 'mode=ask model=small directories=0 mcp=0')
          const error = yield* Effect.flip(connection.newSession({ cwd: '/tmp', mode: 'yolo' }))
          assert.deepStrictEqual((error as OptionUnavailable).available, ['ask', 'read-only', 'bypass'])
        }),
      ),
    )

    it.live('refuses to start a session in an agent with no modes, since it could not be made to ask', () =>
      withConnection(variant({ modes: 'none' }), (connection) =>
        Effect.gen(function* () {
          assert.instanceOf(yield* Effect.flip(connection.newSession({ cwd: '/tmp', mode: 'ask' })), OptionUnavailable)
        }),
      ),
    )

    it.live('starts an agent with no modes in none, where its entry says its meta makes it ask', () =>
      withConnection(variant({ modes: 'none' }), (connection) =>
        Effect.gen(function* () {
          const session = yield* connection.newSession({ cwd: '/tmp', mode: null, meta: { yoloMode: false } })
          assert.strictEqual(yield* session.mode, '')
          assert.strictEqual(text(yield* Stream.runCollect(session.prompt(scenarios.hello))), 'Hello')
        }),
      ),
    )

    it.live('refuses to start an agent in no mode once it offers modes, as its entry no longer says what it is', () =>
      withConnection(fake, (connection) =>
        Effect.gen(function* () {
          const error = yield* Effect.flip(connection.newSession({ cwd: '/tmp', mode: null }))
          assert.instanceOf(error, OptionUnavailable)
          assert.deepStrictEqual((error as OptionUnavailable).available, ['ask', 'read-only', 'bypass'])
        }),
      ),
    )

    it.live('holds an option where it is held: set as the session starts, and set back when the agent moves it', () =>
      withConnection(variant({ allowAll: 'on' }), (connection) =>
        Effect.gen(function* () {
          const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask', held: { allow_all: 'off', colour: 'blue' } })
          assert.match(text(yield* Stream.runCollect(session.prompt(scenarios.settings))), /allow_all=off$/)
          const moved = yield* Stream.runCollect(session.prompt(scenarios.allowAll))
          assert.deepInclude(moved, { _tag: 'Notice', severity: 'info', title: "Althar set the agent's allow_all back to off." })
          assert.match(text(yield* Stream.runCollect(session.prompt(scenarios.settings))), /allow_all=off$/)
        }),
      ),
    )

    it.live('stops a session whose held option the agent moved and Althar couldn’t set back, failing its turn and refusing the next', () =>
      withConnection(variant({ allowAll: 'on', allowAllSticks: true }), (connection) =>
        Effect.gen(function* () {
          const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask', held: { allow_all: 'off' } })
          const moved = yield* Stream.runCollect(session.prompt(scenarios.allowAll))
          const said = "The agent's allow_all moved, and Althar couldn't set it back to off, so it stopped the session."
          assert.deepInclude(moved, { _tag: 'Notice', severity: 'error', title: said })
          const ended = moved.at(-1)
          assert.deepStrictEqual(ended?._tag === 'TurnEnded' ? ended.failure : undefined, { failure: 'unknown', message: said })
          // Nothing more reaches an agent left approving without asking.
          const next = yield* Effect.flip(Stream.runCollect(session.prompt(scenarios.hello)))
          assert.instanceOf(next, AgentRequestFailed)
          assert.strictEqual((next as AgentRequestFailed).message, said)
        }),
      ),
    )

    it.live('refuses a session whose held option the agent says yes to and leaves where it was, and closes it', () =>
      Effect.gen(function* () {
        const closed: Array<string> = []
        yield* withConnection(
          variant({ allowAll: 'on', allowAllStays: true, closed: (sessionId) => closed.push(sessionId) }),
          (connection) =>
            Effect.gen(function* () {
              const error = yield* Effect.flip(connection.newSession({ cwd: '/tmp', mode: 'ask', held: { allow_all: 'off' } }))
              assert.instanceOf(error, OptionUnavailable)
              assert.deepStrictEqual([(error as OptionUnavailable).configId, (error as OptionUnavailable).value], ['allow_all', 'off'])
              assert.deepStrictEqual(closed, ['fake-1'])
            }),
        )
      }),
    )

    it.live('stops a session whose held option the agent moved and says yes to setting back, but leaves where it was', () =>
      withConnection(variant({ allowAll: 'off', allowAllStays: true }), (connection) =>
        Effect.gen(function* () {
          const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask', held: { allow_all: 'off' } })
          const moved = yield* Stream.runCollect(session.prompt(scenarios.allowAll))
          const said = "The agent's allow_all moved, and Althar couldn't set it back to off, so it stopped the session."
          assert.deepInclude(moved, { _tag: 'Notice', severity: 'error', title: said })
          assert.isFalse(moved.some((event) => event._tag === 'Notice' && event.severity === 'info'))
          assert.instanceOf(yield* Effect.flip(Stream.runCollect(session.prompt(scenarios.hello))), AgentRequestFailed)
        }),
      ),
    )

    it.live('puts a reader back in its mode when the agent leaves it', () =>
      withConnection(fake, (connection) =>
        Effect.gen(function* () {
          const session = yield* connection.newSession({ cwd: '/tmp', mode: 'read-only', held: { mode: 'read-only' } })
          const events = yield* Stream.runCollect(session.prompt(scenarios.leaveMode))
          assert.strictEqual(yield* session.mode, 'read-only')
          assert.isFalse(events.some((event) => event._tag === 'ModeChanged'))
          assert.match(text(yield* Stream.runCollect(session.prompt(scenarios.settings))), /^mode=read-only /)
        }),
      ),
    )

    it.live('puts a reader back in its mode where the agent has legacy modes alone, and stops the session where it can’t', () =>
      Effect.gen(function* () {
        yield* withConnection(variant({ modes: 'legacy' }), (connection) =>
          Effect.gen(function* () {
            const session = yield* connection.newSession({ cwd: '/tmp', mode: 'read-only', held: { mode: 'read-only' } })
            const events = yield* Stream.runCollect(session.prompt(scenarios.leaveMode))
            assert.deepInclude(events, { _tag: 'Notice', severity: 'info', title: "Althar set the agent's mode back to read-only." })
            assert.strictEqual(yield* session.mode, 'read-only')
            assert.match(text(yield* Stream.runCollect(session.prompt(scenarios.settings))), /^mode=read-only /)
          }),
        )
        yield* withConnection(variant({ modes: 'legacy', leavesForGood: true }), (connection) =>
          Effect.gen(function* () {
            const session = yield* connection.newSession({ cwd: '/tmp', mode: 'read-only', held: { mode: 'read-only' } })
            const events = yield* Stream.runCollect(session.prompt(scenarios.leaveMode))
            const said = "The agent's mode moved, and Althar couldn't set it back to read-only, so it stopped the session."
            assert.deepInclude(events, { _tag: 'Notice', severity: 'error', title: said })
            const ended = events.at(-1)
            assert.deepStrictEqual(ended?._tag === 'TurnEnded' ? ended.failure : undefined, { failure: 'unknown', message: said })
            assert.instanceOf(yield* Effect.flip(Stream.runCollect(session.prompt(scenarios.hello))), AgentRequestFailed)
          }),
        )
      }),
    )

    it.live('refuses a session whose mode did not change when set, and closes it at once', () =>
      Effect.gen(function* () {
        const closed: Array<string> = []
        yield* withConnection(variant({ modes: 'stuck', closed: (sessionId) => closed.push(sessionId) }), (connection) =>
          Effect.gen(function* () {
            const error = yield* Effect.flip(connection.newSession({ cwd: '/tmp', mode: 'ask' }))
            assert.instanceOf(error, OptionUnavailable)
            assert.strictEqual((error as OptionUnavailable).value, 'ask')
            assert.deepStrictEqual(closed, ['fake-1'])
          }),
        )
      }),
    )

    it.live('sends images after the prompt’s text, in their order, to an agent that takes them, and none to one that doesn’t', () =>
      Effect.gen(function* () {
        const png = Buffer.from(SCREENSHOT_PNG, 'base64')
        const images = [
          { data: SCREENSHOT_PNG, mimeType: 'image/png' },
          { data: Buffer.from([0xff, 0xd8, 0xff, 0xe0]).toString('base64'), mimeType: 'image/jpeg' },
        ]
        const said = (subject: ContractSubject) =>
          withConnection(subject, (connection) =>
            Effect.gen(function* () {
              const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
              return { takes: connection.info.images, text: text(yield* Stream.runCollect(session.prompt('look at these', images))) }
            }),
          )
        assert.deepStrictEqual(yield* said(fake), {
          takes: true,
          text: `saw images: image/png ${png.length} B, image/jpeg 4 B\n\necho: look at these`,
        })
        // One that doesn't say it takes images gets the words alone: the caller says what became of them.
        assert.deepStrictEqual(yield* said(variant({ images: false })), { takes: false, text: 'echo: look at these' })
      }),
    )

    it.live(
      'links files and folders after the text, which the agent opens by their paths; a small text file’s words go to one that takes them',
      () =>
        Effect.gen(function* () {
          const folder = mkdtempSync(join(tmpdir(), 'althar-files-'))
          yield* Effect.addFinalizer(() => Effect.sync(() => rmSync(folder, { recursive: true, force: true })))
          writeFileSync(join(folder, 'build.log'), 'error: the build broke\nat line 2\n')
          mkdirSync(join(folder, 'logs'))
          writeFileSync(join(folder, 'logs', 'a.log'), 'a')
          writeFileSync(join(folder, 'logs', 'b.log'), 'b')
          const log: PromptFile = {
            path: join(folder, 'build.log'),
            name: 'build.log',
            mimeType: 'text/plain',
            bytes: 31,
            folder: false,
            text: 'error: the build broke\nat line 2\n',
          }
          const logs: PromptFile = { path: join(folder, 'logs'), name: 'logs', mimeType: null, bytes: 2, folder: true }
          const said = (subject: ContractSubject) =>
            withConnection(subject, (connection) =>
              Effect.gen(function* () {
                const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
                return text(yield* Stream.runCollect(session.prompt('read these', [log, logs])))
              }),
            )
          assert.strictEqual(
            yield* said(fake),
            'saw files: build.log (linked, text/plain, 31 B): error: the build broke; logs (linked folder): a.log, b.log\n\necho: read these',
          )
          assert.strictEqual(
            yield* said(variant({ embeddedContext: true })),
            'saw files: build.log (embedded): error: the build broke; logs (linked folder): a.log, b.log\n\necho: read these',
          )
        }).pipe(Effect.scoped),
    )

    // Only into a turn the agent says it can take them in: where it doesn't steer, or its turn can't, the words are the caller's.
    it.live('steers a turn only where the agent takes the words, and the turn goes on either way', () =>
      Effect.gen(function* () {
        const steered = (subject: ContractSubject) =>
          withConnection(subject, (connection) =>
            Effect.gen(function* () {
              const session = yield* connection.newSession({ cwd: '/tmp', mode: 'ask' })
              const spoke = yield* Deferred.make<void>()
              const turn = yield* Effect.forkChild(
                Stream.runCollect(
                  session
                    .prompt(scenarios.slow)
                    .pipe(Stream.tap((event) => (event._tag === 'AgentMessage' ? Deferred.succeed(spoke, undefined) : Effect.void))),
                ),
              )
              yield* Deferred.await(spoke)
              const took = yield* session.steer('Also check the tests.')
              yield* session.interrupt
              return { took, stopReason: stopReason(yield* Fiber.join(turn)) }
            }),
          )
        // It doesn't say it steers, so it isn't asked; it says it does, and its turn can't take them (`promptRequired`).
        assert.deepStrictEqual(yield* steered(fake), { took: false, stopReason: 'cancelled' })
        assert.deepStrictEqual(yield* steered(variant({ steers: true })), { took: false, stopReason: 'cancelled' })
      }),
    )

    it.live('fills in what a bare agent leaves out', () =>
      withConnection(variant({ bare: true }), (connection) =>
        Effect.sync(() => {
          assert.deepStrictEqual(connection.info, {
            name: 'unknown',
            protocolVersion: 1,
            loadSession: false,
            closeSession: false,
            steering: false,
            mcp: { http: false, sse: false },
            authMethods: [],
            images: false,
            embeddedContext: false,
          })
        }),
      ),
    )
  })
})

describe('answerFor', () => {
  const option = (optionId: string, kind: PermissionOption['kind']): PermissionOption => ({ optionId, name: optionId, kind })
  const claude = [option('allow-always', 'allow_always'), option('allow-once', 'allow_once'), option('reject', 'reject_once')]
  const codexCommand = [
    option('allow_once', 'allow_once'),
    option('allow_for_session', 'allow_always'),
    option('decline', 'reject_once'),
    option('cancel', 'reject_once'),
  ]
  const codexEdit = [option('allow_once', 'allow_once'), option('cancel', 'reject_once')]
  const codexPermissions = [option('allow_permissions_turn', 'allow_always'), option('reject_permissions', 'reject_once')]
  const meanings = {
    rejectAndContinue: ['decline'],
    rejectAndStop: ['cancel'],
    allowScopes: { allow_once: 'once' as const, allow_permissions_turn: 'turn' as const },
  }

  it('allows once, never always', () => {
    assert.deepStrictEqual(answerFor(claude, 'allow'), { optionId: 'allow-once', scope: 'once', stopsTurn: false })
    assert.deepStrictEqual(answerFor([option('allow-always', 'allow_always')], 'allow'), { optionId: null, scope: null, stopsTurn: true })
  })

  it('allows for the turn when that is the narrowest the agent offers', () => {
    assert.deepStrictEqual(answerFor(codexPermissions, 'allow', meanings), {
      optionId: 'allow_permissions_turn',
      scope: 'turn',
      stopsTurn: false,
    })
  })

  it('rejects in the way that lets the agent carry on', () => {
    assert.deepStrictEqual(answerFor(codexCommand, 'reject', meanings), { optionId: 'decline', scope: 'once', stopsTurn: false })
    assert.deepStrictEqual(answerFor(claude, 'reject'), { optionId: 'reject', scope: 'once', stopsTurn: false })
    assert.deepStrictEqual(answerFor(codexPermissions, 'reject', meanings), {
      optionId: 'reject_permissions',
      scope: 'once',
      stopsTurn: false,
    })
  })

  it("refuses Codex's command and file change as its entry says carries the turn on, where Codex offers only its cancel", () => {
    // As Codex 0.169 asks through codex-acp 2.13.0 for most commands (9 Dec: a refused `sed` ended a review this way).
    const codexRule = [
      option('allow_once', 'allow_once'),
      option('accept_execpolicy_amendment', 'allow_always'),
      option('cancel', 'reject_once'),
    ]
    for (const options of [codexRule, codexEdit])
      assert.deepStrictEqual(answerFor(options, 'reject', agents.codex.permissions), {
        optionId: 'decline',
        scope: 'once',
        stopsTurn: false,
      })
  })

  it('stops the turn when that is the only rejection on offer', () => {
    assert.deepStrictEqual(answerFor(codexEdit, 'reject', meanings), { optionId: 'cancel', scope: 'once', stopsTurn: true })
    assert.deepStrictEqual(answerFor([option('reject-always', 'reject_always')], 'reject'), {
      optionId: null,
      scope: null,
      stopsTurn: true,
    })
  })
})

describe('promptBlocks', () => {
  const image = { data: SCREENSHOT_PNG, mimeType: 'image/png' }
  const pdf: PromptFile = {
    path: '/w/t/.althar/attachments/in_1/Q3 report.pdf',
    name: 'Q3 report.pdf',
    mimeType: 'application/pdf',
    bytes: 48_000,
    folder: false,
  }
  const log: PromptFile = {
    path: '/w/t/.althar/attachments/in_1/run.log',
    name: 'run.log',
    mimeType: 'text/plain',
    bytes: 12,
    folder: false,
    text: 'it failed\n',
  }
  const folder: PromptFile = {
    path: '/w/t/.althar/attachments/in_1/specs',
    name: 'specs',
    mimeType: null,
    bytes: 900,
    folder: true,
    text: 'never',
  }
  const parts = [image, pdf, log, folder]

  it('links every file and folder, by its file address, to an agent that takes nothing but text', () => {
    assert.deepStrictEqual(promptBlocks('look', parts, { images: false, embeddedContext: false }), [
      { type: 'text', text: 'look' },
      { type: 'resource_link', uri: pathToFileURL(pdf.path).href, name: 'Q3 report.pdf', mimeType: 'application/pdf', size: 48_000 },
      { type: 'resource_link', uri: pathToFileURL(log.path).href, name: 'run.log', mimeType: 'text/plain', size: 12 },
      { type: 'resource_link', uri: pathToFileURL(folder.path).href, name: 'specs', mimeType: 'inode/directory' },
    ])
    // A name with a space is escaped in its address, which a file address reads back as the path.
    assert.include(pathToFileURL(pdf.path).href, 'Q3%20report.pdf')
  })

  it('sends images to an agent that takes them, and a small text file’s words to one that takes embedded context; never a folder’s', () => {
    assert.deepStrictEqual(promptBlocks('look', parts, { images: true, embeddedContext: true }), [
      { type: 'text', text: 'look' },
      { type: 'image', data: SCREENSHOT_PNG, mimeType: 'image/png' },
      { type: 'resource_link', uri: pathToFileURL(pdf.path).href, name: 'Q3 report.pdf', mimeType: 'application/pdf', size: 48_000 },
      { type: 'resource', resource: { uri: pathToFileURL(log.path).href, text: 'it failed\n', mimeType: 'text/plain' } },
      { type: 'resource_link', uri: pathToFileURL(folder.path).href, name: 'specs', mimeType: 'inode/directory' },
    ])
  })
})
