import { type IssueDraftState, issueDraftLifecycle } from '@althar/domain'

import { make, type Move, move } from './records'

/*
 * An issue draft's state is written here and nowhere else (docs/plans/refactor.md, 2.3): it is made pending, and each
 * move goes through `move`, checked against its lifecycle in `@althar/domain` (docs/architecture/06, "Drafting
 * issues"). One the lifecycle forbids fails under the tests, and in a release is said in the log, with whose move it
 * was, and made all the same. IssueDrafts records each move's fact with it, in one transaction with its card.
 */

/** An issue draft, pending, as every draft starts, with what else `columns` holds. */
export const newIssueDraft = (columns: Readonly<Record<string, unknown>> & { readonly state?: never }, by: string) =>
  make(issueDraftLifecycle, 'issue_drafts', { state: 'pending', columns, by })

/**
 * Moves a draft to `to`, with what else `set` changes, only from where `from` says it stands, as its caller read it in
 * the transaction it moves in, or, as Althar starts, where an earlier launch left it. Its new revision, or none where it
 * stands elsewhere or isn't there. `by` names the move for the log: the module and function that make it.
 */
export const moveIssueDraftFrom = (
  draftId: string,
  draft: Move<IssueDraftState> & { readonly from: IssueDraftState | ReadonlyArray<IssueDraftState> },
) => move(issueDraftLifecycle, 'issue_drafts', draftId, draft)
