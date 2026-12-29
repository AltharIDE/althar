import { Effect } from 'effect'

import { changesIn, ensure, hearing, same } from './hearing'
import { type Case, commandId } from './server'

/*
 * Commands (shape plan, "The protocol"; sync plan, 1.5): each carries the id its client made, and the same id again is
 * a retry, answered from the first one's receipt with nothing done twice. What a command changes says so, with its id,
 * to the watches of whoever sent it, so a press its client holds lets go on it, and to nobody else's.
 */

export const commands: ReadonlyArray<Case> = [
  {
    name: 'commands: a retry with the same id is answered from the first one’s receipt, and changes nothing again',
    run: (server) =>
      Effect.gen(function* () {
        const client = yield* server.connect()
        const projectId = yield* server.project
        yield* server.settled
        const from = (yield* client.GetConnectionInfo({})).positions
        const watch = yield* hearing(client.WatchFrom({ positions: from, live: false }))
        const making = commandId()
        const made = yield* client.CreateTask({ commandId: making, projectId, title: 'Once' })
        const again = yield* client.CreateTask({ commandId: making, projectId, title: 'Once' })
        yield* same(again.id, made.id, 'A retry answers with what the first made')
        const renaming = commandId()
        yield* client.RenameTask({ commandId: renaming, taskId: made.id, title: 'Renamed once' })
        yield* client.RenameTask({ commandId: renaming, taskId: made.id, title: 'Renamed once' })
        yield* server.settled
        yield* watch.upTo((yield* client.GetConnectionInfo({})).positions, from)
        const tasks = (yield* client.ListTasks({ projectId })).tasks
        yield* same(
          tasks.map((task) => task.id),
          [made.id],
          'One task was made',
        )
        const renames = changesIn(watch.heard).filter((event) => event.aggregateId === made.id && event.renamedTo !== undefined)
        yield* same(
          renames.map((event) => event.renamedTo),
          ['Renamed once'],
          'One rename is on the log',
        )
      }),
  },
  {
    name: 'commands: a change names the command that caused it to its sender’s watch, and to no other person’s',
    run: (server) =>
      Effect.gen(function* () {
        const person = yield* server.connect('person')
        const other = yield* server.connect('actor')
        const projectId = yield* server.project
        yield* server.settled
        const from = (yield* person.GetConnectionInfo({})).positions
        const mine = yield* hearing(person.WatchFrom({ positions: from, live: false }))
        const theirs = yield* hearing(other.WatchFrom({ positions: from, live: false }))
        const making = commandId()
        const task = yield* person.CreateTask({ commandId: making, projectId, title: 'Caused' })
        yield* server.settled
        const now = (yield* person.GetConnectionInfo({})).positions
        yield* mine.upTo(now, from)
        yield* theirs.upTo(now, from)
        const ofTask = changesIn(mine.heard).filter((event) => event.aggregateType === 'task' && event.aggregateId === task.id)
        yield* ensure(ofTask.length > 0, 'The task’s change is on the log', mine.heard)
        yield* same(ofTask[0]?.command, making, 'The sender’s watch hears the command that made it')
        // The same changes, at the same places, to another person's watch: none names a command, none being theirs.
        yield* same(
          changesIn(theirs.heard).map((event) => [event.log, event.sequence]),
          changesIn(mine.heard).map((event) => [event.log, event.sequence]),
          'Both watches hear the same changes',
        )
        const named = changesIn(theirs.heard).filter((event) => event.command !== undefined)
        yield* same(named, [], 'Another person’s watch hears no command of the sender’s')
      }),
  },
]
