import { Effect } from 'effect'

import { type Access, type AccessLine, line } from '../checks/access'
import { ConnectorFailed } from '../http/errors'
import { type FakeReleaseControls, makeFakeReleases } from './fakeReleases'
import type {
  Account,
  BranchUpdate,
  ChangeList,
  ChangeRequest,
  ChangeState,
  ChangeToReview,
  Check,
  Choice,
  ChosenField,
  CodeHost,
  Comment,
  Container,
  Hosting,
  Issue,
  IssueChange,
  IssueComment,
  IssueField,
  ListedChange,
  ListedRepository,
  RepositoryReach,
  MergeMethod,
  MergeRules,
  NewHostRepository,
  NewReview,
  Person,
  Product,
  Repository,
  RepositoryOwner,
  Review,
  ReviewDecision,
  Tracker,
  TrackerCapabilities,
  Verdict,
} from '../model/model'
import {
  cantChange,
  cantFind,
  issueMatches,
  leftAsItIs,
  mergedForGood,
  noListing,
  noPictures,
  noReopen,
  noReviews,
  notOpen,
  notOurBuild,
  pageAt,
  stillOpen,
  unchangeable,
  unfindable,
  unstarted,
} from '../model/model'
import { products } from '../products/products'
import { trackerCapabilities } from '../trackers/trackers'

/** What a fake of a product without a tracker of its own finds by: as GitHub. */
const GITHUB_FINDS = trackerCapabilities('github')?.finds ?? {}

/*
 * A code host and tracker that lives in memory, for tests and the desktop's
 * end-to-end suite, as the fake agent stands in for real agents. It keeps
 * repositories, changes, comments, reviews, checks and issues, and lets a
 * test act as other people on it: comment, review, run checks, merge. It
 * files issues where it can (its repositories, and containers a test adds),
 * and keeps every one it filed. Its
 * clock starts at a fixed time and moves a second per event, so cursors
 * behave as on a real service. Pushes go to whatever URL the test gives,
 * such as a bare repository on disk.
 */

/** A check as a fake host runs it: its log, or the refusal reading it meets, and its page. */
export type FakeCheck = Pick<Check, 'name' | 'state' | 'startedAt' | 'completedAt'> & {
  readonly log?: string | ConnectorFailed
  readonly url?: string
  /** Whether it runs again when asked: it does, unless the service says none do; false for one another CI service reported, or why the host refuses. */
  readonly rerun?: false | ConnectorFailed
}

export interface FakeServiceOptions {
  readonly product?: Product
  readonly account?: Account
  /** Where its repositories' pages are, as a connection to a host of the company's own says: github.com's or gitlab.com's unless said. */
  readonly webUrl?: string
  /** Where a push to a repository goes. Without it, a push target that fails. */
  readonly pushUrl?: (path: ReadonlyArray<string>) => string
  /**
   * The commit a branch is at where pushes to its repository go (`pushUrl`), as the host has it once pushed; null where it
   * can't be read or isn't there. An open change's head follows its branch there, from a name of the fake's own on, until a
   * test or a call puts it at another. Without it, no push moves one.
   */
  readonly branchAt?: (url: string, branch: string) => string | null
  /** The header that signs a push or a fetch there in, as a host's sign-in does; none unless said. */
  readonly pushHeader?: string
  /** The commit a change's branch is at on the host, as the host reads it now; without it, a name of the fake's own. */
  readonly headOf?: (number: number) => string | null
  /** Whether a change conflicts with its target, as the host works it out now; without it, the host doesn't say. */
  readonly conflictsOf?: (number: number) => boolean | undefined
  /** What merging a change needs, as the host says now (DEV-204); without it, the host doesn't read it at all. */
  readonly rulesOf?: (number: number) => MergeRules
  /** The viewer's current permission for the explicit GitHub queue bypass. False unless given. */
  readonly canBypassQueue?: () => boolean
  /** The checks a change's commit has, by the commit, as a host runs them on each; without it, or where it says nothing, those `setChecks` gave. */
  readonly checksFor?: (number: number, sha: string) => ReadonlyArray<FakeCheck> | undefined
  /** The checks a commit that is no change's head has, such as its default branch's latest: none without it. */
  readonly checksOn?: (sha: string) => ReadonlyArray<FakeCheck> | undefined
  /** Whether it lists changes: true unless said, as every host Althar knows does. */
  readonly lists?: boolean
  /** A scope the connection lacks, which listing changes needs: listing is refused for it, as a host refuses a token without it. */
  readonly listLacks?: string
  /** How many of the newest it reads before narrowing them, as a host that narrows a page at a time stops: all unless said. */
  readonly listReads?: number
  /** Whether the host can run a check again; it can, unless a test says. A check run again is in `reruns`. */
  readonly reruns?: boolean
  /** Whether it reads and posts reviews: every code host does unless a test says otherwise. */
  readonly reviews?: boolean
  /** Whether it takes pictures in its conversations: as GitHub and GitLab do, unless said, and no other. */
  readonly pictures?: boolean
  /** Whether reading a change says the repository its branch is on: it does, unless a test says, as a host that can't. */
  readonly saysHead?: boolean
  /** What of an issue it updates: as its product's adapter does, unless a test says. */
  readonly changes?: ReadonlyArray<IssueField>
  /** What of those it sets as it files an issue, the rest left to `update` right after: as its product's adapter does, unless a test says. */
  readonly creates?: ReadonlyArray<IssueField>
  /** What it narrows a search by: as its product's adapter does, unless a test says. */
  readonly finds?: TrackerCapabilities['finds']
  /**
   * What each call waits for before it answers, by method, as a host far away takes its time: a gate the test opens when
   * it has seen what it looks for meanwhile, never a time of the fake's. At once unless said.
   */
  readonly waitsFor?: (method: string) => Effect.Effect<void>
  /** Whether the host merges a change by itself once asked to and its checks pass: as GitLab and Data Center do, unless said. */
  readonly autoMerge?: boolean
  /**
   * GitHub's: whether its rules still wait on something for a change (a required check that hasn't reported, a review), so
   * auto-merge turns on for it. Where nothing waits, GitHub merges it at once, as `gh pr merge --auto` does: unless said.
   */
  readonly rulesWait?: (number: number) => boolean
  /** Its hosting facts over its product's, as a host whose auto-merge holds the head it was turned on at (GitLab's). */
  readonly hosting?: Partial<Hosting>
}

/** What each product's adapter changes of an issue, as the fake takes them. */
const CHANGES_OF = (product: Product): ReadonlyArray<IssueField> =>
  product === 'linear'
    ? [
        'status',
        'close',
        'priority',
        'assignee',
        'labels',
        'project',
        'milestone',
        'cycle',
        'parent',
        'estimate',
        'due',
        'title',
        'description',
      ]
    : product === 'jira_cloud' || product === 'jira_dc'
      ? ['status', 'close', 'priority', 'assignee', 'labels', 'milestone', 'parent', 'type', 'components', 'due', 'title', 'description']
      : product === 'trello'
        ? ['status', 'close', 'assignee', 'labels', 'due', 'title', 'description']
        : product === 'clickup'
          ? ['status', 'close', 'priority', 'assignee', 'labels', 'parent', 'estimate', 'type', 'due', 'title', 'description']
          : product === 'gitlab'
            ? ['status', 'close', 'assignee', 'labels', 'milestone', 'estimate', 'type', 'due', 'title', 'description']
            : ['status', 'close', 'assignee', 'labels', 'project', 'milestone', 'parent', 'type', 'title', 'description']

/** What of those each product's adapter sets as it files an issue. */
const CREATES_OF = (product: Product): ReadonlyArray<IssueField> =>
  product === 'linear'
    ? ['status', 'assignee', 'project', 'milestone', 'cycle', 'parent', 'estimate', 'due']
    : product === 'jira_cloud' || product === 'jira_dc'
      ? ['assignee', 'milestone', 'parent', 'type', 'components', 'due']
      : product === 'trello'
        ? ['assignee', 'due']
        : product === 'clickup'
          ? ['assignee', 'due', 'status', 'parent']
          : product === 'gitlab'
            ? ['assignee', 'milestone', 'estimate', 'type', 'due']
            : ['assignee', 'milestone', 'type']

/** A team's statuses, on the fake, as Linear's are: each with its category, in their order on the board. */
const STATUSES: ReadonlyArray<Issue['status']> = [
  { name: 'Backlog', category: 'backlog' },
  { name: 'Todo', category: 'todo' },
  { name: 'In Progress', category: 'started' },
  { name: 'In Review', category: 'started' },
  { name: 'Done', category: 'done' },
  { name: 'Canceled', category: 'cancelled' },
]

/** A repository's, on the fake, as GitHub's are. */
const OPEN_CLOSED: ReadonlyArray<Issue['status']> = [
  { name: 'Open', category: 'todo' },
  { name: 'Closed', category: 'done' },
]

/** The labels, people besides the account, and projects the fake's issues can be set to. */
const LABELS = ['bug', 'docs', 'payments']
const PEOPLE = [{ id: 'user-sam', login: 'sam', name: 'Sam Rivera' }]
const PROJECTS = ['Q4 launch', 'Payments v2']
/** Each project's milestones, by the project's name. */
const MILESTONES: Readonly<Record<string, ReadonlyArray<string>>> = { 'Q4 launch': ['Beta', 'GA'], 'Payments v2': ['Design'] }
const CYCLES = [
  { name: 'Cycle 12', also: ['12', 'current'] },
  { name: 'Cycle 13', also: ['13', 'next'] },
]
const TYPES = ['Task', 'Bug', 'Story']
const COMPONENTS = ['API', 'Web']

/** The fake's controls: what a test does as other people on the service, and what it checks afterwards. */
export interface FakeControls {
  /**
   * A repository the account can reach, as `repositories` lists it: public,
   * with no description, never pushed to and not archived, unless `listed` says.
   */
  addRepository(
    path: ReadonlyArray<string>,
    defaultBranch?: string,
    listed?: Partial<Pick<ListedRepository, 'description' | 'private' | 'pushedAt' | 'archived'>>,
  ): Repository
  /** Where the account can make a repository, in place of itself alone, as `owners` says. */
  setOwners(owners: ReadonlyArray<RepositoryOwner>): void
  /** Lists fewer than the account has, as a token made for some of them does, or all again (`null`): all unless said. */
  limitReach(limited: RepositoryReach['limited']): void
  /** Every repository `createRepository` made, in order, as it was asked for. */
  readonly repositoriesMade: ReadonlyArray<NewHostRepository>
  /** Lets the account push to a repository, or no longer, as its owners would: it can until it is told otherwise. */
  letPush(path: ReadonlyArray<string>, can: boolean): void
  /**
   * Says a repository was forked from another, by its path, with the addresses to clone it by and the root of its forks where
   * given; or, with null, that it is no fork. Until then the fake doesn't say.
   */
  forkFrom(
    path: ReadonlyArray<string>,
    parent: ReadonlyArray<string> | null,
    more?: { readonly addresses?: ReadonlyArray<string>; readonly source?: ReadonlyArray<string> },
  ): void
  /** Its clock is at this time from now on, a second further at each thing that happens. */
  clockAt(iso: string): void
  addIssue(issue: {
    readonly ref: string
    readonly key?: string
    readonly title: string
    readonly body?: string
    readonly assigned?: boolean
    /** Where its work stands: To do unless said. */
    readonly status?: Issue['status']
    /**
     * What else it has, as a tracker reads it: its labels, priority, project, milestone, cycle, parent, people and the like;
     * when it was made (`createdAt`), the time it was added unless said.
     */
    readonly with?: Partial<Omit<Issue, 'id' | 'ref' | 'key' | 'title' | 'body' | 'status'>>
  }): Issue
  /**
   * A place issues can be filed, such as a Linear team (`{ id: 'team-1', key:
   * 'MER', name: 'Meridian' }`). Its repositories are such places already, by
   * their path. An issue filed in one is keyed by its key (MER-1), or else
   * numbered in it (`team-1#1`).
   */
  addContainer(container: { readonly id: string; readonly key?: string | null; readonly name: string }): Container
  /**
   * Someone comments on a change: in its conversation, or on a line. The
   * account's own login is the account; anyone else can write to the
   * repository unless `member` says not, as a passer-by on a public one.
   */
  commentAs(
    number: number,
    author: string,
    body: string,
    options?: { readonly path?: string; readonly line?: number; readonly bot?: boolean; readonly member?: boolean },
  ): Comment
  reviewAs(
    number: number,
    author: string,
    verdict: Verdict,
    body?: string,
    options?: { readonly member?: boolean; readonly bot?: boolean },
  ): Review
  setChecks(number: number, checks: ReadonlyArray<FakeCheck>): void
  /**
   * How a commit's checks stand, as one check the host ran on it, whoever's commit it is: a change's head or a branch's, as
   * `writeTo` gives. Reading its checks says it, over what anything else said, and so does a listing of a change at it.
   */
  checksAt(sha: string, state: 'passed' | 'failed' | 'running'): void
  /**
   * Whether an open change conflicts with its target, as the host works it out now: reading or listing it says so, where
   * `conflictsOf` says nothing. Undefined is the host not saying again. Its `updatedAt` stays, as GitHub's does.
   */
  conflict(number: number, yes: boolean | undefined): void
  /**
   * Where a change's reviews leave it, as the host sums them up in a listing, over what `reviewAs`'s verdicts say; undefined
   * goes back to those. Only `review_required` needs it: a verdict says the others.
   */
  decide(number: number, decision: ReviewDecision | null | undefined): void
  /** Someone merges a change on the host itself. */
  mergeByHand(number: number): void
  close(number: number): void
  /** Someone touches a change on the host in a way it says nothing of, as with a label: it was updated now. */
  touch(number: number): void
  /** Someone reopens a closed change on the host itself. */
  reopen(number: number): void
  /** Someone marks a draft ready on the host itself. */
  readyByHand(number: number): void
  /** Someone puts a change back in draft on the host itself. */
  draftByHand(number: number): void
  /**
   * Reading a change answers it as it stands now, until `catchUp`, whatever
   * happens to it meanwhile: as a host's replicas can, for a moment after it
   * merged one.
   */
  lagReads(): void
  catchUp(): void
  /** Merges are taken but left open, as Bitbucket answers one that takes long, until `mergeByHand` lands it. */
  landLater(): void
  /** GitHub's update-branch lands after its read-back, which so says null, as GitHub's does on a host under load. */
  readBackLater(): void
  /**
   * Target branches merge through a merge queue, as GitHub's can: a merge
   * puts a change in it, open and queued, until `mergeByHand` lands it or
   * `dequeue` takes it out. GitLab's is its merge train; Bitbucket Cloud's
   * refuses a plain merge and is entered only on its site (`enqueueByHand`).
   */
  mergeQueue(): void
  /** Its target branches require these checks from now on, as its rules say where a test's `rulesOf` doesn't. */
  requires(checks: ReadonlyArray<string>): void
  /** A branch of its repositories is protected from now on. */
  protect(branch: string): void
  /** Someone puts a change in the merge queue outside Althar, as on the host's site. */
  enqueueByHand(number: number): void
  /**
   * The merge-group commit the queue built for a change, whose checks the queue judged: read with `queue`. `unconfirmed`, it
   * is only the host's word, as GitHub's removal commit is while it doesn't answer the question that would confirm it.
   */
  queueCommit(number: number, sha: string, unconfirmed?: boolean): void
  /** The merge queue takes a change out unmerged, saying why. */
  dequeue(number: number, why: NonNullable<ChangeRequest['leftQueue']>): void
  /** Someone else writes to a branch of a repository (its first unless said), outside Althar: its new head. */
  writeTo(branch: string, path?: ReadonlyArray<string>): string
  /** Where a branch of a repository (its first unless said) is now. */
  branchHeadOf(branch: string, path?: ReadonlyArray<string>): string
  /** Someone pushes to a change's branch: its new head, the commit given where a test pushed one to git itself. */
  pushTo(number: number, head?: string): string
  /**
   * Who made a commit, as the host reads its author (`madeBy`): an account by its login, a bot where `bot` says. A commit
   * none was said for is the account's, as Althar pushes as the account.
   */
  madeAs(sha: string, author: string, options?: { readonly bot?: boolean }): void
  /** Every merge Althar asked for, in order: plain, auto-merge turned on, or into the queue or train, in the way asked and at the head it named. */
  readonly merged: ReadonlyArray<{
    readonly number: number
    readonly how: 'merge' | 'auto' | 'queue'
    readonly method: MergeMethod | null
    readonly head: string | null
  }>
  /** Every change whose branch Althar brought up to date, in order. */
  readonly updated: ReadonlyArray<number>
  /**
   * The next call to `method` fails with this: when to try again for a rate limit, and the HTTP status a host would give; with
   * `said`, in the host's words, `after` calls that go through first, and `undone` where it failed before it was sent.
   */
  failNext(
    method: string,
    reason: ConnectorFailed['reason'],
    retryAt?: string,
    status?: number,
    said?: { readonly message?: string; readonly after?: number; readonly undone?: boolean },
  ): void
  /** Calls to `method` are held from now on, until `letGo`: `isHeld`, for what waits for them (`waitsFor`). */
  hold(method: string): void
  letGo(): void
  isHeld(method: string): boolean
  /** The next call to `method` is done on the host and its answer lost on the way back, as `unreachable`: these two so far. */
  loseAnswer(method: 'openChange' | 'merge'): void
  /** Every change opened, with every comment on it, Althar's included. */
  readonly changes: ReadonlyArray<ChangeRequest>
  /** The ids of the checks Althar ran again, in order. */
  readonly reruns: ReadonlyArray<string>
  /** Every issue `create` filed, in order, as it was filed: labels and all, since the fake takes any label. */
  readonly created: ReadonlyArray<Issue>
  /** Every change `update` made, in order, with the issue's ref. */
  readonly issueChanges: ReadonlyArray<{ readonly ref: string; readonly change: IssueChange }>
  commentsOn(number: number): ReadonlyArray<Comment>
  issueComments(ref: string): ReadonlyArray<string>
  linksOn(ref: string): ReadonlyArray<{ readonly url: string; readonly title: string }>
  /** The fork a change came from, by its path; null for one from the repository's own branch. */
  forkOf(number: number): string | null
  /** The fork a pull request's branch is on is gone, as the host says of it from now on. */
  loseFork(number: number): void
  /**
   * Someone opens a change on one of the fake's repositories, as Althar
   * reviews one it didn't open: its author one of the repository's people
   * unless `member` says not, from a fork where `fork` names one (an empty
   * path for a fork that is gone).
   */
  addPullRequest(input: {
    readonly path: ReadonlyArray<string>
    readonly title: string
    readonly author: string
    readonly body?: string
    readonly member?: boolean
    readonly fork?: ReadonlyArray<string>
    readonly source?: string
    readonly target?: string
    readonly headSha?: string
    readonly baseSha?: string
    readonly state?: ChangeState
    readonly additions?: number
    readonly deletions?: number
    readonly changedFiles?: number
    readonly draft?: boolean
    /** Whose review it asks for, by login. */
    readonly reviewers?: ReadonlyArray<string>
  }): ChangeRequest
  /**
   * The target branch moves on, so the change's branch is behind it. With
   * `conflicts`, it changed those files too, so bringing it up to date would
   * conflict in them.
   */
  fallBehind(number: number, conflicts?: ReadonlyArray<string>): void
  /** Someone pushes to the change's branch on the host, so it is at a commit the caller hasn't read. */
  pushByHand(number: number): void
  /** Someone changes a change's title or description on the host itself. */
  editByHand(number: number, set: { readonly title?: string; readonly body?: string; readonly target?: string }): void
  /** The account may push to the branch of a change from a fork (an outside author's, which allows it): by default it may not. */
  allowForkPush(number: number, allow?: boolean): void
  /** Every branch brought up to date, in order, by the number of the change and the commit it is at after. */
  readonly branchesUpdated: ReadonlyArray<{ readonly number: number; readonly head: string }>
  /** Every picture uploaded, in order, with the address the host gave it. */
  readonly uploads: ReadonlyArray<{ readonly name: string; readonly mediaType: string; readonly bytes: number; readonly url: string }>
  /** Someone deletes a comment on the host itself, Althar's included. */
  deleteComment(number: number, id: string): void
  /** Every review posted, in order, with the change it is on. */
  readonly reviewsPosted: ReadonlyArray<{ readonly number: number; readonly id: string; readonly review: NewReview }>
  /** Every branch `deleteBranch` deleted, by the number of the change it was the branch of, in order. */
  readonly branchesDeleted: ReadonlyArray<number>
  /** Method names, in the order they were called. */
  readonly calls: ReadonlyArray<string>
}

/**
 * The fake, with what a connection to it can do: everything, on the
 * repositories it has. `failNext('access', …)` makes the next check stop at
 * its account: refused where the reason is `unauthorized`.
 */
export type FakeService = CodeHost & Tracker & FakeControls & FakeReleaseControls & { readonly access: Access }

const START = Date.parse('2026-10-01T09:00:00.000Z')

/**
 * A tracker's fake read as a code host: it has no hosting, so whatever of it is read fails, saying so, rather than act as
 * some host would. Nothing is read in spreading or printing it.
 */
const noHosting = (product: Product): Hosting =>
  new Proxy({} as Hosting, {
    get: (_, key) => {
      if (typeof key === 'symbol' || key === 'then' || key === 'toJSON') return undefined
      throw new Error(`${products[product].name} is a tracker, with no hosting: its fake read ${key} as a code host's`)
    },
  })

export const makeFakeService = (options: FakeServiceOptions = {}): FakeService => {
  const product = options.product ?? 'github'
  const account: Account = options.account ?? { id: '1', login: 'you', name: 'You' }
  const me: Person = { ...account, bot: false }
  let tick = 0
  const now = () => new Date(START + (tick += 1) * 1000).toISOString()
  const repositories = new Map<string, Repository>()
  /** How `repositories` lists each, by its path in lower case. */
  const listings = new Map<string, Pick<ListedRepository, 'description' | 'private' | 'pushedAt' | 'archived'>>()
  /** Where the account can make a repository: itself, as its product has it, unless a test says. */
  let reach: RepositoryReach = { limited: null }
  let owners: ReadonlyArray<RepositoryOwner> = [
    product === 'bitbucket_cloud'
      ? { id: account.login, name: account.name ?? account.login, kind: 'workspace' }
      : {
          id: product === 'bitbucket_dc' ? `~${account.login.toUpperCase()}` : account.login,
          name: account.name ?? account.login,
          kind: 'user',
        },
  ]
  const made: Array<NewHostRepository> = []
  const changes: Array<ChangeRequest> = []
  /** Each change's repository, by number. */
  const repositoryOf = new Map<number, string>()
  /** The fork each change came from, by number, by its path. */
  const forks = new Map<number, string>()
  /** Changes whose author isn't one of the repository's people, by number. */
  const outsiders = new Set<number>()
  /** Whose review each change asks for, by number, by login. */
  const asked = new Map<number, ReadonlyArray<string>>()
  /** Where each change's target branch is, by number, where a test says. */
  const bases = new Map<number, string>()
  const posted: Array<{ readonly number: number; readonly id: string; readonly review: NewReview }> = []
  /** How far each change's branch is behind its target, in commits, and the files it would conflict in. */
  const behind = new Map<number, { readonly commits: number; readonly conflicts: ReadonlyArray<string> }>()
  /** Changes from a fork whose branch the account may push to. */
  const pushable = new Set<number>()
  const updated: Array<{ readonly number: number; readonly head: string }> = []
  const comments = new Map<number, Array<Comment>>()
  const uploaded: Array<{ readonly name: string; readonly mediaType: string; readonly bytes: number; readonly url: string }> = []
  const reviews = new Map<number, Array<Review>>()
  const checks = new Map<number, Array<Check>>()
  const logs = new Map<string, string | ConnectorFailed | null>()
  const reran: Array<string> = []
  const starting = new Set<string>()
  /** Who made each commit a test said, by the commit. */
  const makers = new Map<string, Person>()
  const guarded = new Set<string>()
  /** How each commit's checks stand where a test said, by the commit. */
  const standing = new Map<string, 'passed' | 'failed' | 'running'>()
  /** Whether each change conflicts, and where its reviews leave it, by number, where a test said. */
  const conflicting = new Map<number, boolean>()
  const decided = new Map<number, ReviewDecision | null>()
  /** Checks that don't run again when asked, by id: false, or the host's refusal. */
  const fixed = new Map<string, false | ConnectorFailed>()
  const issues = new Map<string, Issue>()
  const assigned = new Set<string>()
  const issueComments = new Map<string, Array<string>>()
  const links = new Map<string, Array<{ readonly url: string; readonly title: string }>>()
  const containers = new Map<string, Container>()
  const created: Array<Issue> = []
  const issueChanges: Array<{ readonly ref: string; readonly change: IssueChange }> = []
  const changesHere = options.changes ?? CHANGES_OF(product)
  const createsHere = (options.creates ?? CREATES_OF(product)).filter((field) => changesHere.includes(field))
  const gaps = trackerCapabilities(product)?.gaps
  const capabilitiesHere = {
    links: true,
    starts: true,
    changes: changesHere,
    creates: createsHere,
    assignees: product === 'linear' || product === 'jira_cloud' || product === 'jira_dc' ? ('one' as const) : ('many' as const),
    // It finds by what its product's adapter does, unless a test says: a code host without issues as GitHub.
    finds: options.finds ?? trackerCapabilities(product)?.finds ?? GITHUB_FINDS,
    // Its issues are a repository's, and its gaps said, as its product's adapter says.
    repositories: trackerCapabilities(product)?.repositories ?? false,
    ...(gaps === undefined ? {} : { gaps }),
  }
  /** Its statuses: a repository's issue is open or closed; any other has a team's. */
  const statusesOf = (issue: Issue) => (issue.ref.includes('#') ? OPEN_CLOSED : STATUSES)
  const failures = new Map<
    string,
    {
      readonly reason: ConnectorFailed['reason']
      readonly retryAt?: string
      readonly status?: number
      readonly message?: string
      readonly undone?: boolean
      after: number
    }
  >()
  const calls: Array<string> = []
  const deleted: Array<number> = []
  let ids = 0
  const nextId = () => String((ids += 1))

  /** Changes as reading them answers while reads lag: as they stood when they began to. */
  let lagged: ReadonlyArray<ChangeRequest> | null = null
  /** Whether a merge is taken but not landed yet. */
  let landsLater = false
  let readsBackLater = false
  /** Its answer on what merging a change needs. */
  const ruled = (rulesOf: (number: number) => MergeRules) => (_repository: Repository, change: ChangeRequest) =>
    Effect.andThen(called('mergeRules'), () => Effect.succeed(rulesOf(change.number)))
  /** Whether merges go through a merge queue; the changes in it, and why the queue last took each out. */
  let queues = false
  const inQueue = new Set<number>()
  const leftQueue = new Map<number, NonNullable<ChangeRequest['leftQueue']>>()
  /** The merge-group commit the queue built for each change, read with `queue`. */
  const queueShas = new Map<number, string>()
  const unconfirmedQueue = new Set<number>()
  /** Changes set to merge by themselves, as GitLab's and Data Center's auto-merge, until `mergeByHand` lands one. */
  const autoMerging = new Set<number>()
  const autoMerges = options.autoMerge ?? (product === 'gitlab' || product === 'bitbucket_dc')
  /** Each branch's commits, oldest first, by repository and branch: its head is the last. */
  const histories = new Map<string, Array<string>>()
  /** The commit of its target each change's branch has, by number: where its target was when it opened, or was brought up to date. */
  const upTo = new Map<number, string>()
  const mergesAsked: Array<{ number: number; how: 'merge' | 'auto' | 'queue'; method: MergeMethod | null; head: string | null }> = []
  const updates: Array<number> = []
  let writes = 0
  const historyOf = (repositoryId: string, branch: string) => {
    const key = `${repositoryId} ${branch}`
    const found = histories.get(key)
    if (found !== undefined) return found
    const started = [`${branch}-0`]
    histories.set(key, started)
    return started
  }
  const repositoryAt = (path?: ReadonlyArray<string>) => {
    const found = path === undefined ? [...repositories.values()][0] : repositories.get(path.join('/').toLowerCase())
    if (found === undefined) throw new Error(`No repository ${path?.join('/') ?? ''}`)
    return found
  }
  /** Lands a change: it is merged, and its target moves on to its merge. */
  const land = (number: number) => {
    const change = changeNumbered(number)
    inQueue.delete(number)
    autoMerging.delete(number)
    if (change.state !== 'open') return
    // Beside its head, where a host's own answer has it: what is kept of it is written so.
    const { id, number: numbered, title, body, url, draft, source, target, headSha, ...rest } = change
    const stands = { id, number: numbered, title, body, url, state: 'merged' as const, draft, source, target, headSha }
    const at = changes.findIndex((one) => one.number === number)
    changes[at] = { ...stands, mergeCommit: `merge-${number}`, ...rest, state: 'merged' }
    update(number, {})
    ended.set(number, changeNumbered(number).updatedAt)
    historyOf(repositoryOf.get(number) ?? '', change.target).push(`merge-${number}`)
  }

  /** Records a call, held until what the test said it waits for, and fails it if a test asked. */
  const called = (method: string) =>
    Effect.suspend(() => {
      calls.push(method)
      const waits = options.waitsFor?.(method)
      return waits === undefined ? failing(method) : Effect.andThen(waits, failing(method))
    })
  /** The commit each change's branch was last seen pushed at. */
  const pushedAt = new Map<number, string>()
  /** Puts each open change where its branch was pushed since the last call, with no checks on it yet, as on a real host. */
  const seePushes = () => {
    const { branchAt, pushUrl } = options
    if (branchAt === undefined || pushUrl === undefined) return
    for (const [index, change] of changes.entries()) {
      const { number, headSha } = change
      const its = headSha === `head-${number}` || headSha === pushedAt.get(number)
      const path = forks.get(number) ?? [...repositories.values()].find(({ id }) => id === repositoryOf.get(number))?.path.join('/')
      if (change.state !== 'open' || !its || path === undefined || path === '') continue
      const head = branchAt(pushUrl(path.split('/')), change.source)
      if (head === null) continue
      const was = pushedAt.get(number)
      if (was !== undefined && was !== head) checks.delete(number)
      pushedAt.set(number, head)
      changes[index] = { ...change, headSha: head }
    }
  }
  const failing = (method: string) =>
    Effect.suspend(() => {
      seePushes()
      const failure = failures.get(method)
      if (failure === undefined) return Effect.void
      if (failure.after > 0) {
        failure.after -= 1
        return Effect.void
      }
      failures.delete(method)
      return Effect.fail(
        new ConnectorFailed({
          product,
          reason: failure.reason,
          message: failure.message ?? `The fake ${method} failed (${failure.reason})`,
          ...(failure.retryAt === undefined ? {} : { retryAt: failure.retryAt }),
          ...(failure.status === undefined ? {} : { status: failure.status }),
          ...(failure.undone === undefined ? {} : { undone: failure.undone }),
        }),
      )
    })
  const lostAnswers = new Set<string>()
  /** What a call did, or, where a test lost its answer, the failure the caller sees instead. */
  const answered = <A>(method: string, answer: A) => {
    if (!lostAnswers.delete(method)) return Effect.succeed(answer)
    return Effect.fail(new ConnectorFailed({ product, reason: 'unreachable', message: `The fake ${method}'s answer was lost` }))
  }
  const missing = (what: string) => new ConnectorFailed({ product, reason: 'not_found', message: `No ${what}` })
  /** The open changes from a branch into a repository: from the fork `from` says, or from its own. */
  const openFrom = (repository: Repository, source: string, from?: Repository) =>
    changes.filter(
      (change) =>
        repositoryOf.get(change.number) === repository.id &&
        change.source === source &&
        forks.get(change.number) === from?.path.join('/') &&
        change.state === 'open',
    )
  const changeNumbered = (number: number) => {
    const change = changes.find((candidate) => candidate.number === number)
    if (change === undefined) throw new Error(`No change ${number}`)
    return change
  }
  /** The methods whose calls wait. */
  const held = new Set<string>()
  /** When each that merged or closed did. */
  const ended = new Map<number, string>()
  const update = (number: number, set: Partial<ChangeRequest>) => {
    const index = changes.findIndex((candidate) => candidate.number === number)
    const change = changes[index]
    if (change === undefined) return
    const at = now()
    changes[index] = { ...change, ...set, updatedAt: at }
    if (set.state === 'open') ended.delete(number)
    else if (set.state !== undefined && set.state !== change.state) ended.set(number, at)
  }
  const person = (login: string, bot = false): Person => (login === me.login ? me : { id: `user-${login}`, login, name: login, bot })
  /** Where issues can be filed: its repositories, by path, then the containers a test added. */
  const filable = (): ReadonlyArray<Container> => [
    ...[...repositories.values()].map((repository) => {
      const path = repository.path.join('/')
      return { id: path, key: path, name: path }
    }),
    ...containers.values(),
  ]

  /** What a field can be set to on the fake, for an issue with these statuses. */
  const choicesOf = (
    field: ChosenField,
    statuses: ReadonlyArray<Issue['status']>,
  ): Effect.Effect<ReadonlyArray<Choice>, ConnectorFailed> => {
    const allowed: IssueField = field
    if (!changesHere.includes(allowed)) return Effect.fail(cantChange(product, allowed, 'the fake has no such field'))
    const named = (prefix: string, names: ReadonlyArray<string>) =>
      names.map((name): Choice => ({ id: `${prefix}-${name.toLowerCase().replace(/\s+/g, '-')}`, name }))
    switch (field) {
      case 'status':
        return Effect.succeed(statuses.map((status) => ({ id: status.name.toLowerCase(), name: status.name })))
      case 'labels':
        return Effect.succeed(LABELS.map((label) => ({ id: `label-${label}`, name: label })))
      case 'assignee':
        return Effect.succeed([me, ...PEOPLE].map((person) => ({ id: person.id, name: person.name ?? person.login, also: [person.login] })))
      case 'project':
        return Effect.succeed(PROJECTS.map((project) => ({ id: `project-${project.toLowerCase()}`, name: project })))
      // A Linear milestone is its project's; a repository's are its own.
      case 'milestone':
        return Effect.succeed(
          PROJECTS.flatMap((project) =>
            (MILESTONES[project] ?? []).map((name): Choice => ({
              id: `milestone-${name.toLowerCase()}`,
              name,
              ...(product === 'linear' ? { in: `project-${project.toLowerCase()}`, also: [`${project} / ${name}`] } : {}),
            })),
          ),
        )
      case 'cycle':
        return Effect.succeed(CYCLES.map((cycle): Choice => ({ id: `cycle-${cycle.also[0] ?? ''}`, name: cycle.name, also: cycle.also })))
      case 'type':
        return Effect.succeed(named('type', TYPES))
      case 'components':
        return Effect.succeed(named('component', COMPONENTS))
    }
  }

  /** An issue with a change made, as the fake's adapters make it; undefined for a status it hasn't. */
  const changed = (found: Issue, wanted: IssueChange): Issue | undefined => {
    const statuses = statusesOf(found)
    const closed = statuses.find((status) => status.category === 'done')
    const status =
      wanted.status !== undefined
        ? statuses.find((one) => one.name.toLowerCase() === wanted.status?.name.toLowerCase())
        : wanted.close === true
          ? closed
          : found.status
    if (status === undefined) return undefined
    const people: ReadonlyArray<Person> = [me, ...PEOPLE.map((person) => ({ ...person, bot: false }))]
    const removed = new Set((wanted.labels?.remove ?? []).map((label) => label.name.toLowerCase()))
    const assignees = (() => {
      const asked = wanted.assignee
      if (asked === undefined) return found.assignees
      if (asked === null) return []
      const added = people.filter((person) => asked.add.some((choice) => choice.id === person.id))
      // One assignee, where the adapter has one: the one added is in place of whoever had it.
      if (capabilitiesHere.assignees === 'one')
        return added.length > 0
          ? added.slice(-1)
          : found.assignees.filter((person) => !asked.remove.some((choice) => choice.id === person.id))
      const kept = found.assignees.filter((person) => !asked.remove.some((choice) => choice.id === person.id))
      return [...kept, ...added.filter((person) => !kept.some((had) => had.id === person.id))]
    })()
    const parent = wanted.parent == null ? wanted.parent : (issues.get(wanted.parent.ref) ?? null)
    return {
      ...found,
      status,
      assignees,
      ...(wanted.title === undefined ? {} : { title: wanted.title }),
      ...(wanted.description === undefined ? {} : { body: wanted.description }),
      ...(wanted.priority === undefined
        ? {}
        : { priority: { level: wanted.priority, name: wanted.priority === 'none' ? 'No priority' : wanted.priority } }),
      ...(wanted.labels === undefined
        ? {}
        : {
            labels: [
              ...new Set([
                ...found.labels.filter((label) => !removed.has(label.toLowerCase())),
                ...wanted.labels.add.map((label) => label.name),
              ]),
            ],
          }),
      ...(wanted.project === undefined
        ? {}
        : { project: wanted.project === null ? null : { id: wanted.project.id, name: wanted.project.name } }),
      ...(wanted.milestone === undefined
        ? {}
        : { milestone: wanted.milestone === null ? null : { id: wanted.milestone.id, name: wanted.milestone.name } }),
      ...(wanted.cycle === undefined ? {} : { cycle: wanted.cycle?.name ?? null }),
      ...(parent === undefined ? {} : { parent: parent === null ? null : { key: parent.key, title: parent.title } }),
      ...(wanted.estimate === undefined ? {} : { estimate: wanted.estimate }),
      ...(wanted.type === undefined ? {} : { type: wanted.type.name }),
      ...(wanted.components === undefined ? {} : { components: wanted.components.map((component) => component.name) }),
      ...(wanted.due === undefined ? {} : { due: wanted.due }),
      updatedAt: now(),
    }
  }

  const service: FakeService = {
    product,
    ...makeFakeReleases({ product, called }),
    words: product === 'gitlab' ? { noun: 'merge request', short: 'MR', prefix: '!' } : { noun: 'pull request', short: 'PR', prefix: '#' },
    capabilities: {
      drafts: true,
      checkLogs: true,
      threads: true,
      reviews: options.reviews ?? ['github', 'gitlab', 'bitbucket_cloud', 'bitbucket_dc'].includes(product),
      pictures: options.pictures ?? (product === 'github' || product === 'gitlab'),
      // As each adapter declares: a declined Bitbucket Cloud pull request is final, and Data Center's builds are another service's.
      reopen: product !== 'bitbucket_cloud',
      rerun: product !== 'bitbucket_dc',
      ...capabilitiesHere,
    },
    // What its product does its own way, as its adapter says; a tracker's alone has none, so a test of one never acts as a host.
    // A tracker's reads fail on any fact, so its facts are spread only where a test gives some of its own.
    hosting:
      options.hosting === undefined
        ? (products[product].hosting ?? noHosting(product))
        : { ...(products[product].hosting ?? noHosting(product)), ...options.hosting },
    account: Effect.andThen(called('account'), Effect.succeed(account)),
    repository: (path) =>
      Effect.andThen(called('repository'), () => {
        // Found whatever the case, as GitHub and GitLab find them.
        const found = repositories.get(path.join('/').toLowerCase())
        return found === undefined ? Effect.fail(missing(`repository ${path.join('/')}`)) : Effect.succeed(found)
      }),
    findChange: (repository, source, from) =>
      Effect.andThen(called('findChange'), () => Effect.succeed(openFrom(repository, source, from)[0] ?? null)),
    findChanges: (repository, source, from) =>
      Effect.andThen(called('findChanges'), () => Effect.succeed(openFrom(repository, source, from))),
    openChange: (repository, change) =>
      Effect.andThen(called('openChange'), () => {
        const open = changes.find(
          (candidate) =>
            repositoryOf.get(candidate.number) === repository.id &&
            candidate.source === change.source &&
            forks.get(candidate.number) === change.from?.path.join('/') &&
            candidate.state === 'open',
        )
        if (open !== undefined) return answered('openChange', open)
        const number = changes.length + 1
        const opened: ChangeRequest = {
          id: `change-${number}`,
          number,
          title: change.title,
          body: change.body,
          url: `${repository.webUrl}/pull/${number}`,
          state: 'open',
          draft: change.draft,
          source: change.source,
          target: change.target,
          // As GitHub answers it: the head of the branch it was opened from, where the test says what that is, as every read after does.
          headSha: options.headOf?.(number) ?? `head-${number}`,
          author: me,
          additions: 12,
          deletions: 3,
          changedFiles: 2,
          updatedAt: now(),
        }
        changes.push(opened)
        repositoryOf.set(number, repository.id)
        upTo.set(number, historyOf(repository.id, change.target).at(-1) ?? '')
        if (change.from !== undefined) forks.set(number, change.from.path.join('/'))
        seePushes()
        // Asked again now it is among the changes, by a test that reads a head from its change's branch.
        const head = options.headOf?.(number)
        const stands = changeNumbered(number)
        return answered('openChange', head == null ? stands : { ...stands, headSha: head })
      }),
    change: (_repository, number, ask) =>
      Effect.andThen(called('change'), () => {
        const found = (lagged ?? changes).find((change) => change.number === number)
        if (found === undefined) return Effect.fail(missing(`change ${number}`))
        const head = options.headOf?.(number) ?? null
        const conflicts = found.state === 'open' ? (options.conflictsOf?.(number) ?? conflicting.get(number)) : undefined
        const fork = forks.get(number)
        return Effect.succeed({
          ...found,
          ...(head === null ? {} : { headSha: head }),
          ...(conflicts === undefined ? {} : { conflicts }),
          ...(options.saysHead === false ? {} : { headRepository: fork === undefined ? null : fork === '' ? [] : fork.split('/') }),
          ...(fork === undefined ? {} : { maintainerEdits: pushable.has(number) }),
          ...(ask?.queue === true && queues && found.state === 'open'
            ? {
                queued: inQueue.has(number),
                leftQueue: leftQueue.get(number) ?? null,
                queueSha: queueShas.get(number) ?? null,
                ...(unconfirmedQueue.has(number) ? { queueUnconfirmed: true } : {}),
              }
            : {}),
          // GitLab says it on every read, Data Center when asked.
          ...(autoMerges && (product === 'gitlab' || ask?.queue === true) ? { autoMerge: autoMerging.has(number) } : {}),
        })
      }),
    ...(options.rulesOf === undefined ? {} : { mergeRules: ruled(options.rulesOf) }),
    listChanges: (repository, query) =>
      Effect.andThen(called('listChanges'), () => {
        if (options.lists === false) return Effect.fail(noListing(product, service.words))
        if (options.listLacks !== undefined)
          return Effect.fail(
            new ConnectorFailed({
              product,
              reason: 'forbidden',
              status: 403,
              message: 'Resource not accessible by token',
              scope: options.listLacks,
            }),
          )
        const words = (query.text ?? '')
          .toLowerCase()
          .split(/\s+/)
          .filter((word) => word !== '')
        const newest = changes
          .filter((change) => repositoryOf.get(change.number) === repository.id && (query.state === 'all' || change.state === query.state))
          .toSorted((a, b) => (a.updatedAt < b.updatedAt ? 1 : a.updatedAt > b.updatedAt ? -1 : b.number - a.number))
        const read = newest.slice(0, options.listReads ?? newest.length)
        const found = read.filter(
          (change) =>
            (query.author === undefined || change.author?.login.toLowerCase() === query.author.toLowerCase()) &&
            words.every((word) => change.title.toLowerCase().includes(word)) &&
            (query.reviewRequested !== true || (asked.get(change.number) ?? []).includes(me.login)) &&
            (query.draft === undefined || change.draft === query.draft) &&
            (query.updatedUntil === undefined || change.updatedAt <= query.updatedUntil),
        )
        const listed = found.slice(0, query.limit).map((change): ListedChange => {
          // Each reviewer's latest verdict: a request for changes holds over an approval.
          const latest = new Map((reviews.get(change.number) ?? []).map((review) => [review.author.login, review.verdict]))
          const verdicts = [...latest.values()]
          const ran = checks.get(change.number) ?? []
          const head = options.headOf?.(change.number) ?? change.headSha
          const said = head === null ? undefined : standing.get(head)
          const fork = forks.get(change.number)
          const conflicts = change.state === 'open' ? (options.conflictsOf?.(change.number) ?? conflicting.get(change.number)) : undefined
          const decision = decided.get(change.number)
          const over = ended.get(change.number)
          return {
            ...change,
            body: '',
            ...(over === undefined ? {} : { endedAt: over }),
            ...(conflicts === undefined ? {} : { conflicts }),
            forkOwner: fork === undefined || fork === '' ? null : (fork.split('/')[0] ?? null),
            reviewDecision:
              decision !== undefined
                ? decision
                : verdicts.includes('changes_requested')
                  ? 'changes_requested'
                  : verdicts.includes('approved')
                    ? 'approved'
                    : null,
            checks:
              said !== undefined
                ? said
                : ran.length === 0
                  ? null
                  : ran.some((check) => check.state === 'failed')
                    ? 'failed'
                    : ran.some((check) => check.state === 'queued' || check.state === 'running')
                      ? 'running'
                      : 'passed',
          }
        })
        return Effect.succeed({ changes: listed, more: found.length > listed.length || read.length < newest.length } satisfies ChangeList)
      }),
    markReady: (_repository, change) =>
      Effect.andThen(called('markReady'), () => {
        update(change.number, { draft: false })
        return Effect.succeed(changeNumbered(change.number))
      }),
    merge: (repository, change, how) =>
      Effect.andThen(called('merge'), () => {
        const now = changeNumbered(change.number)
        if (how?.method !== undefined && !repository.merges.includes(how.method))
          return Effect.fail(new ConnectorFailed({ product, reason: 'rejected', message: `Merging by ${how.method} isn’t allowed here` }))
        if (how?.auto === true && !autoMerges)
          return Effect.fail(new ConnectorFailed({ product, reason: 'rejected', message: 'This host has no auto-merge' }))
        // As GitHub: a draft, or a change already merged or closed, isn't merged; nor one whose head moved on.
        if (now.draft || now.state !== 'open')
          return Effect.fail(
            new ConnectorFailed({
              product,
              reason: 'rejected',
              message: now.draft ? 'Pull request is in draft state' : 'Pull request is not mergeable',
            }),
          )
        if (change.headSha !== (options.headOf?.(change.number) ?? now.headSha))
          return Effect.fail(new ConnectorFailed({ product, reason: 'rejected', status: 409, message: 'Head branch was modified' }))
        const method = how?.method ?? repository.merges[0] ?? null
        // GitHub turns auto-merge on only where its rules still wait on something: a change it would merge now, it merges.
        if (how?.auto === true && product === 'github' && options.rulesWait?.(change.number) !== true) {
          mergesAsked.push({ number: change.number, how: 'merge', method, head: change.headSha })
          if (!landsLater) land(change.number)
          return Effect.succeed(changeNumbered(change.number))
        }
        if (how?.auto === true) {
          mergesAsked.push({ number: change.number, how: 'auto', method, head: change.headSha })
          autoMerging.add(change.number)
          return Effect.succeed({ ...changeNumbered(change.number), autoMerge: true })
        }
        // As GitHub's and Bitbucket Cloud's, a merge on a branch with a queue puts it in the queue.
        if (queues && (product === 'github' || product === 'bitbucket_cloud')) {
          mergesAsked.push({ number: change.number, how: 'queue', method: null, head: change.headSha })
          inQueue.add(change.number)
          leftQueue.delete(change.number)
          queueShas.delete(change.number)
          return Effect.succeed({ ...changeNumbered(change.number), queued: true })
        }
        mergesAsked.push({ number: change.number, how: 'merge', method, head: change.headSha })
        if (!landsLater) land(change.number)
        return answered('merge', changeNumbered(change.number))
      }),
    ...(product === 'github'
      ? {
          mergeWithoutQueue: (_repository: Repository, change: ChangeRequest) =>
            Effect.andThen(called('mergeWithoutQueue'), () => {
              if (options.canBypassQueue?.() !== true)
                return Effect.fail(new ConnectorFailed({ product, reason: 'forbidden', message: 'Queue bypass is not allowed' }))
              const now = changeNumbered(change.number)
              if (now.draft || now.state !== 'open')
                return Effect.fail(new ConnectorFailed({ product, reason: 'rejected', message: 'Pull request is not mergeable' }))
              if (change.headSha !== (options.headOf?.(change.number) ?? now.headSha))
                return Effect.fail(new ConnectorFailed({ product, reason: 'rejected', status: 409, message: 'Head branch was modified' }))
              mergesAsked.push({ number: change.number, how: 'merge', method: null, head: change.headSha })
              land(change.number)
              return Effect.succeed({ ...changeNumbered(change.number), queued: false })
            }),
        }
      : {}),
    mergeWays: () =>
      Effect.andThen(called('mergeWays'), () =>
        Effect.succeed({
          queue:
            queues && (product === 'github' || product === 'bitbucket_cloud')
              ? 'merge_queue'
              : queues && product === 'gitlab'
                ? 'merge_train'
                : null,
          autoMerge: autoMerges,
          server:
            product === 'gitlab' ? 'GitLab 18.5 (the fake)' : product === 'bitbucket_dc' ? 'Bitbucket Data Center 9.4 (the fake)' : null,
        } as const),
      ),
    enqueue: (_repository, change) =>
      Effect.andThen(called('enqueue'), () => {
        if (!queues || product === 'bitbucket_dc')
          return Effect.fail(new ConnectorFailed({ product, reason: 'rejected', message: 'There is no merge queue here' }))
        const now = changeNumbered(change.number)
        if (now.state !== 'open' || now.draft)
          return Effect.fail(new ConnectorFailed({ product, reason: 'rejected', message: 'It can’t be queued as it is' }))
        if (change.headSha !== (options.headOf?.(change.number) ?? now.headSha))
          return Effect.fail(new ConnectorFailed({ product, reason: 'rejected', status: 409, message: 'Head branch was modified' }))
        mergesAsked.push({ number: change.number, how: 'queue', method: null, head: change.headSha })
        inQueue.add(change.number)
        leftQueue.delete(change.number)
        queueShas.delete(change.number)
        if (product === 'gitlab') autoMerging.add(change.number)
        return Effect.succeed({ ...now, queued: true })
      }),
    leaveQueue: (_repository, change) =>
      Effect.andThen(called('leaveQueue'), () => {
        if (inQueue.delete(change.number)) leftQueue.set(change.number, 'removed')
        autoMerging.delete(change.number)
        return Effect.succeed({ ...changeNumbered(change.number), queued: false, autoMerge: false })
      }),
    branchHead: (repository, branch) =>
      Effect.andThen(called('branchHead'), () => Effect.succeed(historyOf(repository.id, branch).at(-1) ?? `${branch}-0`)),
    ...(product === 'github' || product === 'gitlab'
      ? {
          isProtected: (_repository: Repository, branch: string) =>
            Effect.andThen(called('isProtected'), () => Effect.succeed(guarded.has(branch))),
        }
      : {}),
    madeBy: (_repository, sha) => Effect.andThen(called('madeBy'), () => Effect.succeed(makers.get(sha) ?? me)),
    contains: (repository, change, sha) =>
      Effect.andThen(called('contains'), () => {
        const history = historyOf(repository.id, change.target)
        const has = upTo.get(change.number) ?? history[0] ?? ''
        const at = history.indexOf(sha)
        return Effect.succeed(at !== -1 && at <= history.indexOf(has))
      }),
    // As GitHub's alone, which merges in the background: whether a head is the merge its update made from another.
    ...(product === 'github'
      ? {
          madeFrom: (repository: Repository, change: ChangeRequest, from: string, base?: string) =>
            Effect.andThen(called('madeFrom'), () => {
              if (change.headSha?.startsWith(`${from}+`) !== true) return Effect.succeed(false)
              if (base === undefined) return Effect.succeed(true)
              // Its target's head asked for, or a later one, where the target moved on before the merge.
              const merged = change.headSha.slice(from.length + 1)
              const history = historyOf(repository.id, change.target)
              return Effect.succeed(merged === base || (history.includes(base) && history.indexOf(merged) >= history.indexOf(base)))
            }),
        }
      : {}),
    closeChange: (_repository, change) =>
      Effect.andThen(called('closeChange'), () => {
        // As GitHub: one merged or closed already stays as it is.
        if (changeNumbered(change.number).state === 'open') update(change.number, { state: 'closed' })
        return Effect.succeed(changeNumbered(change.number))
      }),
    reopenChange: (_repository, change) =>
      Effect.andThen(called('reopenChange'), () => {
        if (product === 'bitbucket_cloud') return Effect.fail(noReopen(product, service.words, change.number))
        const now = changeNumbered(change.number)
        if (now.state === 'merged') return Effect.fail(mergedForGood(product, service.words, change.number))
        if (now.state === 'closed') update(change.number, { state: 'open' })
        return Effect.succeed(changeNumbered(change.number))
      }),
    editChange: (_repository, change, edit) =>
      Effect.andThen(called('editChange'), () => {
        update(change.number, {
          ...(edit.title === undefined ? {} : { title: edit.title }),
          ...(edit.body === undefined ? {} : { body: edit.body }),
          ...(edit.base === undefined ? {} : { target: edit.base }),
        })
        return Effect.succeed(changeNumbered(change.number))
      }),
    deleteBranch: (_repository, change) =>
      Effect.andThen(called('deleteBranch'), () => {
        if (changeNumbered(change.number).state === 'open') return Effect.fail(stillOpen(product, service.words, change.number))
        if (!deleted.includes(change.number)) deleted.push(change.number)
        return Effect.void
      }),
    updateBranch: (repository, change, ask) =>
      Effect.andThen(called('updateBranch'), (): Effect.Effect<BranchUpdate, ConnectorFailed> => {
        const now = changeNumbered(change.number)
        if (now.state !== 'open') return Effect.fail(notOpen(product, service.words, change.number, now.state))
        // A push since the caller read it: never merged unseen, or overwritten.
        const head = options.headOf?.(change.number) ?? now.headSha
        if (head !== ask.expectedHead) return Effect.succeed({ outcome: 'moved', head } as const)
        // A branch from a fork is the author's: the account pushes to it only where they allowed it.
        if (forks.has(change.number) && !pushable.has(change.number))
          return Effect.succeed({
            outcome: 'no_access',
            reason: `The account may not push to ${now.source} on the author’s fork.`,
          } as const)
        const behindBy = behind.get(change.number)
        if (behindBy === undefined) {
          // Unless a test said it fell behind, it is behind where its target moved on past what its branch has, as the merge line reads it.
          const target = historyOf(repository.id, now.target).at(-1) ?? ''
          if (target === '' || upTo.get(change.number) === target) return Effect.succeed({ outcome: 'current' } as const)
          const made = `${head ?? 'head'}+${target}`
          upTo.set(change.number, target)
          update(change.number, { headSha: made })
          updates.push(change.number)
          updated.push({ number: change.number, head: made })
          return Effect.succeed({ outcome: 'updated', head: product === 'github' && readsBackLater ? null : made } as const)
        }
        if (behindBy.commits === 0) return Effect.succeed({ outcome: 'current' } as const)
        if (behindBy.conflicts.length > 0) return Effect.succeed({ outcome: 'conflict', files: behindBy.conflicts } as const)
        const merged = `merge-${change.number}-${updated.length + 1}`
        update(change.number, { headSha: merged })
        behind.delete(change.number)
        updated.push({ number: change.number, head: merged })
        // GitHub merges in the background and says only that it will; the others, in a copy, know the commit they pushed.
        return Effect.succeed({ outcome: 'updated', head: product === 'github' ? null : merged } as const)
      }),
    checks: (_repository, sha) =>
      Effect.andThen(called('checks'), () => {
        const said = standing.get(sha)
        // Run again, it shows as running for a reading, as below.
        if (said !== undefined)
          return Effect.succeed([
            { id: `check-${sha}`, name: 'ci', state: starting.delete(`check-${sha}`) ? 'running' : said, url: null, summary: null },
          ])
        const change =
          changes.find((candidate) => candidate.headSha === sha || options.headOf?.(candidate.number) === sha) ??
          changes.find((candidate) => `head-${candidate.number}` === sha)
        const ran = change === undefined ? undefined : options.checksFor?.(change.number, sha)
        const elsewhere = change === undefined ? options.checksOn?.(sha) : undefined
        if (elsewhere !== undefined)
          return Effect.succeed(
            elsewhere.map((check, index): Check => {
              const id = `check-${sha}-${index}`
              logs.set(id, check.log ?? null)
              return { id, name: check.name, state: check.state, url: check.url ?? null, summary: null }
            }),
          )
        if (change === undefined || ran === undefined)
          return Effect.succeed(
            change === undefined
              ? []
              : (checks.get(change.number) ?? []).map((check) =>
                  starting.delete(check.id) ? { ...check, state: 'running' as const } : check,
                ),
          )
        return Effect.succeed(
          ran.map((check, index): Check => {
            const id = `check-${change.number}-${sha}-${index}`
            logs.set(id, check.log ?? null)
            if (check.rerun === undefined) fixed.delete(id)
            else fixed.set(id, check.rerun)
            // Run again, a check shows as running for a reading, as a host's does once it has started it again.
            const again = starting.delete(id)
            return {
              id,
              name: check.name,
              state: again ? 'running' : check.state,
              url: check.url ?? null,
              summary: null,
              ...(check.startedAt === undefined ? {} : { startedAt: check.startedAt }),
              ...(check.completedAt === undefined ? {} : { completedAt: check.completedAt }),
            }
          }),
        )
      }),
    checkLog: (_repository, check) =>
      Effect.andThen(called('checkLog'), () => {
        const log = logs.get(check.id) ?? null
        return log instanceof ConnectorFailed ? Effect.fail(log) : Effect.succeed(log)
      }),
    rerun: (_repository, check) =>
      Effect.andThen(called('rerun'), () => {
        const again = fixed.get(check.id)
        if (again instanceof ConnectorFailed) return Effect.fail(again)
        if (product === 'bitbucket_dc') return Effect.fail(notOurBuild(product, { name: check.name, url: check.url }))
        if (options.reruns === false || again === false) return Effect.succeed(false)
        reran.push(check.id)
        starting.add(check.id)
        return Effect.succeed(true)
      }),
    activity: (_repository, number, cursor) =>
      Effect.andThen(called('activity'), () => {
        const after = <T extends { readonly at: string }>(items: ReadonlyArray<T>) =>
          items.filter((item) => cursor === null || item.at >= cursor)
        const said = after(comments.get(number) ?? [])
        const reviewed = after(reviews.get(number) ?? [])
        const latest = [...said, ...reviewed].reduce((max, item) => (item.at > max ? item.at : max), cursor ?? '')
        return Effect.succeed({ comments: said, reviews: reviewed, cursor: latest })
      }),
    reply: (_repository, number, reply) =>
      Effect.andThen(called('reply'), () => {
        const comment: Comment = {
          id: nextId(),
          author: me,
          member: true,
          body: reply.body,
          at: now(),
          url: null,
          threadId: reply.threadId,
          path: null,
          line: null,
        }
        comments.set(number, [...(comments.get(number) ?? []), comment])
        return Effect.succeed(comment)
      }),
    uploadPicture: (repository, picture) =>
      Effect.andThen(called('uploadPicture'), () => {
        if (!service.capabilities.pictures) return Effect.fail(noPictures(product))
        const url = `https://fake.example/${repository.path.join('/')}/assets/${nextId()}/${encodeURIComponent(picture.name)}`
        uploaded.push({ name: picture.name, mediaType: picture.mediaType, bytes: picture.bytes.byteLength, url })
        return Effect.succeed(url)
      }),
    editComment: (_repository, number, commentId, body) =>
      Effect.andThen(called('editComment'), () => {
        const said = comments.get(number) ?? []
        const found = said.find((comment) => comment.id === commentId && comment.threadId === null)
        if (found === undefined) return Effect.fail(missing(`comment ${commentId}`))
        // As a host: only its author edits it.
        if (found.author.id !== account.id)
          return Effect.fail(new ConnectorFailed({ product, reason: 'forbidden', status: 403, message: 'Only its author edits a comment' }))
        const edited: Comment = { ...found, body, at: now() }
        comments.set(
          number,
          said.map((comment) => (comment.id === commentId ? edited : comment)),
        )
        return Effect.succeed(edited)
      }),
    changeToReview: (_repository, number) =>
      Effect.andThen(called('changeToReview'), () => {
        if (!service.capabilities.reviews) return Effect.fail(noReviews(product, service.words))
        const found = changes.find((change) => change.number === number)
        if (found === undefined) return Effect.fail(missing(`change ${number}`))
        const fork = forks.get(number)
        return Effect.succeed({
          ...found,
          member: !outsiders.has(number),
          fork: fork === undefined ? null : fork === '' ? [] : fork.split('/'),
          baseSha: bases.get(number) ?? null,
        } satisfies ChangeToReview)
      }),
    postReview: (_repository, number, review) =>
      Effect.andThen(called('postReview'), () => {
        if (!service.capabilities.reviews) return Effect.fail(noReviews(product, service.words))
        const found = changes.find((change) => change.number === number)
        if (found === undefined) return Effect.fail(missing(`change ${number}`))
        // As GitHub: a change merged or closed takes no review; nor a comment on a line it doesn't have.
        if (found.state !== 'open')
          return Effect.fail(new ConnectorFailed({ product, reason: 'rejected', status: 422, message: 'Pull request is closed' }))
        const id = nextId()
        posted.push({ number, id, review })
        return Effect.succeed({ id, url: `${found.url}#pullrequestreview-${id}` })
      }),
    pushTarget: (repository) =>
      Effect.andThen(called('pushTarget'), () =>
        options.pushUrl === undefined
          ? Effect.fail(new ConnectorFailed({ product, reason: 'forbidden', message: 'The fake takes no pushes' }))
          : Effect.succeed({ url: options.pushUrl(repository.path), header: options.pushHeader ?? null }),
      ),
    // Every one it has, last pushed to first, then those never pushed to, as they were added.
    repositories: () =>
      Effect.andThen(called('repositories'), () =>
        Effect.succeed(
          [...repositories.entries()]
            .map(([key, repository]): ListedRepository => {
              const listed = listings.get(key)
              return {
                path: repository.path,
                description: listed?.description ?? null,
                private: listed?.private ?? false,
                pushedAt: listed?.pushedAt ?? null,
                webUrl: repository.webUrl,
                archived: listed?.archived ?? false,
              }
            })
            .toSorted((a, b) => (b.pushedAt ?? '').localeCompare(a.pushedAt ?? '')),
        ),
      ),
    reach: () => Effect.andThen(called('reach'), () => Effect.succeed(reach)),
    owners: () => Effect.andThen(called('owners'), () => Effect.succeed(owners)),
    // As a host: in one of its owners alone, and never over one of that path already, whatever the case.
    createRepository: (asked) =>
      Effect.andThen(called('createRepository'), () => {
        if (!owners.some((owner) => owner.id === asked.owner.id && owner.kind === asked.owner.kind))
          return Effect.fail(
            new ConnectorFailed({
              product,
              reason: 'forbidden',
              status: 403,
              message: `The account may not make a repository in ${asked.owner.name}`,
            }),
          )
        const path = [asked.owner.id, asked.name]
        if (repositories.has(path.join('/').toLowerCase()))
          return Effect.fail(
            new ConnectorFailed({ product, reason: 'rejected', status: 422, message: 'name already exists on this account' }),
          )
        made.push(asked)
        return Effect.succeed(
          service.addRepository(path, 'main', {
            private: asked.private,
            ...(asked.description === undefined || asked.description === '' ? {} : { description: asked.description }),
          }),
        )
      }),
    issue: (ref) =>
      Effect.andThen(called('issue'), () => {
        // A key in any case, as Linear's adapter takes one.
        const found = issues.get(/^[A-Z][A-Z0-9]*-\d+$/i.test(ref) ? ref.toUpperCase() : ref)
        return found === undefined ? Effect.fail(missing(`issue ${ref}`)) : Effect.succeed(found)
      }),
    mine: (mineOptions = {}) =>
      Effect.andThen(called('mine'), () =>
        Effect.succeed(
          [...issues.values()]
            .filter(
              (issue) => assigned.has(issue.ref) && (mineOptions.container === undefined || issue.container === mineOptions.container),
            )
            .slice(0, mineOptions.limit ?? 50),
        ),
      ),
    comment: (issue, body) =>
      Effect.andThen(called('comment'), () => {
        issueComments.set(issue.ref, [...(issueComments.get(issue.ref) ?? []), body])
        return Effect.void
      }),
    link: (issue, link) =>
      Effect.andThen(called('link'), () => {
        links.set(issue.ref, [...(links.get(issue.ref) ?? []), link])
        return Effect.void
      }),
    // Into In Progress from where the tracker has it, as Linear's adapter moves one.
    start: (issue) =>
      Effect.andThen(called('start'), () => {
        const found = issues.get(issue.ref) ?? issue
        if (!unstarted(found.status.category)) return Effect.succeed(leftAsItIs(found))
        const status: Issue['status'] = { name: 'In Progress', category: 'started' }
        issues.set(found.ref, { ...found, status, updatedAt: now() })
        return Effect.succeed({ moved: true, status })
      }),
    containers: () => Effect.andThen(called('containers'), () => Effect.succeed(filable())),
    choices: (issue, field) => Effect.andThen(called('choices'), () => choicesOf(field, statusesOf(issue))),
    choicesIn: (id, field) =>
      Effect.andThen(called('choicesIn'), () =>
        filable().some((candidate) => candidate.id === id)
          ? choicesOf(field, repositories.has(id.toLowerCase()) ? OPEN_CLOSED : STATUSES)
          : Effect.fail(missing(`container ${id}`)),
      ),
    update: (issue, wanted) =>
      Effect.andThen(called('update'), () => {
        const refused = unchangeable(capabilitiesHere, wanted)
        if (refused !== undefined) return Effect.fail(cantChange(product, refused, 'the fake has no such field'))
        const found = issues.get(issue.ref)
        if (found === undefined) return Effect.fail(missing(`issue ${issue.ref}`))
        const after = changed(found, wanted)
        if (after === undefined) return Effect.fail(new ConnectorFailed({ product, reason: 'rejected', message: 'No such status' }))
        issues.set(found.ref, after)
        issueChanges.push({ ref: found.ref, change: wanted })
        return Effect.succeed(after)
      }),
    create: (id, draft) =>
      Effect.andThen(called('create'), () => {
        const container = filable().find((candidate) => candidate.id === id)
        if (container === undefined) return Effect.fail(missing(`container ${id}`))
        // As an adapter files only what it sets as it files: the rest is `update`'s, right after.
        const beyond = Object.keys(draft.fields ?? {}).find((field) => !createsHere.includes(field as IssueField))
        if (beyond !== undefined)
          return Effect.fail(new ConnectorFailed({ product, reason: 'rejected', message: `The fake files no ${beyond}` }))
        // A repository's issues are numbered `owner/repo#1`, a team's by its key (MER-1).
        const refOf = (number: number) =>
          repositories.has(id.toLowerCase()) || container.key === null ? `${id}#${number}` : `${container.key}-${number}`
        let number = 1
        while (issues.has(refOf(number))) number += 1
        const ref = refOf(number)
        const added: Issue = {
          ...service.addIssue({ ref, title: draft.title, body: draft.body, assigned: false }),
          labels: [...draft.labels],
          container: container.name,
          // A priority where it takes them, as the adapters do; none without.
          priority:
            draft.priority === undefined || !changesHere.includes('priority')
              ? null
              : { level: draft.priority, name: draft.priority === 'none' ? 'No priority' : draft.priority },
        }
        const filed = changed(added, draft.fields ?? {}) ?? added
        issues.set(ref, filed)
        created.push(filed)
        return Effect.succeed(filed)
      }),
    // Every filter as the model means it, a page at a time; one its product can't narrow by refused, as the adapter would be never asked it.
    find: (query) =>
      Effect.andThen(called('find'), () => {
        const refused = unfindable(capabilitiesHere, query)
        if (refused.length > 0) return Effect.fail(cantFind(product, `The fake finds no issues by ${refused.join(', ')}`))
        const within = query.container === undefined ? undefined : filable().find((one) => one.id === query.container)
        return Effect.succeed(
          pageAt(
            [...issues.values()].filter(
              (issue) =>
                issueMatches(issue, query, me) &&
                (within === undefined || issue.container === within.name || issue.container === within.key),
            ),
            query,
          ),
        )
      }),
    comments: (issue, limit) =>
      Effect.andThen(called('comments'), () =>
        Effect.succeed(
          (issueComments.get(issue.ref) ?? []).slice(-limit).map((body): IssueComment => ({ author: me, body, at: issue.updatedAt })),
        ),
      ),
    access: (input) =>
      called('access').pipe(
        Effect.map(() => {
          const unseen = input.repositories.filter((path) => !repositories.has(path.join('/').toLowerCase())).map((path) => path.join('/'))
          const host =
            product !== 'linear' && product !== 'jira_cloud' && product !== 'jira_dc' && product !== 'trello' && product !== 'clickup'
          const lines: ReadonlyArray<AccessLine> = [
            line('account', 'ok', { fact: account.login }),
            ...(input.repositories.length === 0
              ? []
              : [
                  unseen.length === 0
                    ? line('reach', 'ok', { fact: [...new Set(input.repositories.map((path) => path[0] ?? ''))].join(', ') })
                    : line('reach', 'no', { reason: { kind: 'unseen', names: unseen, url: null } }),
                ]),
            ...(host
              ? (['push', 'changes', 'checks', 'issues'] as const).map((need) => line(need, 'ok'))
              : (['read', 'comment', 'move'] as const).map((need) => line(need, 'ok'))),
          ]
          return { account, lines, expiresAt: null, scopes: null }
        }),
        Effect.catch((error) =>
          Effect.succeed({
            account: null,
            lines: [
              line('account', 'no', {
                reason: error.reason === 'unauthorized' ? { kind: 'refused' } : { kind: 'failed', message: error.message },
              }),
            ],
            expiresAt: null,
            scopes: null,
          }),
        ),
      ),

    addRepository: (path, defaultBranch = 'main', listed = {}) => {
      const repository: Repository = {
        id: `repo-${repositories.size + 1}`,
        path: [...path],
        defaultBranch,
        webUrl: `${options.webUrl ?? `https://${product === 'gitlab' ? 'gitlab.com' : 'github.com'}`}/${path.join('/')}`,
        canPush: true,
        merges: ['squash', 'merge'],
      }
      repositories.set(path.join('/').toLowerCase(), repository)
      listings.set(path.join('/').toLowerCase(), {
        description: listed.description ?? null,
        private: listed.private ?? false,
        pushedAt: listed.pushedAt ?? null,
        archived: listed.archived ?? false,
      })
      return repository
    },
    setOwners: (set) => void (owners = [...set]),
    limitReach: (limited) => void (reach = { limited }),
    get repositoriesMade() {
      return [...made]
    },
    letPush: (path, can) => {
      const key = path.join('/').toLowerCase()
      const found = repositories.get(key)
      if (found !== undefined) repositories.set(key, { ...found, canPush: can })
    },
    forkFrom: (path, parent, more = {}) => {
      const key = path.join('/').toLowerCase()
      const found = repositories.get(key)
      if (found === undefined) return
      const said =
        parent === null
          ? null
          : {
              path: [...parent],
              ...(more.addresses === undefined ? {} : { addresses: [...more.addresses] }),
              ...(more.source === undefined ? {} : { source: { path: [...more.source] } }),
            }
      repositories.set(key, { ...found, parent: said })
    },
    clockAt: (iso) => {
      tick = Math.floor((Date.parse(iso) - START) / 1000)
    },
    addIssue: (input) => {
      const added = now()
      const container = input.ref.includes('#') ? (input.ref.split('#')[0] ?? null) : (input.ref.split('-')[0] ?? null)
      const issue: Issue = {
        id: `issue-${nextId()}`,
        ref: input.ref,
        key: input.key ?? (input.ref.includes('#') ? `#${input.ref.split('#')[1]}` : input.ref),
        title: input.title,
        body: input.body ?? '',
        url: input.ref.includes('#')
          ? `https://github.com/${input.ref.replace('#', '/issues/')}`
          : `https://linear.app/fake/issue/${input.ref}/${input.title.toLowerCase().replace(/[^a-z0-9]+/g, '-')}`,
        status: input.status ?? { name: 'Todo', category: 'todo' },
        priority: input.ref.includes('#') ? null : { level: 'high', name: 'High' },
        assignees: input.assigned === false ? [] : [me],
        labels: [],
        container,
        updatedAt: added,
        createdAt: added,
        ...input.with,
      }
      issues.set(input.ref, issue)
      if (issue.assignees.some((person) => person.id === me.id)) assigned.add(input.ref)
      return issue
    },
    addContainer: (input) => {
      const container: Container = { id: input.id, key: input.key ?? null, name: input.name }
      containers.set(container.id, container)
      return container
    },
    commentAs: (number, author, body, commentOptions = {}) => {
      const id = nextId()
      const comment: Comment = {
        id,
        author: person(author, commentOptions.bot === true),
        member: commentOptions.member ?? true,
        body,
        at: now(),
        url: `${changeNumbered(number).url}#comment-${id}`,
        threadId: commentOptions.path === undefined ? null : id,
        path: commentOptions.path ?? null,
        line: commentOptions.line ?? null,
      }
      comments.set(number, [...(comments.get(number) ?? []), comment])
      return comment
    },
    reviewAs: (number, author, verdict, body = '', reviewOptions = {}) => {
      const review: Review = {
        id: nextId(),
        author: person(author, reviewOptions.bot === true),
        member: reviewOptions.member ?? true,
        verdict,
        body,
        at: now(),
        url: null,
      }
      reviews.set(number, [...(reviews.get(number) ?? []), review])
      return review
    },
    setChecks: (number, list) => {
      seePushes()
      update(number, { headSha: `head-${number}` })
      // At what is pushed already, which is no push after these.
      seePushes()
      checks.set(
        number,
        list.map((check, index) => {
          const id = `check-${number}-${index}`
          logs.set(id, check.log ?? null)
          return { id, name: check.name, state: check.state, url: check.url ?? null, summary: null }
        }),
      )
    },
    checksAt: (sha, state) => void standing.set(sha, state),
    conflict: (number, yes) => {
      if (yes === undefined) conflicting.delete(number)
      else conflicting.set(number, yes)
    },
    decide: (number, decision) => {
      if (decision === undefined) decided.delete(number)
      else decided.set(number, decision)
    },
    mergeByHand: (number) => land(number),
    close: (number) => update(number, { state: 'closed' }),
    touch: (number) => update(number, {}),
    reopen: (number) => update(number, { state: 'open' }),
    readyByHand: (number) => update(number, { draft: false }),
    draftByHand: (number) => update(number, { draft: true }),
    lagReads: () => void (lagged = [...changes]),
    catchUp: () => void (lagged = null),
    landLater: () => void (landsLater = true),
    readBackLater: () => void (readsBackLater = true),
    mergeQueue: () => void (queues = true),
    requires: (checks) => void Object.assign(service, { mergeRules: ruled(() => ({ requiredChecks: checks, needs: [] })) }),
    protect: (branch) => void guarded.add(branch),
    enqueueByHand: (number) => {
      inQueue.add(number)
      leftQueue.delete(number)
      queueShas.delete(number)
    },
    queueCommit: (number, sha, unconfirmed) => {
      queueShas.set(number, sha)
      if (unconfirmed === true) unconfirmedQueue.add(number)
      else unconfirmedQueue.delete(number)
    },
    dequeue: (number, why) => {
      inQueue.delete(number)
      autoMerging.delete(number)
      leftQueue.set(number, why)
    },
    writeTo: (branch, path) => {
      const head = `other-${(writes += 1)}`
      historyOf(repositoryAt(path).id, branch).push(head)
      return head
    },
    branchHeadOf: (branch, path) => historyOf(repositoryAt(path).id, branch).at(-1) ?? `${branch}-0`,
    pushTo: (number, pushed) => {
      seePushes()
      const head = pushed ?? `${changeNumbered(number).headSha ?? 'head'}+push-${(writes += 1)}`
      update(number, { headSha: head })
      return head
    },
    madeAs: (sha, author, made = {}) => void makers.set(sha, person(author, made.bot === true)),
    get merged() {
      return [...mergesAsked]
    },
    get updated() {
      return [...updates]
    },
    hold: (method) => void held.add(method),
    letGo: () => held.clear(),
    isHeld: (method) => held.has(method),
    failNext: (method, reason, retryAt, status, said) =>
      void failures.set(method, {
        reason,
        after: said?.after ?? 0,
        ...(said?.message === undefined ? {} : { message: said.message }),
        ...(retryAt === undefined ? {} : { retryAt }),
        ...(status === undefined ? {} : { status }),
        ...(said?.undone === undefined ? {} : { undone: said.undone }),
      }),
    loseAnswer: (method) => void lostAnswers.add(method),
    get reruns() {
      return reran
    },
    get changes() {
      return [...changes]
    },
    get created() {
      return [...created]
    },
    get issueChanges() {
      return [...issueChanges]
    },
    commentsOn: (number) => comments.get(number) ?? [],
    get uploads() {
      return uploaded
    },
    deleteComment: (number, id) => {
      comments.set(
        number,
        (comments.get(number) ?? []).filter((comment) => comment.id !== id),
      )
    },
    issueComments: (ref) => issueComments.get(ref) ?? [],
    linksOn: (ref) => links.get(ref) ?? [],
    forkOf: (number) => forks.get(number) ?? null,
    loseFork: (number) => {
      forks.set(number, '')
    },
    addPullRequest: (input) => {
      const repository = repositories.get(input.path.join('/').toLowerCase())
      if (repository === undefined) throw new Error(`No repository ${input.path.join('/')}`)
      const number = changes.length + 1
      const opened: ChangeRequest = {
        id: `change-${number}`,
        number,
        title: input.title,
        body: input.body ?? '',
        url: `${repository.webUrl}/pull/${number}`,
        state: input.state ?? 'open',
        draft: input.draft ?? false,
        source: input.source ?? `${input.author}/change-${number}`,
        target: input.target ?? repository.defaultBranch,
        headSha: input.headSha ?? `head-${number}`,
        author: person(input.author),
        additions: input.additions ?? 58,
        deletions: input.deletions ?? 20,
        changedFiles: input.changedFiles ?? 4,
        updatedAt: now(),
      }
      changes.push(opened)
      repositoryOf.set(number, repository.id)
      upTo.set(number, historyOf(repository.id, opened.target).at(-1) ?? '')
      if (input.fork !== undefined) forks.set(number, input.fork.join('/'))
      if (input.member === false) outsiders.add(number)
      if (input.baseSha !== undefined) bases.set(number, input.baseSha)
      if (input.reviewers !== undefined) asked.set(number, input.reviewers)
      return opened
    },
    fallBehind: (number, conflicts = []) => {
      changeNumbered(number)
      behind.set(number, { commits: (behind.get(number)?.commits ?? 0) + 1, conflicts })
    },
    pushByHand: (number) => update(number, { headSha: `${changeNumbered(number).headSha ?? 'head'}-pushed` }),
    editByHand: (number, set) => update(number, set),
    allowForkPush: (number, allow = true) => {
      if (allow) pushable.add(number)
      else pushable.delete(number)
    },
    get branchesUpdated() {
      return [...updated]
    },
    get reviewsPosted() {
      return [...posted]
    },
    get branchesDeleted() {
      return [...deleted]
    },
    calls,
  }
  return service
}
