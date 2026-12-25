import { Effect, Stream } from 'effect'

import type { FeedPosition, FeedPositions } from '../workspaces/identities'
import { refusedAs } from '../versions/refusals'
import { changesIn, ensure, hearing, restartsIn, same } from './hearing'
import { type Case, type Client, commandId, type Server } from './server'

/*
 * `SnapshotRequired`, per log (shape plan, 1.1): a log a watch can't go on with from where the client stood in it is
 * read again from where it stands, said for that log alone, while every other log goes on from the client's place.
 * Each why a client's places can come to: ahead of the log or of no log here (`elsewhere`), not the change there now
 * (`mismatch`), none held in a log with changes (`unheld`), older than the log keeps (`too_old`), and a log that moved
 * under the watch (`moved`). Places of another workspace refuse the watch whole.
 */

/** Two projects, each with a task: where each log stands, and a change made on either as it is asked for. */
const twoProjects = (server: Server, client: Client) =>
  Effect.gen(function* () {
    const ids = [yield* server.project, yield* server.project] as const
    const tasks = [
      yield* client.CreateTask({ commandId: commandId(), projectId: ids[0], title: 'On a' }),
      yield* client.CreateTask({ commandId: commandId(), projectId: ids[1], title: 'On b' }),
    ] as const
    yield* server.settled
    const positions = (yield* client.GetConnectionInfo({})).positions
    let renamed = 0
    /** A change on a project's log, by renaming its task: the title it was given, which no other change has. */
    const change = (on: 0 | 1) =>
      Effect.suspend(() => {
        const title = `Renamed ${++renamed}`
        return Effect.as(client.RenameTask({ commandId: commandId(), taskId: tasks[on].id, title }), title)
      })
    return { a: ids[0], b: ids[1], positions, change }
  })

const placeIn = (positions: FeedPositions, log: string): FeedPosition =>
  positions.logs.find((one) => one.log === log) ?? { log, sequence: 0, checkpoint: null }

/** Positions with one log's place as given, or left out. */
const withPlace = (positions: FeedPositions, log: string, place: FeedPosition | undefined): FeedPositions => ({
  workspaceId: positions.workspaceId,
  logs: [...positions.logs.filter((one) => one.log !== log), ...(place === undefined ? [] : [place])],
})

/**
 * Watches from `from`, and checks it is told to read `log` again for `why`, from where the log stands (`at`), and
 * nothing else; then that `b`'s log goes on from the client's place there, and `log` from where it was told.
 */
const toldAlone = (
  server: Server,
  client: Client,
  setup: Effect.Success<ReturnType<typeof twoProjects>>,
  from: FeedPositions,
  why: string,
  at?: () => Effect.Effect<number, unknown>,
) =>
  Effect.gen(function* () {
    const { a, b, change } = setup
    const watch = yield* hearing(client.WatchFrom({ positions: from, live: false }))
    yield* watch.until((heard) => restartsIn(heard).length > 0, `it was told to read ${a} again`)
    const onB = yield* change(1)
    yield* watch.until((heard) => changesIn(heard).some((event) => event.renamedTo === onB), 'it heard the change on the other log')
    const [restart, ...more] = restartsIn(watch.heard)
    yield* same(more, [], 'Only the one log is read again')
    const stands = at === undefined ? placeIn((yield* client.GetConnectionInfo({})).positions, a).sequence : yield* at()
    yield* same([restart?.log, restart?.why], [a, why], `The log is read again for why it can't go on (${why})`)
    yield* ensure(restart?.position?.sequence === stands, 'It goes on from where the log stands', restart)
    // The other log from the client's own place: the first change after it is the next place there.
    const onTheOther = changesIn(watch.heard).find((event) => event.log === b)
    yield* same(onTheOther?.sequence, placeIn(from, b).sequence + 1, 'The other log goes on from the client’s place')
    // And the log read again goes on from where it was told.
    const onA = yield* change(0)
    yield* watch.until((heard) => changesIn(heard).some((event) => event.renamedTo === onA), 'it heard the change on the log read again')
    const next = changesIn(watch.heard).find((event) => event.log === a)
    yield* same(next?.sequence, (restart?.position?.sequence ?? 0) + 1, 'The log read again goes on from where it was told')
  })

/** A checkpoint no change has. */
const NO_CHANGE = '0'.repeat(32)

export const restarts: ReadonlyArray<Case> = [
  {
    name: 'snapshots: a place ahead of a log, or in no log here, is read again for that log alone (elsewhere)',
    run: (server) =>
      Effect.gen(function* () {
        const client = yield* server.connect()
        const setup = yield* twoProjects(server, client)
        const { a, positions } = setup
        const ahead = { ...placeIn(positions, a), sequence: placeIn(positions, a).sequence + 5 }
        yield* toldAlone(server, client, setup, withPlace(positions, a, ahead), 'elsewhere')
        // A log of no project here is forgotten: no place to go on from.
        const none = `proj_${NO_CHANGE}`
        const watch = yield* hearing(
          client.WatchFrom({ positions: withPlace(positions, none, { log: none, sequence: 3, checkpoint: NO_CHANGE }), live: false }),
        )
        yield* watch.until((heard) => restartsIn(heard).length > 0, 'it was told of the log that isn’t here')
        yield* same(
          restartsIn(watch.heard).map((one) => [one.log, one.why, one.position]),
          [[none, 'elsewhere', null]],
          'A log that isn’t here is read again, with nowhere to go on from',
        )
        // Another workspace's places refuse the watch whole.
        const elsewhere = { workspaceId: `home_${NO_CHANGE}`, logs: [] }
        const refused = yield* Effect.flip(Stream.runHead(client.WatchFrom({ positions: elsewhere, live: false })))
        yield* ensure(refusedAs(refused, 'SnapshotRequired'), 'Another workspace’s places refuse the watch', refused)
      }),
  },
  {
    name: 'snapshots: a place that isn’t the log’s change there is read again for that log alone (mismatch)',
    run: (server) =>
      Effect.gen(function* () {
        const client = yield* server.connect()
        const setup = yield* twoProjects(server, client)
        const { a, positions } = setup
        yield* toldAlone(server, client, setup, withPlace(positions, a, { ...placeIn(positions, a), checkpoint: NO_CHANGE }), 'mismatch')
      }),
  },
  {
    name: 'snapshots: a log with changes the client holds no place in is read again alone (unheld)',
    run: (server) =>
      Effect.gen(function* () {
        const client = yield* server.connect()
        const setup = yield* twoProjects(server, client)
        yield* toldAlone(server, client, setup, withPlace(setup.positions, setup.a, undefined), 'unheld')
      }),
  },
  {
    name: 'snapshots: a place older than its log keeps is read again for that log alone (too_old)',
    run: (server) =>
      Effect.gen(function* () {
        const client = yield* server.connect()
        const setup = yield* twoProjects(server, client)
        // Its place, then more after it, then the log trimmed to its last: the place is no longer kept.
        yield* setup.change(0)
        yield* server.settled
        yield* server.trim(setup.a)
        yield* toldAlone(server, client, setup, setup.positions, 'too_old')
      }),
  },
  {
    name: 'snapshots: a log that moves under a watch is read again alone, from where it is now (moved)',
    run: (server) =>
      Effect.gen(function* () {
        const client = yield* server.connect()
        const { a, b, positions, change } = yield* twoProjects(server, client)
        const watch = yield* hearing(client.WatchFrom({ positions, live: false }))
        // Once the watch is going, a's next change lands past its next place.
        const first = yield* change(1)
        yield* watch.until((heard) => changesIn(heard).some((event) => event.renamedTo === first), 'the watch to go')
        yield* server.jump(a)
        const onB = yield* change(1)
        yield* watch.until((heard) => changesIn(heard).some((event) => event.renamedTo === onB), 'it heard the next change on b')
        const restart = restartsIn(watch.heard)
        yield* same(
          restart.map((one) => [one.log, one.why]),
          [[a, 'moved']],
          'Only the log that moved is read again',
        )
        const stands = placeIn((yield* client.GetConnectionInfo({})).positions, a).sequence
        yield* ensure(restart[0]?.position?.sequence === stands, 'It goes on from where the log is now', restart)
        yield* ensure(stands > placeIn(positions, a).sequence + 1, 'The log moved past its next place')
        const onA = yield* change(0)
        yield* watch.until((heard) => changesIn(heard).some((event) => event.renamedTo === onA), 'it heard the change on a')
        const places = changesIn(watch.heard)
          .filter((event) => event.log === b)
          .map((event) => event.sequence)
        yield* same(
          places,
          Array.from({ length: places.length }, (_, n) => placeIn(positions, b).sequence + n + 1),
          'b goes on as it was',
        )
        const next = changesIn(watch.heard).find((event) => event.log === a)
        yield* same(next?.sequence, stands + 1, 'a goes on from where it was told')
      }),
  },
]
