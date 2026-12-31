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
 * out where they name what only the workspace knows, its computer: the workspace says them, and a client by its message.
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
  no_board: 'A chat with no project has no board to go on.',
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

/**
 * A project and what goes into one, each code with its facts in each shape the runtime sent them, and what a client
 * released before codes read for it: a folder, a clone, a repository put on a host, a branch, a document, a message's
 * images and files, and a note.
 */
const PROJECTS: ReadonlyArray<PinnedSentence> = [
  { code: { _tag: 'NotARepository', path: '/a/b' }, said: "/a/b isn't a git repository. Choose another folder." },
  {
    code: { _tag: 'FolderRefused', why: 'unreadable', folder: 'app' },
    said: 'Althar can’t read app. Give it access to the folder, then choose it again.',
  },
  {
    code: { _tag: 'FolderRefused', why: 'too_wide', folder: 'app' },
    said: 'app holds too much to be one project. Choose the folder its code is in.',
  },
  {
    code: { _tag: 'FolderRefused', why: 'too_many', folder: 'app' },
    said: 'app has too many files, too many to start a repository with. Choose the folder its code is in.',
  },
  {
    code: { _tag: 'FolderRefused', why: 'too_many', folder: 'app', count: 0 },
    said: 'app has 0 files, too many to start a repository with. Choose the folder its code is in.',
  },
  {
    code: { _tag: 'FolderRefused', why: 'repositories_inside', folder: 'app' },
    said: 'app has git repositories inside it. Choose one of them instead.',
  },
  {
    code: { _tag: 'FolderRefused', why: 'repositories_inside', folder: 'app', names: ['a', 'b', 'c'] },
    said: 'app has git repositories inside it: a, b, c. Choose one of them, or the folder each is in.',
  },
  {
    code: { _tag: 'FolderRefused', why: 'repositories_inside', folder: 'app', names: ['a', 'b', 'c', 'd', 'e'] },
    said: 'app has git repositories inside it: a, b, c and 2 more. Choose one of them, or the folder each is in.',
  },
  {
    code: { _tag: 'FolderRefused', why: 'broken_repository', folder: 'app' },
    said: 'app has a .git that git can’t read. Mend it, or choose another folder.',
  },
  {
    code: { _tag: 'FolderRefused', why: 'taken', folder: 'app', in: 'p' },
    said: 'There’s a folder named app in p already, with something in it. Choose another place.',
  },
  {
    code: { _tag: 'CloneRefused', why: 'sso', remote: 'x', host: 'GitHub' },
    said: 'GitHub wants you signed in to its organization’s single sign-on before x can be cloned.',
  },
  { code: { _tag: 'CloneRefused', why: 'not_found', remote: 'x', host: '' }, said: 'x isn’t a repository’s address.' },
  { code: { _tag: 'CloneRefused', why: 'not_found', remote: 'x', host: 'GitHub' }, said: 'GitHub has no x that Althar can see.' },
  {
    code: { _tag: 'CloneRefused', why: 'unreachable', remote: 'x', host: 'GitHub' },
    said: 'Althar couldn’t reach GitHub to clone x. Check your connection, then try again.',
  },
  { code: { _tag: 'CloneRefused', why: 'failed', remote: 'x', host: 'GitHub' }, said: 'x couldn’t be cloned from GitHub.' },
  {
    code: { _tag: 'GitMissing', on: 'macos' },
    said: 'Althar needs git, which isn’t installed. Run xcode-select --install in a terminal, then try again.',
  },
  {
    code: { _tag: 'GitMissing', on: 'windows' },
    said: 'Althar needs git, which isn’t installed. Get it from git-scm.com/downloads/win, then start Althar again.',
  },
  {
    code: { _tag: 'GitMissing', on: 'linux' },
    said: 'Althar needs git, which isn’t installed. Install it as git-scm.com/downloads/linux says for your system, then try again.',
  },
  { code: { _tag: 'PublishRefused', why: 'has_remote', remote: 'x' }, said: 'Its repository is on x already.' },
  {
    code: { _tag: 'PublishRefused', why: 'taken', remote: 'x', host: 'GitLab' },
    said: 'There’s a x on GitLab already. Choose another name.',
  },
  {
    code: { _tag: 'PublishRefused', why: 'push_failed', remote: 'x', host: 'GitLab' },
    said: 'x is made on GitLab, but pushing to it didn’t work. Try again.',
  },
  {
    code: { _tag: 'RepositoryRefused', why: 'taken', name: 'app', in: 'code' },
    said: 'There’s a folder named app in code already. Choose another place, or rename the project.',
  },
  { code: { _tag: 'RepositoryRefused', why: 'no_name' }, said: 'Name the project first: its repository is named after it.' },
  {
    code: { _tag: 'RepositoriesNeeded', unknown: [], choices: ['web', 'api'] },
    said: "Say which of the project's repositories the task changes: web, api.",
  },
  {
    code: { _tag: 'RepositoriesNeeded', unknown: ['a', 'b'], choices: ['web', 'api'] },
    said: 'The project has no repository called a or b. It has web, api.',
  },
  { code: { _tag: 'BranchNotFound', repository: 'x', branch: 'release/2' }, said: 'x has no branch release/2, on its remote or here.' },
  { code: { _tag: 'ProjectRefused', why: 'no_name' }, said: 'Give the project a name.' },
  { code: { _tag: 'ProjectRefused', why: 'last_repository' }, said: 'A project needs a repository. Add another first.' },
  { code: { _tag: 'ProjectRefused', why: 'no_role' }, said: "That isn't a role a repository can have." },
  { code: { _tag: 'ProjectRefused', why: 'not_a_fork' }, said: "That repository isn't a fork." },
  {
    code: { _tag: 'ProjectRefused', why: 'no_upstream_access' },
    said: "You can't push to the repository it was forked from yet. Its owners can give you access.",
  },
  { code: { _tag: 'ProjectRefused', why: 'id_taken' }, said: "Couldn't make the project. Close the tab and start again." },
  {
    code: { _tag: 'ProjectRefused', why: 'bad_setup' },
    said: 'Name each file from the repository’s root, inside it and not in .git, and give at most 20 commands.',
  },
  { code: { _tag: 'UnknownAgent', agentId: 'codex' }, said: 'Althar has no agent called codex.' },
  { code: { _tag: 'DocumentRefused', why: 'not_markdown' }, said: 'Only markdown documents open here. Open the file in your editor.' },
  { code: { _tag: 'DocumentRefused', why: 'outside' }, said: 'This file isn’t in the task’s worktree.' },
  { code: { _tag: 'DocumentRefused', why: 'too_large' }, said: 'This document is too large to show here. Open it in your editor.' },
  { code: { _tag: 'TableRefused', why: 'not_table' }, said: 'Only CSV and TSV files show as a table. Open the file in your editor.' },
  { code: { _tag: 'TableRefused', why: 'outside' }, said: 'This file isn’t in the task’s worktree.' },
  { code: { _tag: 'TableRefused', why: 'too_large' }, said: 'This file is too large to show as a table. Open it in your editor.' },
  { code: { _tag: 'TableRefused', why: 'broken' }, said: 'This file doesn’t read as a table.' },
  { code: { _tag: 'TableRefused', why: 'broken', line: 1204 }, said: 'This file stops reading as a table at line 1,204.' },
  { code: { _tag: 'ImageRefused', why: 'unsupported' }, said: "An image isn't a PNG, JPEG, GIF or WebP image." },
  { code: { _tag: 'ImageRefused', why: 'unsupported', name: 'shot.png' }, said: "shot.png isn't a PNG, JPEG, GIF or WebP image." },
  { code: { _tag: 'ImageRefused', why: 'too_large' }, said: 'An image is over 5 MB.' },
  { code: { _tag: 'ImageRefused', why: 'too_large', name: 'shot.png' }, said: 'shot.png is over 5 MB.' },
  { code: { _tag: 'ImageRefused', why: 'too_many' }, said: 'A message can carry at most 10 images.' },
  { code: { _tag: 'ImageRefused', why: 'missing' }, said: "An image isn't kept any more. Add it again." },
  { code: { _tag: 'ImageRefused', why: 'missing', name: 'shot.png' }, said: "shot.png isn't kept any more. Add it again." },
  { code: { _tag: 'ImageRefused', why: 'unkept' }, said: 'Images can’t be sent here.' },
  { code: { _tag: 'FileRefused', why: 'too_large' }, said: 'A file is over 50 MB.' },
  { code: { _tag: 'FileRefused', why: 'too_large', name: 'a.txt' }, said: 'a.txt is over 50 MB.' },
  { code: { _tag: 'FileRefused', why: 'too_many_files' }, said: 'A file holds over 2,000 files.' },
  { code: { _tag: 'FileRefused', why: 'too_many_files', name: 'a.txt' }, said: 'a.txt holds over 2,000 files.' },
  { code: { _tag: 'FileRefused', why: 'too_many' }, said: 'A message can carry at most 10 files and folders.' },
  { code: { _tag: 'FileRefused', why: 'too_much' }, said: "A message's files come to at most 100 MB together." },
  { code: { _tag: 'FileRefused', why: 'unreadable' }, said: "Althar couldn't read A file." },
  { code: { _tag: 'FileRefused', why: 'unreadable', name: 'a.txt' }, said: "Althar couldn't read a.txt." },
  { code: { _tag: 'FileRefused', why: 'missing' }, said: "A file isn't there any more. Add it again." },
  { code: { _tag: 'FileRefused', why: 'missing', name: 'a.txt' }, said: "a.txt isn't there any more. Add it again." },
  { code: { _tag: 'FileRefused', why: 'nowhere' }, said: "The task's folder isn't ready yet." },
  { code: { _tag: 'FileRefused', why: 'gone' }, said: 'The task’s worktree and branch are gone, so there is nowhere to put the file.' },
  {
    code: { _tag: 'FileRefused', why: 'in_way' },
    said: 'Something else is where the task’s folder goes. Move it away, then send the file again.',
  },
  { code: { _tag: 'NoteRefused', why: 'empty' }, said: 'A note needs some words.' },
  { code: { _tag: 'NoteRefused', why: 'long', most: 300 }, said: 'A note is at most 300 characters.' },
  { code: { _tag: 'NoteRefused', why: 'full', most: 40 }, said: 'A project keeps at most 40 notes. Remove one first.' },
]

/**
 * A code host, a tracker and the agents' accounts, as PROJECTS: a service not connected or that said no, a push its
 * remote didn't take, a command-line tool's sign-in, an account, the drafts of issues and reviews, a rule, and a
 * record made twice. Left without words where they name the workspace's computer, or say what git or a connection's host
 * said only the workspace has.
 */
const HOSTS: ReadonlyArray<PinnedSentence> = [
  { code: { _tag: 'NotConnected', service: 'GitHub' }, said: "Althar isn't connected to GitHub. Connect it, then try again." },
  { code: { _tag: 'NotAnIssue', what: 'pull request' }, said: 'That link is to a pull request, not an issue.' },
  { code: { _tag: 'DraftClosed', state: 'filed' }, said: 'That issue is filed already. Change it on its tracker.' },
  { code: { _tag: 'DraftClosed', state: 'discarded' }, said: 'That issue draft was discarded.' },
  { code: { _tag: 'DraftClosed', state: 'filing' }, said: 'That issue is being filed now.' },
  { code: { _tag: 'DraftClosed' }, said: 'That issue draft can’t change now.' },
  { code: { _tag: 'DraftUntitled' }, said: 'An issue needs a title.' },
  { code: { _tag: 'ChangesClosed', state: 'applied' }, said: 'Those changes are applied already.' },
  { code: { _tag: 'ChangesClosed', state: 'discarded' }, said: 'Those changes were discarded.' },
  { code: { _tag: 'ChangesClosed', state: 'applying' }, said: 'Those changes are being applied.' },
  { code: { _tag: 'ChangesClosed' }, said: 'Those issue changes can’t change now.' },
  { code: { _tag: 'ReviewDraftClosed', state: 'posted' }, said: 'That review is posted already. Change it on GitHub.' },
  { code: { _tag: 'ReviewDraftClosed', state: 'discarded' }, said: 'That review draft was discarded.' },
  { code: { _tag: 'ReviewDraftClosed', state: 'posting' }, said: 'That review is being posted now.' },
  { code: { _tag: 'ReviewDraftClosed' }, said: 'That review draft can’t change now.' },
  { code: { _tag: 'ReviewDraftIncomplete', missing: 'verdict' }, said: 'Choose a verdict before you post the review.' },
  { code: { _tag: 'ReviewDraftIncomplete', missing: 'summary' }, said: 'A review needs a summary.' },
  { code: { _tag: 'ReviewDraftIncomplete', missing: 'comment' }, said: 'Write the comment, or drop it.' },
  { code: { _tag: 'CliSignedOut' } },
  { code: { _tag: 'CliUnanswered', tool: 'gh' }, said: "gh didn't answer in time. Try again in a moment." },
  {
    code: { _tag: 'CliElsewhere', tool: 'gh', address: 'http://x' },
    said: "Althar only gives gh's sign-in to a server it knows, over HTTPS. http://x isn't one.",
  },
  {
    code: { _tag: 'OtherAccount', login: 'ann', expected: 'bob' },
    said: "This token is ann's. Make one as bob, or connect ann as well from the list.",
  },
  {
    code: { _tag: 'RuleOnAnotherList', pattern: 'git push', exact: true, list: 'ask' },
    said: '“git push” is on “Always ask me”. Take it off “Always ask me” first.',
  },
  {
    code: { _tag: 'RuleOnAnotherList', pattern: 'git push', exact: true, list: 'never' },
    said: '“git push” is on “Never”. Take it off “Never” first.',
  },
  {
    code: { _tag: 'RuleOnAnotherList', pattern: 'git push', exact: false, list: 'ask' },
    said: 'Commands starting “git push” are on “Always ask me”. Take them off “Always ask me” first.',
  },
  {
    code: { _tag: 'RuleOnAnotherList', pattern: 'git push', exact: false, list: 'never' },
    said: 'Commands starting “git push” are on “Never”. Take them off “Never” first.',
  },
  { code: { _tag: 'CommandIdReused' }, said: 'Something went wrong. Try again.' },
  {
    code: { _tag: 'AccountRefused', why: 'no_room' },
    said: "Althar has nowhere to keep a new account's folder here. Choose a folder the agent signed in with instead.",
  },
  {
    code: { _tag: 'AccountRefused', why: 'not_a_folder' },
    said: "That isn't a folder. Choose the folder the agent keeps the account's sign-in in.",
  },
  { code: { _tag: 'AccountRefused', why: 'usual' }, said: "That's the agent's usual sign-in: it stays." },
  { code: { _tag: 'AccountRefused', why: 'taken' }, said: 'That folder is an account already.' },
  { code: { _tag: 'AccountRefused', why: 'no_name' }, said: 'Give the account a name.' },
  { code: { _tag: 'AccountRefused', why: 'one' }, said: "This agent can't have a second account yet." },
  { code: { _tag: 'AccountRefused', why: 'no_terminal' }, said: 'This agent signs in only inside Althar: sign in with the browser.' },
  { code: { _tag: 'AccountRefused', why: 'host' }, said: 'Enter a GitHub Enterprise hostname or HTTPS address for GitHub Copilot CLI.' },
  {
    code: { _tag: 'AccountRefused', why: 'no_sign_out' },
    said: 'This agent has no command that signs it out. Sign in again to switch accounts.',
  },
  { code: { _tag: 'SignOutFailed', staying: false } },
  {
    code: { _tag: 'SignOutFailed', staying: true, line: 'claude logout' },
    said: "Couldn't sign this account out. Try again, or run claude logout in Terminal.",
  },
  { code: { _tag: 'OutwardUncertain' }, said: 'That may have gone through. Check on the host before trying again.' },
  {
    code: { _tag: 'ConnectorFailed', why: 'unauthorized', service: 'GitHub' },
    said: "GitHub no longer takes Althar's sign-in. Sign in to it again.",
  },
  { code: { _tag: 'ConnectorFailed', why: 'forbidden', service: 'GitHub' }, said: "GitHub won't let this account do that." },
  {
    code: { _tag: 'ConnectorFailed', why: 'forbidden', service: 'GitHub', said: 'Bad credentials' },
    said: "GitHub won't let this account do that: Bad credentials.",
  },
  { code: { _tag: 'ConnectorFailed', why: 'not_found', service: 'GitHub' }, said: "GitHub can't find it any more." },
  {
    code: { _tag: 'ConnectorFailed', why: 'rate_limited', service: 'GitHub' },
    said: 'GitHub is rate limiting. Try again in a little while.',
  },
  {
    code: { _tag: 'ConnectorFailed', why: 'unreachable', service: 'GitHub' },
    said: "Althar couldn't reach GitHub. Try again in a moment.",
  },
  { code: { _tag: 'ConnectorFailed', why: 'rejected', service: 'GitHub' }, said: 'GitHub said no.' },
  {
    code: { _tag: 'ConnectorFailed', why: 'rejected', service: 'GitHub', said: 'Bad credentials' },
    said: 'GitHub said no: Bad credentials.',
  },
  {
    code: { _tag: 'ConnectorFailed', why: 'invalid_response', service: 'GitHub' },
    said: "GitHub answered in a way Althar didn't understand.",
  },
  { code: { _tag: 'GitFailed' } },
  {
    code: { _tag: 'PushRefused', why: 'behind', remote: 'origin/main' },
    said: 'origin/main has commits that aren’t here yet, so it didn’t take the push. Bring them in, then push again.',
  },
  {
    code: { _tag: 'PushRefused', why: 'denied', remote: 'origin/main' },
    said: 'git couldn’t sign in to push to origin/main. Push once from a terminal so your sign-in is kept, then push again here.',
  },
  { code: { _tag: 'PushRefused', why: 'sign_in_denied', remote: 'origin/main' } },
  {
    code: { _tag: 'PushRefused', why: 'denied', remote: 'origin/main', host: 'GitLab' },
    said: 'GitLab didn’t accept your sign-in, so nothing was pushed. Sign git in to GitLab from a terminal, then try again.',
  },
  {
    code: { _tag: 'PushRefused', why: 'forbidden', remote: 'origin/main' },
    said: 'Your account can’t push to this repository on origin/main, so nothing was pushed. Push to a fork of it, or ask its owners for access.',
  },
  { code: { _tag: 'PushRefused', why: 'sign_in_forbidden', remote: 'origin/main' } },
  {
    code: { _tag: 'PushRefused', why: 'forbidden', remote: 'origin/main', host: 'GitLab' },
    said: 'Your account can’t push to this repository on GitLab, so nothing was pushed. Push to a fork of it, or ask its owners for access.',
  },
  {
    code: { _tag: 'PushRefused', why: 'protected', remote: 'origin/main' },
    said: 'The branch is protected, so origin/main didn’t take the push. Push to another branch or a fork, or ask its owners to let you push to it.',
  },
  {
    code: { _tag: 'PushRefused', why: 'protected', remote: 'origin/main', needs: [] },
    said: 'Nothing was pushed:  is a skill or OpenSpec file, which stays on this computer. To push it, turn on what it needs in the project’s Settings, under Repository files.',
  },
  {
    code: { _tag: 'PushRefused', why: 'protected', remote: 'origin/main', needs: ['writeSkills', 'pushProtected'] },
    said: 'Nothing was pushed:  is a skill or OpenSpec file, which stays on this computer. To push it, turn on “Write Althar-managed skills” and “Push skill/OpenSpec files” in the project’s Settings, under Repository files.',
  },
  {
    code: { _tag: 'PushRefused', why: 'protected', remote: 'origin/main', host: 'GitLab' },
    said: 'The branch is protected on GitLab, so it didn’t take the push. Push to another branch or a fork, or ask its owners to let you push to it.',
  },
  {
    code: { _tag: 'PushRefused', why: 'protected', remote: 'origin/main', host: 'GitLab', needs: [] },
    said: 'Nothing was pushed:  is a skill or OpenSpec file, which stays on this computer. To push it, turn on what it needs in the project’s Settings, under Repository files.',
  },
  {
    code: { _tag: 'PushRefused', why: 'protected', remote: 'origin/main', host: 'GitLab', needs: ['writeSkills', 'pushProtected'] },
    said: 'Nothing was pushed:  is a skill or OpenSpec file, which stays on this computer. To push it, turn on “Write Althar-managed skills” and “Push skill/OpenSpec files” in the project’s Settings, under Repository files.',
  },
  {
    code: { _tag: 'PushRefused', why: 'protected', remote: 'origin/main', said: 'hook declined', needs: [] },
    said: 'Nothing was pushed: hook declined is a skill or OpenSpec file, which stays on this computer. To push it, turn on what it needs in the project’s Settings, under Repository files.',
  },
  {
    code: { _tag: 'PushRefused', why: 'protected', remote: 'origin/main', said: 'hook declined', needs: ['writeSkills', 'pushProtected'] },
    said: 'Nothing was pushed: hook declined is a skill or OpenSpec file, which stays on this computer. To push it, turn on “Write Althar-managed skills” and “Push skill/OpenSpec files” in the project’s Settings, under Repository files.',
  },
  {
    code: { _tag: 'PushRefused', why: 'protected', remote: 'origin/main', said: 'hook declined', host: 'GitLab', needs: [] },
    said: 'Nothing was pushed: hook declined is a skill or OpenSpec file, which stays on this computer. To push it, turn on what it needs in the project’s Settings, under Repository files.',
  },
  {
    code: {
      _tag: 'PushRefused',
      why: 'protected',
      remote: 'origin/main',
      said: 'hook declined',
      host: 'GitLab',
      needs: ['writeSkills', 'pushProtected'],
    },
    said: 'Nothing was pushed: hook declined is a skill or OpenSpec file, which stays on this computer. To push it, turn on “Write Althar-managed skills” and “Push skill/OpenSpec files” in the project’s Settings, under Repository files.',
  },
  {
    code: { _tag: 'PushRefused', why: 'unreachable', remote: 'origin/main' },
    said: 'Althar couldn’t reach origin/main, so nothing was pushed. Check this computer’s connection, then try again.',
  },
  {
    code: { _tag: 'PushRefused', why: 'unreachable', remote: 'origin/main', host: 'GitLab' },
    said: 'Althar couldn’t reach GitLab, so nothing was pushed. Check this computer’s connection, then try again.',
  },
  {
    code: { _tag: 'PushRefused', why: 'unanswered', remote: 'origin/main' },
    said: 'origin/main didn’t answer in time, so Althar stopped waiting for the push. git may have been waiting for a sign-in it couldn’t ask for here: sign git in to origin/main from a terminal, then try again.',
  },
  {
    code: { _tag: 'PushRefused', why: 'unanswered', remote: 'origin/main', host: 'GitLab' },
    said: 'GitLab didn’t answer in time, so Althar stopped waiting for the push. git may have been waiting for a sign-in it couldn’t ask for here: sign git in to GitLab from a terminal, then try again.',
  },
  { code: { _tag: 'PushRefused', why: 'refused', remote: 'origin/main' }, said: 'origin/main refused the push.' },
  {
    code: { _tag: 'PushRefused', why: 'refused', remote: 'origin/main', said: 'hook declined' },
    said: 'origin/main refused the push: hook declined.',
  },
  {
    code: { _tag: 'PushRefused', why: 'failed', remote: 'origin/main' },
    said: 'Althar couldn’t push to origin/main. What git said is under Details.',
  },
  {
    code: { _tag: 'PushRefused', why: 'failed', remote: 'origin/main', host: 'GitLab' },
    said: 'Althar couldn’t push to GitLab. What git said is under Details.',
  },
  {
    code: { _tag: 'PushRefused', why: 'moved', remote: 'origin/main' },
    said: 'origin/main has commits pushed since you looked, so nothing was replaced. Look again before replacing them.',
  },
  {
    code: { _tag: 'PushRefused', why: 'never', remote: 'origin/main' },
    said: 'The project’s rules never allow force pushes, so origin/main’s commits stay. Ask the lead to merge instead.',
  },
  {
    code: { _tag: 'PushRefused', why: 'contributor_force_push', remote: 'origin/main' },
    said: 'Althar never force-pushes to a contributor’s branch. Ask the lead to bring in origin/main’s commits, then push again.',
  },
  {
    code: { _tag: 'PushRefused', why: 'maintainer_edits_disabled', remote: 'origin/main' },
    said: 'Maintainer edits are disabled on origin/main. Ask the author to allow maintainer edits, then push again.',
  },
  {
    code: { _tag: 'PushRefused', why: 'queued', remote: 'PR #1533' },
    said: 'PR #1533 is in the merge queue, which locks its branch, so the new commits didn’t go up. Take it out of the queue and push.',
  },
  {
    code: { _tag: 'PushRefused', why: 'fork_gone', remote: 'origin/main' },
    said: 'origin/main’s branch was on a fork that is gone, so nothing was pushed. Close it, and what’s here goes in a new pull request.',
  },
  {
    code: { _tag: 'PushRefused', why: 'unplaced', remote: 'origin/main' },
    said: 'The host doesn’t say where origin/main’s branch is, and this project’s remotes don’t settle it, so nothing was pushed.',
  },
  {
    code: { _tag: 'PushRefused', why: 'no_push_address', remote: 'origin/main' },
    said: 'This clone’s push address for origin/main is ‘’, which isn’t a repository, so nothing was pushed. Set another with git remote set-url --push.',
  },
  {
    code: { _tag: 'PushRefused', why: 'no_push_address', remote: 'origin/main', said: 'hook declined' },
    said: 'This clone’s push address for origin/main is ‘hook declined’, which isn’t a repository, so nothing was pushed. Set another with git remote set-url --push.',
  },
]

/** What isn't there any more that a workspace's workers and its windows elsewhere ask of it, said its own way. */
const GONE_ELSEWHERE: ReadonlyArray<readonly [what: Gone, said: string, name?: string]> = [
  ['worker', 'This workspace has no such worker.'],
  ['project_here', 'That project isn’t in this workspace.'],
  ['worker_file', 'This worker file is unavailable.'],
  ['task_file', 'The task has no file at src/a.ts.', 'src/a.ts'],
  ['terminal', 'No terminal term_1.', 'term_1'],
  ['picture', 'This picture isn’t kept here.'],
  ['snapshot', 'This folder snapshot is unavailable.'],
  ['preview', 'This worker preview connection is unavailable.'],
]

/** Each why of a code about the workspace itself, and what a released client read of each: undefined where the workspace says it. */
const WORKSPACE_WHYS = {
  SnapshotRequired: {
    unconfirmed: 'Althar could not confirm this snapshot’s history position.',
    moved: 'The change history moved while this snapshot was read. Read it again.',
    elsewhere: 'This saved position belongs to another workspace or a newer database. Read a fresh snapshot before watching again.',
    mismatch: 'The saved position does not match this workspace’s current history. Read a fresh snapshot before watching again.',
    too_old: 'This saved position is older than the available change history. Read a fresh snapshot before watching again.',
  },
  CommandRefused: {
    outcome_unknown: 'Althar stopped before it could confirm this action. Check what happened before starting it again with a new command.',
    unrecorded: 'Althar could not record this action. Its outcome is not confirmed.',
    bad_id: 'This action has an invalid command id.',
    unencodable: 'This action could not be encoded.',
    id_reused: 'This command id was already used for a different action or device.',
    too_many: 'Althar is handling too many actions from this device. Try again once they finish.',
  },
  DeviceRefused: {
    unauthenticated: 'This device could not authenticate. Pair it again with a new code from the workspace.',
    connection_unauthenticated: 'This connection could not authenticate. Check the workspace and pair the device again.',
    revoked: 'This device no longer has access. Pair it again with a new code from the workspace.',
    key_taken: 'This key already belongs to a device. Use a new key to change its authority or pair it again.',
    too_many: 'Revoke an unused device before pairing another.',
    not_found: 'This registered device was not found.',
    not_a_connection: 'Choose a connection device registered on this workspace.',
    unreadable: 'Althar could not read its device identities.',
    bad_request: 'This device list request is invalid.',
  },
  ConnectionRefused: {
    refused: 'The workspace refused this connection request.',
    no_socket: 'Althar could not open its private API connection.',
  },
  PairingRefused: {
    code: 'This pairing code is invalid, expired or already used. Create a new code on the host.',
    too_many: 'Several pairing codes are active. Wait five minutes before creating another.',
    unreachable: 'Phones can’t reach this workspace yet. Let phones in, or configure its HTTPS access on the host, then make a code.',
  },
  ApprovalRefused: {
    unverified: 'This approval could not be verified. Open it again from Althar.',
    unavailable: 'This approval is unavailable. Open the request in Althar again.',
    key_refused: 'Althar could not register this security key.',
    mismatch: 'This approval was for something else. Approve it again.',
    not_needed: 'This phone can do that without approving it.',
  },
  ApproverRefused: {
    enrollment: 'This code to turn on approvals expired or was used. Make a new one from your computer.',
    other_device: 'This code to turn on approvals is for another device.',
    device: 'This device isn’t paired with the workspace any more. Pair it again.',
    proof: 'Althar couldn’t check this phone’s approval key. Try turning approvals on again.',
    key_taken: 'This approval key already belongs to another approver.',
    attestation: 'This phone couldn’t prove its approval key is kept safely enough to approve with.',
    attestation_unavailable: 'This workspace can’t check phones’ approval keys yet. Update Althar on it.',
    not_found: 'This approver isn’t there any more.',
    revoked: 'This approver was turned off.',
  },
  WorkersOff: {
    none: 'This workspace takes no workers.',
    certificates: 'This workspace takes workers only by its operator’s certificates.',
    operator: 'This workspace’s workers get their projects from its operator.',
  },
  // In the words of what manages the workspace's workers, which the workspace says.
  WorkerRefused: { not_removed: undefined, not_updated: undefined, not_added: undefined, not_changed: undefined, file_unread: undefined },
  FolderSnapshotRefused: {
    downloading: 'Finish downloading an earlier folder snapshot first.',
    unavailable: 'The worker is unavailable. You can still make a snapshot of the workspace’s copy.',
    unstaged: 'The worker did not return staged files for every repository.',
    moved: 'The task checkout changed while the snapshot was being made. Try again when work settles.',
    unverified: 'Althar could not make a verified folder snapshot.',
    behind: undefined,
    worker_said: undefined,
  },
  AgentConnectionRefused: {
    active: 'Close this agent’s active conversations before changing its connection.',
    unsaved: 'The connection could not be saved. Try again.',
    unsupported: 'This runtime does not support adding agents.',
    invalid: 'Check the connection’s name, executable and arguments.',
    shell: 'Use the executable’s path without a shell command or surrounding spaces.',
    modes: 'Choose modes that ask before commands and prevent a reader from editing.',
    checking: 'Cancel the compatibility check before editing this connection.',
    not_saved: 'Save the connection before checking it.',
    blocked: undefined,
  },
  GoalRefused: {
    not_task: 'Goals belong to task conversations.',
    length: 'Enter a goal between 1 and 4,000 characters.',
    closed: 'Start a goal on an open task.',
    attachments: 'Send attachments in a message alongside the goal.',
  },
} as const

type Whyful = keyof typeof WORKSPACE_WHYS

/** The workspace itself: a place in its history, an action's receipt, devices, pairing and approvals, workers and snapshots, an agent connection, a goal. */
const HOME: ReadonlyArray<PinnedSentence> = [
  ...(Object.keys(WORKSPACE_WHYS) as Array<Whyful>).flatMap((tag) =>
    byWhy(WORKSPACE_WHYS[tag] as Readonly<Record<string, string | undefined>>, (why) => ({ _tag: tag, why }) as SentCode),
  ),
  ...GONE_ELSEWHERE.map(([what, said, name]): PinnedSentence => ({
    code: { _tag: 'NotFound', what, ...(name === undefined ? {} : { name }) },
    said,
  })),
  {
    code: { _tag: 'Forbidden', why: 'network' },
    said: 'This workspace’s HTTPS access is set on its host: run althar-host configure-network there.',
  },
  { code: { _tag: 'RequestFailed' }, said: 'Althar could not complete this action.' },
  { code: { _tag: 'ConnectionClosed' }, said: 'The Althar connection closed.' },
  { code: { _tag: 'OptionUnavailable', value: 'max' }, said: "The agent doesn't offer max." },
  { code: { _tag: 'TurnInProgress' }, said: 'The lead is still on its last turn.' },
  {
    code: { _tag: 'CoordinatorUnavailable', name: 'Codex' },
    said: "Codex isn't signed in. Sign it in, or pick another agent for the coordinator.",
  },
  { code: { _tag: 'DatabaseInUse' }, said: 'Another copy of Althar is using this profile.' },
  {
    code: { _tag: 'DiskFull' },
    said: 'The disk Althar keeps its data on is full, so it couldn’t save that. Free some space, then try again.',
  },
  {
    code: { _tag: 'OpenElsewhere', agent: 'codex' },
    said: 'Codex still has this conversation open in another window. Close it there and send again.',
  },
  {
    code: { _tag: 'OpenElsewhere', agent: 'claude_code' },
    said: 'Claude Code still has this conversation open in another window. Close it there and send again.',
  },
  ...byWhy(
    {
      unsaved: 'Althar couldn’t save whether phones are let in. Check the profile’s folder and try again.',
      certificate: 'Althar couldn’t keep the certificate phones check. Check the profile’s folder and try again.',
      port_taken: undefined,
      shut_unsaved: 'Phones are shut out now, but Althar couldn’t save that, so they’d be let in again when it restarts. Try again.',
    },
    (why) => ({ _tag: 'PhonesRefused', why }),
  ),
  ...byWhy(
    {
      unsaved: 'Althar couldn’t save whether this computer is reached from anywhere. Check the profile’s folder and try again.',
      key: 'Althar couldn’t keep this computer’s relay key. Check the profile’s folder and try again.',
    },
    (why) => ({ _tag: 'RelayRefused', why }),
  ),
  { code: { _tag: 'WorkerRemoveRefused', why: 'working', name: 'runner-1' }, said: 'runner-1 is at work. Stop its work to remove it.' },
  {
    code: { _tag: 'WorkerRemoveRefused', why: 'working', name: 'runner-1', count: 1 },
    said: 'runner-1 is at work on a task. Stop its work to remove it.',
  },
  {
    code: { _tag: 'WorkerRemoveRefused', why: 'working', name: 'runner-1', count: 3 },
    said: 'runner-1 is at work on 3 tasks. Stop its work to remove it.',
  },
  {
    code: { _tag: 'WorkerRemoveRefused', why: 'offline', name: 'runner-1' },
    said: 'runner-1 went offline as it was being removed, so its tasks didn’t move from it. Remove it again to move them as its last turn there left them.',
  },
  {
    code: { _tag: 'WorkerRemoveRefused', why: 'arriving', name: 'runner-1' },
    said: 'A task is still moving to runner-1. Remove it once that move is done.',
  },
  {
    code: { _tag: 'WorkerRemoveRefused', why: 'stranded', name: 'runner-1' },
    said: 'runner-1 went offline during a task. Start it again so it can stop that work, then remove it.',
  },
  {
    code: { _tag: 'WorkerRemoveRefused', why: 'kept', name: 'runner-1', task: 'Wander' },
    said: '“Wander” couldn’t come back from runner-1, so runner-1 stays. Try again in a moment.',
  },
  {
    code: {
      _tag: 'WorkerRemoveRefused',
      why: 'kept',
      name: 'runner-1',
      task: 'Wander',
      problem: 'runner-1 has work that hasn’t come back yet, so the task stays there with it.',
    },
    said: '“Wander” couldn’t come back from runner-1, so runner-1 stays: runner-1 has work that hasn’t come back yet, so the task stays there with it.',
  },
]

/** A pull request attached to a task, refused: PR #12, on northwind/web. */
const ATTACH: ReadonlyArray<PinnedSentence> = [
  ...byWhy(
    {
      link_unconnected: 'Althar isn’t connected to where that link points. Connect its host in Settings, then attach it.',
      not_a_pull_request: 'That link isn’t to a pull request.',
      no_number: 'Give the pull request’s link, or its number: #123.',
      repository_unconnected: 'The task’s repository isn’t on a code host Althar is connected to. Connect it in Settings.',
      not_there: 'That pull request isn’t there, or Althar’s sign-in can’t see it.',
    },
    (why) => ({ _tag: 'AttachRefused', why }),
  ),
  {
    code: { _tag: 'AttachRefused', why: 'task_closed', state: 'done' },
    said: 'The task is done: only an open one follows a pull request.',
  },
  {
    code: { _tag: 'AttachRefused', why: 'other_repository', path: 'northwind/api' },
    said: 'That pull request is on northwind/api, which isn’t one of the task’s repositories.',
  },
  {
    code: { _tag: 'AttachRefused', why: 'several', repositories: ['web', 'api'] },
    said: 'The task changes several repositories (web, api): give the pull request’s link.',
  },
  { code: { _tag: 'AttachRefused', why: 'host_said', said: 'Bad credentials' }, said: 'The host said: Bad credentials' },
  {
    code: { _tag: 'AttachRefused', why: 'closed', name: 'PR #12', state: 'merged' },
    said: 'PR #12 is merged: only an open one can be attached.',
  },
  {
    code: { _tag: 'AttachRefused', why: 'unplaced', name: 'PR #12' },
    said: 'The host doesn’t say where PR #12’s branch is, so Althar can’t tell it’s one this task pushes to.',
  },
  { code: { _tag: 'AttachRefused', why: 'fork_gone', name: 'PR #12' }, said: 'PR #12’s branch was on a fork that is gone.' },
  {
    code: { _tag: 'AttachRefused', why: 'edits_disabled', name: 'PR #12', path: 'ann/web' },
    said: 'PR #12 is from ann/web and maintainer edits are disabled. Ask the author to allow maintainer edits, then attach it.',
  },
  {
    code: { _tag: 'AttachRefused', why: 'cant_push', name: 'PR #12', path: 'northwind/web' },
    said: 'Your account can’t push to northwind/web. Sign in with an account that can edit PR #12’s branch.',
  },
  {
    code: { _tag: 'AttachRefused', why: 'elsewhere', name: 'PR #12', branch: 'fix', path: 'ann/web', pushes: 'northwind/web' },
    said: 'PR #12’s branch, fix, is on ann/web, which this task doesn’t push to: it pushes to northwind/web.',
  },
  {
    code: { _tag: 'AttachRefused', why: 'followed', name: 'PR #12', task: 'fix-login' },
    said: 'Task fix-login follows PR #12 already. Abandon it first, or leave PR #12 to it.',
  },
  {
    code: { _tag: 'AttachRefused', why: 'sent_to', name: 'PR #12', task: 'fix-login' },
    said: 'Task fix-login’s work goes to PR #12. Abandon it first, or leave PR #12 to it.',
  },
  {
    code: { _tag: 'AttachRefused', why: 'unfetched', name: 'PR #12', branch: 'fix', path: 'ann/web' },
    said: 'Althar couldn’t fetch PR #12’s branch, fix, from ann/web.',
  },
  {
    code: { _tag: 'AttachRefused', why: 'branch_taken', name: 'PR #12', branch: 'fix' },
    said: 'A branch called fix is in its repository already, from before. Delete or rename it, then attach PR #12.',
  },
  {
    code: { _tag: 'AttachRefused', why: 'lead_working', name: 'PR #12' },
    said: 'Its lead is at work in its worktree. Stop it, or wait for its turn to end, then attach PR #12.',
  },
  {
    code: { _tag: 'AttachRefused', why: 'uncommitted', name: 'PR #12', files: ['a.ts', 'b.ts'] },
    said: 'What isn’t committed in its worktree would be lost: a.ts, b.ts. Commit it or drop it, then attach PR #12.',
  },
  {
    code: { _tag: 'AttachRefused', why: 'conflicts', name: 'PR #12', files: ['a.ts'] },
    said: 'The task’s own commits conflict with PR #12’s head in a.ts, so its branch stays as it was.',
  },
  {
    code: { _tag: 'AttachRefused', why: 'conflicts', name: 'PR #12', files: ['a.ts', 'b.ts', 'c.ts', 'd.ts', 'e.ts', 'f.ts', 'g.ts'] },
    said: 'The task’s own commits conflict with PR #12’s head in a.ts, b.ts, c.ts, d.ts, e.ts and 2 more, so its branch stays as it was.',
  },
]

/** A review of a pull request, refused: pull request #12 on northwind/web. */
const REVIEW: ReadonlyArray<PinnedSentence> = [
  ...byWhy(
    {
      link_unconnected:
        'Althar isn’t connected to where that link points, so it can’t read the pull request. The person connects its host in Settings.',
      not_a_pull_request: 'That link isn’t a pull request.',
      no_number: 'Give the pull request’s link, or its number: #123.',
      repository_unconnected: 'The project’s repository isn’t on a host Althar is connected to. The person connects it in Settings.',
      not_there: 'That pull request isn’t there, or Althar’s sign-in can’t see it.',
      unsupported: 'This host does not support reviews through its adapter.',
      no_agent: 'Althar has no such agent.',
      settled: 'That task is settled: start a review of its own instead.',
      nothing_to_run: 'This task reviews no pull request, so there’s nothing to run.',
      copy_elsewhere: 'The pull request’s copy isn’t on this computer, so it can’t run here.',
      nothing_runs: 'This task reviews no pull request, so nothing of it runs.',
    },
    (why) => ({ _tag: 'ReviewRefused', why }),
  ),
  {
    code: { _tag: 'ReviewRefused', why: 'other_repository', path: 'northwind/api' },
    said: 'That pull request is on northwind/api, which isn’t one of the project’s repositories.',
  },
  {
    code: { _tag: 'ReviewRefused', why: 'several', repositories: ['web', 'api'] },
    said: 'Several of the project’s repositories are on a connected host (web, api): give the pull request’s link.',
  },
  { code: { _tag: 'ReviewRefused', why: 'host_said', said: 'Bad credentials' }, said: 'The host said: Bad credentials' },
  {
    code: { _tag: 'ReviewRefused', why: 'closed', name: 'pull request #12', state: 'closed' },
    said: 'That pull request #12 is closed, so there’s nothing to review.',
  },
  {
    code: { _tag: 'ReviewRefused', why: 'unfetched', name: 'pull request #12', said: 'git fetch: could not read Username' },
    said: 'Althar couldn’t fetch the pull request #12’s code (git fetch: could not read Username). Try again, or tell the person.',
  },
  {
    code: { _tag: 'ReviewRefused', why: 'head_moved', name: 'pull request #12' },
    said: "The pull request #12's head moved while fetching it. Read the current change and start its review again.",
  },
]

/** Running the project, refused; what names the workspace's computer, and what a worker or a fetch said, the workspace says. */
const LAUNCH: ReadonlyArray<PinnedSentence> = [
  ...byWhy(
    {
      branch_in_worktree: 'A branch runs in a copy of its own, not in a task’s worktree.',
      aside: 'An aside doesn’t run the project: nothing is installed in its copy, so it answers fast. Make it a task to run it.',
      project_not_here: undefined,
      task_not_here: 'The task has no worktree here to run.',
      runnable_gone: 'The project has nothing like that to run any more.',
      repository_not_here: undefined,
      task_repository_not_here: 'The task has no worktree of its repository here to run it in.',
      worker_refused: undefined,
      worker_said: undefined,
      project_removed: 'This project has been removed.',
      unfetched: undefined,
      none_to_keep: undefined,
      none_to_run_in: undefined,
      preview_stopped: 'This preview isn’t running now.',
      no_worktree_for_worker: 'The task has no worktree on this computer to open on its worker.',
      project_off_computer: 'The project has no repository on this computer.',
      task_off_computer: 'The task has no worktree on this computer.',
    },
    (why) => ({ _tag: 'LaunchRefused', why }),
  ),
  {
    code: { _tag: 'LaunchRefused', why: 'no_repository_named', repository: 'mobile', repositories: ['web', 'api'] },
    said: "There's no repository called mobile in the project. Its repositories: web, api.",
  },
  {
    code: { _tag: 'LaunchRefused', why: 'no_repository_named', repository: 'mobile', task: true, repositories: [] },
    said: "There's no repository called mobile in the task. Its repositories: none.",
  },
  {
    code: { _tag: 'LaunchRefused', why: 'no_way_to_run', repositories: ['web', 'api'] },
    said: "Althar can't tell how web or api runs: it has no dev, start or serve script, Procfile or Makefile target. Ask the coordinator to keep how it runs.",
  },
  {
    code: { _tag: 'LaunchRefused', why: 'no_way_to_run', repositories: ['web'], on: 'PR #12' },
    said: "Althar can't tell how web runs on PR #12: it has no dev, start or serve script, Procfile or Makefile target. Ask the coordinator to keep how it runs.",
  },
  {
    code: { _tag: 'LaunchRefused', why: 'worker_old', worker: 'Linux worker' },
    said: 'This workspace can’t run commands on Linux worker: update Althar here.',
  },
  {
    code: { _tag: 'LaunchRefused', why: 'worker_taken', worker: 'Builder' },
    said: 'Builder took another task just now, and its release works on one task at a time. Update it to run tasks side by side, or run this once that’s done.',
  },
  {
    code: { _tag: 'LaunchRefused', why: 'other_repository', runnable: 'Storybook', repository: 'api' },
    said: "Storybook runs in another repository than api, so it can't run on its branch or pull request.",
  },
  {
    code: { _tag: 'LaunchRefused', why: 'which_repository', repositories: ['web', 'api'] },
    said: 'Say which repository it runs, as repository: web, api.',
  },
  {
    code: { _tag: 'LaunchRefused', why: 'which_repository_in', repositories: ['web', 'api'] },
    said: 'Say which repository it runs in, as repository: web, api.',
  },
  {
    code: { _tag: 'LaunchRefused', why: 'preview_unreached', port: 5173 },
    said: 'The worker couldn’t reach the app on port 5173. Check that the run listens there, on localhost or every address.',
  },
  {
    code: { _tag: 'LaunchRefused', why: 'worker_no_task', worker: 'Builder' },
    said: 'It runs on Builder for no task, where no terminal opens from here. Its output is in its run.',
  },
  {
    code: { _tag: 'LaunchRefused', why: 'worker_no_terminals', worker: 'Builder' },
    said: 'This workspace can’t open terminals on Builder: update Althar here.',
  },
]

/** Where a task runs, refused: by its plan, or by the worker Builder's own check. */
const PLACEMENT: ReadonlyArray<PinnedSentence> = [
  ...byWhy(
    {
      aside: 'An aside runs on the workspace.',
      none_free: 'No worker is free for this task now.',
      started: 'This task has started already, so where it runs can’t change now.',
      not_under_way:
        'Only a task under way moves. One not started yet runs where its plan places it, and one that ended stays where it ran.',
      update_workspace: 'Update the workspace to run this task on a worker.',
      workspace: 'This task runs on the workspace.',
      review: 'Reviews of pull requests run on the workspace.',
      local: 'Choose Worktree to run it on a worker.',
      lead: 'Choose a lead to run it on a worker.',
      gone: 'That worker isn’t connected to this project now.',
    },
    (why) => ({ _tag: 'PlacementRefused', why }),
  ),
  { code: { _tag: 'PlacementRefused', why: 'repositories', count: 0, most: 3 }, said: 'A worker needs a repository to work in.' },
  {
    code: { _tag: 'PlacementRefused', why: 'repositories', name: 'Builder', count: 2, most: 1 },
    said: 'Builder takes one repository at a time.',
  },
  {
    code: { _tag: 'PlacementRefused', why: 'repositories', name: 'Builder', count: 4, most: 3 },
    said: 'Builder takes up to 3 repositories at a time.',
  },
  {
    code: { _tag: 'PlacementRefused', why: 'on_worker', name: 'Builder' },
    said: 'This task runs on Builder. Move it to the workspace first, then to Local.',
  },
  {
    code: { _tag: 'PlacementRefused', why: 'on_worker', name: 'Builder', workspace: 'this Mac' },
    said: 'This task runs on Builder. Move it to this Mac first, then to Local.',
  },
  {
    code: {
      _tag: 'PlacementRefused',
      why: 'kept_there',
      name: 'Builder',
      problem: 'This task’s checkout changed on the workspace (README.md).',
    },
    said: 'Builder has work that hasn’t come back yet, so the task stays there with it: This task’s checkout changed on the workspace (README.md).',
  },
  ...byWhy(
    {
      kept_there: 'Builder has work that hasn’t come back yet, so the task stays there with it. Try the move again in a moment.',
      not_brought_back:
        'Builder couldn’t bring its work back just now, so it stays there. Reconnect it and move it again, or move it from what its last turn brought back.',
      close_failed: undefined,
      gone: 'Builder isn’t connected to this project now.',
      busy: 'Builder has no room for another task now.',
      full: 'Builder is out of disk space or memory.',
      agent: 'Builder doesn’t have the lead’s agent.',
      signed_out: 'The lead’s agent isn’t signed in on Builder. Sign it in from its sheet in Settings › Computers.',
      unchecked:
        'Builder hasn’t checked it can run a task yet. A worker checks itself as it starts, and an older one updates itself within the hour.',
      agent_starts: 'Builder hasn’t started the lead’s agent once yet: it does as the agent signs in there.',
      git: 'Builder has no git, which a task’s checkout needs.',
    },
    (why) => ({ _tag: 'PlacementRefused', why, name: 'Builder' }),
  ),
  {
    code: {
      _tag: 'PlacementRefused',
      why: 'fetch',
      name: 'Builder',
      repository: 'meridian/api',
      host: 'GitHub',
      problem: 'fatal: could not read Username for ‘https://github.com’: terminal prompts disabled',
      signIn: ['gh auth login', 'gh auth setup-git'],
    },
    said: 'Builder can’t fetch meridian/api from GitHub: fatal: could not read Username for ‘https://github.com’: terminal prompts disabled. Sign its git in there: run gh auth login, then gh auth setup-git.',
  },
  {
    code: { _tag: 'PlacementRefused', why: 'fetch', name: 'Builder', repository: 'https://git.example.com/app.git', problem: '' },
    said: 'Builder can’t fetch https://git.example.com/app.git. Sign its git in to the code host there, with a credential helper or an SSH key the host accepts.',
  },
  {
    code: { _tag: 'PlacementRefused', why: 'agent_starts', name: 'Builder', problem: 'spawn codex ENOENT' },
    said: 'The lead’s agent couldn’t start on Builder: spawn codex ENOENT',
  },
  {
    code: { _tag: 'PlacementRefused', why: 'sandbox', name: 'Builder', problem: 'NoUserNamespaces' },
    said: 'Builder can’t start its agents’ sandbox until its administrator allows it once: Settings › Computers has the command.',
  },
  {
    code: { _tag: 'PlacementRefused', why: 'sandbox', name: 'Builder', problem: 'bwrap failed' },
    said: 'Builder can’t start its agents’ sandbox. Settings › Computers says what it found.',
  },
  {
    code: { _tag: 'PlacementRefused', why: 'disk', name: 'Builder', freeMib: 1536 },
    said: 'Builder has only 1.5 GB free, too little for a task.',
  },
  {
    code: { _tag: 'PlacementRefused', why: 'model', name: 'Builder', model: 'gpt-6.2' },
    said: 'Builder doesn’t offer gpt-6.2. Pick a model it has.',
  },
  { code: { _tag: 'PlacementRefused', why: 'workspace', workspace: 'Studio' }, said: 'This task runs on Studio.' },
]

/**
 * A task's work, each why of each code with its facts, and what a client released before codes read: its changes and
 * presets, the review after a merge, skills and MCP servers, undoing a turn, a branch, screenshots, attaching and
 * reviewing a pull request, running the project and where a task runs. Without words where the workspace names its
 * computer, or says what a worker, a fetch, the merge line or an agent's file said.
 */
const WORK: ReadonlyArray<PinnedSentence> = [
  { code: { _tag: 'CloudRefused', why: 'unreachable' }, said: 'Althar couldn’t reach Althar Cloud. Check your connection, and try again.' },
  {
    code: { _tag: 'CloudRefused', why: 'signed_out' },
    said: 'This computer isn’t signed in to Althar any more. Sign in again, and try again.',
  },
  { code: { _tag: 'CloudRefused', why: 'name_malformed' }, said: 'A name is 1 to 200 characters, on one line.' },
  {
    code: { _tag: 'CloudRefused', why: 'handle_malformed' },
    said: 'A handle is lowercase letters, numbers and single hyphens between them, up to 39 characters.',
  },
  { code: { _tag: 'CloudRefused', why: 'handle_taken', handle: 'admin' }, said: '@admin is taken.' },
  { code: { _tag: 'CloudRefused', why: 'handle_taken' }, said: 'That handle is taken.' },
  { code: { _tag: 'CloudRefused', why: 'picture_unreadable' }, said: 'That isn’t a picture Althar can use. Choose a PNG, JPEG or WebP.' },
  {
    code: { _tag: 'CloudRefused', why: 'picture_too_large' },
    said: 'That picture is too large. Choose one under 5 MB, at most 8192 pixels on a side.',
  },
  { code: { _tag: 'CloudRefused', why: 'confirm' }, said: 'Confirm it’s you with your passkey first.' },
  { code: { _tag: 'CloudRefused', why: 'sign_in_again' }, said: 'Sign in again first: this needs a sign-in from the last 10 minutes.' },
  { code: { _tag: 'CloudRefused', why: 'sole_owner' }, said: 'You’re the only owner of an organization. Hand it on, or delete it, first.' },
  { code: { _tag: 'CloudRefused', why: 'gone' }, said: 'That isn’t on your account any more.' },
  {
    code: { _tag: 'CloudRefused', why: 'another_account' },
    said: 'This computer is signed in to another Althar account now, so nothing was changed.',
  },
  { code: { _tag: 'CloudRefused', why: 'refused' }, said: 'Althar Cloud didn’t take that. Try again.' },
  { code: { _tag: 'InstructionsRefused', why: 'long', most: 4000 }, said: 'Instructions are at most 4,000 characters.' },
  { code: { _tag: 'PresetRefused', why: 'nothing_kept' }, said: 'Say which task, or what parts, to keep.' },
  { code: { _tag: 'PresetRefused', why: 'name_taken', name: 'Quick' }, said: 'Another preset is called Quick.' },
  ...byWhy(
    {
      queue_held: 'Ship the waiting commits before merging without the queue.',
      task_gone: 'That task is gone.',
      merge_line: undefined,
      unnamed: 'A change needs a name: a few words for what it does.',
      no_worktree: 'The task has no worktree of its own here to start a change beside.',
      stacks_and_waits: 'A change either stacks on another or waits for it: not both.',
      review_stays: 'A review stays a review.',
      review_from_pull_request: 'Review a PR starts from a pull request.',
    },
    (why) => ({ _tag: 'ChangeRefused', why }),
  ),
  {
    code: { _tag: 'ChangeRefused', why: 'no_repository', repository: 'mobile', repositories: ['web', 'api'] },
    said: 'The task has no repository called mobile: web, api.',
  },
  { code: { _tag: 'ChangeRefused', why: 'name_taken', name: 'Login' }, said: 'The task has a change called “Login” already.' },
  {
    code: { _tag: 'ChangeRefused', why: 'nothing_below', name: 'Login', repository: 'web' },
    said: 'The task has no change “Login” in web to stack on.',
  },
  {
    code: { _tag: 'ChangeRefused', why: 'nothing_waited', name: 'Login', repository: 'web' },
    said: 'The task has no change “Login” in web to wait for.',
  },
  {
    code: { _tag: 'ChangeRefused', why: 'branch_taken', branch: 'althar/login' },
    said: 'A change of the task is on althar/login already.',
  },
  { code: { _tag: 'ChangeRefused', why: 'worker_repositories', count: 0, most: 3 }, said: 'A worker needs a repository to work in.' },
  { code: { _tag: 'ChangeRefused', why: 'worker_repositories', count: 2, most: 1 }, said: 'A worker takes one repository at a time.' },
  {
    code: { _tag: 'ChangeRefused', why: 'worker_repositories', count: 4, most: 3 },
    said: 'A worker takes up to 3 repositories at a time.',
  },
  {
    code: { _tag: 'ChangeRefused', why: 'no_reviewer_model', name: 'Reviewed' },
    said: "Reviewed is reviewed, and no model apart from its lead's can be used to review it right now.",
  },
  ...byWhy(
    {
      none_waiting: 'No review after a merge waits on you here.',
      no_lead: 'The task has no lead to fix it.',
      task_gone: 'That task isn’t here any more.',
      no_reviewer: 'Its plan names no reviewer, so there is nobody to review it after it merges.',
      saved_waiting: 'A pull request is waiting to merge with its review already saved. Change this choice after that merge finishes.',
      merged: 'It merged already: what its review after the merge does was settled then.',
    },
    (why) => ({ _tag: 'MergeReviewRefused', why }),
  ),
  // Said with a full stop the runtime added as it said them, which a released client read.
  { code: { _tag: 'SkillRefused', why: 'off' }, said: 'Skills are off in this runtime.' },
  {
    code: { _tag: 'SkillRefused', why: 'not_github', source: 'gitlab.com/a/b' },
    said: "gitlab.com/a/b isn't a GitHub repository; paste its address or owner/name.",
  },
  ...byWhy(
    {
      not_read: 'This Althar doesn’t read your agents’ settings.',
      unchanged: undefined,
      no_agent: 'Choose an agent to add it to.',
      bad_name: 'A server’s name is letters, digits, hyphens and underscores.',
      althar: 'althar is the name of Althar’s own server.',
      nowhere: 'Give it an address or a command.',
      both: 'Give it an address or a command, not both.',
      scheme: 'Its address starts with https:// or http://.',
      arguments: 'Only a command takes arguments.',
      variables: 'Only a command takes variables; an address takes headers.',
      headers: 'Only an address takes headers.',
    },
    (why) => ({ _tag: 'ServerRefused', why }),
  ),
  {
    code: { _tag: 'ServerRefused', why: 'not_in_repository', name: 'linear' },
    said: 'This project’s repository has no server named linear.',
  },
  { code: { _tag: 'ServerRefused', why: 'not_had', name: 'linear' }, said: 'None of your agents has a server named linear.' },
  {
    code: { _tag: 'ServerRefused', why: 'bad_variable', name: '1KEY' },
    said: '1KEY isn’t a variable’s name: letters, digits and underscores, not starting with a digit.',
  },
  { code: { _tag: 'ServerRefused', why: 'bad_header', name: 'X Key' }, said: 'X Key isn’t a header’s name.' },
  {
    code: { _tag: 'ServerRefused', why: 'taken', name: 'linear', agents: ['Claude Code'] },
    said: 'Claude Code already has a server named linear.',
  },
  {
    code: { _tag: 'ServerRefused', why: 'taken', name: 'linear', agents: ['Claude Code', 'Codex', 'OpenCode'] },
    said: 'Claude Code, Codex and OpenCode already have a server named linear.',
  },
  ...byWhy(
    {
      stop_first: 'Stop the agent and its background commands before undoing.',
      not_undoable: 'This message cannot be undone. Open a task’s delivered message with a saved checkpoint.',
      busy: 'Stop the task’s work and helpers before undoing. File restore needs the task’s own worktrees.',
      shared_folder: 'Another task shares this folder. Undo needs a worktree used only by this task.',
      unread: 'The agent has not read this message. Take it back from the queue instead.',
      no_checkpoint: 'This part of the conversation has no saved file checkpoint. Nothing was undone.',
      incomplete_checkpoint: 'This turn has no complete file checkpoint. Nothing was undone.',
      folders_moved: 'The task’s folders moved after this turn. Nothing was undone.',
      changed: 'The task’s changes or folders have changed since this turn. Nothing was undone.',
      unchecked: 'The task’s files could not be checked. Nothing was undone.',
      branch_changed: 'The task’s branch changed since this turn. Nothing was undone.',
      interrupted_branch: 'The branch changed while an undo was interrupted. Its saved recovery files have been kept.',
    },
    (why) => ({ _tag: 'UndoRefused', why, files: [] }),
  ),
  ...byWhy(
    {
      outside: 'A file is outside the task’s folder. src/a.ts',
      folder_changed: 'A folder changed since this turn. Nothing was undone. src/a.ts',
      file_changed: 'A file changed since this turn. Nothing was undone. src/a.ts',
      edited_between: 'This file was edited between the turns being undone. Keep or move those edits first. src/a.ts',
      unrestored: 'A file could not be restored. src/a.ts',
    },
    (why) => ({ _tag: 'UndoRefused', why, files: ['src/a.ts'] }),
  ),
  ...byWhy(
    {
      edited: 'These files changed after the turn. Keep or move those edits before undoing. a.ts, b.ts',
      staged: 'Unstage these files before undoing. Their staged changes have been kept. a.ts, b.ts',
      link: 'This turn changed a link or a submodule. Restore those files with Git instead. a.ts, b.ts',
      interrupted_files: 'These files changed during an interrupted undo. Their saved recovery files have been kept. a.ts, b.ts',
    },
    (why) => ({ _tag: 'UndoRefused', why, files: ['a.ts', 'b.ts'] }),
  ),
  {
    code: { _tag: 'BranchRefused', why: 'no_clone', repository: 'web' },
    said: 'web has no clone on this computer to make a branch from.',
  },
  {
    code: { _tag: 'BranchRefused', why: 'bad_name', branch: 'a b' },
    said: 'A branch can’t be called “a b”: no spaces, and no / or . at its end.',
  },
  {
    code: { _tag: 'BranchRefused', why: 'not_connected', repository: 'web' },
    said: 'web’s remote isn’t on a code host Althar is connected to. Connect it in Settings, or make the branch with git.',
  },
  { code: { _tag: 'BranchRefused', why: 'unreachable', where: 'northwind/web' }, said: 'Althar couldn’t reach northwind/web. Try again.' },
  {
    code: { _tag: 'BranchRefused', why: 'branches_unread', where: 'northwind/web' },
    said: 'Althar couldn’t reach northwind/web to read its branches. Try again.',
  },
  {
    code: { _tag: 'BranchRefused', why: 'unread', branch: 'main', where: 'northwind/web' },
    said: 'Althar couldn’t read main on northwind/web. Try again.',
  },
  {
    code: { _tag: 'BranchRefused', why: 'not_taken', where: 'northwind/web', said: 'remote: protected branch hook declined' },
    said: 'northwind/web didn’t take the new branch: remote: protected branch hook declined',
  },
  {
    code: { _tag: 'ScreenshotsRefused', why: 'unkept', caption: 'Sign-in page' },
    said: 'Althar no longer keeps the picture for “Sign-in page”. Ask the lead to take it again, or leave it out.',
  },
  { code: { _tag: 'ScreenshotsRefused', why: 'all_left_out' }, said: 'Every screenshot is left out. Choose at least one to post.' },
  { code: { _tag: 'ScreenshotsRefused', why: 'none' }, said: 'There are no screenshots to post yet.' },
  {
    code: { _tag: 'ScreenshotsRefused', why: 'no_pictures', service: 'Bitbucket', noun: 'pull request' },
    said: 'Bitbucket doesn’t take pictures in a pull request’s conversation, so Althar can’t post screenshots there.',
  },
  ...ATTACH,
  ...REVIEW,
  ...LAUNCH,
  ...PLACEMENT,
]

/** Every code, every why of it and every shape of its facts, and what a client released before codes read for each. */
export const PINNED_SENTENCES: ReadonlyArray<PinnedSentence> = [
  {
    code: { _tag: 'ApiVersionMismatch', runtimeVersion: 2, clientVersion: 1 },
    said: 'This workspace runs a newer Althar than this one. Update this one, then connect again.',
  },
  {
    code: { _tag: 'ApiVersionMismatch', runtimeVersion: 1, clientVersion: 2 },
    said: 'This workspace runs an older Althar than this one. Update Althar on the workspace, then connect again.',
  },
  {
    code: { _tag: 'ApiVersionMismatch', runtimeVersion: 1, clientVersion: 1 },
    said: 'This workspace’s host and its runtime are different releases of Althar. Update Althar on the workspace, then connect again.',
  },
  {
    code: { _tag: 'ApiVersionMismatch', runtimeVersion: 1 },
    said: 'This client didn’t say which API version it speaks; this runtime serves version 1.',
  },
  {
    code: { _tag: 'WorkspaceLacks', call: 'GetPlanUsage' },
    said: 'This workspace runs an older Althar, without this yet. Update Althar on the workspace to use it.',
  },
  {
    code: { _tag: 'WorkspaceKeeps', call: 'ListEditors' },
    said: 'This workspace doesn’t take that from a window on another computer yet.',
  },
  { code: { _tag: 'PersonRequired', why: 'socket' }, said: 'This workspace doesn’t take that from this connection yet.' },
  { code: { _tag: 'PersonRequired', why: 'trackers' }, said: 'Connect or remove a tracker in the person’s own window.' },
  { code: { _tag: 'Forbidden', why: 'admin' }, said: 'Pair and remove devices from a window over SSH, or on the workspace itself.' },
  // Until 1 Dec 2026 "Set goals from Althar’s window or a paired device.", untrue of a window on another computer and of
  // a phone paired with a code, which are sockets and can't: a client released before then reads this from a newer workspace.
  { code: { _tag: 'Forbidden', why: 'goals' }, said: 'Set goals from Althar’s window on the workspace itself.' },
  { code: { _tag: 'ApprovalRequired' }, said: 'This needs your approval on the phone. Approve it again.' },
  { code: { _tag: 'ApprovalExpired' }, said: 'This approval expired. Approve it again.' },
  {
    code: { _tag: 'ApprovalStale', revision: 'attention:attn_1:open:2' },
    said: 'This changed since you approved it. Check it and approve it again.',
  },
  {
    code: { _tag: 'ApprovalNotEnrolled' },
    said: 'This phone can’t approve on this workspace. Turn approvals on for it again from your computer.',
  },
  ...GONE.map(([what, said]): PinnedSentence => ({ code: { _tag: 'NotFound', ...(what === undefined ? {} : { what }) }, said })),
  ...byWhy(TASK, (why) => ({ _tag: 'TaskRefused', why })),
  ...byWhy(SHIP, (why) => ({ _tag: 'ShipRefused', why })),
  ...byWhy(MERGE_INTO, (why) => ({ _tag: 'CantMerge', why, into: 'main', files: ['src/a.ts', 'src/b.ts', 'c.ts'], detail: 'a.ts' })),
  ...byWhy(MERGE_BARE, (why) => ({ _tag: 'CantMerge', why, files: [], detail: 'main' })),
  {
    code: { _tag: 'CantMerge', why: 'untracked', into: 'web’s main', files: ['src/new.ts'], detail: '/code/web' },
    said: 'Your web’s main checkout has an untracked file in the way: new.ts.',
  },
  // New with it: a client released before it reads the same sentence as the workspace's message.
  ...byWhy(
    {
      unsent: 'hermes-box hasn’t sent the task’s last work back yet. Try again in a moment.',
      kept: 'hermes-box isn’t connected, so the lead’s work there can’t be reached. Try again once it’s back.',
      old: 'hermes-box runs an older release, so the lead’s work there can’t be reached. Update it in Settings › Computers.',
      sign_in:
        'hermes-box isn’t signed in to the code host for git, so it can’t push the task’s branch. Sign in there (gh auth login, then gh auth setup-git), then try again.',
      push: 'Couldn’t get the lead’s work from hermes-box.',
    },
    (why) => ({ _tag: 'NotInWorkspace', why, name: 'hermes-box' }),
  ),
  // What git said there, in the host's own words, said after it.
  {
    code: { _tag: 'NotInWorkspace', why: 'push', name: 'hermes-box', said: '! [rejected] HEAD -> task (fetch first)' },
    said: 'Couldn’t get the lead’s work from hermes-box. ! [rejected] HEAD -> task (fetch first).',
  },
  {
    code: {
      _tag: 'NotInWorkspace',
      why: 'sign_in',
      name: 'hermes-box',
      said: "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
    },
    said: "hermes-box isn’t signed in to the code host for git, so it can’t push the task’s branch. fatal: could not read Username for 'https://github.com': terminal prompts disabled. Sign in there (gh auth login, then gh auth setup-git), then try again.",
  },
  ...byWhy(OPEN_FILES, (why) => ({ _tag: 'NoChangeToOpen', why, files: 'a.ts, b.ts' })),
  ...byWhy(OPEN_BARE, (why) => ({ _tag: 'NoChangeToOpen', why })),
  // By their paths, which a workspace of this release sends beside the words it sent before: five named, the rest counted.
  ...byWhy(OPEN_FILES, (why) => ({ _tag: 'NoChangeToOpen', why, files: 'a.ts, b.ts', paths: ['a.ts', 'b.ts'] })),
  {
    code: { _tag: 'NoChangeToOpen', why: 'uncommitted', paths: ['a.ts', 'b.ts', 'c.ts', 'd.ts', 'e.ts', 'f.ts'] },
    said: 'The lead left changes it didn’t commit, in a.ts, b.ts, c.ts, d.ts, e.ts and 1 more. Ask it to commit them, then open the pull request again.',
  },
  { code: { _tag: 'ChangedSinceSeen' }, said: 'The pull request changed since you looked. Look again, then accept it.' },
  { code: { _tag: 'ChangedSinceSeen', what: 'branch' }, said: 'The branch changed since you looked. Look again, then push.' },
  { code: { _tag: 'ChangedSinceSeen', what: 'folder' }, said: 'The task’s folder changed since you looked. Look again, then remove it.' },
  // No client released before codes was sent it: a workspace sends it only to a window that says which draft it saw.
  { code: { _tag: 'DraftChanged', what: 'review' }, said: 'The review draft changed since you looked. Look again, then post it.' },
  { code: { _tag: 'DraftChanged', what: 'issue' }, said: 'The issue draft changed since you looked. Look again, then file it.' },
  { code: { _tag: 'DraftChanged', what: 'automation' }, said: 'The automation changed since you looked. Look at it again first.' },
  // New with it: a client released before it reads the same sentence as the workspace's message.
  {
    code: { _tag: 'NoRoom', free: 127 * 1024 ** 2, needed: 1.2 * 1024 ** 3 },
    said: 'The disk where task folders go has 127 MB free, and this task’s folder needs about 1.2 GB. Free some space there, then try again.',
  },
  ...(Object.keys(BARE) as Array<keyof typeof BARE>).map((tag): PinnedSentence => ({ code: { _tag: tag }, said: BARE[tag] })),
  ...PROJECTS,
  ...HOSTS,
  ...HOME,
  ...WORK,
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
