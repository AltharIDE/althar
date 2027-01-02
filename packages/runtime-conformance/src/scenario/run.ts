import { createHash } from 'node:crypto'
import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { setTimeout } from 'node:timers/promises'

import { Api, type ApprovalChallenge, type ApproverEnrollment, IsCommand } from '@althar/contracts'
import { type Client, hearing, keptAfter, type Who } from '@althar/contracts/conformance'
import type { HostAct } from '@althar/connectors/testing'
import type { TestAsk } from '@althar/contracts/testing'
import { played, type Received, type Script, script, type Turn } from '@althar/provider-adapters/testing'
import { Context, Effect, Exit, Fiber, Scope, Stream } from 'effect'
import { RpcClient, RpcSchema } from 'effect/rpc'

import { approvalsOf } from '../process/approvals'
import { cloudHere } from '../process/cloud'
import { lineIn, lineSaid } from '../process/commandLine'
import { devicesOn, freePort, PHONE_HOST } from '../process/devices'
import { type WorkerAct, workerKeyOf, workersHere } from '../process/workers'
import { type ByHand, type Folder, homeOn } from '../process/home'
import { TOOLS, toolServerHere } from '../process/toolServer'
import { CLOCK } from '../process/processServer'
import { type AppAsk, type AppDoes, processRuntime } from '../process/processRuntime'
import type { Program } from '../process/programs'
import { scriptServer } from '../process/scriptServer'
import { seeded } from '../process/seeds'
import { diskOf } from './disk'
import type { Scenario, Step } from './scenario'
import {
  bindingsIn,
  idsIn,
  indexed,
  lastIn,
  type Places,
  placesIn,
  type Changed,
  type Put,
  type Refusing,
  putBeside,
  readTables,
  recorded,
  type Tables,
} from './tables'

/** What a step gave, as the wire carried it. */
export type Given = { readonly answer: unknown } | { readonly refused: unknown }

/** Everything a runtime gave as a scenario ran against it, as it gave it: what two are compared by (compare/compare.ts). */
export interface Ran {
  readonly program: string
  /** The run's own folder, in every path it made. */
  readonly root: string
  /** The ids its seed had: the same in every run. */
  readonly known: ReadonlySet<string>
  readonly steps: ReadonlyArray<{
    /** Its agents were at work as it ended, so what they had come to is a matter of time. */
    readonly during?: true
    readonly step: string
    readonly given: Given
    /** What the watch of the logs heard from the step before until this one settled. */
    readonly feed: ReadonlyArray<unknown>
  }>
  /** What its agents were started with, offered, prompted and answered. */
  readonly agents: Received & Pick<Script, 'given' | 'answered'>
  readonly tables: Tables
  /** What it left on the disk. */
  readonly disk: ReturnType<typeof diskOf>
  /** Where its store stood as each step had settled: what is past the last, stopping wrote. */
  readonly settles: ReadonlyArray<Places>
}

/** How long a call is asked again for what it is to say (`until`), in milliseconds. */
const UNTIL = 60_000

const nameOf = (step: Step) =>
  'call' in step
    ? step.call
    : 'watch' in step
      ? 'watch'
      : 'relaunch' in step
        ? `${step.relaunch} and relaunch`
        : 'byHand' in step
          ? 'by hand'
          : 'commitAt' in step
            ? 'its commit'
            : 'host' in step
              ? 'on the host'
              : 'app' in step
                ? `the app ${step.app === 'told' || step.app === 'asked' ? `was ${step.app}` : `asks ${step.app.type}`}`
                : 'beside' in step
                  ? 'beside'
                  : 'online' in step
                    ? step.online
                      ? 'online'
                      : 'offline'
                    : 'cloud' in step
                      ? 'the cloud'
                      : 'commandLine' in step
                        ? `the command line ${step.commandLine ? 'let in' : 'kept out'}`
                        : 'worker' in step
                          ? `the worker ${step.worker}`
                          : 'accounts' in step
                            ? `accounts ${step.accounts ? 'on' : 'off'}`
                            : 'enroll' in step
                              ? `${step.enroll} enrolls`
                              : 'pair' in step
                                ? `${step.pair} pairs`
                                : 'knock' in step
                                  ? `knocks at ${step.knock.path}`
                                  : 'cut' in step
                                    ? `${step.cut} cut`
                                    : 'answered' in step
                                      ? `${step.answered} answered`
                                      : 'starts' in step
                                        ? `starts ${step.starts}`
                                        : 'recorded' in step
                                          ? `${step.recorded.last} recorded`
                                          : 'there' in step
                                            ? 'there'
                                            : step.do

/** `value` with each reference in it (`Ref`), a key's too, what it names among `kept`, and a path after one's, of what is in that folder. */
const resolved = (value: unknown, kept: Readonly<Record<string, unknown>>): unknown => {
  if (typeof value === 'string' && value.startsWith('$')) {
    let at: unknown = kept
    const [named = '', ...inside] = value.slice(1).split('/')
    for (const part of named.split('.')) at = (at as Readonly<Record<string, unknown>> | undefined | null)?.[part]
    if (at === undefined) throw new Error(`No step before kept ${value}`)
    if (inside.length === 0) return at
    if (typeof at !== 'string') throw new Error(`What a step before kept as ${value} is no path`)
    return [at, ...inside].join('/')
  }
  if (Array.isArray(value)) return value.map((one) => resolved(one, kept))
  if (typeof value === 'object' && value !== null)
    return Object.fromEntries(Object.entries(value).map(([key, one]) => [resolved(key, kept), resolved(one, kept)]))
  return value
}

/**
 * The turns, each call's input with its references (`Ref`) what Althar last answered a call of that tool: a turn's messages, as
 * read_turn names them (`$read_turn.messages.0`), or what one lists (`$read_errands.0.id`); or what a step before kept; or a finding the turn's prompt names, by its
 * place there (`$found.0`).
 */
const asAnswered = (
  turns: Scenario['turns'],
  answered: () => Script['answered'],
  kept: Readonly<Record<string, unknown>>,
): Scenario['turns'] => {
  const names = (input: unknown): boolean =>
    typeof input === 'string'
      ? input.startsWith('$')
      : typeof input === 'object' && input !== null && Object.entries(input).flat().some(names)
  const named = (act: Turn[number]): Turn[number] => {
    if (!('call' in act) || typeof act.input === 'function' || !names(act.input)) return act
    const { input } = act
    const told = () =>
      Object.fromEntries(answered().flatMap(({ call, answer }) => (/^(?:\{|\[[{\]])/.test(answer) ? [[call, JSON.parse(answer)]] : [])))
    const found = (given: string) => [...given.matchAll(/^- (find_\w+) \[/gm)].map(([, id]) => id)
    return {
      ...act,
      input: (given: string) => resolved(input, { ...kept, ...told(), found: found(given) }) as Readonly<Record<string, unknown>>,
    }
  }
  return Object.fromEntries(Object.entries(turns ?? {}).map(([role, all]) => [role, all.map((turn) => turn.map(named))]))
}

const isData = (piece: unknown): piece is { readonly data: string } =>
  typeof (piece as { readonly data?: unknown } | undefined)?.data === 'string'

/** What a stream gave, with what a terminal printed in one piece, however it came. */
const joined = (given: ReadonlyArray<unknown>, more: unknown): ReadonlyArray<unknown> => {
  const [before, printed] = [given.at(-1), more] as ReadonlyArray<{ readonly _tag?: string; readonly data?: string } | undefined>
  return before?._tag === 'Data' && printed?._tag === 'Data'
    ? [...given.slice(0, -1), { ...before, data: `${before.data}${printed.data}` }]
    : [...given, more]
}

/** What came on a connection, message by message: the last call's answer, and what its streams gave. */
const wire = () => {
  let last: Given | undefined
  const events: Array<unknown> = []
  return {
    heard: (message: unknown) => {
      if (!Array.isArray(message) || message[0] !== 1) return
      const said = message[1] as {
        readonly _tag: string
        readonly values?: ReadonlyArray<unknown>
        readonly exit?: { readonly _tag: string; readonly value?: unknown; readonly cause?: ReadonlyArray<{ readonly error?: unknown }> }
      }
      if (said._tag === 'Chunk') events.push(...(said.values ?? []))
      if (said._tag === 'Exit' && said.exit !== undefined)
        last =
          said.exit._tag === 'Success'
            ? { answer: said.exit.value ?? null }
            : { refused: said.exit.cause?.map((one) => one.error ?? one) ?? null }
    },
    answer: () => {
      const given = last
      last = undefined
      return given
    },
    events: () => events.splice(0),
  }
}

/** A client, and what came on its connection. */
interface Speaking {
  readonly client: Client
  readonly said: ReturnType<typeof wire>
}

/** What the board and search keep of the record, a moment after it. */
const CATCH_UP: ReadonlySet<string> = new Set(['board_card_views', 'finder_dirty', 'finder_rows'])

/** Runs a scenario against a runtime of `program`'s, started for it on a copy of its seed, and stops it. */
export const run = (scenario: Scenario, program: Program): Effect.Effect<Ran, unknown> =>
  Effect.scoped(
    Effect.gen(function* () {
      const home = yield* Effect.acquireRelease(
        Effect.map(
          Effect.promise(async () => seeded(scenario.seed ?? 'empty')),
          (from) => homeOn(from, CLOCK),
        ),
        (made) => Effect.sync(made.remove),
      )
      const usesTools = JSON.stringify(scenario.folders ?? {}).includes(TOOLS)
      const tools = usesTools
        ? yield* Effect.acquireRelease(
            Effect.promise(() => toolServerHere()),
            (here) => Effect.promise(here.close),
          )
        : undefined
      const withTools = (made: Folder): Folder =>
        tools === undefined ? made : (JSON.parse(JSON.stringify(made).replaceAll(TOOLS, tools.address)) as Folder)
      const known = idsIn(home.profile)
      const commandId = (name: string | number) =>
        `cmd_${createHash('sha256').update(`${scenario.name}:${name}`).digest('hex').slice(0, 32)}`
      const kept: Record<string, unknown> = {
        command: new Proxy({}, { get: (_, name) => commandId(String(name)) }),
        worker: new Proxy({}, { get: (_, name) => workerKeyOf(String(name)) }),
        repository: Object.fromEntries((scenario.repositories ?? []).map((name) => [name, home.repository(name)])),
        made: Object.fromEntries(Object.entries(scenario.folders ?? {}).map(([name, made]) => [name, home.folder(name, withTools(made))])),
        binding: bindingsIn(home.profile),
        worktrees: join(home.root, 'worktrees'),
      }
      const turns: Script = script(asAnswered(scenario.turns, () => turns.answered, kept))
      const { path, received, waiting, ...agents } = yield* scriptServer(turns)
      const whole = yield* Effect.scope
      const does = [...(scenario.does ?? [])]
      /** What the app does of the next thing of this kind asked of it. */
      const doesNext = (asked: AppDoes['asked']) => {
        const at = does.findIndex((one) => one.asked === asked)
        return at === -1 ? undefined : (resolved(does.splice(at, 1)[0], kept) as AppDoes)
      }
      const port = yield* freePort
      const approvals = approvalsOf(() => Date.parse(runtime.now()))
      const cloud = scenario.steps.some((step) => 'cloud' in step)
        ? yield* Effect.acquireRelease(Effect.promise(cloudHere), (here) => Effect.promise(here.close))
        : undefined
      const workers = yield* Effect.acquireRelease(
        Effect.sync(() => workersHere(path)),
        (here) => Effect.sync(here.close),
      )
      let launches = 0
      const launched = (clock: string) =>
        Effect.gen(function* () {
          const running = yield* Scope.fork(whole)
          // Each launch's ids its own, as the ones before are in the store.
          const ids = ++launches === 1 ? scenario.name : `${scenario.name}, launch ${launches}`
          const start = {
            program,
            home,
            start: { clock, ids },
            script: path,
            waiting,
            does: doesNext,
            phones: { host: PHONE_HOST, port },
            attestationRoot: approvals.root,
            ...(cloud === undefined ? {} : { cloud: cloud.origin }),
            ...(scenario.pressure === undefined ? {} : { pressure: scenario.pressure }),
            ...(scenario.realAgents === undefined ? {} : { realAgents: scenario.realAgents }),
          }
          return { running, runtime: yield* Scope.provide(processRuntime(start), running) }
        })
      let { running, runtime } = yield* launched(CLOCK)

      const devices = devicesOn(port, () => Date.parse(runtime.now()))
      /** The paired devices come in to the API, each until it is cut. */
      const comeIn = new Map<string, Speaking & { readonly cut: Effect.Effect<void> }>()
      const deviceOf = (name: string) =>
        Effect.suspend(() => {
          const open = comeIn.get(name)
          if (open !== undefined) return Effect.succeed(open)
          const said = wire()
          return devices.connect(name, said.heard).pipe(
            Scope.provide(running),
            Effect.map((connected) => {
              const speaking = { ...connected, said }
              comeIn.set(name, speaking)
              return speaking
            }),
          )
        })

      /** The command line comes in once for each time it is let in. */
      let line: Speaking | undefined
      const lineOf = Effect.suspend(() => {
        if (line !== undefined) return Effect.succeed(line)
        const said = wire()
        return lineIn(home.profile, said.heard).pipe(
          Scope.provide(running),
          Effect.map((client) => (line = { client, said })),
        )
      })

      const clients = new Map<Who, Speaking>()
      const clientOf = (who: Who) =>
        Effect.suspend(() => {
          const open = clients.get(who)
          if (open !== undefined) return Effect.succeed(open)
          const said = wire()
          return runtime.connect(who, said.heard).pipe(
            Scope.provide(running),
            Effect.map((client) => {
              clients.set(who, { client, said })
              return { client, said }
            }),
          )
        })

      /** The calls asked and not waited for, each by its name. */
      const unanswered = new Map<string, Fiber.Fiber<Given, unknown>>()

      const positions = Effect.flatMap(clientOf('person'), ({ client }) =>
        Effect.map(client.GetConnectionInfo({}), (info) => info.positions),
      )
      /** The logs watched from `from` on a connection of their own, objects with them, the threads' items among them. */
      const watching = (threads: ReadonlyArray<string>, from: typeof positions extends Effect.Effect<infer P, infer _E> ? P : never) =>
        Effect.gen(function* () {
          const scope = yield* Scope.fork(running)
          const said = wire()
          const client = yield* Scope.provide(runtime.connect('person', said.heard), scope)
          const watch = yield* Scope.provide(
            hearing(
              client.WatchFrom({ positions: from, objects: { kinds: ['card', 'item', 'project'], threads: [...threads] }, live: false }),
            ),
            scope,
          )
          /** What it heard since last asked, once it has heard every log as far as it stands. */
          const heard = Effect.gen(function* () {
            yield* watch.upTo(yield* positions, from)
            return said.events()
          })
          return { heard, threads, at: () => keptAfter(from, watch.heard), close: Scope.close(scope, Exit.void) }
        })
      let feed = yield* watching([], yield* positions)

      /** What a stream says on a connection of its own, until it says `until`, and no further, or to its end. */
      const listened = (
        step: Extract<Step, { readonly call: string }>,
        payload: unknown,
        begun: () => void = () => {},
      ): Effect.Effect<Given, unknown> =>
        Effect.scoped(
          Effect.gen(function* () {
            const said = wire()
            const client = yield* runtime.connect(step.as ?? 'person', said.heard)
            const stream = (client[step.call] as unknown as (payload: unknown) => Stream.Stream<unknown, unknown>)(payload)
            let given: ReadonlyArray<unknown> = []
            /** The end of the words waited for, in the last of what it gave: of what it printed, or of an event as a whole. */
            const upTo = () => {
              const last = given.at(-1)
              if (step.until === undefined || last === undefined) return undefined
              const at = (isData(last) ? last.data : JSON.stringify(last)).indexOf(step.until)
              return at === -1 ? undefined : at + step.until.length
            }
            const listening = Stream.runForEachWhile(stream, (one) =>
              Effect.sync(() => {
                given = joined(given, one)
                begun()
                return upTo() === undefined
              }),
            )
            yield* Effect.exit(Effect.timeout(listening, UNTIL))
            const end = upTo()
            const last = given.at(-1)
            if (end !== undefined && isData(last))
              return { answer: [...given.slice(0, -1), { _tag: 'Data', data: last.data.slice(0, end) }] }
            // Which events came before the one waited for goes by when it was asked.
            if (end !== undefined) return { answer: [last] }
            const ended = said.answer()
            if (ended === undefined || ('answer' in ended && step.until !== undefined))
              return yield* Effect.fail(new Error(`${scenario.name}: ${step.call} never said ${step.until}: ${JSON.stringify(given)}`))
            return 'refused' in ended ? ended : { answer: given }
          }),
        )

      const command = (step: Extract<Step, { readonly call: string }>, index: number) => {
        const rpc = Api.requests.get(step.call)
        const its = rpc !== undefined && Context.get(rpc.annotations, IsCommand) ? { commandId: commandId(step.command ?? index) } : {}
        return { ...its, ...(resolved(step.with ?? {}, kept) as object) }
      }
      /** A call of a client's, whose messages `said` reads. */
      const asking = (
        { client, said }: Speaking,
        step: Pick<Extract<Step, { readonly call: string }>, 'call' | 'by' | 'approval'>,
        payload: unknown,
      ) => {
        const { approval } = step
        const headers =
          approval === undefined
            ? {}
            : approvals.approves(approval.signedBy ?? step.by ?? '', resolved(approval.of, kept) as ApprovalChallenge)
        const call = client[step.call] as unknown as (payload: unknown) => Effect.Effect<unknown, unknown>
        return Effect.gen(function* () {
          // What the connection was told before is no answer to this call: one its client refuses would take it for its own.
          said.answer()
          const exit = yield* Effect.exit(RpcClient.withHeaders(call(payload), headers))
          // One its own client refused, as with a payload the contract doesn't take, never reached the runtime.
          return said.answer() ?? (yield* Effect.flatMap(exit, () => Effect.die(new Error(`${step.call} was never answered`))))
        })
      }

      /** Waits for what only the computer's own time brings. */
      const comes = (what: string, has: () => boolean) =>
        Effect.gen(function* () {
          const from = Date.now()
          while (!has()) {
            if (Date.now() - from > UNTIL) return yield* Effect.fail(new Error(`${scenario.name}: never came to ${what}`))
            yield* Effect.promise(() => setTimeout(20))
          }
        })

      const take = (step: Step, index: number): Effect.Effect<Given, unknown> =>
        Effect.gen(function* () {
          if ('watch' in step) {
            const next = yield* watching(resolved(step.watch, kept) as ReadonlyArray<string>, feed.at())
            yield* feed.close
            feed = next
            return { answer: null }
          }
          if ('relaunch' in step) {
            yield* step.relaunch === 'quit' ? runtime.stop : runtime.crash
            const clock = runtime.now()
            clients.clear()
            comeIn.clear()
            line = undefined
            yield* Scope.close(running, Exit.void)
            ;({ running, runtime } = yield* launched(clock))
            feed = yield* watching(feed.threads, feed.at())
            return { answer: null }
          }
          if ('byHand' in step) {
            for (const one of resolved(step.byHand, kept) as ReadonlyArray<ByHand>) yield* Effect.sync(() => home.byHand(one))
            return { answer: null }
          }
          if ('pair' in step) {
            const code = resolved(step.code, kept) as string
            const says = devices.read(code)
            const sends = { ...(yield* devices.claim(step.pair, code)), ...step.changed }
            const answered = yield* devices.knock({ path: '/v1/pairing/complete', sends })
            const { status, says: body } = answered as {
              readonly status?: number
              readonly says?: { readonly device?: { readonly deviceId: string } }
            }
            if ((status === 200) !== (step.refused !== true))
              return yield* Effect.fail(new Error(`${scenario.name}, step ${index + 1}: pairing gave ${JSON.stringify(answered)}`))
            if (body?.device !== undefined) devices.keep(step.pair, code, body.device.deviceId)
            return { answer: { code: says, answered } }
          }
          if ('enroll' in step) {
            const { enroll, by, keep: _keep, refused: isRefused, ...otherwise } = step
            const enrollment = resolved(by, kept) as ApproverEnrollment
            const payload = { commandId: commandId(index), ...approvals.enrolls(enroll, enrollment, otherwise) }
            const given = yield* asking(yield* deviceOf(enroll), { call: 'EnrollApprover' }, payload)
            if ('refused' in given !== (isRefused === true))
              return yield* Effect.fail(new Error(`${scenario.name}, step ${index + 1}: enrolling gave ${JSON.stringify(given)}`))
            return given
          }
          if ('knock' in step) return { answer: yield* devices.knock(resolved(step.knock, kept) as typeof step.knock) }
          if ('commandLine' in step) {
            yield* runtime.commandLine(step.commandLine)
            const said = yield* Effect.promise(() => lineSaid(home.profile, step.commandLine))
            if (step.commandLine) return { answer: said }
            line = undefined
            const found = yield* Effect.scoped(Effect.flip(lineIn(home.profile, () => {})))
            return { answer: { said, found: found instanceof Error ? found.message : String(found) } }
          }
          if ('cut' in step) {
            yield* (yield* deviceOf(step.cut)).cut
            comeIn.delete(step.cut)
            return { answer: null }
          }
          if ('commitAt' in step) return { answer: home.commitAt(resolved(step.commitAt, kept) as string) }
          if ('host' in step) {
            yield* Effect.sync(() => home.onHost(resolved(step.host, kept) as ReadonlyArray<HostAct>))
            return { answer: null }
          }
          if ('beside' in step) {
            yield* Effect.sync(() => putBeside(home.profile, resolved(step.beside, kept) as ReadonlyArray<Put | Changed | Refusing>))
            return { answer: null }
          }
          if ('app' in step) {
            const { app } = step
            return { answer: yield* app === 'told' || app === 'asked' ? runtime[app] : runtime.app(resolved(app, kept) as AppAsk) }
          }
          if ('online' in step) {
            yield* runtime.online(step.online)
            return { answer: null }
          }
          if ('cloud' in step) {
            yield* Effect.promise(async () => cloud?.quiet())
            if (step.cloud === 'heard') return { answer: cloud?.heard() }
            cloud?.act(step.cloud)
            return { answer: null }
          }
          if ('worker' in step) {
            const does = resolved(step.does, kept) as WorkerAct
            return { answer: (yield* Effect.promise(() => workers.act(step.worker, does))) ?? null }
          }
          if ('accounts' in step) {
            yield* runtime.accounts(step.accounts)
            return { answer: null }
          }
          if ('answered' in step) {
            const asked = unanswered.get(step.answered)
            if (asked === undefined) return yield* Effect.fail(new Error(`${scenario.name}: nothing asked before is ${step.answered}`))
            unanswered.delete(step.answered)
            return yield* Fiber.join(asked)
          }
          if ('starts' in step) {
            if (step.starts === 'held') agents.holdStarts()
            if (step.starts === 'let') agents.letStart()
            if (step.starts === 'reached') yield* comes('an agent starting', () => agents.starting() > 0)
            return { answer: null }
          }
          if ('there' in step) {
            const path = resolved(step.there, kept) as string
            yield* comes(step.there, () => existsSync(path))
            return { answer: null }
          }
          if ('recorded' in step) {
            yield* comes(JSON.stringify(step.recorded), () => recorded(home.profile, step.recorded))
            return { answer: null }
          }
          if ('do' in step) {
            const { keep: _keep, during: _during, ...asked } = step
            return { answer: yield* runtime.ask(resolved(asked, kept) as TestAsk) }
          }
          const rpc = Api.requests.get(step.call)
          const payload = command(step, index)
          const streams = rpc !== undefined && RpcSchema.isStreamSchema(rpc.successSchema)
          if (step.unanswered !== undefined && streams) {
            // Listened to from here: what the steps after bring comes once it has said how things stand.
            let begins = false
            const listening = listened(step, payload, () => (begins = true))
            unanswered.set(step.unanswered, yield* Effect.forkIn(listening, whole))
            yield* comes(`${step.call} saying how things stand`, () => begins)
            return { answer: null }
          }
          if (step.unanswered !== undefined) {
            // On a connection of its own, as each reads the answer that came last.
            const said = wire()
            const client = yield* Scope.provide(runtime.connect(step.as ?? 'person', said.heard), running)
            unanswered.set(step.unanswered, yield* Effect.forkIn(asking({ client, said }, step, payload), whole))
            return { answer: null }
          }
          if (streams) {
            const given = yield* listened(step, payload)
            if ('refused' in given !== (step.refused === true))
              return yield* Effect.fail(new Error(`${scenario.name}, step ${index + 1}: ${step.call} gave ${JSON.stringify(given)}`))
            return given
          }
          const asked = asking(
            yield* step.over !== undefined ? lineOf : step.by === undefined ? clientOf(step.as ?? 'person') : deviceOf(step.by),
            step,
            payload,
          )
          let given = yield* asked
          const { until } = step
          const from = Date.now()
          const says = () => until === undefined || !('answer' in given) || JSON.stringify(given.answer).includes(until)
          // An answer is read in parts, at once: one that says the words may have read its others before what brought them, so it is
          // asked once more with that over.
          const saysAtRest = Effect.gen(function* () {
            if (!says()) return false
            if (until === undefined || !('answer' in given)) return true
            yield* 'during' in step && step.during === true ? runtime.under : runtime.settled
            given = yield* asked
            return says()
          })
          while (!(yield* saysAtRest)) {
            if (Date.now() - from > UNTIL)
              return yield* Effect.fail(
                new Error(`${scenario.name}, step ${index + 1}: ${step.call} never said ${until}: ${JSON.stringify(given)}`),
              )
            yield* Effect.promise(() => setTimeout(20))
            given = yield* asked
          }
          if (step.either !== true && 'refused' in given !== (step.refused === true))
            return yield* Effect.fail(
              new Error(
                `${scenario.name}, step ${index + 1}: ${step.call} was ${step.refused === true ? 'answered' : 'refused'}: ${JSON.stringify(given)}`,
              ),
            )
          return given
        })

      const steps: Array<Ran['steps'][number]> = []
      const settles: Array<Places> = []
      for (const [index, step] of scenario.steps.entries()) {
        kept.last = lastIn(home.profile)
        const given = yield* take(step, index)
        if ('keep' in step && step.keep !== undefined && 'answer' in given) kept[step.keep] = given.answer
        // Nothing is over while a call is still to be answered: what is written meanwhile is of the step that waits for it.
        if (unanswered.size > 0) {
          settles.push(settles.at(-1) ?? placesIn(home.profile))
          steps.push({ step: `${index + 1} ${nameOf(step)}`, given, feed: [] })
          continue
        }
        yield* 'during' in step && step.during === true ? runtime.under : runtime.settled
        settles.push(placesIn(home.profile))
        // What a change by hand sets going ends in its own time: where the next step waits for it, it is heard with that step.
        const next = scenario.steps[index + 1]
        const waited = 'byHand' in step && next !== undefined && 'until' in next && next.until !== undefined
        steps.push({
          step: `${index + 1} ${nameOf(step)}`,
          given,
          feed: waited ? [] : yield* feed.heard,
          ...('during' in step && step.during === true ? { during: true as const } : {}),
        })
      }
      if (unanswered.size > 0)
        return yield* Effect.fail(new Error(`${scenario.name}: never waited for ${[...unanswered.keys()].join(', ')}`))
      yield* Effect.promise(() => indexed(home.profile))
      // The board and search catch up on the computer's own time, so how far they get as Althar stops an agent at work goes by
      // how fast it does: what they keep is read before.
      const before = scenario.leftAtWork === true ? readTables(home.profile) : {}
      const caughtUp = Object.fromEntries(Object.entries(before).filter(([name]) => CATCH_UP.has(name)))
      yield* runtime.stop
      // Left at work, a role may have turns it never came to, or be prompted past its last: what was played went as written.
      const wrong = turns.wrong.filter((one) => !one.includes('was prompted after its last scripted turn'))
      const asLeft = { ...turns, coordinator: [], lead: [], reviewer: [], helper: [], wrong }
      yield* Effect.sync(() => played(scenario.leftAtWork === true ? asLeft : turns))
      return {
        program: program.name,
        root: home.root,
        known,
        steps,
        agents: { ...received, given: turns.given, answered: turns.answered },
        tables: { ...readTables(home.profile), ...caughtUp },
        disk: diskOf(home),
        // The record as one window, where which step wrote what is no part of what either does, and the feed the store keeps too
        // where no step's feed is compared (`Scenario.compared`).
        settles: settles.map(({ cursor, sequence }) => {
          const anyStep = scenario.compared !== undefined && !scenario.compared.some((where) => where.startsWith('feed'))
          return { cursor: anyStep ? Infinity : cursor, sequence: anyStep || scenario.recordInAnyOrder === true ? Infinity : sequence }
        }),
      }
    }),
  )
