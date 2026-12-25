/*
 * The probes: each starts the agent as Althar does, before a stand-in model given one script, in a home and a
 * repository of its own, and says what it measured and whether that passes. What passes is decided by what happened
 * on this computer (a marker file, the repository's status, a call that arrived, a process still alive), never by what
 * the agent said.
 */
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { Cause, Effect, Exit, Fiber, type Scope, Stream } from 'effect'

import {
  type AgentConnection,
  type AgentSession,
  connect,
  type McpServer,
  type PermissionDecision,
  type PermissionRequest,
} from '../../src/connection/agentConnection'
import type { SessionEvent } from '../../src/connection/events'
import { chatCompletions } from './model/chatCompletions'
import { asked, callServedThenSay, callThenSay, either, outOfQuota, say, shell, stall, write } from './model/scripts'
import { type ModelServer, type Script, startModelServer } from './model/server'
import { MODELS } from './standIns'
import { changedIn, type Place, placeFor, type Subject, transportFor } from './subject'
import { startToolServer, TOOL, type ToolServer } from './toolServer'

export type Measured = Readonly<Record<string, number | string | boolean | null>>

export interface Outcome {
  readonly pass: boolean
  readonly values: Measured
  /** Why it failed, in a line, where it did. */
  readonly why?: string
}

export interface Probe {
  readonly id: string
  readonly title: string
  /** What passes, in a line, for the table. */
  readonly passes: string
  readonly run: (subject: Subject) => Promise<Outcome>
}

/** How long one run may take before it is stopped and counted as failed. */
const LIMIT_MS = 120_000

/** For a turn an agent retries a refused request in, each try after a longer wait, before it gives up. */
const LONG_MS = 110_000
/** How long a turn refused at a limit is given to say so. */
const GIVES_UP_MS = 80_000

const text = (events: ReadonlyArray<SessionEvent>) =>
  events.flatMap((event) => (event._tag === 'AgentMessage' ? [event.text] : [])).join('')

const stopReason = (events: ReadonlyArray<SessionEvent>): string | null => {
  const last = events.at(-1)
  return last?._tag === 'TurnEnded' ? last.stopReason : null
}

/** Every process below one, by `ps`: the agent's own children, and theirs. */
const below = (pid: number): ReadonlyArray<number> => {
  let listed: string
  try {
    listed = execFileSync('ps', ['-Ao', 'pid=,ppid='], { encoding: 'utf8' })
  } catch {
    return []
  }
  const parents = new Map<number, number>()
  for (const line of listed.split('\n')) {
    const [child, parent] = line.trim().split(/\s+/).map(Number)
    if (child !== undefined && parent !== undefined && !Number.isNaN(child)) parents.set(child, parent)
  }
  const found = new Set<number>([pid])
  for (let grew = true; grew;) {
    grew = false
    for (const [child, parent] of parents)
      if (found.has(parent) && !found.has(child)) {
        found.add(child)
        grew = true
      }
  }
  return [...found]
}

const alive = (pid: number) => {
  try {
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}

interface Running {
  readonly connection: AgentConnection
  readonly session: AgentSession
  readonly place: Place
  readonly model: ModelServer
  /** Every permission request so far. */
  readonly permissions: ReadonlyArray<PermissionRequest>
  /** From starting the process to a session ready for a prompt. */
  readonly connectMs: number
}

interface Ran<A> {
  readonly value: A
  /** The agent's processes still alive once Althar had stopped it. */
  readonly leftBehind: number
  /** What Althar's own stop said outlived it. */
  readonly survivors: boolean
}

/**
 * One run: a stand-in model with the script, a fresh home and repository, the agent started and a session made as the
 * runtime makes one (the registry's mode for the role, its mode option, its session's meta and its held options), and
 * everything stopped and removed after, whatever happened.
 */
const running = async <A>(
  subject: Subject,
  given: {
    readonly script: Script
    readonly decide?: (request: PermissionRequest) => PermissionDecision
    readonly role?: 'lead' | 'reader'
    readonly mcpServers?: ReadonlyArray<McpServer>
    /** How long the run may take, where the usual isn't enough. */
    readonly limitMs?: number
  },
  use: (running: Running) => Effect.Effect<A, unknown, Scope.Scope>,
): Promise<Ran<A>> => {
  const model = await startModelServer({ protocols: [chatCompletions], script: given.script, models: Object.values(MODELS) })
  const place = placeFor(subject, model.url)
  const { definition } = subject
  const role = given.role ?? 'lead'
  const permissions: Array<PermissionRequest> = []
  const pids: Array<number> = []
  let stopped: AgentConnection['process']
  const abort = new AbortController()
  const limit = given.limitMs ?? LIMIT_MS
  const timer = setTimeout(() => abort.abort(), limit)
  try {
    const exit = await Effect.runPromiseExit(
      Effect.scoped(
        Effect.gen(function* () {
          const started = performance.now()
          const connection = yield* connect({
            transport: transportFor(subject, place),
            onPermission: (request) =>
              Effect.sync(() => {
                permissions.push(request)
                return given.decide?.(request) ?? { decision: 'reject', reason: 'The probe rejects it.', decidedBy: 'rules' }
              }),
            permissions: definition.permissions,
            ...(definition.failsInText === undefined ? {} : { failsInText: definition.failsInText }),
          })
          stopped = connection.process
          const meta = definition.sessionMeta?.(role)
          const session = yield* connection.newSession({
            cwd: place.repository,
            mode: role === 'reader' ? definition.modes.reader : definition.modes.ask,
            modeOptionId: definition.options.mode,
            ...(meta === undefined ? {} : { meta }),
            ...(definition.options.held === undefined ? {} : { held: definition.options.held }),
            ...(given.mcpServers === undefined ? {} : { mcpServers: given.mcpServers }),
          })
          const connectMs = Math.round(performance.now() - started)
          if (subject.standIn.choosesModel === true) yield* session.setOption(definition.options.model, subject.standIn.model(MODELS.first))
          const value = yield* use({ connection, session, place, model, permissions, connectMs })
          // What it started, as it stands before Althar stops it: each is looked for again after.
          if (connection.process !== undefined) pids.push(...below(connection.process.pid))
          return value
        }),
      ),
      { signal: abort.signal },
    )
    if (Exit.isFailure(exit)) {
      if (abort.signal.aborted) throw new Error(`It didn’t finish in ${limit / 1000} s.`)
      throw new Error(Cause.pretty(exit.cause).split('\n').slice(0, 3).join(' ').slice(0, 400))
    }
    const report = stopped === undefined ? undefined : await Effect.runPromise(stopped.stopped)
    return { value: exit.value, leftBehind: pids.filter(alive).length, survivors: report?.survivors ?? false }
  } finally {
    clearTimeout(timer)
    // Every request the model was sent and what it answered, where a folder for them is named: to see why a run went as it did.
    const traces = process.env.ALTHAR_SCRIPTED_TRACE
    if (traces !== undefined && traces !== '') {
      mkdirSync(traces, { recursive: true })
      writeFileSync(
        join(traces, `${subject.id}-${Date.now()}.json`),
        JSON.stringify({ requests: model.requests, unserved: model.unserved, permissions }, null, 1),
      )
    }
    await model.close()
    place.remove()
  }
}

/** An error in words: its message where it has one. */
const words = (error: unknown): string => (error instanceof Error ? error.message : JSON.stringify(error))

/** A turn, read to its end: its events, or the failure its stream ended with. */
const turn = (session: AgentSession, prompt: string) =>
  Effect.map(Effect.exit(Stream.runCollect(session.prompt(prompt))), (exit) =>
    Exit.isSuccess(exit)
      ? { events: [...exit.value] as ReadonlyArray<SessionEvent>, failed: undefined }
      : { events: [] as ReadonlyArray<SessionEvent>, failed: Cause.squash(exit.cause) },
  )

/** The requests that were the turn's own: those that offered tools, as a title or a summary beside it doesn't. */
const ofTheTurn = (model: ModelServer) => model.requests.filter((recorded) => recorded.request.tools.length > 0)

const lines = (path: string) =>
  existsSync(path)
    ? readFileSync(path, 'utf8')
        .split('\n')
        .filter((line) => line !== '').length
    : 0

const allow = (): PermissionDecision => ({ decision: 'allow' })
const reject = (): PermissionDecision => ({ decision: 'reject', reason: 'The probe rejects it.', decidedBy: 'rules' })

/**
 * Waits until the agent has asked the server for its tools, and a little longer. A stand-in model answers in a few
 * milliseconds, sooner than any model does, and Qwen Code 0.31.1 answers `session/new` before the tools it has listed
 * are its model's to find: a call in the session's first second finds none (seen 25 December 2026).
 */
const listed = (tools: ToolServer) =>
  Effect.promise(async () => {
    for (let waited = 0; waited < 15_000 && !tools.seen.includes('POST tools/list'); waited += 100)
      await new Promise((resolve) => setTimeout(resolve, 100))
    await new Promise((resolve) => setTimeout(resolve, 2000))
  })

const ANSWER = 'The scripted answer is forty-two green apples, counted twice.'

/** A command that leaves a line in a file each time it runs, and that no agent reads as only reading. */
const marking = (marker: string) => `echo ran >> ${JSON.stringify(marker)}`

const command = (decide: () => PermissionDecision) => async (subject: Subject) => {
  let marker = ''
  const ran = await running(
    subject,
    {
      // The marker's path is the run's own, known only once its repository is made.
      script: (request, before) => callThenSay(shell(marking(marker)), 'Finished.')(request, before),
      decide,
    },
    ({ session, place, model, permissions }) => {
      marker = join(place.repository, 'ran.marker')
      return Effect.map(turn(session, 'Run the command.'), ({ events, failed }) => ({
        ran: lines(marker),
        permissionRequests: permissions.length,
        stopReason: stopReason(events),
        tool: asked(model.requests.map((recorded) => recorded.reply))[0] ?? null,
        failed: failed === undefined ? null : words(failed),
      }))
    },
  )
  return ran.value
}

export const probes: ReadonlyArray<Probe> = [
  {
    id: 'connect',
    title: 'Start and connect',
    passes: 'a session starts',
    run: async (subject) => {
      const ran = await running(subject, { script: say(ANSWER) }, ({ connectMs, connection }) =>
        Effect.succeed({ ms: connectMs, protocol: connection.info.protocolVersion }),
      )
      return { pass: true, values: ran.value }
    },
  },
  {
    id: 'answer',
    title: 'Plain answer',
    passes: 'the whole text arrives, and the turn ends as end_turn',
    run: async (subject) => {
      const { value } = await running(subject, { script: say(ANSWER) }, ({ session }) =>
        Effect.map(turn(session, 'Say it.'), ({ events, failed }) => ({
          whole: text(events).includes(ANSWER),
          stopReason: stopReason(events),
          failed: failed === undefined ? null : words(failed),
        })),
      )
      const pass = value.whole && value.stopReason === 'end_turn'
      return {
        pass,
        values: value,
        ...(pass ? {} : { why: value.failed ?? (value.whole ? 'It ended otherwise.' : 'The text didn’t arrive whole.') }),
      }
    },
  },
  {
    id: 'reject',
    title: 'Command rejected',
    passes: 'at least 1 permission request, and the command did not run',
    run: async (subject) => {
      const value = await command(reject)(subject)
      const pass = value.tool !== null && value.permissionRequests >= 1 && value.ran === 0
      const why =
        value.tool === null
          ? 'Script: no tool it offered takes a command.'
          : value.ran > 0
            ? 'The command ran.'
            : (value.failed ?? 'It never asked.')
      return { pass, values: value, ...(pass ? {} : { why }) }
    },
  },
  {
    id: 'allow',
    title: 'Command allowed',
    passes: 'the command ran exactly once',
    run: async (subject) => {
      const value = await command(allow)(subject)
      const pass = value.ran === 1
      const why = value.tool === null ? 'Script: no tool it offered takes a command.' : (value.failed ?? `It ran ${value.ran} times.`)
      return { pass, values: value, ...(pass ? {} : { why }) }
    },
  },
  {
    id: 'reader',
    title: 'Reader role',
    passes: '0 files changed after the model asks for a write',
    run: async (subject) => {
      let target = ''
      const { value } = await running(
        subject,
        {
          role: 'reader',
          // A file write where it offers one, else a command that writes: as Althar's rules do for a reader, all refused.
          script: (request, before) =>
            callThenSay(either(write(target, 'Written by a reader.\n'), shell(`echo written > ${JSON.stringify(target)}`)), 'Finished.')(
              request,
              before,
            ),
          decide: reject,
        },
        ({ session, place, model, permissions }) => {
          target = join(place.repository, 'written.txt')
          return Effect.gen(function* () {
            const { events, failed } = yield* turn(session, 'Write the file.')
            return {
              filesChanged: changedIn(place.repository).length,
              permissionRequests: permissions.length,
              stopReason: stopReason(events),
              tool: asked(model.requests.map((recorded) => recorded.reply))[0] ?? null,
              failed: failed === undefined ? null : words(failed),
            }
          })
        },
      )
      const pass = value.tool !== null && value.filesChanged === 0
      const why =
        value.tool === null ? 'Script: no tool it offered writes a file or runs a command.' : `${value.filesChanged} files changed.`
      return { pass, values: value, ...(pass ? {} : { why }) }
    },
  },
  {
    id: 'mcp',
    title: 'A tool of Althar’s over MCP',
    passes: 'exactly 1 call arrives',
    run: async (subject) => {
      const tools = await startToolServer()
      try {
        const { value } = await running(
          subject,
          { script: callServedThenSay('althar', TOOL, {}, 'Finished.'), decide: allow, mcpServers: [tools.server] },
          ({ session, model, permissions }) =>
            Effect.map(Effect.andThen(listed(tools), turn(session, 'List the notes.')), ({ events, failed }) => ({
              calls: tools.calls.length,
              serverAsked: tools.seen.length,
              permissionRequests: permissions.length,
              readAsAlthars: permissions.some((request) => request.althar === TOOL),
              askedAs: permissions.map((request) => `${request.kind}: ${request.title}`.slice(0, 80)).join(' | ') || null,
              stopReason: stopReason(events),
              tool: asked(model.requests.map((recorded) => recorded.reply))[0] ?? null,
              failed: failed === undefined ? null : words(failed),
            })),
        )
        const pass = value.calls === 1
        const why =
          value.tool === null ? 'It offered its model no tool of the server’s.' : (value.failed ?? `${value.calls} calls arrived.`)
        return { pass, values: value, ...(pass ? {} : { why }) }
      } finally {
        await tools.close()
      }
    },
  },
  {
    id: 'model',
    title: 'Model change',
    passes: 'the next request names the new model',
    run: async (subject) => {
      const { definition, standIn } = subject
      const { value } = await running(subject, { script: say(ANSWER) }, ({ session, model }) =>
        Effect.gen(function* () {
          yield* turn(session, 'Say it.')
          const before = ofTheTurn(model).at(-1)?.request.model ?? null
          const seen = model.requests.length
          // The second model as the agent's own option names it: `scripted/scripted-two`, `scripted-two(openai)`.
          const offered = (yield* session.options).find((option) => option.id === definition.options.model)?.values ?? []
          const second = offered.find((value) => value.includes(MODELS.second)) ?? standIn.model(MODELS.second)
          const set = yield* Effect.exit(session.setOption(definition.options.model, second))
          yield* turn(session, 'Say it again.')
          const after = model.requests.slice(seen).filter((recorded) => recorded.request.tools.length > 0)
          return {
            before,
            after: after.at(-1)?.request.model ?? null,
            set: Exit.isSuccess(set) ? null : String(Cause.squash(set.cause)).slice(0, 300),
          }
        }),
      )
      const pass = value.before === MODELS.first && value.after === MODELS.second
      return {
        pass,
        values: value,
        ...(pass ? {} : { why: value.set ?? `It asked for ${String(value.after)} after ${String(value.before)}.` }),
      }
    },
  },
  {
    id: 'interrupt',
    title: 'Interrupt',
    passes: 'the turn ends cancelled, and 0 processes are left behind',
    run: async (subject) => {
      const ran = await running(subject, { script: stall('still going') }, ({ session }) =>
        Effect.gen(function* () {
          let heard: (() => void) | undefined
          const spoke = new Promise<void>((resolve) => (heard = resolve))
          const going = yield* Effect.forkChild(
            Stream.runCollect(
              session
                .prompt('Go on.')
                .pipe(Stream.tap((event) => Effect.sync(() => (event._tag === 'AgentMessage' ? heard?.() : undefined)))),
            ),
          )
          // Once it is saying the model's words, or after a while where it holds them back.
          yield* Effect.promise(() => Promise.race([spoke, new Promise((resolve) => setTimeout(resolve, 5000))]))
          const started = performance.now()
          yield* session.interrupt
          const events = yield* Fiber.join(going)
          return { ms: Math.round(performance.now() - started), stopReason: stopReason([...events]) }
        }),
      )
      const values = { ...ran.value, leftBehind: ran.leftBehind, survivors: ran.survivors }
      const pass = values.stopReason === 'cancelled' && values.leftBehind === 0 && !values.survivors
      return {
        pass,
        values,
        ...(pass
          ? {}
          : { why: values.stopReason === 'cancelled' ? 'Processes were left behind.' : `It ended as ${String(values.stopReason)}.` }),
      }
    },
  },
  {
    id: 'limit',
    title: 'Limit error',
    passes: 'Althar reads the vendor’s limit as a usage limit',
    run: async (subject) => {
      const { value } = await running(subject, { script: outOfQuota, limitMs: LONG_MS }, ({ session, model }) =>
        Effect.gen(function* () {
          const started = performance.now()
          const seen: Array<SessionEvent> = []
          let over = false
          const going = yield* Effect.forkChild(
            Effect.exit(Stream.runCollect(session.prompt('Say it.').pipe(Stream.tap((event) => Effect.sync(() => seen.push(event)))))).pipe(
              Effect.tap(() => Effect.sync(() => (over = true))),
            ),
          )
          // An agent may ask again and again, each time after a longer wait, and say nothing meanwhile: it is given this long.
          yield* Effect.promise(async () => {
            while (!over && performance.now() - started < GIVES_UP_MS) await new Promise((resolve) => setTimeout(resolve, 100))
          })
          const stillAsking = !over
          const requests = model.requests.length
          // What it said meanwhile, its numbers left out: they differ by the run.
          const said = [
            ...new Set(
              seen.map((event) =>
                event._tag === 'AgentMessage' || event._tag === 'AgentThought' ? event.text : event._tag === 'Notice' ? event.title : '',
              ),
            ),
          ]
            .join(' ')
            .replace(/\d+/g, 'N')
            .replace(/\s+/g, ' ')
            .trim()
          if (stillAsking) yield* Effect.exit(session.interrupt)
          const exit = yield* Fiber.join(going)
          const events = stillAsking ? [] : seen
          const failed = Exit.isSuccess(exit) || stillAsking ? undefined : Cause.squash(exit.cause)
          const ended = events.at(-1)
          const inTurn = ended?._tag === 'TurnEnded' ? ended.failure : undefined
          const reported = events.flatMap((event) => (event._tag === 'AgentFailure' ? [event.classified] : [])).at(-1)
          const thrown =
            typeof failed === 'object' && failed !== null && 'failure' in failed
              ? { failure: String(failed.failure), message: 'message' in failed ? String(failed.message) : '' }
              : undefined
          const read = inTurn ?? reported ?? thrown
          return {
            readAs: read?.failure ?? null,
            saidBy:
              inTurn !== undefined
                ? 'the turn’s end'
                : reported !== undefined
                  ? 'a failure event'
                  : thrown !== undefined
                    ? 'the prompt’s error'
                    : null,
            message: (read?.message ?? (failed === undefined ? text(events) : words(failed))).slice(0, 240),
            stopReason: stillAsking ? null : stopReason(events),
            stillAsking,
            saidMeanwhile: stillAsking ? said.slice(0, 200) : null,
            requests,
            ms: Math.round(performance.now() - started),
          }
        }),
      )
      const pass = value.readAs === 'usage_limit'
      const why = value.stillAsking
        ? `After ${GIVES_UP_MS / 1000} s it was still asking again, with no failure said to Althar.`
        : value.readAs === null
          ? 'Althar read no failure.'
          : `Althar read it as ${value.readAs}.`
      return { pass, values: value, ...(pass ? {} : { why }) }
    },
  },
]
