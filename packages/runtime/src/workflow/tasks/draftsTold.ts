import { Ids, newId, type ProjectId } from '@althar/domain'
import { Effect } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import type { Sessions } from '../../sessions/sessions'
import { Instance } from '../../store/instance/instance'
import { envelope } from '../../store/records/envelope'
import type { DraftTold, FollowUps, Owed } from '../../store/records/followUps'

/*
 * What a task's lead hears of a draft of its, an issue or changes to issues, once the person decided it: quietly, in its
 * thread, as input Althar writes. It is owed in the transaction that says what became of the draft, so Althar closing right
 * after doesn't lose it, and sent by a command of its own, so given twice it is told once. Nothing for the coordinator's,
 * which it hears as news, nor for a task that is over. A lead that isn't running is told all the same: the input waits in its
 * queue and it reads it when it is resumed.
 */

/** Whether a thread is an open task's, whose lead is told. */
const led = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [thread] = yield* sql`
      SELECT 1 FROM threads t JOIN tasks k ON k.id = t.task_id WHERE t.id = ${threadId} AND t.kind = 'task' AND k.state = 'open'`
    return thread !== undefined
  })

/** In the transaction that says what became of a draft: what its lead is told of it, owed; none where it has no lead to tell. */
export const oweLead = (
  followUps: FollowUps['Service'],
  draft: { readonly id: string; readonly projectId: ProjectId; readonly threadId: string },
  about: DraftTold['about'],
  words: string,
) =>
  Effect.gen(function* () {
    if (!(yield* led(draft.threadId))) return undefined
    return yield* followUps.owe(draft.projectId, {
      _tag: 'DraftTold',
      threadId: draft.threadId,
      about,
      draftId: draft.id,
      commandId: yield* newId(Ids.command),
      words,
    })
  })

/**
 * A transaction that may owe a lead a word (`oweLead`, said through `owes`), and what it owed once it is committed; one that
 * didn't commit owes nothing.
 */
export const owing = <A, E, R>(
  followUps: FollowUps['Service'],
  transaction: (owes: (owed: Owed | undefined) => void) => Effect.Effect<A, E, R>,
) =>
  Effect.suspend(() => {
    let owed: Owed | undefined
    return transaction((one) => void (owed = one)).pipe(
      Effect.map((made) => ({ made, owed })),
      Effect.onError(() => (owed === undefined ? Effect.void : followUps.drop(owed))),
    )
  })

/** Leads told what became of their drafts, as it is owed: what `IssueChanges` has done once, for the issues' drafts too. */
export const tellLeads = (
  followUps: FollowUps['Service'],
  sessions: Sessions['Service'],
  provide: <A, E>(effect: Effect.Effect<A, E, SqlClient.SqlClient | Instance | SecureRandom.SecureRandom>) => Effect.Effect<A, E>,
) =>
  followUps.after('Drafts.tellLead', ['DraftTold'], ({ threadId, about, draftId, commandId, words }) =>
    provide(
      Effect.gen(function* () {
        if (!(yield* led(threadId))) return
        const instance = yield* Instance
        yield* sessions.send({
          envelope: yield* envelope('thread.send', { threadId, [about]: draftId }, commandId, instance.systemId),
          threadId,
          body: words,
          quiet: true,
        })
      }),
    ),
  )
