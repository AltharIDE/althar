import { type Edit, GATHER, workspaceOf, LET_GO, makeSync, type Sync, WAITS } from '@althar/client-store'
import { seeded } from '@althar/client-store/testing'
import { type CollectionKey, collectionName, comparePlaces, type FeedObject, placeIn } from '@althar/contracts'
import { until } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Clock, Effect, Layer } from 'effect'
import { TestClock } from 'effect/testing'

import { commandId, connected, said } from '../support/feedObjects'
import { repository } from '../support/support'

/*
 * The client's store against this runtime (docs/plans/sync.md, 2.2): a project changed at random through the API, a
 * store keeping what screens hold current through the feed and `GetCollections`, and at the end each collection it holds
 * as a fresh read gives it. The store's own time (the moment it gathers reads in, how long it follows a thread let go)
 * is a test clock the test moves; the runtime's is its own, waited out by its registry.
 */

type Client = Effect.Success<typeof connected>['client']

/** An object as a screen reads it: where it was made is the store's to keep, of two alike. */
const shape = ({ at: _at, ...object }: FeedObject) => object

const renaming = (id: string, title: string): Edit => ({
  kind: 'card',
  id,
  to: (synced) => (synced?.kind === 'card' && synced.task !== null ? { ...synced, task: { ...synced.task, title } } : null),
})

/** Each collection the store holds, as a fresh read gives it from where the store's part of it begins; or what differs. */
const unlike = (client: Client, sync: Sync, keys: ReadonlyArray<CollectionKey>) =>
  Effect.gen(function* () {
    const snapshot = sync.store.getSnapshot()
    const { collections } = yield* client.GetCollections({ collections: keys.map((key) => ({ key, limit: 200 })) })
    const differ: Array<string> = []
    for (const [index, key] of keys.entries()) {
      const view = snapshot.collections.get(collectionName(key))
      const read = collections[index]
      if (view === undefined || !view.read || view.stale || read?._tag !== 'Range') {
        differ.push(`${collectionName(key)} not current`)
        continue
      }
      const from = view.from
      // In the collection's order, as the store holds it: a read sends its members as it finds them.
      const fresh = read.members
        .filter((object) => from === null || from === undefined || comparePlaces(placeIn(key, object) ?? [], from) >= 0)
        .toSorted((a, b) => comparePlaces(placeIn(key, a) ?? [], placeIn(key, b) ?? []))
      if (JSON.stringify(view.members.map(shape)) !== JSON.stringify(fresh.map(shape)))
        differ.push(`${collectionName(key)}: held ${JSON.stringify(view.members.map(shape))}, read ${JSON.stringify(fresh.map(shape))}`)
    }
    if (snapshot.presses.length > 0) differ.push(`presses held: ${snapshot.presses.join(', ')}`)
    return differ
  })

describe('the client store against the runtime', () => {
  for (const seed of [1, 2, 3])
    it.live(`keeps what it holds as a fresh read gives it, through changes made at random (seed ${seed})`, () =>
      Effect.scoped(
        Effect.gen(function* () {
          const random = seeded(seed)
          const { client, grant, settled } = yield* connected
          const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
          const coordinator = yield* client.GetCoordinator({ projectId: project.id })
          // The store's clock, which the test moves.
          const clock = yield* Layer.build(TestClock.layer())
          const onClock = <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.provideContext(effect, clock)
          const sync = yield* onClock(makeSync(workspaceOf(client)))
          const moment = onClock(TestClock.adjust(GATHER))
          const tasks: Array<{ readonly id: string; readonly threadId: string }> = []
          const keys = (): ReadonlyArray<CollectionKey> => [
            { of: 'settled', projectId: project.id },
            { of: 'items', threadId: coordinator.threadId },
            ...tasks.map((task): CollectionKey => ({ of: 'items', threadId: task.threadId })),
          ]
          // The projects and the board are held throughout, by screens of their own.
          const always: ReadonlyArray<CollectionKey> = [{ of: 'projects' }, { of: 'open', projectId: project.id }]
          for (const key of always) yield* onClock(Effect.forkChild(sync.hold(key)))
          const holding = new Set<string>()
          let spoke = false
          /** When the first press was made, by the store's clock: none is let go by its time while that is within a wait. */
          let firstPress: number | undefined
          for (let step = 0; step < 24; step += 1) {
            const task = random.pick(tasks)
            const roll = random.below(100)
            if (roll < 25 || task === undefined) {
              const made = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: `task ${step}` })
              tasks.push({ id: made.id, threadId: made.threadId })
            } else if (roll < 40) yield* client.RenameTask({ commandId: commandId(), taskId: task.id, title: `renamed ${step}` })
            else if (roll < 50) yield* Effect.ignore(client.AbandonTask({ commandId: commandId(), taskId: task.id }))
            else if (roll < 55) yield* Effect.ignore(client.ReopenTask({ commandId: commandId(), taskId: task.id }))
            else if (roll < 62) {
              const pressed = commandId()
              const title = `pressed ${step}`
              firstPress ??= yield* onClock(Clock.currentTimeMillis)
              // A rename the runtime refuses, of a task abandoned, is taken back; the caller hears the refusal.
              yield* Effect.exit(
                onClock(
                  sync.press(
                    { commandId: pressed, edits: [renaming(task.id, title)] },
                    client.RenameTask({ commandId: pressed, taskId: task.id, title }),
                  ),
                ),
              )
            } else if (roll < 68 && !spoke) {
              spoke = true
              yield* Effect.ignore(said(client, task.threadId))
            } else if (roll < 88) {
              const key = random.pick(keys())
              if (key !== undefined && !holding.has(collectionName(key))) {
                holding.add(collectionName(key))
                yield* onClock(Effect.forkChild(sync.hold(key)))
              }
            } else {
              const name = random.pick([...holding])
              const key = keys().find((one) => collectionName(one) === name)
              if (name !== undefined && key !== undefined) {
                holding.delete(name)
                yield* onClock(sync.release(key))
              }
            }
            yield* moment
          }
          yield* settled
          const held = [...always, ...keys().filter((key) => holding.has(collectionName(key)))]
          // Every press let go by what it caused: the store's clock moves on only while none could have waited its time out.
          const byCause = Effect.gen(function* () {
            const now = yield* onClock(Clock.currentTimeMillis)
            if (firstPress === undefined || now + GATHER - firstPress < WAITS.answered) yield* moment
            return sync.store.getSnapshot().presses
          })
          const left = yield* until(byCause, (presses) => presses.length === 0, 'every press let go by what it caused')
          assert.deepStrictEqual(left, [])
          // Every thread let go no longer followed, and every read gathered in asked.
          yield* onClock(TestClock.adjust(LET_GO * 2))
          const differ = yield* until(
            Effect.andThen(moment, unlike(client, sync, held)),
            (found) => found.length === 0,
            'the store to hold what a fresh read gives',
          )
          assert.deepStrictEqual(differ, [])
        }),
      ),
    )
})
