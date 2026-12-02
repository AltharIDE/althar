import { SchemaAST } from 'effect'

import { ErrorCode, type SentCode } from '../versions/errorCodes'

/*
 * Every sentence a client released before codes read for each code (docs/plans/refactor.md, 3.6), for the tests that
 * hold them: the contract's, of what a client of this release says of a code, and the runtime's, of the message it
 * sends a client already released. Every code the contract lists, each of its whys and each shape of its facts has
 * its sentence here, and a test reads which there are from the schema (`listedCodes`), so a code or a why added
 * without one fails.
 */

/**
 * A code, with its facts in one shape, and the words a client released before codes read for it, word for word. Left
 * out where they name what only the home knows, its computer: the home says them, and a client by its message.
 */
export interface PinnedSentence {
  readonly code: SentCode
  readonly said?: string
}

/** Each why of a code, and what a released client read of each. */
const byWhy = <W extends string>(sentences: Readonly<Record<W, string | undefined>>, code: (why: W) => SentCode) =>
  (Object.keys(sentences) as Array<W>).map((why): PinnedSentence => {
    const said = sentences[why]
    return said === undefined ? { code: code(why) } : { code: code(why), said }
  })

const TASK = {
  merged: 'The task is merged.',
  branch_gone: 'The task’s worktree and branch are gone.',
  abandoned: 'The task is abandoned. Reopen it to carry on.',
  no_title: 'Give the task a title.',
  title_too_long: 'Keep the title to a few words.',
  folder_in_use: 'Something is running in the task’s folder. Stop it, then remove the folder.',
  folder_in_way: 'Something else is where the task’s folder goes. Move it away, then try again.',
  no_lead: 'The task has no lead to change.',
  pull_open: 'Its pull request is open, so it waits there: merge or close it first.',
} as const

const SHIP = {
  held: 'These commits wait for Ship, which runs the review first.',
  working: 'The task is at work. Ship once it’s done.',
  nothing: 'Nothing waits to ship.',
  not_shipping: 'The task isn’t shipping now, so there is no route to change.',
  merging: 'It’s merging already: the merge reached its host before the change.',
} as const

/** A merge refused into main, three files in the way. */
const MERGE_INTO = {
  pull_request: 'The task has a pull request: merge it there.',
  settled: 'The task is settled.',
  changed: 'The task’s branch changed since you looked. Look again, then merge.',
  conflicts: 'It conflicts with main in a.ts, b.ts and 1 more.',
  resolving: 'It conflicts with main in a.ts, b.ts and 1 more. The lead is resolving it.',
  busy: 'Your main checkout has uncommitted changes to a.ts, b.ts and 1 more.',
  submodule: 'Submodule src/a.ts has uncommitted changes, or isn’t at the commit recorded for it.',
  unreadable: 'Couldn’t read the default branch’s checkout. Nothing was merged.',
  untracked: 'Your main checkout has untracked files in the way: a.ts, b.ts and 1 more.',
  moved: 'a.ts moved meanwhile. Merge again.',
  missing: undefined,
  nothing: "Its work is already in main: there's nothing to merge.",
} as const

/** The same, with no branch named and no files, only what it is about. */
const MERGE_BARE = {
  pull_request: 'The task has a pull request: merge it there.',
  settled: 'The task is settled.',
  changed: 'The task’s branch changed since you looked. Look again, then merge.',
  conflicts: 'It conflicts with the default branch in main.',
  resolving: 'It conflicts with the default branch in main. The lead is resolving it.',
  busy: 'Your the default branch checkout has changes in the way.',
  submodule: 'Submodule main has uncommitted changes, or isn’t at the commit recorded for it.',
  unreadable: 'Couldn’t read the default branch’s checkout. Nothing was merged.',
  untracked: 'Your the default branch checkout has untracked files in the way: .',
  moved: 'main moved meanwhile. Merge again.',
  missing: undefined,
  nothing: "Its work is already in the default branch: there's nothing to merge.",
} as const

/** A pull request with nothing to open, the files it concerns named. */
const OPEN_FILES = {
  working: "The task's work isn't done yet.",
  settled: 'The task is settled.',
  opened: 'The task already has its pull request.',
  nothing: 'Every commit is in a pull request already.',
  uncommitted: 'The lead left changes it didn’t commit, in a.ts, b.ts. Ask it to commit them, then open the pull request again.',
  conflicts:
    'It conflicts with the default branch, in a.ts, b.ts. Ask the lead to merge the default branch in, then open the pull request again.',
} as const

/** The same, with none named. */
const OPEN_BARE = {
  ...OPEN_FILES,
  uncommitted: 'The lead left changes it didn’t commit. Ask it to commit them, then open the pull request again.',
  conflicts: 'It conflicts with the default branch. Ask the lead to merge the default branch in, then open the pull request again.',
} as const

type Gone = NonNullable<Extract<SentCode, { readonly _tag: 'NotFound' }>['what']>

/** What isn't there any more, by what the code says it is, left out for what the interface has no word for. */
const GONE: ReadonlyArray<readonly [what: Gone | undefined, said: string]> = [
  ['project', "That project isn't there any more."],
  ['task', "That task isn't there any more."],
  ['worktree', "That task’s worktree isn't there any more."],
  ['message', "That message isn't there any more."],
  ['plan', "That plan isn't there any more."],
  ['automation', "That automation isn't there any more."],
  ['call', "That call isn't there any more."],
  ['agent', "That agent isn't there any more."],
  ['folder', "That folder isn't there any more."],
  ['account', "That account isn't there any more."],
  ['repository', "That repository isn't there any more."],
  ['output', "That output isn't there any more."],
  ['document', "That document isn't there any more."],
  ['file', "That file isn't there any more."],
  ['note', "That note isn't there any more."],
  ['preset', "That preset isn't there any more."],
  ['helper', "That helper isn't there any more."],
  ['change', "That change isn't there any more."],
  ['remote', 'Its repositories have no remote to push to. Add one with git, then push again.'],
  [
    'offered_model',
    'No account this project uses offers that model. Allow the account that does in the project’s settings, or pick another model.',
  ],
  [undefined, "That thing isn't there any more."],
]

/** The codes whose words need no fact, and what a released client read of each. */
const BARE = {
  SessionRunning: 'An agent is already working on this task.',
  NoSession: 'The task isn’t running.',
  RetryRefused: 'There is no failed turn or lost connection to try again.',
  NothingToClear: 'The view is already clear.',
  AlreadyDelivered: 'The agent already has that message.',
  AttentionClosed: 'That call is closed.',
  QuestionUnanswered: 'Answer each question: pick an option, or write your own.',
  AlwaysNotOffered: "That can't be kept as a rule. Answer it once.",
  NothingToWaitFor: "The agent didn't say when its limit resets. Pick another model, or try again.",
  NotHeld: "The step isn't waiting for its usage limit any more.",
  RulesChanged: "The project's rules changed meanwhile. Make the change again.",
} as const

/** Every code, every why of it and every shape of its facts, and what a client released before codes read for each. */
export const PINNED_SENTENCES: ReadonlyArray<PinnedSentence> = [
  {
    code: { _tag: 'ApiVersionMismatch', runtimeVersion: 2, clientVersion: 1 },
    said: 'This home runs a newer Althar than this one. Update this one, then connect again.',
  },
  {
    code: { _tag: 'ApiVersionMismatch', runtimeVersion: 1, clientVersion: 2 },
    said: 'This home runs an older Althar than this one. Update Althar on the home, then connect again.',
  },
  {
    code: { _tag: 'ApiVersionMismatch', runtimeVersion: 1, clientVersion: 1 },
    said: 'This home’s host and its runtime are different releases of Althar. Update Althar on the home, then connect again.',
  },
  {
    code: { _tag: 'ApiVersionMismatch', runtimeVersion: 1 },
    said: 'This client didn’t say which API version it speaks; this runtime serves version 1.',
  },
  {
    code: { _tag: 'HomeLacks', call: 'GetPlanUsage' },
    said: 'This home runs an older Althar, without this yet. Update Althar on the home to use it.',
  },
  { code: { _tag: 'HomeKeeps', call: 'ListEditors' }, said: 'This home doesn’t take that from a window on another computer yet.' },
  { code: { _tag: 'PersonRequired', why: 'socket' }, said: 'This home doesn’t take that from this connection yet.' },
  { code: { _tag: 'PersonRequired', why: 'trackers' }, said: 'Connect or remove a tracker in the person’s own window.' },
  { code: { _tag: 'Forbidden', why: 'admin' }, said: 'Pair and remove devices from a window over SSH, or on the home itself.' },
  // Until 1 Dec 2026 "Set goals from Althar’s window or a paired device.", untrue of a window on another computer and of
  // a phone paired with a code, which are sockets and can't: a client released before then reads this from a newer home.
  { code: { _tag: 'Forbidden', why: 'goals' }, said: 'Set goals from Althar’s window on the home itself.' },
  ...GONE.map(([what, said]): PinnedSentence => ({ code: { _tag: 'NotFound', ...(what === undefined ? {} : { what }) }, said })),
  ...byWhy(TASK, (why) => ({ _tag: 'TaskRefused', why })),
  ...byWhy(SHIP, (why) => ({ _tag: 'ShipRefused', why })),
  ...byWhy(MERGE_INTO, (why) => ({ _tag: 'CantMerge', why, into: 'main', files: ['src/a.ts', 'src/b.ts', 'c.ts'], detail: 'a.ts' })),
  ...byWhy(MERGE_BARE, (why) => ({ _tag: 'CantMerge', why, files: [], detail: 'main' })),
  {
    code: { _tag: 'CantMerge', why: 'untracked', into: 'web’s main', files: ['src/new.ts'], detail: '/code/web' },
    said: 'Your web’s main checkout has an untracked file in the way: new.ts.',
  },
  ...byWhy(OPEN_FILES, (why) => ({ _tag: 'NoChangeToOpen', why, files: 'a.ts, b.ts' })),
  ...byWhy(OPEN_BARE, (why) => ({ _tag: 'NoChangeToOpen', why })),
  { code: { _tag: 'ChangedSinceSeen' }, said: 'The pull request changed since you looked. Look again, then accept it.' },
  { code: { _tag: 'ChangedSinceSeen', what: 'branch' }, said: 'The branch changed since you looked. Look again, then push.' },
  { code: { _tag: 'ChangedSinceSeen', what: 'folder' }, said: 'The task’s folder changed since you looked. Look again, then remove it.' },
  // No client released before codes was sent it: a home sends it only to a window that says which draft it saw.
  { code: { _tag: 'DraftChanged', what: 'review' }, said: 'The review draft changed since you looked. Look again, then post it.' },
  { code: { _tag: 'DraftChanged', what: 'issue' }, said: 'The issue draft changed since you looked. Look again, then file it.' },
  { code: { _tag: 'DraftChanged', what: 'automation' }, said: 'The automation changed since you looked. Look at it again first.' },
  // New with it: a client released before it reads the same sentence as the home's message.
  {
    code: { _tag: 'NoRoom', free: 127 * 1024 ** 2, needed: 1.2 * 1024 ** 3 },
    said: 'The disk where task folders go has 127 MB free, and this task’s folder needs about 1.2 GB. Free some space there, then try again.',
  },
  ...(Object.keys(BARE) as Array<keyof typeof BARE>).map((tag): PinnedSentence => ({ code: { _tag: tag }, said: BARE[tag] })),
]

/** A fact of a code that is words: the words it takes, and whether a code may leave it out. */
export interface ListedFact {
  readonly name: string
  readonly words: ReadonlyArray<string>
  readonly optional: boolean
}

/** The words a schema takes, through its unions and optionality: a field's literals. */
const literalsIn = (ast: SchemaAST.AST): ReadonlyArray<string> =>
  SchemaAST.isUnion(ast) ? ast.types.flatMap(literalsIn) : SchemaAST.isLiteral(ast) ? [String(ast.literal)] : []

/** Each code the contract lists, by the schema: its tag, and of each of its facts that are words, which it takes. */
export const listedCodes = (): ReadonlyArray<{ readonly tag: string; readonly facts: ReadonlyArray<ListedFact> }> =>
  (ErrorCode.ast as SchemaAST.Union).types.filter(SchemaAST.isObjects).flatMap((member) => {
    const fields = member.propertySignatures
    const tag = fields.flatMap((field) => (field.name === '_tag' ? literalsIn(field.type) : [])).join()
    const facts = fields
      .filter((field) => field.name !== '_tag')
      .map((field): ListedFact => ({
        name: String(field.name),
        // What a client makes of a word it doesn't know is never sent, so never pinned.
        words: literalsIn(field.type).filter((word) => word !== 'unknown'),
        optional: SchemaAST.isUnion(field.type) && field.type.types.some((type) => type._tag === 'Undefined'),
      }))
      .filter((fact) => fact.words.length > 0)
    // The fallback is what a client makes of a code it doesn't know: never sent, so never pinned.
    return tag === 'Unknown' ? [] : [{ tag, facts }]
  })
