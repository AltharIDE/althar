import { fileURLToPath } from 'node:url'

import { Deferred, Effect, Exit, Fiber, Stream } from 'effect'

import {
  type AgentConnection,
  type AgentSession,
  connect,
  type InProcessAgent,
  type NewSessionOptions,
  type PermissionDecision,
  type PromptPart,
} from '../../src/connection/agentConnection'
import type { SessionEvent } from '../../src/connection/events'
import { type FieldAnswer, type Question, type QuestionAnswer, questionContent } from '../../src/connection/questions'
import {
  type AgentExited,
  AgentRequestFailed,
  type AgentStartFailed,
  type OptionUnavailable,
  type TurnInProgress,
} from '../../src/failures/errors'
import type { CapturedFrame } from '../../src/processes/process'
import type { PermissionMeanings } from '../../src/registry/registry'
import { codexLikeMeanings, type FakeAgentOptions, SCREENSHOT_PNG, scenarios } from '../../src/testing'

/*
 * What a client does with an agent, as data, and what it hears of it: played by the TypeScript client here and by the
 * Rust one (apps/runtime/crates/agents/tests/agents/driven.rs), against the same fake agent as a process of its own, so
 * the two are compared on a whole conversation and not on their parts alone.
 */

/** What the fake agent is told of itself, as JSON. */
export type AgentCase = Omit<
  {
    readonly [
      K in keyof FakeAgentOptions as FakeAgentOptions[K] extends ((...args: never) => unknown) | undefined ? never : K
    ]: FakeAgentOptions[K]
  },
  'script' | 'holds'
> & { readonly connection?: 'offline' | 'server' }

/** What the rude agent does: writes what isn't ACP, a line with no end, or leaves a program of its own running. */
export type Rude = 'rubbish' | 'endless' | 'child' | 'childAndExit'

/** What is done once a turn has said something: a message of these words, any, or that it asked something. */
export interface When {
  readonly heard: 'message' | 'asked'
  readonly says?: string
  readonly next: 'interrupt' | 'cancel' | { readonly steer: string }
}

export type Step =
  | {
      readonly do: 'prompt'
      readonly text: string
      readonly parts?: ReadonlyArray<PromptPart>
      readonly when?: When
      readonly between?: number
    }
  | { readonly do: 'steer'; readonly text: string }
  | { readonly do: 'interrupt' }
  | { readonly do: 'setOption'; readonly id: string; readonly value: string }
  | { readonly do: 'stopBackground'; readonly id: string; readonly between?: number }
  /** Starts another session, which the steps after it are said in. */
  | { readonly do: 'newSession'; readonly session: NewSessionOptions }

export interface HeardCase {
  readonly name: string
  readonly agent: AgentCase
  /** The agent is the rude one, which does this once it is prompted (`rudeAgentMain.ts`). */
  readonly rude?: Rude
  /** Another program is the agent. */
  readonly started?: { readonly command: string; readonly args: ReadonlyArray<string>; readonly env: Readonly<Record<string, string>> }
  readonly permissions?: PermissionMeanings
  readonly failsInText?: string
  readonly expectedVersion?: string
  readonly session: NewSessionOptions
  /** What the rules say of everything: a decision, that they fail, or never anything. */
  readonly decide: PermissionDecision | 'fails' | 'never'
  /** What the person answers: nothing at all where they can't be asked. */
  readonly answer?: { readonly action: 'decline' } | { readonly picks: Readonly<Record<string, FieldAnswer>> } | 'fails' | 'never'
  /** Why the agent's worker can't send back what it did, asked as each turn ends. */
  readonly unsent?: string
  readonly steps: ReadonlyArray<Step>
  /** Not the same twice, as it says a path or a time: compared as it runs, and not kept. */
  readonly live?: true
}

const reject: PermissionDecision = { decision: 'reject' }
const rules: PermissionDecision = { decision: 'reject', reason: 'edits wait for review', decidedBy: 'rules' }
const coordinator: PermissionDecision = { decision: 'reject', reason: 'Outside the task.', decidedBy: 'coordinator' }
const allow: PermissionDecision = { decision: 'allow' }

const { carryOn: _carryOn, ...stopsWhereOffered } = codexLikeMeanings

const ask: NewSessionOptions = { cwd: '/tmp', mode: 'ask' }
const prompt = (text: string, more: Omit<Extract<Step, { readonly do: 'prompt' }>, 'do' | 'text'> = {}): Step => ({
  do: 'prompt',
  text,
  ...more,
})

const one = (name: string, text: string, more: Partial<HeardCase> = {}): HeardCase => ({
  name,
  agent: {},
  permissions: stopsWhereOffered,
  session: ask,
  decide: reject,
  steps: [prompt(text)],
  ...more,
})

const HELD = { ...ask, held: { allow_all: 'off' } }
const READER: NewSessionOptions = { cwd: '/tmp', mode: 'read-only', held: { mode: 'read-only' } }

export const CASES: ReadonlyArray<HeardCase> = [
  one('a short turn', scenarios.hello),
  one('thoughts', scenarios.think),
  one('its plan, usage, notices and options', scenarios.updates),
  one('an update the protocol doesn’t have', scenarios.unknownUpdate),
  one('an echo of what it is told', 'what next?'),
  one('leave given', scenarios.tool, { decide: allow }),
  one('leave refused', scenarios.tool),
  one('only always offered', scenarios.toolAlwaysOnly, { decide: allow }),
  one('leave for a fetch', scenarios.fetch, { decide: allow }),
  one('a bare request', scenarios.bareAsk, { decide: allow }),
  one('Claude Code’s request for a tool of Althar’s', scenarios.claudeMcpAsk, { decide: allow }),
  one('Codex’s request for a tool of Althar’s', scenarios.codexMcpAsk, { decide: allow }),
  one('commands one after another', `${scenarios.run}git status --short`, {
    decide: allow,
    steps: [prompt(`${scenarios.run}git status --short`), prompt(`${scenarios.run}git status`)],
  }),
  one('commands at once', `${scenarios.runEach}make deploy; ./deploy.sh`, { decide: allow, live: true }),
  one('a command refused by the person', scenarios.commandChoices, { decide: { decision: 'reject', reason: 'not now' } }),
  one('a command refused by the rules', scenarios.commandChoices, { decide: rules }),
  one('an edit refused by the rules', scenarios.fileEdit, { decide: rules }),
  one('an edit refused by the coordinator', scenarios.fileEdit, { decide: coordinator }),
  one('an edit refused by the person', scenarios.fileEdit, { decide: { decision: 'reject', reason: 'not now.' } }),
  one('an edit refused in the way its entry says', scenarios.fileEdit, { permissions: codexLikeMeanings }),
  one('a refusal said in the call', scenarios.commandChoices, {
    permissions: { ...codexLikeMeanings, reasonInBand: true },
    decide: rules,
  }),
  one('an agent that keeps asking', scenarios.stubborn),
  one('rules that fail', scenarios.tool, { decide: 'fails' }),
  ...[
    scenarios.commandChoices,
    scenarios.fileEdit,
    scenarios.silentAfterRefusal,
    scenarios.silentEndTurn,
    scenarios.silentForever,
    scenarios.silentThenEnds,
  ].map((text) =>
    one(`a refusal that goes with the next prompt: ${text}`, text, {
      session: { ...ask, refusals: 'withNext' },
      decide: rules,
      steps: [prompt(text), prompt('what next?')],
    }),
  ),
  one('a silent end, refusals explained at once', scenarios.silentForever, { decide: rules }),
  one('interrupted as it speaks', scenarios.slow, {
    steps: [prompt(scenarios.slow, { when: { heard: 'message', next: 'interrupt' } }), prompt(scenarios.hello)],
  }),
  one('interrupted with no turn', scenarios.hello, { steps: [{ do: 'interrupt' }, prompt(scenarios.hello)] }),
  one('interrupted after a refusal', scenarios.deniedThenWait, {
    decide: coordinator,
    session: { ...ask, refusals: 'withNext' },
    steps: [
      prompt(scenarios.deniedThenWait, { when: { heard: 'message', says: 'chosen=decline', next: 'interrupt' } }),
      prompt('what next?'),
    ],
  }),
  one('interrupted as it waits for leave', scenarios.commandChoices, {
    decide: 'never',
    steps: [prompt(scenarios.commandChoices, { when: { heard: 'asked', next: 'interrupt' } })],
    // Which of the two answers first, the agent withdrawing its request or Althar dropping it, is the computer's.
    live: true,
  }),
  one('interrupted as it waits for leave it doesn’t withdraw', scenarios.commandChoices, {
    agent: { keepsRequests: true },
    decide: 'never',
    steps: [prompt(scenarios.commandChoices, { when: { heard: 'asked', next: 'interrupt' } })],
  }),
  one('a plain question answered', scenarios.question, { answer: { picks: { database: { values: ['sqlite'] } } } }),
  one('a plain question declined', scenarios.question, { answer: { action: 'decline' } }),
  one('a question no one can be asked', scenarios.question),
  one('a question whose asking fails', scenarios.question, { answer: 'fails' }),
  one('a question dropped with its turn', scenarios.question, {
    agent: { keepsRequests: true },
    answer: 'never',
    steps: [prompt(scenarios.question, { when: { heard: 'asked', next: 'cancel' } }), prompt(scenarios.hello)],
  }),
  one('Claude Code’s questions', scenarios.questions, {
    answer: { picks: { question_0: { values: [], words: 'DuckDB' }, question_1: { values: ['Unit tests', 'Lint'] } } },
  }),
  one('a choice asked as leave', scenarios.choice, {
    permissions: { ...codexLikeMeanings, questions: 'interaction_' },
    answer: { picks: { answer: { values: ['2'] } } },
  }),
  one('a choice asked as leave, declined', scenarios.choice, {
    permissions: { ...codexLikeMeanings, questions: 'interaction_' },
    answer: { action: 'decline' },
  }),
  one('a choice the rules are asked', scenarios.choice, { decide: allow }),
  one('steered', scenarios.steered, {
    agent: { steers: true },
    steps: [
      { do: 'steer', text: 'No turn runs.' },
      prompt(scenarios.steered, { when: { heard: 'message', next: { steer: 'Say the word steered.' } } }),
    ],
  }),
  one('steered where its turn can’t take it', scenarios.slow, {
    agent: { steers: true },
    steps: [prompt(scenarios.slow, { when: { heard: 'message', next: { steer: 'Also check the tests.' } } })],
  }),
  one('steered where the agent doesn’t', scenarios.slow, {
    steps: [prompt(scenarios.slow, { when: { heard: 'message', next: { steer: 'Also check the tests.' } } })],
  }),
  one('its last words after the turn', scenarios.lastWords, { steps: [prompt(scenarios.lastWords, { between: 1 })] }),
  one('an update after the turn', scenarios.afterTurn, { steps: [prompt(scenarios.afterTurn, { between: 1 })] }),
  one('a command left running, and stopped', scenarios.background, {
    steps: [prompt(scenarios.background), { do: 'stopBackground', id: 'bg-1', between: 1 }, { do: 'stopBackground', id: 'bg-1' }],
    live: true,
  }),
  one('a command left running, and closed', scenarios.background, { live: true }),
  one('a command Codex leaves running', scenarios.backgroundCodex, {
    steps: [prompt(scenarios.backgroundCodex, { between: 2 })],
    live: true,
  }),
  one('what it hands back', scenarios.handsBack, { live: true }),
  one('a usage limit', scenarios.usageLimit, { steps: [prompt(scenarios.usageLimit), prompt(scenarios.hello)] }),
  one('a missing sign-in', scenarios.auth),
  one('a limit said as a message', scenarios.limitInText, { failsInText: 'Error: ', live: true }),
  one('a limit said as a message, read as words', scenarios.limitInText),
  one('an exhausted quota', scenarios.quota),
  one('a full context', scenarios.contextFull),
  one('a warning', scenarios.rateWarning),
  one('offline', 'Say hi.', { agent: { connection: 'offline' } }),
  one('a server error', 'Say hi.', { agent: { connection: 'server' } }),
  one('gone in its turn', scenarios.exit, { steps: [prompt(scenarios.exit), prompt(scenarios.hello)] }),
  one('the mode, model, directories and servers it was given', scenarios.settings, {
    session: {
      cwd: '/tmp',
      mode: 'read-only',
      additionalDirectories: ['/tmp/api'],
      mcpServers: [
        { type: 'stdio', name: 'althar', command: 'althar-tools', args: ['a', 'b c'], env: { ALTHAR_SESSION: 's1' } },
        { type: 'http', name: 'docs', url: 'http://127.0.0.1:9/mcp', headers: { authorization: 'made-up-for-a-test' } },
      ],
      meta: { althar: true, nested: { b: 1, a: [2] } },
    },
    steps: [
      { do: 'setOption', id: 'model', value: 'large' },
      { do: 'setOption', id: 'model', value: 'huge' },
      { do: 'setOption', id: 'colour', value: 'blue' },
      prompt(scenarios.settings),
    ],
  }),
  one('its mode left', scenarios.leaveMode, { session: { cwd: '/tmp', mode: 'read-only' } }),
  one('its mode held', scenarios.leaveMode, { session: READER, steps: [prompt(scenarios.leaveMode), prompt(scenarios.settings)] }),
  one('its legacy mode held', scenarios.leaveMode, {
    agent: { modes: 'legacy' },
    session: READER,
    steps: [prompt(scenarios.leaveMode), prompt(scenarios.settings)],
  }),
  one('its legacy mode left for good', scenarios.leaveMode, {
    agent: { modes: 'legacy', leavesForGood: true },
    session: READER,
    steps: [prompt(scenarios.leaveMode), prompt(scenarios.hello)],
  }),
  one('its legacy mode refused', scenarios.hello, { agent: { modes: 'legacy' }, session: { cwd: '/tmp', mode: 'yolo' } }),
  one('a mode it doesn’t have', scenarios.hello, { session: { cwd: '/tmp', mode: 'yolo' } }),
  one('a mode by another id', scenarios.hello, { session: { ...ask, modeOptionId: 'posture' } }),
  one('no modes', scenarios.hello, { agent: { modes: 'none' } }),
  one('no modes, and none asked for', scenarios.hello, {
    agent: { modes: 'none' },
    session: { cwd: '/tmp', mode: null, meta: { yoloMode: false } },
  }),
  one('modes, and none asked for', scenarios.hello, { session: { cwd: '/tmp', mode: null } }),
  one('a mode that doesn’t change', scenarios.hello, { agent: { modes: 'stuck' } }),
  one('an option held', scenarios.allowAll, {
    agent: { allowAll: 'on' },
    session: { ...ask, held: { allow_all: 'off', colour: 'blue' } },
    steps: [prompt(scenarios.settings), prompt(scenarios.allowAll), prompt(scenarios.settings)],
  }),
  one('a held option that sticks', scenarios.allowAll, {
    agent: { allowAll: 'on', allowAllSticks: true },
    session: HELD,
    steps: [prompt(scenarios.allowAll), prompt(scenarios.hello)],
  }),
  one('a held option that stays on', scenarios.hello, { agent: { allowAll: 'on', allowAllStays: true }, session: HELD }),
  one('a held option it says it set back', scenarios.allowAll, {
    agent: { allowAll: 'off', allowAllStays: true },
    session: HELD,
    steps: [prompt(scenarios.allowAll), prompt(scenarios.hello)],
  }),
  one('two sessions', scenarios.hello, {
    steps: [prompt(scenarios.hello), { do: 'newSession', session: { cwd: '/tmp', mode: 'read-only' } }, prompt(scenarios.settings)],
  }),
  ...[true, false].map((images) =>
    one(`pictures and files, ${images ? 'taken' : 'not taken'}`, 'look at these', {
      agent: { images, embeddedContext: images },
      steps: [
        prompt('look at these', {
          parts: [
            { data: SCREENSHOT_PNG, mimeType: 'image/png' },
            { path: '/nowhere/a b/run #1.log', name: 'run #1.log', mimeType: 'text/plain', bytes: 10, folder: false, text: 'it failed\n' },
            { path: '/nowhere/specs', name: 'specs', mimeType: null, bytes: 2, folder: true },
          ],
        }),
      ],
    }),
  ),
  one('work its worker can’t send back yet', scenarios.hello, {
    unsent: 'The agent worker lease expired.',
    steps: [prompt(scenarios.hello), prompt(scenarios.hello)],
  }),
  one('a bare agent', scenarios.hello, { agent: { bare: true } }),
  one('rubbish among what it says', 'go on', { rude: 'rubbish', live: true, steps: [prompt('go on'), prompt('again')] }),
  one('a line with no end', 'go on', { rude: 'endless', live: true, steps: [prompt('go on'), prompt('again')] }),
  one('a program left running', 'go on', { rude: 'child', live: true }),
  one('gone, and a program of its own left running', 'go on', { rude: 'childAndExit', live: true }),
  one('another version', scenarios.hello, { expectedVersion: '9.9.9' }),
]

/** What was heard of a case, as JSON. */
export interface Heard {
  readonly info?: unknown
  readonly failed?: unknown
  readonly steps: ReadonlyArray<unknown>
  /** What the rules and the person were asked, in order. */
  readonly asked: ReadonlyArray<unknown>
  readonly between: ReadonlyArray<SessionEvent>
}

type AgentError = AgentStartFailed | AgentExited | AgentRequestFailed | OptionUnavailable | TurnInProgress

/** An error as the comparison has it: what a client is told, and not what the agent wrote to its stderr. */
const saidOf = (error: AgentError) => {
  switch (error._tag) {
    case 'AgentRequestFailed':
      return {
        _tag: error._tag,
        method: error.method,
        failure: error.failure,
        message: error.message,
        resetsAt: error.resetsAt ?? null,
        raw: error.raw ?? null,
      }
    case 'AgentExited':
      return { _tag: error._tag, code: error.code, signal: error.signal }
    case 'OptionUnavailable':
      return { _tag: error._tag, configId: error.configId, value: error.value, available: error.available }
    case 'TurnInProgress':
      return { _tag: error._tag, sessionId: error.sessionId }
    case 'AgentStartFailed':
      return { _tag: error._tag, reason: error.reason }
  }
}

const workerSays = (message: string) => new AgentRequestFailed({ method: 'workspace/checkpoint', failure: 'transient', message })

/** Neither client is held to what the other makes of an update ACP's schema refuses: the TypeScript's SDK drops one. */
const known = (event: SessionEvent) => event._tag !== 'Other'

const agentMain = fileURLToPath(new URL('./heardAgentMain.ts', import.meta.url))
const rudeMain = fileURLToPath(new URL('./rudeAgentMain.ts', import.meta.url))

/** What starts a case's agent, a process of its own. */
export const startedBy = (one: HeardCase): NonNullable<HeardCase['started']> =>
  one.started ?? { command: 'bun', args: one.rude === undefined ? [agentMain, JSON.stringify(one.agent)] : [rudeMain, one.rude], env: {} }

/** What the TypeScript client hears of a case: of the agent it names, or of one in this process. */
export const heardOf = (
  one: HeardCase,
  capture: (frame: CapturedFrame) => void = () => undefined,
  agent?: InProcessAgent,
): Effect.Effect<Heard> =>
  Effect.scoped(
    Effect.gen(function* () {
      const asked: Array<unknown> = []
      const steps: Array<unknown> = []
      const between: Array<SessionEvent> = []
      let onAsked: Deferred.Deferred<void> | undefined
      const asks = (question: unknown) =>
        Effect.suspend(() => {
          asked.push(question)
          return onAsked === undefined ? Effect.void : Effect.asVoid(Deferred.succeed(onAsked, undefined))
        })
      const { decide, answer } = one
      const answered = (question: Question): Effect.Effect<QuestionAnswer> =>
        answer === undefined || answer === 'never'
          ? Effect.never
          : answer === 'fails'
            ? Effect.die('no one is there')
            : 'action' in answer
              ? Effect.succeed(answer)
              : Effect.succeed({ action: 'accept', content: questionContent(question, answer.picks) })

      const connecting = yield* Effect.exit(
        connect({
          transport:
            agent === undefined
              ? {
                  _tag: 'Process',
                  spec: startedBy(one),
                  cwd: process.cwd(),
                  capture,
                  ...(one.expectedVersion === undefined ? {} : { expectedVersion: one.expectedVersion }),
                }
              : { _tag: 'InProcess', agent },
          onPermission: (request) =>
            Effect.andThen(
              asks(request),
              decide === 'fails' ? Effect.die('no rules') : decide === 'never' ? Effect.never : Effect.succeed(decide),
            ),
          ...(one.permissions === undefined ? {} : { permissions: one.permissions }),
          ...(one.unsent === undefined ? {} : { checkpoint: Effect.fail(workerSays(one.unsent)) }),
          ...(one.failsInText === undefined ? {} : { failsInText: one.failsInText }),
          ...(answer === undefined ? {} : { onQuestion: (question: Question) => Effect.andThen(asks(question), answered(question)) }),
        }).pipe(Effect.map((connection): AgentConnection => connection)),
      )
      const failed = (exit: Exit.Exit<unknown, AgentError>) =>
        Exit.isFailure(exit) ? exit.cause.reasons.flatMap((reason) => (reason._tag === 'Fail' ? [saidOf(reason.error)] : []))[0] : undefined
      if (Exit.isFailure(connecting)) return { failed: failed(connecting), steps, asked, between }
      const connection = connecting.value
      const { info } = connection

      const started = (options: NewSessionOptions) =>
        Effect.gen(function* () {
          const exit = yield* Effect.exit(connection.newSession(options))
          if (Exit.isFailure(exit)) return failed(exit)
          const session = exit.value
          yield* Effect.forkScoped(
            Stream.runForEach(session.events, (event) => Effect.sync(() => void (known(event) && between.push(event)))),
          )
          // Until what is said between turns is listened to.
          yield* Effect.sleep('20 millis')
          return session
        })
      const isSession = (one: unknown): one is AgentSession => typeof one === 'object' && one !== null && 'prompt' in one
      const first = yield* started(one.session)
      if (!isSession(first)) return { info, failed: first, steps, asked, between }
      let session = first

      const until = (count: number) =>
        Effect.gen(function* () {
          while (between.length < count) yield* Effect.sleep('5 millis')
        })
      const play = (step: Step) =>
        Effect.gen(function* () {
          switch (step.do) {
            case 'steer':
              return { steered: yield* session.steer(step.text) }
            case 'interrupt':
              yield* session.interrupt
              return {}
            case 'setOption':
              return { options: yield* session.setOption(step.id, step.value) }
            case 'stopBackground':
              return { stopped: yield* session.stopBackground(step.id) }
            case 'newSession': {
              const next = yield* started(step.session)
              if (!isSession(next)) return { failed: next }
              session = next
              return { sessionId: next.sessionId }
            }
            case 'prompt': {
              const { when } = step
              const events: Array<SessionEvent> = []
              const seen = yield* Deferred.make<void>()
              if (when?.heard === 'asked') onAsked = seen
              const turn = yield* Effect.forkChild(
                Effect.exit(
                  Stream.runForEach(session.prompt(step.text, step.parts ?? []), (event) =>
                    Effect.suspend(() => {
                      if (known(event)) events.push(event)
                      const hears =
                        when?.heard === 'message' && event._tag === 'AgentMessage' && (when.says === undefined || event.text === when.says)
                      return hears ? Effect.asVoid(Deferred.succeed(seen, undefined)) : Effect.void
                    }),
                  ),
                ),
              )
              let steered: boolean | undefined
              if (when !== undefined) {
                yield* Deferred.await(seen)
                if (when.next === 'interrupt') yield* session.interrupt
                else if (when.next === 'cancel') yield* session.cancel
                else {
                  steered = yield* session.steer(when.next.steer)
                  // Words it didn't take leave its turn as it was.
                  if (!steered) yield* session.interrupt
                }
              }
              const error = failed(yield* Fiber.join(turn))
              return {
                events,
                ...(steered === undefined ? {} : { steered }),
                ...(error === undefined ? {} : { failed: error }),
                options: yield* session.options,
                mode: yield* session.mode,
              }
            }
          }
        })
      for (const step of one.steps) {
        const done = yield* Effect.exit(play(step))
        steps.push(Exit.isSuccess(done) ? done.value : { failed: failed(done) })
        if ('between' in step && step.between !== undefined) yield* until(step.between)
      }
      return { info, steps, asked, between }
    }),
  )
