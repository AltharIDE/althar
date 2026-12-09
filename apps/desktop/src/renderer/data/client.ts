import {
  API_VERSION,
  codedError,
  errorWords,
  homeHas,
  homeLacks,
  homeTooOldFor,
  homeVersionRefusal,
  IsCommand,
  ownClientsOnly,
  refusedAs,
  refusingCalls,
  socketCanCall,
  type ClientIdentity,
  type ConnectionInfo,
  type FeedPositions,
  type FinderQuery,
  type GoalSetBy,
  type SearchDocuments,
} from '@althar/contracts'
import { checkedPositions, checkedWatch, keptPlaces } from './checkedWatch'

import {
  type TerminalChunk,
  type PlaceId,
  type StorageSize,
  type AlwaysScope,
  type AutomationDefinition,
  type BoardTask,
  type OnePressAction,
  type FoundAccount,
  type ProjectRulesView,
  type SandboxEdits,
  Api,
  ApiError,
  BACKGROUND,
  isKnownEvent,
  clientProtocol,
  LANE_HEADER,
  THREAD_ITEMS_AT_ONCE,
  type DomMessagePort,
  domPort,
  untraced,
  type ThreadItem,
  type WatchEvent,
  PictureApi,
  WorkerPreviewApi,
  WorkerSnapshotApi,
} from '@althar/contracts'
import { Cause, Context, Duration, Effect, Exit, Fiber, Layer, Option, SchemaAST, Scope, Stream } from 'effect'
import { type Rpc, RpcClient, type RpcGroup, RpcSchema } from 'effect/rpc'

/*
 * The data layer (ADR-010): the only code that talks to the runtime. It is
 * Effect inside; what it hands the view models is plain promises and a
 * subscription, so they stay ordinary React hooks.
 *
 * Every call of the API the window makes is a method here, made from the
 * contract (`Calls`): named as its tag is with a small first letter, and given
 * its payload as the contract has it, a command's without its id. A new call
 * needs nothing written here. What is written by hand (`Written`) does more
 * than pass a payload on, or isn't a call.
 *
 * Every command gets an id here. On a local connection, when its answer doesn't come back
 * (the runtime didn't answer, rather than said no), it is tried once more
 * with the same id, and the runtime answers the retry from the first one's
 * receipt instead of doing it twice. Remote commands are sent once and never replayed automatically.
 * A watch goes on in each of the home's logs from the window's own place in it: a local one picks up after a broken
 * stream; a remote one checks each place is its home's.
 */

/** What may change of a project's rules at once: any of it. */
export type ProjectRulesChange = { readonly projectId: string } & Partial<
  Omit<ProjectRulesView, 'projectId' | 'revision' | 'sandbox' | 'trustedBots' | 'suggestedBots'>
> & {
    /** The bots its leads hear, by their accounts, the list whole (code-hosts § Review and triage bots). */
    readonly trustedBots?: ReadonlyArray<string>
    /** What the person changed of what leads' sandboxes let through: each list's edits, whole. */
    readonly sandbox?: { readonly commands?: SandboxEdits; readonly hosts?: SandboxEdits }
    /** The revision a change that replaces a list was made against: refused where the rules have moved on since. */
    readonly expectedRevision?: number
  }

/** A card in Needs you settled with one press (DEV-173): a call's by the call, else its task's. */
export type OnePress =
  | { readonly taskId: string; readonly action: OnePressAction }
  | { readonly attentionId: string; readonly action: OnePressAction }

/**
 * What the window never calls of the API: what a worker serves its home (a launch's preview and its sockets, its files
 * and snapshots), and a picture by its digest, which the main process reads for the window.
 */
const OTHERS_GROUPS = [WorkerPreviewApi, WorkerSnapshotApi, PictureApi] as const

/**
 * Nor these: pairing a device by a code and registering or revoking its key, which the home's operator does, and what
 * the connection is, which `connect` reads before anything else and keeps as `connection`.
 */
const OTHERS_CALLS = [
  'IssueDevicePairing',
  'RegisterClientDevice',
  'RevokeClientDevice',
  'GetConnectionInfo',
] as const satisfies ReadonlyArray<RpcGroup.Rpcs<Api>['_tag']>

const UNREACHED: ReadonlySet<string> = new Set([...OTHERS_GROUPS.flatMap((group) => [...group.requests.keys()]), ...OTHERS_CALLS])

/** The API's calls the window may make: all but those. */
type Reached = Exclude<
  RpcGroup.Rpcs<Api>,
  { readonly _tag: RpcGroup.Rpcs<(typeof OTHERS_GROUPS)[number]>['_tag'] | (typeof OTHERS_CALLS)[number] }
>

/** What a call is given: its payload, a command's without the id the client makes for it. */
type Given<R extends Rpc.Any> =
  Rpc.PayloadConstructor<R> extends { readonly commandId: unknown }
    ? Omit<Rpc.PayloadConstructor<R>, 'commandId'>
    : Rpc.PayloadConstructor<R>

/** A payload with nothing it needs may be left out. */
type Arguments<P> = Partial<P> extends P ? [payload?: P] : [payload: P]

/**
 * Every call of the API the window makes, as the contract has it: named as its tag is with a small first letter
 * (`GetHome`, `getHome`), given its payload, and answering a promise as `settle` does. A stream isn't one: the client
 * watches its own way.
 */
export type Calls = {
  readonly [R in Reached as Rpc.SuccessSchema<R> extends RpcSchema.Stream<infer _A, infer _E> ? never : Uncapitalize<R['_tag']>]: (
    ...payload: Arguments<Given<R>>
  ) => Promise<Rpc.Success<R>>
}

/** The window's client: every call as `Calls` has it, and where one is written by hand, that one. */
export type Client = Written & Omit<Calls, keyof Written>

/**
 * What the client says its own way: a call that does more than pass its payload on (reads in batches, gives up on a
 * signal, answers with part of what the runtime does, goes through main) or streams; and what isn't a call.
 */
interface Written {
  /** What a connection to another computer's home is, read once by `connect` before anything else. */
  readonly connection?: ConnectionInfo
  /**
   * Tasks found by what they were about, best first: in one project, or every one; with no words, the ones changed last.
   * `signal` gives up on it, for a search no one waits on any more.
   */
  readonly getSearchDocuments: (after?: string, search?: FinderQuery, signal?: AbortSignal) => Promise<SearchDocuments>
  /**
   * Several items of a thread in one call, as `getThreadItem` reads each: by id, null for one it keeps for Althar and
   * never shows, or that has gone. Asked of more than one call takes, it reads in as many.
   */
  readonly getThreadItems: (threadId: string, itemIds: Iterable<string>) => Promise<ReadonlyMap<string, ThreadItem | null>>
  /**
   * Runs `start`, and every read it starts goes behind (`BACKGROUND`): a read nobody waits on, as the change feed starts
   * them to keep what a screen holds current, which the runtime answers a few at a time, after a press. What `start`
   * returns, as it returned it.
   */
  readonly behind: <A>(start: () => A) => A
  /** The next page of a project's settled tasks, older than the one settled at `before` (`taskId` breaking a tie): its tasks. */
  readonly getOlderSettled: (projectId: string, before: string, taskId: string) => Promise<ReadonlyArray<BoardTask>>
  /** What a place Althar keeps data in takes on disk (About › Storage), kept for the session by the runtime, or measured again on a refresh; `signal` gives up on it, which stops the walk when no one else waits. */
  readonly getStorageSize: (place: PlaceId, refresh: boolean, signal?: AbortSignal) => Promise<StorageSize>
  /** Makes an automation in a project, on this Mac: proposed, waiting for the person to turn it on, unless `on`. Its id, of what the runtime answers. */
  readonly makeAutomation: (input: {
    readonly projectId: string
    readonly definition: AutomationDefinition
    readonly on?: boolean
  }) => Promise<string>
  /**
   * The person's answer to a permission; with `always`, kept in the project's rules by that scope, one of those offered.
   * Where main answers permissions for this window (`connect`'s `answerPermission`), it goes through main.
   */
  readonly answer: (input: {
    readonly attentionId: string
    readonly decision: 'allow' | 'reject'
    readonly reason?: string
    readonly always?: AlwaysScope
  }) => Promise<void>
  /** Folders account switchers keep the agent's accounts in, not added yet: the list, of what the runtime answers. */
  readonly findAccounts: (agentId: string) => Promise<ReadonlyArray<FoundAccount>>
  /** What to tell the lead so its branch takes the pull request's commits in by merging, the note alone; they are fetched to its worktree first. */
  readonly mergeNote: (taskId: string, url?: string) => Promise<string>
  /** What a terminal prints, from what it printed so far, until it ends or `stop` is called; `onEnd` once the stream ends either way but `stop`. */
  readonly attachTerminal: (id: string, onChunk: (chunk: TerminalChunk) => void, onEnd: (failure?: unknown) => void) => () => void
  /**
   * Calls `listener` with each change after `from`, where a read said each of the home's logs stood (or from now), until
   * the returned function is called, and a log the window is to read again as `SnapshotRequired`; and `onWatching` each
   * time it starts listening, at first and again after it broke, when what streams only to those listening (an agent's
   * words, a command's output) may have been missed. `onReset` where the home refused the watch whole, and everything is
   * read again.
   */
  readonly watch: (listener: (event: WatchEvent) => void, from?: FeedPositions, onWatching?: () => void, onReset?: () => void) => () => void
  /** Closes the connection. */
  readonly close: () => Promise<void>
}

/** An agent to start on a thread; without a model or effort, the agent's own. */
export interface Start {
  readonly threadId: string
  readonly agentId: string
  readonly model?: string
  readonly effort?: string
}

/**
 * Tell a step's agent what to do, hand the step to an agent (on an account,
 * model and effort, where one was picked), wait for a usage limit's reset, or
 * abandon it.
 */
export type StuckAnswer =
  | { readonly kind: 'tell'; readonly note: string }
  | { readonly kind: 'retry'; readonly agentId: string; readonly accountId?: string; readonly model?: string; readonly effort?: string }
  | { readonly kind: 'wait' }
  | { readonly kind: 'abandon' }

/** A branch or a pull request to run, in a copy of its own (ADR-066); in a project of several repositories, which one's. */
export type RunRef =
  | { readonly branch: string; readonly repository?: string }
  | { readonly pullRequest: string; readonly repository?: string }

/**
 * What went wrong with a call, in words a view can show: the window's own words for its code, else what its home
 * said (`errorWords`).
 */
export const messageOf = (error: unknown): string =>
  error instanceof ApiError ? errorWords(error) : "Althar's runtime didn't answer. If it keeps happening, restart Althar."

/** A new command id, as the contract has them. */
export const newCommandId = (): string => `cmd_${globalThis.crypto.randomUUID().replaceAll('-', '')}`

/**
 * A new project's id, as the runtime makes them: `proj_` and a UUIDv7, so
 * ids sort by when they were made. The window makes one for a project before
 * it is made, to draw its mark from as it is named.
 */
export const newProjectId = (now: number = Date.now()): string => `proj_${uuidV7(now)}`

/** A new task's id, as the runtime makes them: the window makes one for an aside as + is pressed, to key its pill from then. */
export const newTaskId = (now: number = Date.now()): string => `task_${uuidV7(now)}`

/** A UUIDv7 as 32 hex digits: ids sort by when they were made. */
const uuidV7 = (now: number) => {
  const bytes = globalThis.crypto.getRandomValues(new Uint8Array(16))
  // 48 bits of milliseconds, then the version and the variant over the random rest.
  for (let i = 0; i < 6; i++) bytes[i] = Math.floor(now / 2 ** (8 * (5 - i))) % 256
  bytes[6] = ((bytes[6] ?? 0) & 0x0f) | 0x70
  bytes[8] = ((bytes[8] ?? 0) & 0x3f) | 0x80
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('')
}

/**
 * How deep the window is in `behind`: a read started meanwhile goes behind. It is said as the call is made, which is
 * synchronous, so only what `behind`'s `start` starts is behind, never a call made after it returns.
 */
let behindNow = 0

/** The header a read nobody waits on carries. */
const laneHeaders = { [LANE_HEADER]: BACKGROUND }

/**
 * Runs a call and settles its promise with the call's own failure, not Effect's wrapper around it, or stops it with
 * `signal`. One made while `behind` runs says so; the runtime puts a read so marked behind, and answers a command as it
 * comes either way.
 */
const settle = <A>(effect: Effect.Effect<A, unknown>, signal?: AbortSignal): Promise<A> =>
  Effect.runPromiseExit(
    behindNow > 0 ? RpcClient.withHeaders(effect, laneHeaders) : effect,
    signal === undefined ? undefined : { signal },
  ).then((exit) => {
    if (Exit.isSuccess(exit)) return exit.value
    throw Cause.squash(exit.cause)
  })

/**
 * A message as it streams, whole again, from what a watch that asked for deltas sends: each item's text as far as it
 * came, by id, for this run of the watch, the latest few more than the runtime keeps for it (`SENT_KEPT`), so any it
 * sends what was added to is here.
 */
const STREAMED_KEPT = 256
const wholeAgain = () => {
  const texts = new Map<string, string>()
  return (event: WatchEvent): WatchEvent | undefined => {
    if (event._tag !== 'Streaming' || event.offset === undefined) return event
    const { offset, ...rest } = event
    const before = offset === 0 ? '' : texts.get(event.itemId)
    // What came before it never came on this watch: nothing to add it to. The runtime sends each item whole first.
    if (before === undefined || before.length !== offset) return undefined
    const text = before + event.text
    texts.delete(event.itemId)
    texts.set(event.itemId, text)
    const oldest = texts.keys().next()
    if (texts.size > STREAMED_KEPT && oldest.done !== true) texts.delete(oldest.value)
    return { ...rest, text }
  }
}

/** How long before a command with no answer is tried again, once. */
const RETRY_AFTER = Duration.millis(300)

/** How long before a broken watch picks up again. */
const REWATCH_AFTER = Duration.seconds(1)

/** A command, under one id however often it is tried: once more when the runtime didn't answer, never when it said no. */
const retryingCommand = <A>(run: (commandId: string) => Effect.Effect<A, unknown>): Promise<A> => {
  const commandId = newCommandId()
  return settle(
    Effect.catchCause(run(commandId), (cause) => {
      const refused = Option.exists(Cause.findErrorOption(cause), (error) => error instanceof ApiError)
      return refused || Cause.hasInterruptsOnly(cause) ? Effect.failCause(cause) : Effect.andThen(Effect.sleep(RETRY_AFTER), run(commandId))
    }),
  )
}

/** How a connection sends a command: tried once more under its id on this computer's runtime, sent once to a home. */
type Command = <A>(run: (commandId: string) => Effect.Effect<A, unknown>) => Promise<A>

/**
 * Every call the window makes as the contract has it (`Calls`), through `api` as it is when the call is made: a query
 * settled, a command sent as `command` sends it. So a call this connection may not make is refused before it goes, and
 * one made while `behind` runs goes behind, as one written by hand is and does.
 */
const contractCalls = (api: object, command: Command): Calls => {
  const calls: Record<string, (payload?: object) => Promise<unknown>> = {}
  for (const rpc of Api.requests.values()) {
    const tag = rpc._tag
    if (UNREACHED.has(tag) || RpcSchema.isStreamSchema(rpc.successSchema)) continue
    // Made from the contract's list, a call is a name and a payload here; `Calls` says what each takes and answers.
    const call = (payload: object) => (Reflect.get(api, tag) as (payload: object) => Effect.Effect<unknown, unknown>)(payload)
    // A call that takes nothing is given nothing, whatever it is called with: `onClick={client.leftHome}`'s event is no payload.
    const ast = rpc.payloadSchema.ast
    const takes = SchemaAST.isObjects(ast) ? ast.propertySignatures.some((field) => field.name !== 'commandId') : !SchemaAST.isVoid(ast)
    const given = (payload: object | undefined) => (takes && payload !== undefined ? payload : {})
    calls[tag.charAt(0).toLowerCase() + tag.slice(1)] = Context.get(rpc.annotations, IsCommand)
      ? (payload) => command((commandId) => call({ commandId, ...given(payload) }))
      : (payload) => settle(call(given(payload)))
  }
  return calls as Calls
}

/** Connects to the runtime over a port, and keeps the connection until `close`. */
export const connect = async (
  port: DomMessagePort,
  expected?: ClientIdentity,
  answerPermission?: (answer: Parameters<Client['answer']>[0] & { readonly commandId: string }) => Promise<void>,
): Promise<Client> => {
  const scope = await Effect.runPromise(Scope.make())
  const rawApi = await Effect.runPromise(
    Effect.gen(function* () {
      const protocol = yield* Layer.build(clientProtocol(domPort(port)))
      return yield* RpcClient.make(Api, untraced).pipe(Effect.provideContext(protocol))
    }).pipe(
      Scope.provide(scope),
      Effect.onError(() => Scope.close(scope, Exit.void)),
    ),
  )
  let connection: ConnectionInfo | undefined
  try {
    if (expected !== undefined) {
      connection = await settle(rawApi.GetConnectionInfo({}).pipe(Effect.timeout('10 seconds')))
      // A home of another major version: which of the two to update, in words, with both versions.
      if (connection.apiVersion !== API_VERSION) throw homeVersionRefusal(connection.apiVersion)
      if (
        expected.role !== 'socket' ||
        connection.identity.role !== 'socket' ||
        connection.identity.homeId !== expected.homeId ||
        connection.identity.actorId !== expected.actorId ||
        connection.identity.deviceId !== expected.deviceId
      )
        throw new ApiError({ reason: 'AuthenticationFailed', message: 'This connection changed its expected home or authority.' })
      checkedPositions(connection.positions, expected.homeId)
    }
  } catch (error) {
    await Effect.runPromise(Scope.close(scope, Exit.void))
    throw error
  }
  const command: Command =
    expected === undefined ? retryingCommand : <A>(run: (id: string) => Effect.Effect<A, unknown>) => settle(run(newCommandId()))
  // On another computer's home, a call is refused before it goes where the home doesn't have it, being of an older
  // release, though a window on another computer could make it there; or where the home doesn't take it from this
  // window: by what it says this connection may call, where it says, else by what this app's own contracts allow a socket.
  const home = connection
  const api =
    home === undefined
      ? rawApi
      : refusingCalls(rawApi, (tag) => {
          if (homeTooOldFor(home, tag)) return homeLacks(tag)
          return (home.calls?.includes(tag) ?? socketCanCall(tag)) ? undefined : refusedHere(tag)
        })
  const written: Written = {
    ...(connection === undefined ? {} : { connection }),
    getSearchDocuments: (after, search, signal) =>
      settle(
        api.GetSearchDocuments({
          ...(after === undefined ? {} : { after }),
          ...(search === undefined ? {} : { search }),
        }),
        signal,
      ),
    getThreadItems: (threadId, itemIds) => {
      const asked = [...new Set(itemIds)]
      const calls = Array.from({ length: Math.ceil(asked.length / THREAD_ITEMS_AT_ONCE) }, (_, at) =>
        settle(api.GetThreadItems({ threadId, itemIds: asked.slice(at * THREAD_ITEMS_AT_ONCE, (at + 1) * THREAD_ITEMS_AT_ONCE) })),
      )
      return Promise.all(calls).then((read) => {
        const found = new Map<string, ThreadItem | null>(asked.map((id) => [id, null]))
        for (const item of read.flat()) found.set(item.id, item)
        return found
      })
    },
    behind: (start) => {
      behindNow += 1
      try {
        return start()
      } finally {
        behindNow -= 1
      }
    },
    getOlderSettled: (projectId, before, taskId) => settle(api.GetOlderSettled({ projectId, before, taskId })).then((older) => older.tasks),
    makeAutomation: ({ projectId, definition, on }) =>
      command((commandId) => api.MakeAutomation({ commandId, projectId, definition, ...(on === undefined ? {} : { on }) })).then(
        (made) => made.automationId,
      ),
    getStorageSize: (place, refresh, signal) => settle(api.GetStorageSize({ place, refresh }), signal),
    answer: (input) =>
      answerPermission === undefined
        ? command((commandId) => api.Answer({ commandId, ...input }))
        : answerPermission({ commandId: newCommandId(), ...input }),
    findAccounts: (agentId) => settle(api.FindAccounts({ agentId })).then((list) => list.found),
    mergeNote: (taskId, url) =>
      command((commandId) => api.MergeNote({ commandId, taskId, ...(url === undefined ? {} : { url }) })).then(({ note }) => note),
    attachTerminal: (id, onChunk, onEnd) => {
      const fiber = Effect.runFork(
        Stream.runForEach(api.AttachTerminal({ id }), (chunk) => Effect.sync(() => onChunk(chunk))).pipe(
          Effect.matchCause({
            onSuccess: () => onEnd(),
            onFailure: (cause) => {
              if (!Cause.hasInterruptsOnly(cause)) onEnd(Cause.squash(cause))
            },
          }),
        ),
      )
      return () => void Effect.runFork(Fiber.interrupt(fiber))
    },
    watch: (listener, from, onWatching, onReset) => {
      if (expected !== undefined) {
        const watching = checkedWatch(
          {
            watch: (positions) => Stream.filter(api.WatchFrom({ positions }), isKnownEvent),
            snapshot: () => api.ListProjects(),
          },
          expected.homeId,
          checkedPositions(from, expected.homeId),
          listener,
          onWatching,
          onReset,
        )
        const fiber = Effect.runFork(Effect.catchCause(watching, () => Scope.close(scope, Exit.void)))
        return () => void Effect.runFork(Fiber.interrupt(fiber))
      }
      // Each log's place, from what was read or, from now, as the watch first begins.
      let kept = from === undefined ? undefined : keptPlaces(from)
      const fresh = Effect.map(api.GetConnectionInfo({}), (info) => (kept = keptPlaces(info.positions)))
      const places = Effect.suspend(() => (kept !== undefined ? Effect.succeed(kept) : fresh))
      // A stream that ends or breaks starts again from each log's last change heard, so nothing in between is missed.
      // Said once the watch's request has gone, a moment after it starts, so a read made then comes after it on the port.
      const started = Effect.sync(() => void setTimeout(() => onWatching?.(), 0))
      // An agent's message comes as what was added since this run of the watch last sent it, and goes to listeners whole.
      const heard = Effect.flatMap(places, (at) => {
        const whole = wholeAgain()
        return Stream.runForEach(
          // An event of a type a newer home sends, and this window doesn't know, is passed over.
          Stream.onStart(Stream.filter(api.WatchFrom({ positions: at.positions(), deltas: true }), isKnownEvent), started),
          (event) =>
            Effect.map(at.heard(event), (placed) => {
              const shown = placed === undefined ? undefined : whole(placed)
              if (shown !== undefined) listener(shown)
            }),
        )
      })
      // The whole watch refused, its places none of the home's now (its store replaced under it): where each log stands
      // is read afresh, then everything read again after it, so nothing between is missed, and it goes on from there.
      const recovered = Effect.catchIf(
        heard,
        (failure) => refusedAs(failure, 'SnapshotRequired'),
        () =>
          Effect.andThen(
            fresh,
            Effect.sync(() => onReset?.()),
          ),
      )
      const fiber = Effect.runFork(Effect.forever(Effect.andThen(Effect.ignore(recovered), Effect.sleep(REWATCH_AFTER))))
      return () => void Effect.runFork(Fiber.interrupt(fiber))
    },
    close: () => Effect.runPromise(Scope.close(scope, Exit.void)),
  }
  return { ...contractCalls(api, command), ...written }
}

/** The port the preload hands the page, once the main process has made it. */
export const receivePort = (
  target: Pick<Window, 'addEventListener' | 'removeEventListener'> = window,
  signal?: AbortSignal,
): Promise<DomMessagePort> =>
  new Promise((resolve, reject) => {
    const aborted = () => {
      target.removeEventListener('message', onMessage)
      reject(new Error('The connection was cancelled.'))
    }
    if (signal?.aborted === true) {
      reject(new Error('The connection was cancelled.'))
      return
    }
    const onMessage = (event: MessageEvent) => {
      const port = event.ports[0]
      if (event.data !== 'althar:port' || port === undefined) return
      target.removeEventListener('message', onMessage)
      signal?.removeEventListener('abort', aborted)
      resolve(port)
    }
    target.addEventListener('message', onMessage)
    signal?.addEventListener('abort', aborted, { once: true })
  })

/**
 * A call the window's home doesn't take from it, refused before it goes: with a code of its own, so a screen can say
 * calmly what isn't shown here rather than an error. One only the person's own clients make, as pairing a device, no
 * home takes from this window, now or later (`ownClientsOnly`): refused as its home refuses it, saying where it's made.
 */
export const refusedHere = (tag: string) =>
  ownClientsOnly(tag)
    ? codedError({ _tag: 'Forbidden', why: 'admin' }, { detail: tag })
    : codedError({ _tag: 'HomeKeeps', call: tag }, { detail: tag })

/**
 * Whether this window may make a call: any, on this computer's own runtime;
 * on another computer's home, one the home has and says its connection may.
 * A home from before it said is taken to allow none of what came since, such
 * as making projects from a window: its window offers no more than it can do.
 */
export const canCall = (client: Pick<Client, 'connection'>, tag: string) =>
  client.connection === undefined || (homeHas(client.connection, tag) && (client.connection.calls?.includes(tag) ?? false))

/**
 * Whether this window sets goals, as `/goal` and the goal's controls offer to: any, on this computer's own runtime; on
 * another computer's home, only where the home says it has the call (`has`) and lists it for this connection. Every
 * release before goals came to a socket (v0.11.0 and host-v0.3.3 the last) lists `SetThreadGoal` in a socket's `calls`,
 * as its contract marked it, yet refuses it, and none of them says `has`: offered there, each press would be refused.
 */
export const setsGoals = (client: Pick<Client, 'connection'>) =>
  client.connection === undefined ||
  (canCall(client, 'SetThreadGoal') && (client.connection.identity.role !== 'socket' || client.connection.has !== undefined))

/**
 * Who a goal is set by once this window sets or changes it, as its home keeps it: the person, on this computer's own
 * runtime; another connection, on another computer's home, which this window reaches through the home's socket.
 */
export const goalsSetBy = (client: Pick<Client, 'connection'>): GoalSetBy =>
  client.connection === undefined ? 'person' : 'anotherConnection'

/**
 * Whether this window's home doesn't have a call it could make there, being of an older release: updating it there
 * would give it. One a window on another computer can't make anyway is held as before, whatever the home's age.
 */
export const homeLacksCall = (client: Pick<Client, 'connection'>, tag: string) =>
  client.connection !== undefined && homeTooOldFor(client.connection, tag)
