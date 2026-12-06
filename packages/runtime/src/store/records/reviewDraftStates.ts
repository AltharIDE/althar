import { type ReviewDraftState, reviewDraftLifecycle } from '@althar/domain'

import { make, type Move, move } from './records'

/*
 * A review draft's state is written here and nowhere else (docs/plans/refactor.md, 2.3): it is made pending, and each
 * move goes through `move`, checked against its lifecycle in `@althar/domain` (docs/architecture/06, "Reviewing
 * someone else's pull request"). One the lifecycle forbids fails under the tests, and in a release is said in the log,
 * with whose move it was, and made all the same. Reviews records each move's fact with it, in one transaction with its
 * card.
 */

/** A review draft, pending, as every draft starts, with what else `columns` holds. */
export const newReviewDraft = (columns: Readonly<Record<string, unknown>> & { readonly state?: never }, by: string) =>
  make(reviewDraftLifecycle, 'review_drafts', { state: 'pending', columns, by })

/**
 * Moves a draft to `to`, with what else `set` changes, only from where `from` says it stands, as its caller read it in
 * the transaction it moves in. Its new revision, or none where it stands elsewhere or isn't there. `by` names the move
 * for the log: the module and function that make it.
 */
export const moveReviewDraftFrom = (
  draftId: string,
  draft: Move<ReviewDraftState> & { readonly from: ReviewDraftState | ReadonlyArray<ReviewDraftState> },
) => move(reviewDraftLifecycle, 'review_drafts', draftId, draft)
