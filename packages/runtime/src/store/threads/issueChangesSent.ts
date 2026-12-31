import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { changeWords, type Said } from './issueChangeWords'

/*
 * What of a card of changes to issues is on their trackers, whatever its state says (workflow/tasks/issueChanges.ts): a card
 * that didn't all apply, whose answer was lost, or that Althar closed in the middle of applying, may have changed some of it
 * by the time the person discards it. Its receipts say which.
 */

/** What an entry of a card is read by here: what it says, and whether it applied. */
export interface Sent extends Omit<Said, 'link'> {
  readonly tracker: string
  readonly applied: boolean | null
  readonly link?: { readonly url: string; readonly title: string }
  readonly receipt?: string
}

/** The key of what applying one does: the pull request's link where it is shared (`receipt`), else the card's own for it. */
export const receiptOf = (changesId: string, entry: Pick<Sent, 'link' | 'receipt'>, index: number) =>
  entry.link === undefined ? `issue_change:${changesId}:${index}` : (entry.receipt ?? `issue_change:${changesId}:${index}`)

/** A card's entries that went through, and those Althar can't tell of: their answer was lost, or never waited for. */
export const sentOf = <E extends Sent>(card: { readonly id: string; readonly projectId: string; readonly entries: ReadonlyArray<E> }) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const keys = card.entries.map((entry, index) => receiptOf(card.id, entry, index))
    const receipts = yield* sql<{ key: string; state: string }>`
      SELECT idempotency_key AS key, state FROM mutation_receipts
      WHERE project_id = ${card.projectId} AND idempotency_key IN ${sql.in(keys)}`
    const stands = (index: number, states: ReadonlyArray<string>) =>
      receipts.some((receipt) => receipt.key === keys[index] && states.includes(receipt.state))
    const through = card.entries.map((entry, index) => entry.applied === true || stands(index, ['confirmed']))
    return {
      through: card.entries.filter((_, index) => through[index] === true),
      // Even where a later try failed plainly, an earlier one may have gone through.
      unsure: card.entries.filter((_, index) => through[index] !== true && stands(index, ['uncertain', 'intended'])),
    }
  })

/** What of a discarded card is on its trackers all the same, or may be, in a sentence or two; nothing where none of it is. */
export const stillThere = (card: Parameters<typeof sentOf>[0]) =>
  Effect.map(sentOf(card), ({ through, unsure }) => {
    const trackers = [...new Set(unsure.map((entry) => entry.tracker))].join(', ')
    return [
      ...(through.length === 0 ? [] : [` This went through before, and stays: ${changeWords(through)}.`]),
      ...(unsure.length === 0
        ? []
        : [` Althar can’t tell whether this went through: ${changeWords(unsure)}. Look on ${trackers} before you say it didn’t.`]),
    ].join('')
  })
