import type { ApprovalSubject } from '@althar/contracts'
import { Effect } from 'effect'
import type { SqlClient, SqlError } from 'effect/sql'

/*
 * What an approved call acts on, as a challenge binds it (ADR-119, "Bound to the state it acts on"): read as the
 * challenge is made, and again as the call comes, which is refused where it changed (`ApprovalStale`). Only what the
 * runtime reads: a call this table doesn't name binds no revision, and its challenge binds it by its payload alone.
 *
 * - A call waiting on the person (answering a permission or a question, a stuck step, a checkout, asking the
 *   coordinator to fix a step): the call, by its state and its row's revision, which moves with every change to it.
 * - A merge or a push: the task's pull requests, by each link's revision, which moves with what was last seen of it,
 *   its head and its checks. The head the person saw is in the payload besides, which the merge itself holds to.
 * - Confirming or revoking an approver, and revoking a connection's device: the row, by its revision.
 */

/** What a challenge binds of what a call acts on, and what the phone shows of it, as data. */
export interface Bound {
  readonly subject: ApprovalSubject
  readonly revision: string
  readonly facts: Readonly<Record<string, unknown>>
}

type Reader = (sql: SqlClient.SqlClient, payload: Readonly<Record<string, unknown>>) => Effect.Effect<Bound, SqlError.SqlError>

const named = (payload: Readonly<Record<string, unknown>>, field: string): string => {
  const value = payload[field]
  return typeof value === 'string' ? value : ''
}

const attention: Reader = (sql, payload) =>
  Effect.map(
    sql<{ id: string; projectId: string; taskId: string | null; threadId: string | null; kind: string; state: string; revision: number }>`
      SELECT id, project_id, task_id, thread_id, kind, state, revision FROM attention_requests WHERE id = ${named(payload, 'attentionId')}`,
    ([row]): Bound =>
      row === undefined
        ? {
            subject: { attentionId: named(payload, 'attentionId') },
            revision: `attention:${named(payload, 'attentionId')}:gone`,
            facts: {},
          }
        : {
            subject: {
              projectId: row.projectId,
              ...(row.taskId === null ? {} : { taskId: row.taskId }),
              ...(row.threadId === null ? {} : { threadId: row.threadId }),
              attentionId: row.id,
            },
            revision: `attention:${row.id}:${row.state}:${row.revision}`,
            facts: { attention: { kind: row.kind, state: row.state } },
          },
  )

const pullRequests: Reader = (sql, payload) =>
  Effect.map(
    sql<{ id: string; projectId: string; url: string; state: string | null; revision: number }>`
      SELECT id, project_id, url, state, revision FROM external_links
      WHERE task_id = ${named(payload, 'taskId')} AND kind = 'change' ORDER BY id`,
    (links): Bound => {
      const url = named(payload, 'url')
      const [first] = links
      return {
        subject: {
          ...(first === undefined ? {} : { projectId: first.projectId }),
          taskId: named(payload, 'taskId'),
          ...(url === '' ? {} : { pullRequest: url }),
        },
        revision: `change:${links.map((link) => `${link.id}@${link.revision}`).join(',')}`,
        facts: { pullRequests: links.map((link) => ({ url: link.url, state: link.state })) },
      }
    },
  )

const approver: Reader = (sql, payload) =>
  Effect.map(
    sql<{
      id: string
      deviceId: string
      revision: number
    }>`SELECT id, device_id, revision FROM approvers WHERE id = ${named(payload, 'approverId')}`,
    ([row]): Bound => ({
      subject: {},
      revision: row === undefined ? `approver:${named(payload, 'approverId')}:gone` : `approver:${row.id}:${row.revision}`,
      facts: row === undefined ? {} : { approver: { deviceId: row.deviceId } },
    }),
  )

const device: Reader = (sql, payload) =>
  Effect.map(
    sql<{ deviceId: string; name: string; revision: number }>`SELECT c.device_id, d.name, c.revision FROM client_devices c
      JOIN devices d ON d.id = c.device_id WHERE c.device_id = ${named(payload, 'deviceId')}`,
    ([row]): Bound => ({
      subject: {},
      revision: row === undefined ? `device:${named(payload, 'deviceId')}:gone` : `device:${row.deviceId}:${row.revision}`,
      facts: row === undefined ? {} : { device: { name: row.name } },
    }),
  )

/** Which calls bind a revision, and how it is read. */
export const APPROVAL_REVISIONS: Readonly<Record<string, Reader>> = {
  Answer: attention,
  AnswerQuestion: attention,
  AnswerStuck: attention,
  AnswerCheckout: attention,
  FixWithCoordinator: attention,
  Merge: pullRequests,
  MergeWhenGreen: pullRequests,
  Push: pullRequests,
  ConfirmApprover: approver,
  RevokeApprover: approver,
  RevokeConnectionDevice: device,
}

/** What a call acts on now, as its challenge binds it: nothing read, for a call the table doesn't name. */
export const boundOf = (sql: SqlClient.SqlClient, call: string, payload: unknown): Effect.Effect<Bound, SqlError.SqlError> => {
  const reader = APPROVAL_REVISIONS[call]
  const fields = payload !== null && typeof payload === 'object' ? (payload as Readonly<Record<string, unknown>>) : {}
  return reader === undefined ? Effect.succeed({ subject: {}, revision: '', facts: {} }) : reader(sql, fields)
}
