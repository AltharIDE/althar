import { Effect, Exit, Scope } from 'effect'

import { changesIn, ensure, hearing, keptAfter, restartsIn, same } from './hearing'
import { heardObjects, newestObjects } from './reads'
import { type Case, commandId } from './server'

/*
 * Subscribing (shape plan, "The protocol"): a client watches a project from where it stands in each log and is sent
 * every change after, with what each moved, in order; it keeps the last place it heard, and a watch from there goes on
 * with nothing missed and nothing sent twice.
 */

export const subscribing: ReadonlyArray<Case> = [
  {
    name: 'subscribing: a project’s changes and objects come in order, each once, across a reconnect from the places kept',
    run: (server) =>
      Effect.gen(function* () {
        const client = yield* server.connect()
        const projectId = yield* server.project
        yield* server.settled
        const { positions: from } = yield* client.ListProjects()
        if (from === undefined) return yield* ensure(false, 'The projects say where each log stood as they were read')
        const task = yield* client.CreateTask({ commandId: commandId(), projectId, title: 'Named 0' })
        const titles = Array.from({ length: 6 }, (_, n) => `Named ${n + 1}`)
        const rename = (title: string) => client.RenameTask({ commandId: commandId(), taskId: task.id, title })
        const watching = { objects: { kinds: ['card'] }, live: false } as const

        // A watch from before the task, closed once it has heard as far as the logs then stood.
        const first = yield* Scope.make()
        const before = yield* hearing(client.WatchFrom({ positions: from, ...watching })).pipe(Scope.provide(first))
        for (const title of titles.slice(0, 3)) yield* rename(title)
        yield* server.settled
        yield* before.upTo((yield* client.GetConnectionInfo({})).positions, from)
        yield* Scope.close(first, Exit.void)
        const kept = keptAfter(from, before.heard)

        // Changes while it isn't watching, then a watch from the places it kept, and one more change as it watches.
        for (const title of titles.slice(3, 5)) yield* rename(title)
        const after = yield* hearing(client.WatchFrom({ positions: kept, ...watching }))
        yield* rename(titles[5] ?? '')
        yield* server.settled
        const now = (yield* client.GetConnectionInfo({})).positions
        yield* after.upTo(now, kept)

        const heard = [...before.heard, ...after.heard]
        yield* same(restartsIn(heard), [], 'Places kept from what was heard go on, each log from its own')
        // In each log, every place from where the client stood to where the log stands now, once each and in order.
        for (const { log, sequence } of now.logs) {
          const begun = from.logs.find((one) => one.log === log)?.sequence ?? 0
          const places = changesIn(heard)
            .filter((event) => event.log === log)
            .map((event) => event.sequence)
          yield* same(
            places,
            Array.from({ length: Math.max(0, sequence - begun) }, (_, n) => begun + n + 1),
            `The places of log ${log}, from ${begun}: each once, in order, none missed`,
          )
        }
        const renames = changesIn(heard).flatMap((event) =>
          event.aggregateType === 'task' && event.aggregateId === task.id && event.renamedTo !== undefined ? [event.renamedTo] : [],
        )
        yield* same(renames, titles, 'Each rename comes once, in the order it was made')
        const card = newestObjects(heardObjects(heard)).find((one) => one.kind === 'card' && one.id === task.id)
        yield* same(card?.kind === 'card' ? card.task?.title : card, titles.at(-1), 'The newest card heard has the last title')
      }),
  },
]
