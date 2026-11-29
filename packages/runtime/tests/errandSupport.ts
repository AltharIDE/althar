import type { MessageSender } from '@althar/contracts'
import { makeFakeService, type FakeService, type FakeServiceOptions } from '@althar/connectors/testing'
import { Ids, newId, type ProjectId } from '@althar/domain'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../src/Connections'
import { Coordinator } from '../src/Coordinator'
import { Instance } from '../src/Instance'
import { Projects } from '../src/Projects'
import { timestamp } from '../src/records'
import * as Runtime from '../src/Runtime'
import { Sessions } from '../src/Sessions'
import type { ToolAccess } from '../src/ToolServer'
import { fakeConnectors, HOST, hosted, runtime } from './support'

/*
 * A project whose release errands a test keeps and watches: its repository on
 * a fake GitHub, the coordinator in a session of its own, and a task drafted.
 */

export const PATH = ['meridian', 'api']

/** A fake GitHub with the repository, whose links are on the test's own host. */
export const github = (options: FakeServiceOptions = {}) => {
  const raw = makeFakeService(options)
  const host: FakeService = {
    ...raw,
    change: (...args) => Effect.map(raw.change(...args), (change) => ({ ...change, url: change.url.replace('https://github.com', HOST) })),
  }
  const repository = host.addRepository(PATH)
  return { host, repository, working: hosted(PATH).working }
}

/** The coordinator of a project of the repository, its host connected, a session of its own, and a task drafted in it. */
export const project = (working: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const opened = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const projectId = opened.projectId as ProjectId
    const threadId = yield* (yield* Coordinator).thread(projectId)
    const sessionId = yield* newId(Ids.providerSession)
    yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId, threadId, agentId: 'codex', state: 'active', startedAt: yield* timestamp })}`
    const coordinator = { role: 'coordinator', projectId, threadId, taskId: null, sessionId } satisfies ToolAccess
    const task = yield* (yield* Projects).createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId,
      title: 'Release prep',
      draft: true,
    })
    const [row] = yield* sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${task.taskId}`
    return { sql, projectId, coordinator, taskId: task.taskId, slug: row?.slug ?? '' }
  })

/** The person's word in a turn of the coordinator's: its message's id. */
export const turn = (access: ToolAccess, body: string, sender: MessageSender = { kind: 'window' }) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${yield* timestamp} WHERE thread_id = ${access.threadId} AND state = 'delivered'`
    const accepted = yield* (yield* Sessions).send({
      envelope: yield* Runtime.envelope('thread.send', {}),
      threadId: access.threadId,
      body,
      sender,
      origin: 'system',
    })
    const turnId = yield* newId(Ids.turnDelivery)
    yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: access.projectId, threadId: access.threadId, providerSessionId: access.sessionId, controllerGeneration: 1, state: 'delivered', origin: 'person', requestedAt: yield* timestamp, deliveredAt: yield* timestamp })}`
    yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId: access.projectId, deliveryId: turnId, userInputId: accepted.inputId, position: 1 })}`
    return accepted.inputId
  })

/** Links the task to a pull request of the fake's, followed or not: its link. */
export const link = (
  sql: SqlClient.SqlClient,
  at: { readonly projectId: string; readonly taskId: string },
  pull: { readonly id: string; readonly number: number; readonly url: string },
  options: { readonly listening: boolean; readonly state?: string },
) =>
  Effect.gen(function* () {
    const url = pull.url.replace('https://github.com', HOST)
    const now = yield* timestamp
    yield* sql`INSERT INTO external_links ${sql.insert({
      id: yield* newId(Ids.externalLink),
      projectId: at.projectId,
      taskId: at.taskId,
      product: 'github',
      kind: 'change',
      externalId: pull.id,
      ref: String(pull.number),
      key: String(pull.number),
      url,
      snapshot: JSON.stringify({ ...pull, repository: PATH, ...(options.state === undefined ? {} : { state: options.state }) }),
      listening: options.listening ? 1 : 0,
      createdAt: now,
      updatedAt: now,
    })}`
    return url
  })

/** The runtime, with the fake as its GitHub. */
export const withHost = (host: FakeService) => runtime(':memory:', {}, { connectors: fakeConnectors({ github: host }) })
