import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { change } from './records'

/*
 * What Althar last saw of an external link, a pull request's, a review's or an issue's, is written here and nowhere
 * else (docs/plans/refactor.md, 2.4): its snapshot, the JSON its readers decode, as its host said it, and its state
 * beside it, the column queries find and compare links by (0112), each write naming whose it is. The JSON keeps the
 * state too, for a release, so what still reads it there reads it as before. A pull request's state is what its host
 * says, not a lifecycle of Althar's, so no write is refused; but one merged never opens again, so a write that keeps it
 * as anything else is said in the log, with whose it was, as a read gone stale or two writers crossing would.
 */

/** A snapshot's state, where it says one: a pull request's or a review's, `open`, `merged` or `closed`. */
const stateOf = (snapshot: object): string | null => ('state' in snapshot && typeof snapshot.state === 'string' ? snapshot.state : null)

/** A link's snapshot as the store keeps it: its JSON, and its state beside it. A link made with one takes these columns. */
export const snapshotColumns = (snapshot: object) => ({ snapshot: JSON.stringify(snapshot), state: stateOf(snapshot) })

/** What `keepSnapshot` is given. */
export interface Kept {
  /** What was seen, whole: it takes the place of what was kept. */
  readonly snapshot: object
  /** What else changes with it, never the snapshot itself or its state. */
  readonly set?: Readonly<Record<string, unknown>> & { readonly snapshot?: never; readonly state?: never }
  /** Whose write it is, said with one the log should hear of: the module and function that make it, as `Issues.attach`. */
  readonly by: string
}

/** Keeps what was seen of a link, with what else `set` changes and its next revision, as `change` does, and returns that revision. */
export const keepSnapshot = (linkId: string, kept: Kept) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [was] = yield* sql<{ state: string | null }>`SELECT state FROM external_links WHERE id = ${linkId}`
    const to = stateOf(kept.snapshot)
    const revision = yield* change('external_links', linkId, { ...kept.set, snapshot: JSON.stringify(kept.snapshot), state: to })
    if (was?.state === 'merged' && to !== 'merged')
      yield* Effect.logWarning('A merged pull request’s link was kept as no longer merged').pipe(
        Effect.annotateLogs({ link: linkId, to: to ?? 'none', by: kept.by }),
      )
    return revision
  }).pipe(Effect.withSpan('keepSnapshot'))
