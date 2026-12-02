import { type AttentionState, attentionRequestLifecycle } from '@althar/domain'
import { RowNotFound } from '@althar/persistence-sqlite'
import { Effect } from 'effect'

import { make, type Move, move } from './records'

/*
 * An attention request's state is written here and nowhere else
 * (docs/plans/refactor.md, 2.3): it is made open, and each move goes through
 * `move`, checked against its lifecycle in `@althar/domain`
 * (docs/architecture/05, "Attention request lifecycle"). One the lifecycle
 * forbids fails under the tests, and in a release is said in the log, with
 * whose move it was, and made all the same.
 */

/**
 * A call, open, as every call starts, with what else `columns` holds. `by` names it for the log: the module and
 * function that make it.
 */
export const openAttention = (columns: Readonly<Record<string, unknown>> & { readonly state?: never }, by: string) =>
  make(attentionRequestLifecycle, 'attention_requests', { state: 'open', columns, by })

/**
 * Moves a call to `to` from wherever it stands, with what else `set`
 * changes, and returns its new revision, as `change` did. `by` names the
 * move for the log: the module and function that make it.
 */
export const moveAttention = (attentionId: string, call: Omit<Move<AttentionState>, 'from'>) =>
  Effect.flatMap(move(attentionRequestLifecycle, 'attention_requests', attentionId, call), (revision) =>
    revision === undefined ? Effect.fail(new RowNotFound({ table: 'attention_requests', id: attentionId })) : Effect.succeed(revision),
  )
