import type { ObjectKind } from '@althar/contracts'

import { type KeptObject, objectKey } from './objects'

/*
 * Presses held until what they caused arrives (docs/plans/sync.md, 1.5): a press shows its result at once, over what
 * the workspace last said, and is let go by cause, not by time. What ends one:
 *
 * - The workspace names the command that caused a change to the client that sent it (`Changed.command`). Once one has, the
 *   press waits only for each object it shows to be said as new as that change: made there or after (its `at`), or sent
 *   with a change that names the command. It goes in the same update as the last of them, so nothing between shows
 *   neither nor both. The workspace names only the person's own changes: what Althar writes later for them, as a loop carries
 *   out an intent, names no command, and a press for it ends as one never named does (below).
 * - The workspace refuses it, by a code: it is taken back at once. A failure that isn't the workspace's word (the connection broke
 *   under the call, or the workspace lost track of it) says nothing of whether the command ran: the press stays.
 * - Its wait ends, named by nothing or its objects never said again: sent and never answered, answered and never named
 *   (a command that changed nothing, or whose change Althar writes later), lost on the way, or named and an object it
 *   shows never said as new. Then each collection it shows in is read again (marked out of date), and it goes in the
 *   update that brings that read: what shows then is what the workspace has, never what was before the press. One in no
 *   collection held goes at once.
 *
 * What a press shows is worked out from the object as the workspace last said it, each time that changes, as TanStack DB
 * works its optimistic rows out over its synced ones (its `recomputeOptimisticState`): a card renamed while its agent
 * moves it shows both. An object the press makes itself, such as a message on its way, is the press's own (`made`):
 * nothing the workspace says is it, and it goes once the workspace's own is here.
 */

/** What a press changes of one object, worked out from the object as the workspace last said it. */
export interface Edit {
  readonly kind: ObjectKind
  readonly id: string
  /** The object as shown, from the object as synced (undefined where the store has none); null hides it. */
  readonly to: (synced: KeptObject | undefined) => KeptObject | null
  /**
   * One the press makes itself, which no object the workspace sends is. It goes once the workspace's own is here: an object of its
   * kind, in a collection it shows in, that came with a change naming the press; or one it says is it (`madeAs`: its
   * words, say, as the client sent them), made as new as the change that named the press. Where neither can tell, as a
   * thread not followed catches up with no command to say which item is whose, once each collection it shows in is
   * current through that change.
   */
  readonly made?: true | { readonly madeAs: (object: KeptObject) => boolean }
  /**
   * Where what the press caused shows in steps, as a card the workspace works out again once its lead stops: whether the object
   * as the workspace says it is where the press goes. Until it is, the press waits past the change that named it, as one whose
   * object is never said again does (`named`), and goes as that wait ends all the same.
   */
  readonly until?: (synced: KeptObject) => boolean
}

/** A press: the command the client sends, and what it shows until what it caused arrives. */
export interface Press {
  readonly commandId: string
  readonly edits: ReadonlyArray<Edit>
}

/**
 * Where a press stands: sent, and not yet answered; answered, and waiting to be named; lost on the way, its outcome
 * unknown; named by the change at `cursor`, waiting for its objects to be said as new; or waited out, and waiting for
 * each collection it shows in (`names`) to be read by a read asked after the store's mark `after`.
 */
export type Standing =
  | { readonly at: 'sent'; readonly since: number }
  | { readonly at: 'answered'; readonly since: number }
  | { readonly at: 'lost'; readonly since: number }
  | { readonly at: 'named'; readonly cursor: number; readonly since: number }
  | { readonly at: 'checking'; readonly after: number; readonly names: ReadonlyArray<string>; readonly since: number }

export interface Holding {
  readonly press: Press
  standing: Standing
  /** The objects that came with a change naming its command, by key: what the workspace says it caused. */
  readonly caused: Set<string>
}

/**
 * How long a press waits, by the clock, at each standing, before its collections are read again: a send that hangs; a
 * command answered and never named; one lost on the way; one named whose object is never said again, as one the client
 * follows no more; and the read again, which a workspace that can't answer bounds too.
 */
export const WAITS = { sent: 15_000, answered: 5_000, lost: 5_000, named: 5_000, checking: 10_000 } as const

export const editKey = (edit: Edit) => objectKey(edit.kind, edit.id)

/** What a press is done with by, as the store says it. */
export interface Said {
  /** Where the newest the workspace said of an object was made; undefined where it said none. */
  readonly madeAt: (key: string) => number | undefined
  /** The object as the workspace last said it; undefined where it said none, or said it gone. */
  readonly object: (key: string) => KeptObject | undefined
  /** Whether the workspace's own of what a press made is here, as new as the change at `cursor` that named the press. */
  readonly madeHere: (edit: Edit, holding: Holding, cursor: number) => boolean
}

/**
 * Whether a press named by a change is done with: every object it shows that the workspace says, said as new as that change
 * (made there or after, or sent with a change naming it), and where it says, as the press waits `until` it is; or gone
 * since; and what it made, the workspace's own of it here. One the store has no object of waits for nothing.
 */
export const caughtUp = (holding: Holding, said: Said) => {
  if (holding.standing.at !== 'named') return false
  const { cursor } = holding.standing
  return holding.press.edits.every((edit) => {
    if (edit.made !== undefined) return said.madeHere(edit, holding, cursor)
    const key = editKey(edit)
    const object = edit.until === undefined ? undefined : said.object(key)
    const there = object === undefined || edit.until === undefined || edit.until(object)
    if (holding.caused.has(key)) return there
    const at = said.madeAt(key)
    return at === undefined || (at >= cursor && there)
  })
}

/** Whether a press has waited as long as it waits by the clock where it stands. */
export const waitedOut = (holding: Holding, now: number) => now - holding.standing.since >= WAITS[holding.standing.at]

/** An object as shown: as synced, with what each press held shows of it, in the order they were pressed. */
export const shown = (key: string, synced: KeptObject | undefined, holdings: Iterable<Holding>): KeptObject | undefined => {
  let object = synced
  for (const { press } of holdings) for (const edit of press.edits) if (editKey(edit) === key) object = edit.to(object) ?? undefined
  return object
}
