import { Effect, Exit, Scope } from 'effect'

import { type HeardEvent, type HeardLiveLaneEvent, PRESENCE_LASTS } from '../api/workspace'
import type { ItemObject } from '../sync/objects'
import { refusedAs } from '../versions/refusals'
import { changesIn, ensure, hearing, same } from './hearing'
import { heardObjects, newestObjects, unlikeReads } from './reads'
import { type Case, type Client, commandId, type Server } from './server'

/*
 * The live lane (shape plan, 1.3): what happens now, apart from the logs and never in them. An agent's message reaches
 * a client as it streams, on a watch of its own, and its log has only the item, made and written whole, never each
 * save of it on the way. Neither the lane nor the logs waits for a client to take the other's. Who is looking where is
 * said by a client and heard by the others that see the place, every one there as a watch begins, and goes when its
 * connection goes or when it isn't said again in time.
 */

/** The live lane's events, as a client tells them from the logs'. */
const LIVE = new Set([
  'Streaming',
  'Context',
  'Background',
  'Launches',
  'Terminals',
  'PlanUsage',
  'CloudAccount',
  'Drafting',
  'Output',
  'Presence',
])

type Presence = Extract<HeardLiveLaneEvent, { readonly _tag: 'Presence' }>
const presencesIn = (heard: ReadonlyArray<HeardEvent | HeardLiveLaneEvent>): ReadonlyArray<Presence> =>
  heard.flatMap((event) => (event._tag === 'Presence' ? [event] : []))
/** Where each presence heard stands now, by its id: the last heard of it. */
const presentIn = (heard: ReadonlyArray<HeardLiveLaneEvent>) => new Map(presencesIn(heard).map((one) => [one.id, one]))
const liveIn = (heard: ReadonlyArray<HeardEvent | HeardLiveLaneEvent>) => heard.filter((event) => LIVE.has(event._tag))
const streamedIn = (heard: ReadonlyArray<HeardEvent | HeardLiveLaneEvent>) =>
  heard.flatMap((event) => (event._tag === 'Streaming' ? [event] : []))

type Message = ItemObject & { readonly item: { readonly kind: 'agent_message' } }
/** The agent's messages in what a watch was sent, each as it was sent last. */
const messagesIn = (heard: ReadonlyArray<HeardEvent>): ReadonlyArray<Message> =>
  newestObjects(heardObjects(heard)).flatMap((one) => (one.kind === 'item' && one.item?.kind === 'agent_message' ? [one as Message] : []))

/**
 * A task in a project of its own, settled, and where each log stands. Its coordinator's thread is where a case's agent
 * talks, as a server that runs no task's agents yet runs that one.
 */
const aTask = (server: Server, client: Client, title: string) =>
  Effect.gen(function* () {
    const projectId = yield* server.project
    const task = yield* client.CreateTask({ commandId: commandId(), projectId, title })
    yield* server.settled
    const coordinator = (yield* client.ListProjects()).projects.find((one) => one.id === projectId)?.coordinatorThreadId ?? ''
    yield* ensure(coordinator !== '', 'The project has a coordinator')
    return { projectId, task, coordinator, from: (yield* client.GetConnectionInfo({})).positions }
  })

/** The server's agent started on a thread and given a turn: it says its message, in pieces. */
const asked = (server: Server, client: Client, threadId: string) =>
  Effect.gen(function* () {
    yield* client.StartSession({ commandId: commandId(), threadId, agentId: server.agent.id })
    yield* client.Send({ commandId: commandId(), threadId, body: 'Go on.', disposition: 'after_current' })
    // What is said in one burst is one turn: it goes to the agent once a moment has gone by with nothing more.
    yield* server.lapse('1 second')
  })

/** Until a watch of a thread's items was sent the agent's message written whole. */
const writtenWhole = (
  server: Server,
  watch: { readonly until: (check: (heard: ReadonlyArray<HeardEvent>) => boolean, what: string) => Effect.Effect<void> },
) =>
  watch.until(
    (heard) => messagesIn(heard).some((one) => one.item.content.text === server.agent.pieces.join('')),
    'the agent’s message to be written whole',
  )

export const liveLane: ReadonlyArray<Case> = [
  {
    name: 'live lane: an agent’s message streams to the lane and to a watch merged with it, and its log has it made and written whole',
    run: (server) =>
      Effect.gen(function* () {
        const client = yield* server.connect()
        const phone = yield* server.connect('device')
        const { task, coordinator, from } = yield* aTask(server, client, 'Streams')
        const threads = [coordinator]
        const logs = yield* hearing(client.WatchFrom({ positions: from, objects: { kinds: ['item'], threads }, live: false }))
        const quiet = yield* hearing(client.Watch({ objects: { kinds: ['item'], threads }, live: false }))
        // A watch of the changes that doesn't say, as every client before the lane: the lane comes merged into it.
        const merged = yield* hearing(client.WatchFrom({ positions: from }))
        const live = yield* hearing(client.WatchLive({ deltas: true }))
        // Each watch listens before the agent starts, as the protocol itself shows: the lane's hear a presence said after
        // they opened, and the one from now hears a change made after it opened.
        yield* phone.SayPresence({ threadId: coordinator })
        const toldOf = (heard: ReadonlyArray<HeardEvent | HeardLiveLaneEvent>) =>
          presencesIn(heard).some((one) => one.at?.threadId === coordinator)
        yield* live.until(toldOf, 'the lane to listen')
        yield* merged.until(toldOf, 'the merged watch to listen')
        yield* client.RenameTask({ commandId: commandId(), taskId: task.id, title: 'Streams, watched' })
        yield* quiet.until((heard) => changesIn(heard).some((one) => one.renamedTo === 'Streams, watched'), 'the watch from now to listen')

        yield* asked(server, client, coordinator)
        yield* writtenWhole(server, logs)
        yield* writtenWhole(server, quiet)
        const messages = messagesIn(logs.heard)
        const ids = new Set(messages.map((one) => one.id))
        yield* live.until((heard) => streamedIn(heard).some((one) => ids.has(one.itemId)), 'it streamed on the lane')
        yield* merged.until((heard) => streamedIn(heard).some((one) => ids.has(one.itemId)), 'it streamed on the merged watch')
        // As it streamed: each delta after what this watch was sent of it, each a part of what it says at last, in order.
        for (const message of messages) {
          let shown = ''
          for (const event of streamedIn(live.heard))
            if (event.itemId === message.id) {
              yield* ensure(event.offset === undefined || event.offset <= shown.length, 'A delta goes on from what was sent', event)
              shown = shown.slice(0, event.offset ?? 0) + event.text
              yield* ensure(message.item.content.text.startsWith(shown), 'What streamed is what the message says, as far as it came', {
                shown,
                message,
              })
            }
        }
        // Never on the log: a message longer than a server saves at once, whose first line, what a card shows of it,
        // came with its first piece, is on the log as it was made and once written whole, never at each save between.
        for (const message of messages) {
          const ofItem = changesIn(logs.heard).filter((event) => event.aggregateId === message.id)
          yield* ensure(ofItem.length > 0 && ofItem.length <= 2, 'The message is on the log as it was made and written whole', ofItem)
        }
        // Apart: told one more thing on the lane, and one more change after it, the watches that leave the lane out have
        // heard none of it, and the lane none of the logs.
        yield* phone.SayPresence({ projectId: task.projectId })
        yield* client.RenameTask({ commandId: commandId(), taskId: task.id, title: 'Streams, told' })
        const renamedLast = (heard: ReadonlyArray<HeardEvent>) => changesIn(heard).some((one) => one.renamedTo === 'Streams, told')
        yield* live.until((heard) => presencesIn(heard).some((one) => one.at?.threadId === null), 'the last presence')
        yield* logs.until(renamedLast, 'the last change on the logs’ watch')
        yield* quiet.until(renamedLast, 'the last change on the watch from now')
        yield* same(liveIn(logs.heard), [], 'WatchFrom told to leave the lane out carries none of it')
        yield* same(liveIn(quiet.heard), [], 'Watch told to leave the lane out carries none of it')
        yield* same(
          live.heard.filter((event) => !LIVE.has(event._tag)),
          [],
          'The lane carries only what happens now',
        )
        yield* server.settled
        yield* logs.upTo((yield* client.GetConnectionInfo({})).positions, from)
        yield* same(yield* unlikeReads(server, client, threads, heardObjects(logs.heard)), [], 'Its item is what a read gives')
      }),
  },
  {
    name: 'live lane: a lane the client doesn’t take holds no watch of the logs up, and logs it doesn’t take hold no lane up',
    run: (server) =>
      Effect.gen(function* () {
        const client = yield* server.connect()
        const phone = yield* server.connect('device')
        const { projectId, task, coordinator, from } = yield* aTask(server, client, 'Held')
        const threads = [coordinator]
        // Opened and never taken from: the server can send each only as far as the client makes room.
        yield* client.WatchLive({}, { asQueue: true, streamBufferSize: 1 })
        yield* client.WatchFrom({ positions: from, live: false }, { asQueue: true, streamBufferSize: 1 })
        const logs = yield* hearing(client.WatchFrom({ positions: from, objects: { kinds: ['item'], threads }, live: false }))
        const live = yield* hearing(client.WatchLive({}))
        yield* phone.SayPresence({ threadId: coordinator })
        yield* live.until((heard) => presencesIn(heard).some((one) => one.at?.threadId === coordinator), 'the lane to listen')
        // The logs the client doesn't take fill: changes, each settled apart from the next.
        for (const n of [1, 2, 3]) {
          const title = `Held ${n}`
          yield* client.RenameTask({ commandId: commandId(), taskId: task.id, title })
          yield* server.settled
          yield* logs.until((heard) => changesIn(heard).some((one) => one.renamedTo === title), `change ${n} on the logs`)
        }
        // While the lane it doesn't take streams the agent's every piece, the logs it does take have the message whole.
        yield* asked(server, client, coordinator)
        yield* writtenWhole(server, logs)
        // And the lane it takes hears what happens now, however far behind the logs it doesn't take are.
        yield* live.until((heard) => streamedIn(heard).some((one) => one.threadId === coordinator), 'the lane to hear the agent stream')
        yield* phone.SayPresence({ projectId })
        yield* live.until(
          (heard) => presencesIn(heard).some((one) => one.at?.projectId === projectId && one.at.threadId === null),
          'the next presence',
        )
      }),
  },
  {
    name: 'live lane: who is looking is heard by the other clients, and goes with its connection or when it isn’t said again',
    run: (server) =>
      Effect.gen(function* () {
        const phone = yield* server.connect('device')
        const projectId = yield* server.project
        const task = yield* phone.CreateTask({ commandId: commandId(), projectId, title: 'Looked at' })
        yield* server.settled
        const from = (yield* phone.GetConnectionInfo({})).positions
        const watching = yield* hearing(phone.WatchLive({}))

        // A window looks at the task: the phone hears where, and whose; the window, which knows, doesn't.
        const opened = yield* Scope.make()
        const window = yield* server.connect('person').pipe(Scope.provide(opened))
        const own = yield* hearing(window.WatchLive({})).pipe(Scope.provide(opened))
        const { identity } = yield* window.GetConnectionInfo({})
        yield* window.SayPresence({ threadId: task.threadId })
        yield* watching.until((heard) => presencesIn(heard).some((one) => one.at?.threadId === task.threadId), 'the window’s presence')
        const said = presencesIn(watching.heard).find((one) => one.at?.threadId === task.threadId)
        yield* same(
          said === undefined ? said : { actorId: said.actorId, deviceId: said.deviceId, at: said.at },
          { actorId: identity.actorId, deviceId: identity.deviceId, at: { projectId, threadId: task.threadId, taskId: task.id } },
          'Where it looks: the task’s thread, its task and project; and whose',
        )
        const windowsId = said?.id ?? ''
        // A watch that begins is told every presence there is at once.
        const late = yield* hearing(phone.WatchLive({}))
        yield* late.until((heard) => presentIn(heard).get(windowsId)?.at?.threadId === task.threadId, 'the presence there already')
        // The phone looks at the project; the window hears it, and never its own.
        yield* phone.SayPresence({ projectId })
        yield* own.until(
          (heard) => presencesIn(heard).some((one) => one.at?.projectId === projectId && one.at.threadId === null),
          'the phone’s',
        )
        yield* same(
          presencesIn(own.heard).filter((one) => one.id === windowsId),
          [],
          'A connection isn’t told its own presence',
        )
        const phonesId = presencesIn(own.heard).find((one) => one.at?.threadId === null)?.id ?? ''

        // The window closes: its presence goes.
        yield* Scope.close(opened, Exit.void)
        yield* watching.until((heard) => presentIn(heard).get(windowsId)?.at === null, 'the window’s presence to go as it closed')

        // The phone's lasts as long as it is said again in time, and goes once it isn't.
        const back = yield* server.connect('person')
        const after = yield* hearing(back.WatchLive({}))
        yield* after.until((heard) => presentIn(heard).get(phonesId)?.at?.projectId === projectId, 'the phone’s presence, there already')
        yield* server.lapse(PRESENCE_LASTS / 2)
        yield* phone.SayPresence({ projectId })
        yield* server.lapse(PRESENCE_LASTS / 2 + 1_000)
        // Told where it looks next, the window has heard by then whatever was told before it: it never went.
        yield* phone.SayPresence({ threadId: task.threadId })
        yield* after.until((heard) => presentIn(heard).get(phonesId)?.at?.threadId === task.threadId, 'the phone to look at the task')
        yield* same(
          presencesIn(after.heard).filter((one) => one.id === phonesId && one.at === null),
          [],
          'Said again in time, it stays',
        )
        yield* server.lapse(PRESENCE_LASTS)
        yield* after.until((heard) => presentIn(heard).get(phonesId)?.at === null, 'the phone’s presence to go, not said again')
        // And none of it was on a log.
        yield* server.settled
        yield* same((yield* back.GetConnectionInfo({})).positions, from, 'Who is looking moves no log')
      }),
  },
  {
    name: 'live lane: who is looking is told only to those who see where, and nobody says they look where they can’t',
    run: (server) =>
      Effect.gen(function* () {
        const person = yield* server.connect('person')
        const phone = yield* server.connect('device')
        const other = yield* server.connect('actor')
        const { projectId, task } = yield* aTask(server, person, 'Seen')
        const coordinator = (yield* person.ListProjects()).projects.find((one) => one.id === projectId)?.coordinatorThreadId ?? null
        yield* ensure(coordinator !== null, 'The project has the person’s conversation with its coordinator')
        const mine = yield* hearing(phone.WatchLive({}))
        const theirs = yield* hearing(other.WatchLive({}))
        yield* person.SayPresence({ projectId })
        const atProject = (heard: ReadonlyArray<HeardLiveLaneEvent>) =>
          presencesIn(heard).some((one) => one.at?.projectId === projectId && one.at.threadId === null)
        yield* mine.until(atProject, 'the person’s own device to hear them at the project')
        yield* theirs.until(atProject, 'another person to hear them at the project')
        const id = presencesIn(mine.heard).find((one) => one.at?.projectId === projectId)?.id ?? ''
        // In their own conversation with the coordinator: their devices hear where; another person, only that they went.
        yield* person.SayPresence({ threadId: coordinator ?? '' })
        yield* mine.until((heard) => presentIn(heard).get(id)?.at?.threadId === coordinator, 'their device to hear them there')
        yield* person.SayPresence({ threadId: task.threadId })
        yield* theirs.until((heard) => presentIn(heard).get(id)?.at?.threadId === task.threadId, 'another person to hear them at the task')
        yield* same(
          presencesIn(theirs.heard)
            .filter((one) => one.id === id)
            .map((one) => (one.at === null ? 'gone' : one.at.threadId))
            // A place said just as the watch began is heard twice: among those there were, and as it was said.
            .filter((at, index, all) => index === 0 || at !== all[index - 1]),
          [null, 'gone', task.threadId],
          'Another person hears where they see, and that the person went where they don’t',
        )
        // Nobody says they look at another person’s conversation, or at a project removed.
        const theirsRefused = yield* Effect.flip(other.SayPresence({ threadId: coordinator ?? '' }))
        yield* ensure(refusedAs(theirsRefused, 'NotFound'), 'Another person’s conversation isn’t a place to look', theirsRefused)
        yield* person.RemoveProject({ commandId: commandId(), projectId })
        yield* server.settled
        const removed = yield* Effect.flip(person.SayPresence({ threadId: task.threadId }))
        yield* ensure(refusedAs(removed, 'NotFound'), 'A removed project’s thread isn’t a place to look', removed)
      }),
  },
]
