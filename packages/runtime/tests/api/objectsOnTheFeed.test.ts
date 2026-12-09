import { generateKeyPairSync } from 'node:crypto'

import type { FeedObject } from '@althar/contracts'
import { scenarios } from '@althar/provider-adapters/testing'
import { until } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { changed, commandId, connected, hearing, heardObjects, newestObjects, said, unlikeReads } from '../support/feedObjects'
import { repository } from '../support/support'

/*
 * Objects on the feed (docs/plans/sync.md, Phase 1): a watch that asks for objects is sent, with each change, what it
 * moved of them, each equal to what a read gives at the same place (1.6); the client that sent a command hears it named
 * on what it caused (1.1, 1.5); and what was written and logged nowhere is logged now, each by a kind of its own.
 */

describe('objects on the feed', () => {
  it.live('sends what each change moved, each as a read gives it once nothing moves it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant, settled, workspace } = yield* connected
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const { positions } = yield* client.ListProjects()
        assert.isDefined(positions)
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Objects' })
        // From before the task, following its thread: everything it moved comes, with what it moved.
        const watch = yield* hearing(
          client.WatchFrom({ positions, objects: { kinds: ['card', 'item', 'project'], threads: [task.threadId] } }),
          positions,
        )
        const info = yield* client.GetConnectionInfo({})
        assert.deepStrictEqual(info.projections, { card: 1, item: 1, project: 1 })
        yield* said(client, task.threadId)
        // Once what it started is done and the watch has heard all of it, the newest of each is what a read gives:
        // every change that moved one after sent it again.
        yield* settled
        yield* watch.upTo((yield* client.GetConnectionInfo({})).positions)
        const objects = heardObjects(watch.heard)
        const kinds = new Set(objects.map((one) => (one.kind === 'gone' ? one.of : one.kind)))
        assert.deepStrictEqual([...kinds].sort(), ['card', 'item', 'project'])
        assert.deepStrictEqual(yield* unlikeReads(client, workspace([task.threadId]), objects), [])
        const card = newestObjects(objects).find((one) => one.kind === 'card' && one.id === task.id)
        assert.strictEqual(card?.kind === 'card' ? card.task?.title : undefined, 'Objects')
        // And the comparison tells one that says what is no longer so: a card's clock or computer, or a card gone.
        if (card?.kind === 'card') {
          const stale: ReadonlyArray<FeedObject> = [
            { ...card, turnsAt: new Date(0).toISOString() },
            { ...card, here: { deviceId: 'elsewhere', localTaken: null } },
            { kind: 'gone', of: 'card', id: task.id, at: card.at },
          ]
          for (const one of stale) assert.lengthOf(yield* unlikeReads(client, workspace([task.threadId]), [one]), 1, JSON.stringify(one))
        }
        // Each goes once a batch, with the last change that moved it; a change carries only what it moved. Each was made
        // after its change, but a card the watcher worked out from the changes before it, which comes with its change.
        for (const event of changed(watch.heard)) {
          const ids = (event.objects ?? []).map((one) => `${one.kind === 'gone' ? one.of : one.kind}:${one.id}`)
          assert.strictEqual(new Set(ids).size, ids.length)
          for (const object of event.objects ?? []) {
            const worked = (object.kind === 'card' || (object.kind === 'gone' && object.of === 'card')) && event.aggregateType === 'card'
            if (!(worked && event.aggregateId === object.id)) assert.isAtLeast(object.at, event.cursor, JSON.stringify(event))
          }
          if (event.aggregateType === 'setting') assert.isUndefined(event.objects)
        }
      }),
    ),
  )

  it.live('never sends a card that says less than its place in the feed, as renames race the watcher', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant, settled } = yield* connected
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Named 0' })
        yield* settled
        const { positions } = yield* client.ListProjects()
        assert.isDefined(positions)
        const watch = yield* hearing(client.WatchFrom({ positions, objects: { kinds: ['card'] } }), positions)
        // Enough that the watcher works the card out while more wait on the writer: two dozen go by in one gathering.
        const titles = Array.from({ length: 120 }, (_, n) => `Named ${n + 1}`)
        yield* Effect.forEach(titles, (title) => client.RenameTask({ commandId: commandId(), taskId: task.id, title }), {
          concurrency: 4,
          discard: true,
        })
        yield* settled
        yield* watch.upTo((yield* client.GetConnectionInfo({})).positions)
        const renames = changed(watch.heard).filter(
          (event) => event.aggregateType === 'task' && event.aggregateId === task.id && event.renamedTo !== undefined,
        )
        assert.lengthOf(renames, titles.length)
        const cards = heardObjects(watch.heard).flatMap((one) =>
          one.kind === 'card' && one.id === task.id && one.task !== null ? [one] : [],
        )
        assert.isNotEmpty(cards)
        // A card shows every change up to its `at`, and may show some after: its title is the last given by then, or a later one.
        for (const card of cards) {
          const given = renames.findLast((rename) => rename.cursor <= card.at)
          const may = new Set([
            given?.renamedTo ?? 'Named 0',
            ...renames.filter((rename) => rename.cursor > card.at).map((rename) => rename.renamedTo),
          ])
          assert.isTrue(
            may.has(card.task?.title),
            `${card.task?.title} at ${card.at}, though ${given?.renamedTo} was given at ${given?.cursor}`,
          )
        }
        const newest = newestObjects(cards).at(0)
        assert.strictEqual(newest?.kind === 'card' ? newest.task?.title : undefined, renames.at(-1)?.renamedTo)
      }),
    ),
  )

  it.live('sends the coordinator’s item for a task as its card moves, as a read of the item gives it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant, settled, workspace } = yield* connected
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const coordinator = yield* client.GetCoordinator({ projectId: project.id })
        const { positions } = yield* client.ListProjects()
        assert.isDefined(positions)
        const watch = yield* hearing(
          client.WatchFrom({ positions, objects: { kinds: ['item'], threads: [coordinator.threadId] } }),
          positions,
        )
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Carded' })
        yield* settled
        yield* client.RenameTask({ commandId: commandId(), taskId: task.id, title: 'Carded again' })
        yield* settled
        yield* watch.upTo((yield* client.GetConnectionInfo({})).positions)
        const { items } = yield* client.GetCoordinator({ projectId: project.id })
        const shown = items.find((item) => item.kind === 'task' && item.content.taskId === task.id)
        assert.isDefined(shown)
        // The card's change carries the item that shows it, though the item's own row never moved.
        const ofCard = changed(watch.heard).filter((event) => event.aggregateType === 'card' && event.aggregateId === task.id)
        assert.isTrue(
          ofCard.some((event) => event.objects?.some((one) => one.kind === 'item' && one.id === shown?.id)),
          JSON.stringify(ofCard),
        )
        const objects = heardObjects(watch.heard)
        assert.deepStrictEqual(yield* unlikeReads(client, workspace([coordinator.threadId]), objects), [])
        const item = newestObjects(objects).find((one) => one.id === shown?.id)
        assert.strictEqual(item?.kind === 'item' && item.item?.kind === 'task' ? item.item.content.title : undefined, 'Carded again')
      }),
    ),
  )

  it.live('sends none to a watch that asks for none', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const { positions } = yield* client.ListProjects()
        assert.isDefined(positions)
        const { heard } = yield* hearing(client.WatchFrom({ positions }))
        yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Plain' })
        yield* until(
          Effect.sync(() => changed(heard)),
          (seen) => seen.some((event) => event.aggregateType === 'card'),
          'the task’s card',
        )
        assert.isTrue(changed(heard).every((event) => event.objects === undefined))
      }),
    ),
  )

  it.live('names the command that caused a change, and the card it moved, to the client that sent it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const { positions } = yield* client.ListProjects()
        assert.isDefined(positions)
        const { heard } = yield* hearing(client.WatchFrom({ positions }))
        const making = commandId()
        const task = yield* client.CreateTask({ commandId: making, projectId: project.id, title: 'Caused' })
        const sending = yield* said(client, task.threadId)
        yield* until(
          Effect.sync(() => changed(heard)),
          (seen) => seen.some((event) => event.aggregateType === 'card' && event.aggregateId === task.id),
          'the task’s card',
        )
        const ofTask = changed(heard).filter((event) => event.aggregateType === 'task' && event.aggregateId === task.id)
        // Made by CreateTask; moved after by the start the next press asked for.
        assert.strictEqual(ofTask[0]?.command, making)
        // The watcher's card names the press that moved it, so a client holding that press lets go on the card.
        const card = changed(heard).find((event) => event.aggregateType === 'card' && event.aggregateId === task.id)
        assert.isTrue(card?.command === making || card?.command === undefined)
        assert.isTrue(
          changed(heard).some((event) => event.aggregateType === 'card' && event.aggregateId === task.id && event.command !== undefined),
        )
        // What the person sent names their press; what the agent says back is its own, and names none.
        const { items } = yield* client.GetThread({ threadId: task.threadId })
        const asked = items.find((item) => item.kind === 'user_message' && item.content.text === scenarios.hello)
        const answered = items.find((item) => item.kind === 'agent_message' && item.content.text === 'Hello')
        yield* until(
          Effect.sync(() => changed(heard)),
          (seen) => seen.some((event) => event.aggregateId === answered?.id),
          'the lead’s answer',
        )
        const of = (id: string | undefined) => changed(heard).filter((event) => event.aggregateId === id)
        assert.isTrue(of(asked?.id).length > 0 && of(asked?.id).every((event) => event.command === sending), JSON.stringify(of(asked?.id)))
        assert.isTrue(
          of(answered?.id).every((event) => event.command === undefined),
          JSON.stringify(of(answered?.id)),
        )
      }),
    ),
  )

  it.live('logs what was written and logged nowhere, each by its kind, on the workspace’s log or its project’s', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const { positions } = yield* client.ListProjects()
        assert.isDefined(positions)
        const { heard } = yield* hearing(client.WatchFrom({ positions }))
        const coAuthor = commandId()
        yield* client.SetCoAuthor({ commandId: coAuthor, on: false })
        yield* client.SetFolderWait({ commandId: commandId(), wait: 'week' })
        yield* client.SetModelBlocked({ commandId: commandId(), agentId: 'claude', model: 'large', blocked: true })
        yield* client.TunePreset({ commandId: commandId(), id: 'builtin:change', tuning: { brief: 'Keep it short.' } })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Kept' })
        yield* client.SavePreset({ commandId: commandId(), name: 'Mine', taskId: task.id, projectOnly: true })
        const publicKey = generateKeyPairSync('ed25519').publicKey.export({ format: 'jwk' }).x ?? ''
        const device = yield* client.RegisterClientDevice({ commandId: commandId(), name: 'Phone', publicKey, role: 'paired_device' })
        yield* client.RevokeClientDevice({ commandId: commandId(), deviceId: device.deviceId })
        const of = (kind: string) => changed(heard).filter((event) => event.aggregateType === kind)
        yield* until(
          Effect.sync(() => of('client_device')),
          (seen) => seen.length === 2,
          'the device paired and revoked',
        )
        const workspace = positions.workspaceId
        assert.deepStrictEqual(
          of('setting').map((event) => [event.aggregateId, event.log]),
          [
            ['settings:coAuthor', workspace],
            ['settings:folderWait', workspace],
          ],
        )
        assert.strictEqual(of('setting')[0]?.command, coAuthor)
        assert.deepStrictEqual(
          of('model_preference').map((event) => [event.aggregateId, event.log]),
          [['claude', workspace]],
        )
        assert.deepStrictEqual(
          of('preset').map((event) => event.log),
          [workspace, project.id],
        )
        assert.deepStrictEqual(
          of('client_device').map((event) => [event.aggregateId, event.log]),
          [
            [device.deviceId, workspace],
            [device.deviceId, workspace],
          ],
        )
      }),
    ),
  )
})
