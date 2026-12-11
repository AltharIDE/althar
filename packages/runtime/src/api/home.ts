import { API_VERSION, type ApiHandlers, type ApiError, type AgentStatus, type WatchEvent, codedError } from '@althar/contracts'
import { Ledger } from '@althar/persistence-sqlite'
import { Effect, Option, Queue, Stream } from 'effect'
import { SqlClient } from 'effect/sql'

import { Accounts } from '../agents/accounts/accounts'
import { contained } from '../store/instance/failures'
import { type AgentEntry, Agents, RuntimeConfig } from '../store/instance/config'
import { machineFacts } from './clients/homeFolders'
import { Instance } from '../store/instance/instance'
import { MachineLoad } from '../read/usage/machineLoad'
import { deltasFor, Live, newestOf, watchedKey, watchedOf } from '../store/instance/live'
import { missedReports } from '../agents/models/missedReports'
import { Models } from '../agents/models/models'
import { Installs } from '../agents/installs/installs'
import { Queries } from '../read/queries/queries'
import { Busy } from '../workflow/busy/busy'
import { timestamp } from '../store/records/records'
import { afterOpen, startup } from '../kit/background/startup'
import { anyOf } from '../agents/accounts/signIns'
import type { ApiKit } from './kit'

/** How often the change feed is read when nothing says it grew: a fallback, not the way changes arrive. */
const FEED_FALLBACK = '1 second'

/**
 * The home as a whole: its status, the change feed (Watch, WatchFrom), the home screen, and this computer.
 * Machine, load, places and missed reports; leaving the home screen.
 */
export const homeHandlers = ({ identity, api, personHome, cursorNow, accountStatus }: ApiKit) =>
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
    /*
     * Changes from the store's feed after `since`, or from now: the window
     * reads again what shows them. It reads when the ledger says the feed grew,
     * so it is quick when something happens and idle when nothing does, and
     * once a second in case a signal is ever missed.
     */
    const changes = (since: number | undefined, checked = false): Stream.Stream<WatchEvent, ApiError> =>
      Stream.unwrap(
        api(
          Effect.gen(function* () {
            // Listening starts before the first read, so nothing added in between is missed.
            const grown = Queue.take(yield* ledger.listen)
            const start = since ?? (yield* queries.cursor)
            return Stream.paginate(start, (cursor) =>
              api(
                Effect.gen(function* () {
                  const batch = yield* queries.changesSince(cursor, 500)
                  if (batch.length === 0) yield* Effect.raceFirst(grown, Effect.sleep(FEED_FALLBACK))
                  const events: ReadonlyArray<WatchEvent> = batch.map(({ checkpoint, renamedTo, renamedByAgent, ...change }) => ({
                    _tag: 'Changed',
                    ...change,
                    ...(renamedTo === null ? {} : { renamedTo, renamedByAgent: renamedByAgent === 1 }),
                    ...(checked ? { checkpoint } : {}),
                  }))
                  return [events, Option.some(batch.at(-1)?.cursor ?? cursor)] as const
                }),
              ),
            )
          }),
        ),
      )
    /*
     * What is happening now, for one watch: an agent's message or thought as
     * far as it has streamed, before the store has all of it; how full its
     * context is, as it says; a command's output; and what the runtime sends
     * whole as it changes. Each is whole, so a watch that falls behind is sent
     * the newest of each (`newestOf`), and nothing piles up for a window that
     * stopped reading. With `deltas`, a message comes as what was added since
     * this watch last sent it, not whole every time to every window.
     */
    const streaming = (deltas: boolean): Stream.Stream<WatchEvent> =>
      Stream.unwrap(
        Effect.gen(function* () {
          // Listening first, then what is being drafted now: nothing between is missed, and a newer draft takes its place.
          const subscribed = yield* live.subscribe
          const now = yield* live.drafting
          const events = Stream.flatMap(Stream.concat(Stream.fromIterable(now), subscribed), (event) => {
            const shown = watchedOf(event)
            return shown === undefined ? Stream.empty : Stream.make(shown)
          })
          const newest = yield* newestOf(events, watchedKey)
          if (!deltas) return newest
          const sent = deltasFor()
          return Stream.flatMap(newest, (event) => {
            const delta = sent(event)
            return delta === undefined ? Stream.empty : Stream.make(delta)
          })
        }),
      )
    return {
      WatchFrom: ({ position }) =>
        Stream.unwrap(
          Effect.gen(function* () {
            const latest = yield* api(cursorNow)
            if (position.homeId !== instance.homeId || position.cursor > latest)
              return yield* codedError({ _tag: 'SnapshotRequired', why: 'elsewhere' })
            const [entry] = yield* api(sql<{ checkpoint: string }>`SELECT checkpoint FROM change_log WHERE cursor = ${position.cursor}`)
            if (
              (position.cursor === 0 && position.checkpoint !== null) ||
              (position.cursor > 0 && (position.checkpoint === null || entry === undefined || entry.checkpoint !== position.checkpoint))
            )
              return yield* codedError({ _tag: 'SnapshotRequired', why: 'mismatch' })
            const [oldest] = yield* api(sql<{ cursor: number }>`SELECT min(cursor) AS cursor FROM change_log`)
            if (oldest?.cursor != null && position.cursor < oldest.cursor - 1)
              return yield* codedError({ _tag: 'SnapshotRequired', why: 'too_old' })
            return Stream.merge(changes(position.cursor, true), streaming(false))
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
      GetHome: ({ since, cached }) => api(queries.home(since, identity.deviceId, cached)),
      LeftHome: () =>
        api(
          Effect.gen(function* () {
            yield* sql`UPDATE devices SET home_looked_at = ${yield* timestamp} WHERE id = ${identity.deviceId}`
          }),
        ),
      GetLoad: () => api(machine.now),
      GetPlaces: () => api(busy.places),
      GetMissedReports: () => api(missedReports),
      Watch: ({ since, deltas }) => Stream.merge(changes(since), streaming(deltas === true)),
    } satisfies Partial<ApiHandlers>
  })
