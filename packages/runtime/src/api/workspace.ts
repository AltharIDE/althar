import { randomUUID } from 'node:crypto'

import {
  API_VERSION,
  type ApiHandlers,
  type ApiError,
  type AgentStatus,
  type FeedPosition,
  type ObjectsWanted,
  type WatchEvent,
  codedError,
} from '@althar/contracts'
import { Ledger } from '@althar/persistence-sqlite'
import { Effect, Option, Queue, Semaphore, Stream } from 'effect'
import { SqlClient } from 'effect/sql'

import { Accounts } from '../agents/accounts/accounts'
import { contained } from '../store/instance/failures'
import { type AgentEntry, Agents, RuntimeConfig } from '../store/instance/config'
import { machineFacts } from './clients/workspaceFolders'
import { Instance } from '../store/instance/instance'
import { MachineLoad } from '../read/usage/machineLoad'
import { deltasFor, Live, newestOf, type Watched, watchedKey, watchedOf } from '../store/instance/live'
import { Presence } from '../store/instance/presence'
import { NotFound } from '../kit/errors/errors'
import { missedReports } from '../agents/models/missedReports'
import { Models } from '../agents/models/models'
import { Installs } from '../agents/installs/installs'
import { Queries } from '../read/queries/queries'
import type { LookedAt } from '../read/queries/thread'
import { Busy } from '../workflow/busy/busy'
import { timestamp } from '../store/records/records'
import { afterOpen, startup } from '../kit/background/startup'
import { anyOf } from '../agents/accounts/signIns'
import type { ApiKit } from './kit'

/** How often the change feed is read when nothing says it grew: a fallback, not the way changes arrive. */
const FEED_FALLBACK = '1 second'

/**
 * The workspace as a whole: its status, the change feed (Watch, WatchFrom), the home screen, and this computer.
 * Machine, load, places and missed reports; leaving the home screen.
 */
export const workspaceHandlers = ({ identity, api, positioned, personHome, cursorNow, accountStatus }: ApiKit) =>
  Effect.gen(function* () {
    const machine = yield* MachineLoad
    const queries = yield* Queries
    const live = yield* Live
    const accounts = yield* Accounts
    const installs = yield* Installs
    const models = yield* Models
    const instance = yield* Instance
    const sql = yield* SqlClient.SqlClient
    const ledger = yield* Ledger
    const agents = yield* Agents
    const config = yield* RuntimeConfig
    const busy = yield* Busy
    const presence = yield* Presence
    // This connection, as who is looking is told by it (`Presence`): its own presence goes as it closes.
    const connection = randomUUID()
    yield* Effect.addFinalizer(() => presence.leave(connection))
    // What it says of where it looks, one at a time, so the last said is the place that stands.
    const saying = Semaphore.makeUnsafe(1)
    /*
     * An agent, with its accounts: each check starts the agent's own status
     * command, in the account's home. An agent that couldn't be looked at
     * says so on its own, and every other agent is shown as it is.
     */
    const signIn = (entry: AgentEntry, recheck: boolean) =>
      Effect.gen(function* () {
        const statuses = yield* Effect.forEach(
          yield* accounts.of(entry.definition.id),
          (account) =>
            // Checked again, one being signed in in Terminal is asked its models afresh: the sign-in may be done now.
            recheck ? Effect.andThen(models.signInChecked(account.id), accountStatus(account, recheck)) : accountStatus(account, recheck),
          { concurrency: 'unbounded' },
        )
        const install = yield* installs.state(entry.definition)
        return {
          id: entry.definition.id,
          name: entry.definition.name,
          installed: entry.definition.cli === undefined || install.located !== null,
          kept: install.located?.whose === 'althar',
          download:
            install.downloadable && install.size !== null
              ? { size: install.size, installing: install.installing, pinned: install.pinned }
              : null,
          // Left with no account, as when the person removed its last, it is signed out, as Limits and the pickers read it.
          signIn: statuses.length === 0 ? 'signed_out' : anyOf(statuses.map((account) => account.signIn)),
          login: entry.definition.signIn.login,
          version: yield* installs.version(entry.definition).pipe(contained('Status.version', () => null, entry.definition.id)),
          ways: entry.definition.signIn.inApp?.ways ?? [],
          accounts: statuses,
          addsAccounts: entry.definition.home.accounts !== 'one',
          ...(entry.definition.native === undefined && entry.definition.signIn.logout !== undefined ? { signsOut: true } : {}),
          guide: entry.definition.cli?.guide ?? null,
          ...(install.noBuild ? { noBuild: true } : {}),
          problem: null,
        } satisfies AgentStatus
      }).pipe(
        contained(
          'Status.agent',
          (): AgentStatus => ({
            id: entry.definition.id,
            name: entry.definition.name,
            installed: true,
            kept: false,
            download: null,
            signIn: 'unknown',
            login: entry.definition.signIn.login,
            version: null,
            ways: entry.definition.signIn.inApp?.ways ?? [],
            accounts: [],
            addsAccounts: entry.definition.home.accounts !== 'one',
            // Nothing that might be what failed: its command is read no more here.
            guide: null,
            problem: `Althar couldn't check ${entry.definition.name}. Its log has the details.`,
          }),
          entry.definition.id,
        ),
      )
    /** A log as the wire names it: a project's by its id, the workspace's own ('' in the store) by the workspace's. */
    const wireLog = (log: string) => (log === '' ? instance.workspaceId : log)
    const position = (log: string, sequence: number, checkpoint: string | null) => ({
      log: wireLog(log),
      sequence,
      checkpoint: sequence === 0 ? null : checkpoint,
    })
    /** A log to read again, from `position` on, while the others go on: by why (the contract's `SnapshotRequired`). */
    const restart = (
      log: string,
      why: Extract<WatchEvent, { _tag: 'SnapshotRequired' }>['why'],
      at: { readonly sequence: number; readonly checkpoint: string | null } | null,
    ): WatchEvent => ({
      _tag: 'SnapshotRequired',
      log: wireLog(log),
      why,
      position: at === null ? null : position(log, at.sequence, at.checkpoint),
    })
    /*
     * Changes from the store's feed, from the cursor `start`, each in the log it is on, in the order of the cursor: the
     * window reads again what shows them. In each log, it goes on from the last place it sent (`sent`, by
     * log), and passes over one at or before it, which the client has, or reads again. A log met after a gap moved
     * under the watch, and is said to (`moved`), from where it is now. One not in `sent` is a project's made since the
     * watch began, from its start; a watch from now (`fromNow`) takes it from wherever it meets it. It reads when the
     * ledger says the feed grew, so it is quick when something happens and idle when nothing does, and once a second in
     * case a signal is ever missed. The watch begins (`begin`) once it listens, so nothing added in between is missed.
     * Asked for objects (`wanted`), each change comes with what it moved of them, made once for every watch
     * (read/queries/objects.ts); and to the client of whoever made it, with the command that caused it.
     */
    const changes = (
      begin: Effect.Effect<
        { readonly start: number; readonly sent: Map<string, number>; readonly said: ReadonlyArray<WatchEvent> },
        ApiError
      >,
      wanted: ObjectsWanted | undefined,
      fromNow = false,
    ): Stream.Stream<WatchEvent, ApiError> =>
      Stream.unwrap(
        api(
          Effect.gen(function* () {
            const grown = Queue.take(yield* ledger.listen)
            // While it watches, what it asks for is kept as it is made.
            if (wanted !== undefined) yield* queries.askingObjects(wanted)
            const { start, sent, said } = yield* begin
            const read = Stream.paginate(start, (cursor) =>
              api(
                Effect.gen(function* () {
                  const batch = yield* queries.changesSince(cursor, 500)
                  if (batch.length === 0) yield* Effect.raceFirst(grown, Effect.sleep(FEED_FALLBACK))
                  const events: Array<WatchEvent> = []
                  // The changes it sends: one passed over, which the client has, or in a log said moved, moved nothing it holds.
                  const going: Array<(typeof batch)[number]> = []
                  for (const one of batch) {
                    const { log, sequence, checkpoint, renamedTo, renamedByAgent, actorId, commandId, ...change } = one
                    const last = sent.get(log) ?? (fromNow ? sequence - 1 : 0)
                    if (sequence <= last) continue
                    sent.set(log, sequence)
                    if (sequence > last + 1) {
                      events.push(restart(log, 'moved', { sequence, checkpoint }))
                      continue
                    }
                    going.push(one)
                    events.push({
                      _tag: 'Changed',
                      ...change,
                      log: wireLog(log),
                      sequence,
                      checkpoint,
                      ...(renamedTo === null ? {} : { renamedTo, renamedByAgent: renamedByAgent === 1 }),
                      ...(commandId !== null && actorId === identity.actorId ? { command: commandId } : {}),
                    })
                  }
                  // What they moved of the objects it asked for, each with the last change that moved it.
                  const objects = wanted === undefined || going.length === 0 ? undefined : yield* queries.objectsFor(going, wanted)
                  const told =
                    objects === undefined || objects.size === 0
                      ? events
                      : events.map((event) => {
                          const moved = event._tag === 'Changed' ? objects.get(event.cursor) : undefined
                          return moved === undefined ? event : { ...event, objects: [...moved] }
                        })
                  return [told, Option.some(batch.at(-1)?.cursor ?? cursor)] as const
                }),
              ),
            )
            return Stream.concat(Stream.fromIterable(said), read)
          }),
        ),
      )
    /*
     * Where a watch from a client's places starts in each log the workspace has. A place it holds goes on from there, if it is
     * one of the log's; else the log is read again from where it stands now: the place is ahead of it or of no log here
     * (`elsewhere`), older than the log keeps (`too_old`), or isn't the change it was (`mismatch`). A log it holds no
     * place in is read again (`unheld`) where it has changes, whenever it began, as the client can't know what it holds;
     * one with none yet, or none until after the watch began, a project made meanwhile, comes from its start; an archived
     * project's is only followed. The feed is read from the earliest change any of them goes on after, or from now.
     */
    const from = (positions: ReadonlyArray<FeedPosition>) =>
      Effect.gen(function* () {
        // Where the feed stands first, then the logs: what lands between is read from the feed, or is in what is read again.
        const now = yield* cursorNow
        const logs = new Map((yield* queries.logs).map((log) => [log.log, log]))
        const sent = new Map<string, number>()
        const said: Array<WatchEvent> = []
        // The cursor each log the client holds goes on after.
        const after: Array<number> = []
        const held = new Set<string>()
        for (const place of positions) {
          const log = place.log === instance.workspaceId ? '' : place.log
          if (held.has(log)) continue
          held.add(log)
          const kept = logs.get(log)
          if (kept === undefined) {
            said.push(restart(log, 'elsewhere', null))
            continue
          }
          const head = { sequence: kept.head, checkpoint: kept.headCheckpoint }
          // Older than the log keeps before it is checked, as a place no longer kept has no change to match.
          const pruned = kept.oldest !== null && (place.sequence === 0 ? kept.oldest > 1 : place.sequence < kept.oldest)
          const found = place.sequence === 0 || pruned ? undefined : yield* queries.place(log, place.sequence)
          const why =
            place.sequence > kept.head
              ? 'elsewhere'
              : pruned
                ? 'too_old'
                : (place.sequence === 0 ? place.checkpoint !== null : found?.checkpoint !== place.checkpoint)
                  ? 'mismatch'
                  : undefined
          if (why !== undefined) {
            said.push(restart(log, why, head))
            sent.set(log, kept.head)
            continue
          }
          sent.set(log, place.sequence)
          after.push(found?.cursor ?? (kept.firstCursor === null ? now : kept.firstCursor - 1))
        }
        for (const kept of logs.values()) {
          if (held.has(kept.log)) continue
          if (kept.archived === 1 || kept.head === 0) sent.set(kept.log, kept.head)
          // Begun after where the feed stood, it is all in what the feed is read from.
          else if (kept.firstCursor !== null && kept.firstCursor > now) sent.set(kept.log, 0)
          else {
            said.push(restart(kept.log, 'unheld', { sequence: kept.head, checkpoint: kept.headCheckpoint }))
            sent.set(kept.log, kept.head)
          }
        }
        return { start: Math.min(now, ...after), sent, said }
      })
    /*
     * What is happening now, for one watch (the live lane): an agent's message
     * or thought as far as it has streamed, before the store has all of it;
     * how full its context is, as it says; a command's output; who else is
     * looking at what; and what the runtime sends whole as it changes. Each is
     * whole, so a watch that falls behind is sent the newest of each
     * (`newestOf`), and nothing piles up for a window that stopped reading.
     * With `deltas`, a message comes as what was added since this watch last
     * sent it, not whole every time to every window.
     */
    const streaming = (deltas: boolean): Stream.Stream<Watched> =>
      Stream.unwrap(
        Effect.gen(function* () {
          // Listening first, then what is being drafted and who is looking now: nothing between is missed, and a newer
          // one of each takes its place.
          const subscribed = yield* live.subscribe
          const now = [...(yield* live.drafting), ...(yield* presence.now)]
          // The presences this watch was told of, in a place it sees: told again where one goes or moves out of sight.
          const told = new Set<string>()
          const shown = (event: Parameters<typeof watchedOf>[0]) =>
            Effect.gen(function* () {
              const watched = watchedOf(event)
              // Who this connection's own person is looking at, it knows.
              if (watched === undefined || (watched._tag === 'Presence' && watched.id === connection)) return undefined
              if (watched._tag !== 'Presence')
                return !('threadId' in watched) || (yield* sees({ threadId: watched.threadId })) ? watched : undefined
              const { at } = watched
              const seen =
                at !== null &&
                ((at.threadId === null && at.projectId === null) ||
                  (yield* sees(at.threadId === null ? { projectId: at.projectId ?? '' } : { threadId: at.threadId })))
              if (seen) {
                told.add(watched.id)
                return watched
              }
              // Gone, or moved where this connection doesn't see: told it went, where it was told of it.
              return told.delete(watched.id) ? { ...watched, at: null } : undefined
            })
          const events = Stream.concat(Stream.fromIterable(now), subscribed).pipe(
            Stream.mapEffect(shown),
            Stream.filter((event): event is Watched => event !== undefined),
          )
          const newest = yield* newestOf(events, watchedKey)
          if (!deltas) return newest
          const sent = deltasFor()
          return Stream.flatMap(newest, (event) => {
            const delta = sent(event)
            return delta === undefined ? Stream.empty : Stream.make(delta)
          })
        }),
      )
    /** The changes, and what happens now beside them unless the client hears that apart (`WatchLive`). */
    const withLive = (changed: Stream.Stream<WatchEvent, ApiError>, live: boolean | undefined, deltas: boolean | undefined) =>
      live === false ? changed : Stream.merge(changed, streaming(deltas === true))
    /**
     * Whether this connection sees a place, as the feed shows it: a project not archived, and a thread in one, unless it
     * is another person's coordinator thread. Each place is looked up once a connection, on the readers; one that can't
     * be read isn't seen.
     */
    const placesSeen = new Map<string, LookedAt | undefined>()
    const lookUp = (place: { readonly projectId?: string; readonly threadId?: string }) =>
      Effect.gen(function* () {
        const key = place.threadId ?? `project:${place.projectId ?? ''}`
        if (placesSeen.has(key)) return placesSeen.get(key)
        const found = yield* queries.lookedAt(place)
        placesSeen.set(key, found)
        return found
      })
    const seenBy = (at: LookedAt | undefined) => at !== undefined && (at.owner === null || at.owner === identity.actorId)
    const sees = (place: { readonly projectId?: string; readonly threadId?: string }) =>
      Effect.map(lookUp(place), seenBy).pipe(Effect.orElseSucceed(() => false))
    /** Where a client says its person looks: a thread's project and task, found by the thread; a project; or the workspace. */
    const placeOf = (projectId: string | undefined, threadId: string | undefined) =>
      Effect.gen(function* () {
        if (threadId === undefined && projectId === undefined) return { projectId: null, threadId: null, taskId: null }
        const at = yield* queries.lookedAt(threadId === undefined ? { projectId: projectId ?? '' } : { threadId })
        if (at === undefined || !seenBy(at))
          return yield* new NotFound(threadId === undefined ? { kind: 'project', id: projectId ?? '' } : { kind: 'thread', id: threadId })
        return { projectId: at.projectId, threadId: at.threadId, taskId: at.taskId }
      })
    return {
      WatchFrom: ({ positions, deltas, objects, live }) =>
        Stream.unwrap(
          Effect.gen(function* () {
            // Another workspace's places, or another database's of this workspace: none of its logs goes on from them here.
            if (positions.workspaceId !== instance.workspaceId) return yield* codedError({ _tag: 'SnapshotRequired', why: 'elsewhere' })
            return withLive(changes(api(from(positions.logs)), objects), live, deltas)
          }),
        ),
      Status: ({ recheck }) =>
        Effect.map(
          api(
            afterOpen(
              startup(
                'agent-checks',
                Effect.forEach(agents.list, (entry) => startup(`agent-${entry.definition.id}`, signIn(entry, recheck === true)), {
                  concurrency: 'unbounded',
                }),
              ),
            ),
          ),
          (statuses) => ({
            apiVersion: API_VERSION,
            appVersion: config.appVersion,
            agents: statuses,
          }),
        ),
      // The facts of the computer, and where the person's chats with no project go on it, where it is theirs alone and keeps one.
      GetMachine: () =>
        api(
          Effect.zipWith(machineFacts(personHome), queries.computerPlace, (machine, place) =>
            config.ownComputer === undefined || place === null
              ? machine
              : { ...machine, chats: { projectId: place, computer: config.ownComputer.name } },
          ),
        ),
      GetHome: ({ since, cached }) => api(positioned(queries.home(since, identity.deviceId, cached))),
      LeftHome: () =>
        api(
          Effect.gen(function* () {
            yield* sql`UPDATE devices SET home_looked_at = ${yield* timestamp} WHERE id = ${identity.deviceId}`
          }),
        ),
      GetLoad: () => api(machine.now),
      GetPlaces: () => api(busy.places),
      GetMissedReports: () => api(missedReports),
      Watch: ({ deltas, objects, live }) =>
        withLive(
          changes(api(Effect.map(queries.cursor, (start) => ({ start, sent: new Map<string, number>(), said: [] }))), objects, true),
          live,
          deltas,
        ),
      // Its own request, so neither it nor the logs' watch waits for the client to take the other's batches.
      WatchLive: ({ deltas }) => streaming(deltas === true),
      SayPresence: ({ projectId, threadId }) =>
        api(
          saying.withPermits(1)(
            Effect.flatMap(placeOf(projectId, threadId), (at) =>
              presence.say(connection, { actorId: identity.actorId, deviceId: identity.deviceId }, at),
            ),
          ),
        ),
    } satisfies Partial<ApiHandlers>
  })
