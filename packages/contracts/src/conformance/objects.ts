import { Effect } from 'effect'

import { OBJECT_KINDS } from '../sync/objects'
import { ensure, hearing, same } from './hearing'
import { heardObjects, newestObjects, unlikeReads } from './reads'
import { type Case, commandId } from './server'

/*
 * Objects on the log (sync plan, Phase 1; shape plan, 1.2): a watch that asks for objects of some kinds is sent, with
 * each change, what it moved of them, each as reads would give a client once nothing moves it; one that no longer shows
 * comes as gone; and a server says what it works each kind out by (`projections`), which a client keeps them by.
 */

export const objects: ReadonlyArray<Case> = [
  {
    name: 'objects: each card and project a change moved is what reads give once nothing moves it',
    run: (server) =>
      Effect.gen(function* () {
        const client = yield* server.connect()
        const projectId = yield* server.project
        yield* server.settled
        const from = (yield* client.GetConnectionInfo({})).positions
        const watch = yield* hearing(client.WatchFrom({ positions: from, objects: { kinds: ['card', 'project'] }, live: false }))
        const task = yield* client.CreateTask({ commandId: commandId(), projectId, title: 'Objects' })
        yield* client.RenameTask({ commandId: commandId(), taskId: task.id, title: 'Objects, renamed' })
        yield* client.RenameProject({ commandId: commandId(), projectId, name: 'Renamed' })
        yield* server.settled
        yield* watch.upTo((yield* client.GetConnectionInfo({})).positions, from)
        const heard = heardObjects(watch.heard)
        const kinds = new Set(heard.map((one) => (one.kind === 'gone' ? one.of : one.kind)))
        yield* same([...kinds].sort(), ['card', 'project'], 'It is sent the kinds it asked for, and only those')
        yield* same(yield* unlikeReads(server, client, [], heard), [], 'The newest of each is what reads give')
        const card = newestObjects(heard).find((one) => one.kind === 'card' && one.id === task.id)
        yield* same(card?.kind === 'card' ? card.task?.title : card, 'Objects, renamed', 'The card says the last title')
      }),
  },
  {
    name: 'objects: what no longer shows comes as gone',
    run: (server) =>
      Effect.gen(function* () {
        const client = yield* server.connect()
        const projectId = yield* server.project
        yield* client.CreateTask({ commandId: commandId(), projectId, title: 'Going' })
        yield* server.settled
        const from = (yield* client.GetConnectionInfo({})).positions
        const watch = yield* hearing(client.WatchFrom({ positions: from, objects: { kinds: ['project'] }, live: false }))
        yield* client.RemoveProject({ commandId: commandId(), projectId })
        yield* server.settled
        yield* watch.upTo((yield* client.GetConnectionInfo({})).positions, from)
        const project = newestObjects(heardObjects(watch.heard)).find((one) => one.id === projectId)
        yield* same(
          project === undefined ? project : [project.kind, project.kind === 'gone' ? project.of : null],
          ['gone', 'project'],
          'A project removed is gone',
        )
        yield* same(yield* unlikeReads(server, client, [], heardObjects(watch.heard)), [], 'What reads give says the same')
      }),
  },
  {
    name: 'objects: a server says what it works each kind out by, and passes over a kind it doesn’t make',
    run: (server) =>
      Effect.gen(function* () {
        const client = yield* server.connect()
        const projectId = yield* server.project
        yield* server.settled
        const info = yield* client.GetConnectionInfo({})
        for (const kind of OBJECT_KINDS)
          yield* ensure((info.projections?.[kind] ?? 0) >= 1, `It says what it works ${kind} out by`, info.projections)
        const watch = yield* hearing(
          client.WatchFrom({ positions: info.positions, objects: { kinds: ['card', 'no_such_kind'] }, live: false }),
        )
        const task = yield* client.CreateTask({ commandId: commandId(), projectId, title: 'Known' })
        yield* server.settled
        yield* watch.upTo((yield* client.GetConnectionInfo({})).positions, info.positions)
        const kinds = new Set(heardObjects(watch.heard).map((one) => (one.kind === 'gone' ? one.of : one.kind)))
        yield* same([...kinds], ['card'], 'A kind it doesn’t make is passed over, and the rest are sent')
        yield* ensure(
          heardObjects(watch.heard).some((one) => one.id === task.id),
          'The task’s card came',
        )
      }),
  },
]
