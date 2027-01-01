import { Effect, Schema } from 'effect'

import { type Access, type AccessLine, type AccessReason, line } from '../../checks/access'
import { type AdapterOptions, authorizationOf } from '../../credentials/credential'
import { updateInCopy } from '../branchUpdate'
import { ConnectorFailed, nothingDone, onceDone } from '../../http/errors'
import { tail } from '../github/github'
import { CloudParticipants, CloudRestrictions, cloudRulesOf } from './bitbucketRules'
import { makeHttp, paged, withoutTrailingSlashes } from '../../http/http'
import { makeBitbucketCloudReleases } from './bitbucketCloudReleases'
import { postHostReview } from '../hostReviews'
import { authorAsCommitted, authorFrom, botName, mentioned } from '../mentions'
import type {
  Account,
  Activity,
  ChangeList,
  ChangeQuery,
  ChangeRequest,
  Check,
  CheckState,
  CodeHost,
  Comment,
  Hosting,
  ListedChange,
  ListedRepository,
  MergeHow,
  MergeMethod,
  Person,
  Repository,
  Review,
  Verdict,
} from '../../model/model'
import { answerOf, branchPath, lacking, noReopen, plainPage, stillOpen } from '../../model/model'
import {
  type Answer,
  answered,
  failedOf,
  limited,
  probe,
  type Reached,
  reachLine,
  readAs,
  refusalOf,
  seenOf,
  stopped,
  troubled,
  UNREADABLE,
  UNSAID,
} from '../../checks/probe'

/*
 * Bitbucket Cloud: a code host of pull requests over its REST API
 * (`api.bitbucket.org/2.0`), signed in with an Atlassian API token and the
 * account's email. A repository is `workspace/repo`. Its checks are the
 * head's commit statuses, Pipelines' among them, whose steps keep logs.
 * Every comment can be replied to, so each starts a thread. Bitbucket has
 * no issues here: Jira is a tracker of its own.
 */

const timeOf = (at: string) => new Date(at.replace(/(\.\d{3})\d+/, '$1'))

/** A time as the model keeps it: Bitbucket's carry microseconds and an offset. */
export const iso = (at: string): string => timeOf(at).toISOString()

/** A time of an answer that is kept or compared: one that is no time makes it an answer that can't be read. */
const Moment = Schema.String.check(
  Schema.makeFilter((at: string) => (Number.isNaN(timeOf(at).getTime()) ? 'Invalid time value' : undefined)),
)

const User = Schema.Struct({
  uuid: Schema.optional(Schema.String),
  display_name: Schema.optional(Schema.NullOr(Schema.String)),
  // An app's user, such as a bot, has none.
  nickname: Schema.optional(Schema.NullOr(Schema.String)),
  type: Schema.optional(Schema.String),
})
type User = typeof User.Type

/** A commit as Bitbucket reads one: its author as git names them, and the account it links them to, where it does. */
const CommitAnswer = Schema.Struct({
  author: Schema.Struct({ raw: Schema.optional(Schema.String), user: Schema.optional(Schema.NullOr(User)) }),
})

const RepositoryAnswer = Schema.Struct({
  uuid: Schema.String,
  full_name: Schema.String,
  name: Schema.String,
  // An empty repository has no main branch yet.
  mainbranch: Schema.optional(Schema.NullOr(Schema.Struct({ name: Schema.String }))),
  links: Schema.Struct({ html: Schema.Struct({ href: Schema.String }) }),
  // The repository it was forked from, given only for a fork.
  parent: Schema.optional(Schema.NullOr(Schema.Struct({ full_name: Schema.String }))),
})

/** A repository the account can reach, as a list of them says it, for choosing one to clone. Bitbucket archives none. */
const ReachedRepository = Schema.Struct({
  full_name: Schema.String,
  description: Schema.optional(Schema.NullOr(Schema.String)),
  is_private: Schema.Boolean,
  updated_on: Schema.optional(Schema.NullOr(Schema.String)),
  links: Schema.Struct({ html: Schema.Struct({ href: Schema.String }) }),
})

/** A workspace the account is a member of: its own, or a team's. */
const WorkspaceAccess = Schema.Struct({ workspace: Schema.Struct({ slug: Schema.String, name: Schema.String }) })

/**
 * The slug Bitbucket makes a repository's name into, as its own form does:
 * lower case, each run of anything but letters, digits, `.`, `_` and `-`
 * one dash, and none at either end. Bitbucket takes the slug in the address
 * it is made at, so it is made here.
 */
export const slugOf = (name: string): string => {
  const dashed = name
    .toLowerCase()
    .replace(/[^a-z0-9._-]+/g, '-')
    .replace(/-{2,}/g, '-')
  let start = 0
  let end = dashed.length
  while (start < end && dashed[start] === '-') start++
  while (end > start && dashed[end - 1] === '-') end--
  return dashed.slice(start, end)
}

const Permissions = Schema.Struct({
  values: Schema.Array(Schema.Struct({ permission: Schema.String, repository: Schema.Struct({ full_name: Schema.String }) })),
})

const Strategies = Schema.Struct({
  merge_strategies: Schema.optional(Schema.Array(Schema.String)),
  // The one the repository's admins chose.
  default_merge_strategy: Schema.optional(Schema.NullOr(Schema.String)),
})

const PullAnswer = Schema.Struct({
  merge_commit: Schema.optional(Schema.NullOr(Schema.Struct({ hash: Schema.String }))),
  id: Schema.Number,
  title: Schema.String,
  description: Schema.optional(Schema.NullOr(Schema.String)),
  state: Schema.String,
  draft: Schema.optional(Schema.Boolean),
  source: Schema.Struct({
    branch: Schema.Struct({ name: Schema.String }),
    // The head, by its first twelve characters, which git and Bitbucket both take.
    commit: Schema.optional(Schema.NullOr(Schema.Struct({ hash: Schema.String }))),
    // The repository the branch is on: a fork's, for a branch from one; null where the fork is gone.
    repository: Schema.optional(Schema.NullOr(Schema.Struct({ full_name: Schema.String }))),
  }),
  destination: Schema.Struct({
    branch: Schema.Struct({ name: Schema.String }),
    commit: Schema.optional(Schema.Struct({ hash: Schema.String })),
  }),
  author: Schema.optional(Schema.NullOr(User)),
  reviewers: Schema.optional(Schema.Array(User)),
  // Who took part, and how each left it: given in a list only when asked for.
  participants: Schema.optional(
    Schema.Array(Schema.Struct({ approved: Schema.optional(Schema.Boolean), state: Schema.optional(Schema.NullOr(Schema.String)) })),
  ),
  close_source_branch: Schema.optional(Schema.Boolean),
  links: Schema.Struct({ html: Schema.Struct({ href: Schema.String }) }),
  updated_on: Moment,
})
type PullAnswer = typeof PullAnswer.Type

const Statuses = Schema.Struct({
  values: Schema.Array(
    Schema.Struct({
      key: Schema.String,
      name: Schema.optional(Schema.NullOr(Schema.String)),
      state: Schema.String,
      url: Schema.optional(Schema.NullOr(Schema.String)),
      description: Schema.optional(Schema.NullOr(Schema.String)),
    }),
  ),
})

/** A pipeline's target: where it ran (a branch, or a pull request's), at which commit, sent back as it is to run it again. */
const PipelineAnswer = Schema.Struct({
  target: Schema.Record(Schema.String, Schema.Unknown),
})

const Steps = Schema.Struct({
  values: Schema.Array(
    Schema.Struct({
      uuid: Schema.String,
      state: Schema.optional(
        Schema.NullOr(Schema.Struct({ result: Schema.optional(Schema.NullOr(Schema.Struct({ name: Schema.String }))) })),
      ),
    }),
  ),
})

const CommentAnswer = Schema.Struct({
  id: Schema.Number,
  content: Schema.Struct({ raw: Schema.optional(Schema.NullOr(Schema.String)) }),
  user: Schema.optional(Schema.NullOr(User)),
  updated_on: Moment,
  deleted: Schema.optional(Schema.Boolean),
  // A comment of a review not yet published, which only its author sees.
  pending: Schema.optional(Schema.Boolean),
  parent: Schema.optional(Schema.NullOr(Schema.Struct({ id: Schema.Number }))),
  inline: Schema.optional(
    Schema.NullOr(
      Schema.Struct({
        path: Schema.String,
        to: Schema.optional(Schema.NullOr(Schema.Number)),
        from: Schema.optional(Schema.NullOr(Schema.Number)),
      }),
    ),
  ),
  links: Schema.optional(Schema.Struct({ html: Schema.optional(Schema.Struct({ href: Schema.String })) })),
})
type CommentAnswer = typeof CommentAnswer.Type

const Said = Schema.Struct({ date: Moment, user: Schema.optional(Schema.NullOr(User)) })

/** An entry of a pull request's activity: an update, a comment, an approval or changes requested, newest first. */
const ActivityAnswer = Schema.Struct({
  approval: Schema.optional(Said),
  changes_requested: Schema.optional(Said),
  update: Schema.optional(Schema.Struct({ date: Moment })),
  comment: Schema.optional(Schema.Struct({ created_on: Moment })),
})
type ActivityAnswer = typeof ActivityAnswer.Type

/** A merge queue set on a branch, and whether it takes pull requests: ACTIVE and PAUSED (which holds landing) do; DRAINING and SUSPENDED refuse them, INACTIVE needs none. */
const SHUT = new Set(['INACTIVE', 'DRAINING', 'SUSPENDED'])
const MergeQueues = Schema.Struct({ values: Schema.Array(Schema.Struct({ uuid: Schema.String, state: Schema.String })) })
/** A pull request in a queue, as it stands there: REMOVING once it is being taken out. */
const Queued = Schema.Struct({ status: Schema.optional(Schema.String) })

/** A file the pull request changes, and by how many lines. */
const Diffstat = Schema.Struct({ lines_added: Schema.optional(Schema.Number), lines_removed: Schema.optional(Schema.Number) })

const Page = <A>(item: Schema.Codec<A, unknown>) =>
  Schema.Struct({ values: Schema.Array(item), next: Schema.optional(Schema.NullOr(Schema.String)) })

/** How many pages of a hundred comments, fifty entries of activity, or five hundred files of a diff are read. */
const PAGES = 10

/** Bitbucket's strategies, in the order Althar prefers them, and the way each merges. */
const STRATEGIES: ReadonlyArray<readonly [string, MergeMethod]> = [
  ['squash', 'squash'],
  ['squash_fast_forward', 'squash'],
  ['merge_commit', 'merge'],
  // Rebased, then a merge commit: still a merge commit on the target.
  ['rebase_merge', 'merge'],
  ['rebase_fast_forward', 'rebase'],
  ['fast_forward', 'rebase'],
]

/** How a branch lets pull requests into it be merged: the way its repository chose first, then in the order Althar prefers. */
export const mergesOf = (strategies: ReadonlyArray<string>, chosen?: string | null): ReadonlyArray<MergeMethod> => [
  ...new Set(
    [
      ...STRATEGIES.filter(([strategy]) => strategy === chosen && strategies.includes(strategy)),
      ...STRATEGIES.filter(([strategy]) => strategies.includes(strategy)),
    ].map(([, method]) => method),
  ),
]

/** The strategy Althar merges with: the one the repository chose, or else the first Althar prefers that the branch allows. */
export const strategyOf = (strategies: ReadonlyArray<string>, chosen?: string | null): string | undefined =>
  chosen != null && strategies.includes(chosen) ? chosen : STRATEGIES.find(([strategy]) => strategies.includes(strategy))?.[0]

/** A commit status's state; anything Bitbucket adds later is neither a pass nor a failure. */
export const statusState = (state: string): CheckState => {
  switch (state) {
    case 'SUCCESSFUL':
      return 'passed'
    case 'FAILED':
      return 'failed'
    case 'INPROGRESS':
      return 'running'
    case 'STOPPED':
      return 'cancelled'
    default:
      return 'neutral'
  }
}

/** Whether two names for a commit are one: Bitbucket gives twelve characters, git forty. */
const sameCommit = (a: string, b: string) => a.startsWith(b) || b.startsWith(a)

/** A string in Bitbucket's query language. */
const quoted = (text: string) => `"${text.replaceAll('\\', '\\\\').replaceAll('"', '\\"')}"`

const personOf = (user: User | null | undefined): Person =>
  user == null
    ? { id: 'ghost', login: 'ghost', name: null, bot: false }
    : {
        id: user.uuid ?? 'ghost',
        login: user.nickname ?? user.display_name ?? user.uuid ?? 'ghost',
        name: user.display_name ?? null,
        bot: user.type === 'app_user',
      }

/** What a pull request changes, from its diff's stat. */
interface Size {
  readonly additions: number
  readonly deletions: number
  readonly changedFiles: number
}

const changeOf = (repository: Repository, pull: PullAnswer, size: Size | null = null): ChangeRequest => ({
  // Numbers are only the repository's own, so the repository names it too.
  id: `${repository.id}:${pull.id}`,
  number: pull.id,
  title: pull.title,
  body: pull.description ?? '',
  url: pull.links.html.href,
  // Declined, or superseded by another, is closed.
  state: pull.state === 'MERGED' ? 'merged' : pull.state === 'OPEN' ? 'open' : 'closed',
  draft: pull.draft === true,
  source: pull.source.branch.name,
  target: pull.destination.branch.name,
  headSha: pull.source.commit?.hash ?? null,
  ...(pull.state === 'MERGED' && pull.merge_commit != null ? { mergeCommit: pull.merge_commit.hash } : {}),
  author: pull.author == null ? null : personOf(pull.author),
  // Bitbucket counts lines only file by file, in the diff's stat, which only reading one pull request asks for.
  additions: size?.additions ?? null,
  deletions: size?.deletions ?? null,
  changedFiles: size?.changedFiles ?? null,
  updatedAt: iso(pull.updated_on),
  // Where its branch is: the repository's own, a fork's, or a fork that is gone.
  ...(pull.source.repository === undefined
    ? {}
    : {
        headRepository:
          pull.source.repository === null
            ? []
            : pull.source.repository.full_name.toLowerCase() === repository.path.join('/').toLowerCase()
              ? null
              : pull.source.repository.full_name.split('/'),
      }),
})

/** Bitbucket's states for each a list can ask for: a declined pull request, or one superseded by another, is closed. */
const LISTED_STATES = {
  open: ['OPEN'],
  closed: ['DECLINED', 'SUPERSEDED'],
  merged: ['MERGED'],
  all: ['OPEN', 'MERGED', 'DECLINED', 'SUPERSEDED'],
} as const

/** How many pull requests a page of Bitbucket's list holds, at most. */
const LISTED_PAGE = 50

/** A pull request as a list gives it: where its participants left it, and no word of its checks, which a list doesn't say. */
const listedOf = (repository: Repository, pull: PullAnswer): ListedChange => {
  const said = pull.participants ?? []
  return {
    ...changeOf(repository, pull),
    // Never read from a list: what it says is read with the pull request.
    body: '',
    forkOwner: null,
    reviewDecision: said.some((one) => one.state === 'changes_requested')
      ? 'changes_requested'
      : said.some((one) => one.approved === true || one.state === 'approved')
        ? 'approved'
        : null,
    checks: null,
  }
}

/** Where a commit status points at a Pipelines run of this repository: its build number. */
const pipelineOf = (repository: Repository, url: string | null | undefined) => {
  const home = withoutTrailingSlashes(repository.webUrl).toLowerCase()
  if (url == null || !url.toLowerCase().startsWith(`${home}/`)) return undefined
  return /^\/(?:pipelines\/results|addon\/pipelines\/home#!\/results)\/(\d+)/.exec(url.slice(home.length))?.[1]
}

/**
 * What Bitbucket Cloud does its own way as a code host: no ref kept for a
 * pull request's head, which is its branch's, no head to hold a merge to, and
 * a pipeline run again whole; and its calls past the model, by REST. Its
 * reviewers are people by their UUIDs, which it replaces as a list.
 */
export const BITBUCKET_CLOUD_HOSTING: Hosting = {
  service: 'Bitbucket',
  cli: null,
  // At least 1,000 an hour.
  allowance: { hourly: 1_000, perMinute: false },
  changeRef: () => null,
  refsKept: false,
  scm: false,
  page: plainPage,
  teams: false,
  branchChecks: true,
  ownVerdicts: true,
  themedPictures: false,
  mergesAtHead: false,
  autoMergesAtHead: false,
  rerunsWhole: true,
  gitSignIn: null,
  // A user is mentioned by their nickname, as typed; one picked from Bitbucket's list is by an account id, which isn't read.
  mentions: (body, login) => mentioned(body, login),
  // None it knows: a bot that pushed to the pull request is one all the same.
  codingAgents: [],
  says: {
    queueButton: 'Add to merge queue',
    notRerun: 'only a Bitbucket pipeline runs again from Althar, and it isn’t one',
    tokenWrites: null,
  },
  calls: {
    change: (repository, number) => `/repositories/${repository.path.map(encodeURIComponent).join('/')}/pullrequests/${number}`,
    reviewers: (api, at, reviewers) =>
      Effect.gen(function* () {
        const now = yield* api.request({ path: at })
        const current = yield* answerOf(
          'bitbucket_cloud',
          Schema.Struct({ reviewers: Schema.Array(Schema.Struct({ uuid: Schema.String })) }),
          now.body,
        )
        return {
          method: 'PUT',
          path: at,
          body: { reviewers: [...new Set([...current.reviewers.map((one) => one.uuid), ...reviewers])].map((uuid) => ({ uuid })) },
        }
      }),
    // A comment, resolved by its own endpoint, and opened again by deleting what resolved it.
    resolve: (_api, at, _url, thread, resolved) =>
      Effect.succeed({ method: resolved ? 'POST' : 'DELETE', path: `${at}/comments/${encodeURIComponent(thread)}/resolve`, body: {} }),
    draft: (_api, at) => Effect.succeed({ method: 'PUT', path: at, body: { draft: true } }),
  },
}

export const makeBitbucketCloud = (options: AdapterOptions): CodeHost => {
  const product = 'bitbucket_cloud' as const
  const api = withoutTrailingSlashes(options.apiUrl)
  const web = withoutTrailingSlashes(options.webUrl)
  const http = makeHttp({ product, fetch: options.fetch, authorization: Effect.map(options.credential, authorizationOf) })
  const repo = (path: ReadonlyArray<string>) => `${api}/repositories/${path.map(encodeURIComponent).join('/')}`
  const pull = (repository: Repository, number: number) => `${repo(repository.path)}/pullrequests/${number}`
  const branchOf = (repository: Repository | ReadonlyArray<string>, name: string) =>
    `${repo('path' in repository ? repository.path : repository)}/refs/branches/${name.split('/').map(encodeURIComponent).join('/')}`

  const noAutoMerge = new ConnectorFailed({ product, reason: 'rejected', message: 'Bitbucket Cloud has no auto-merge' })
  const noQueue = new ConnectorFailed({ product, reason: 'rejected', message: 'The branch has no merge queue taking pull requests' })
  /**
   * The merge queue taking pull requests on a branch, by its id: none where it
   * has none, or the workspace hasn't the feature or won't say (as GitHub's).
   */
  const queueOn = (repository: Repository, branch: string) =>
    http.json(MergeQueues, 'GET', `${repo(repository.path)}/merge-queues?target_branch=${encodeURIComponent(branch)}`).pipe(
      Effect.map((answer) => answer.values.find((queue) => !SHUT.has(queue.state))?.uuid ?? null),
      Effect.catchIf(
        (error) => error.reason === 'not_found' || error.reason === 'forbidden',
        () => Effect.succeed(null),
      ),
    )
  /**
   * Bitbucket's merge, at the head Althar last saw: it takes no head, so the
   * head is checked first. On a branch whose queue takes pull requests, it
   * puts it in instead.
   */
  const postMerge = (repository: Repository, change: ChangeRequest, how?: MergeHow) =>
    Effect.gen(function* () {
      const now = yield* nothingDone(http.json(PullAnswer, 'GET', pull(repository, change.number)))
      const head = now.source.commit?.hash ?? null
      // Bitbucket merges whatever the branch holds, so the head Althar last saw is checked first; a push since is a 409, as GitHub's.
      if (change.headSha !== null && head !== null && !sameCommit(head, change.headSha))
        return yield* new ConnectorFailed({
          product,
          reason: 'rejected',
          status: 409,
          message: `The pull request moved on to ${head} since ${change.headSha.slice(0, 12)} was seen`,
        })
      const branch = yield* nothingDone(http.cached(Strategies, branchOf(repository, now.destination.branch.name)))
      const allowed = branch.merge_strategies ?? []
      // The way asked for, where the branch allows one of its strategies; else the one the repository chose.
      const strategy =
        how?.method === undefined
          ? strategyOf(allowed, branch.default_merge_strategy)
          : (STRATEGIES.find(([one, method]) => method === how.method && allowed.includes(one))?.[0] ??
            strategyOf(allowed, branch.default_merge_strategy))
      // Refused, Bitbucket says why: a merge check, a conflict, a draft. One that takes long answers 202 and lands later.
      yield* http.json(
        Schema.Unknown,
        'POST',
        `${pull(repository, change.number)}/merge`,
        strategy === undefined ? {} : { merge_strategy: strategy },
      )
    })
  const inQueue = (repository: Repository, queue: string, number: number) =>
    http.json(Queued, 'GET', `${repo(repository.path)}/merge-queues/${encodeURIComponent(queue)}/queue/${number}`).pipe(
      Effect.map((answer) => answer.status !== 'REMOVING'),
      Effect.catchIf(
        (error) => error.reason === 'not_found',
        () => Effect.succeed(false),
      ),
    )

  /** A pull request as read, with its size, file by file. */
  const readChange = (repository: Repository, number: number, answer: PullAnswer) =>
    Effect.gen(function* () {
      // Its size, file by file; a diff Bitbucket won't count in time leaves it unsaid, not the pull request unread.
      const files = yield* all(Diffstat, `${pull(repository, number)}/diffstat`).pipe(Effect.orElseSucceed(() => null))
      const size =
        files === null
          ? null
          : {
              additions: files.reduce((sum, file) => sum + (file.lines_added ?? 0), 0),
              deletions: files.reduce((sum, file) => sum + (file.lines_removed ?? 0), 0),
              changedFiles: files.length,
            }
      return changeOf(repository, answer, size)
    })

  const account: Effect.Effect<Account, ConnectorFailed> = Effect.map(http.json(User, 'GET', `${api}/user`), (user) => {
    const { id, login, name } = personOf(user)
    return { id, login, name }
  })

  /** A next page's address, only where it is still Bitbucket's API: the credential goes with it. */
  const onApi = (next: string | null | undefined) => (next != null && next.startsWith(`${api}/`) ? next : null)

  /** Every page of a list, by its `next`, within a bound. */
  const all = <A>(item: Schema.Codec<A, unknown>, first: string) =>
    Effect.gen(function* () {
      const found: Array<A> = []
      let url: string | null | undefined = first
      for (let page = 0; page < PAGES && url != null; page += 1) {
        const answer: { readonly values: ReadonlyArray<A>; readonly next?: string | null | undefined } = yield* http.cached(Page(item), url)
        found.push(...answer.values)
        url = onApi(answer.next)
      }
      return found
    })

  /** Every page of a list asked anew, by its `next`, as far as `paged` follows. */
  const pages = <A>(item: Schema.Codec<A, unknown>, first: string) =>
    paged(first, (url) =>
      Effect.map(http.json(Page(item), 'GET', url), (answer) => ({ items: answer.values, next: onApi(answer.next) ?? undefined })),
    )

  /** The workspaces the account is a member of: Bitbucket lists them for it alone, since the list of every workspace went. */
  const workspaces = Effect.map(pages(WorkspaceAccess, `${api}/user/workspaces?pagelen=100`), (found) =>
    found.map((access) => access.workspace),
  )

  const findChanges = (repository: Repository, source: string, from?: Repository) =>
    Effect.map(
      http.json(
        Page(PullAnswer),
        'GET',
        `${repo(repository.path)}/pullrequests?q=${encodeURIComponent(
          // A fork's branch of the same name isn't this repository's.
          `source.branch.name = ${quoted(source)} AND source.repository.full_name = ${quoted((from ?? repository).path.join('/'))} AND state = "OPEN"`,
        )}`,
      ),
      (pulls) => pulls.values.map((pull) => changeOf(repository, pull)),
    )

  const findChange = (repository: Repository, source: string, from?: Repository) =>
    Effect.map(findChanges(repository, source, from), (found) => found[0] ?? null)

  /** A repository's pull requests, newest change first, narrowed in Bitbucket's query language. */
  const listChanges = (repository: Repository, query: ChangeQuery) =>
    Effect.gen(function* () {
      const limit = Math.min(Math.max(query.limit, 1), LISTED_PAGE)
      const author = query.author?.trim().replace(/^@/, '')
      const words = query.text?.trim()
      const asked = [
        author === undefined || author === '' ? null : `author.nickname = ${quoted(author)}`,
        words === undefined || words === '' ? null : `title ~ ${quoted(words)}`,
        query.reviewRequested === true ? `reviewers.uuid = ${quoted((yield* account).id)}` : null,
        query.draft === undefined ? null : `draft = ${query.draft}`,
      ].filter((part) => part !== null)
      const params = new URLSearchParams({ pagelen: String(limit), sort: '-updated_on', fields: '+values.participants' })
      for (const state of LISTED_STATES[query.state]) params.append('state', state)
      if (asked.length > 0) params.set('q', asked.join(' AND '))
      const pulls = yield* http.cached(Page(PullAnswer), `${repo(repository.path)}/pullrequests?${params.toString()}`)
      return { changes: pulls.values.map((pull) => listedOf(repository, pull)), more: pulls.next != null } satisfies ChangeList
    }).pipe(Effect.mapError(lacking('read:pullrequest:bitbucket')))

  /** Said once: membership couldn't be read, as without the token's `read:workspace` it can't. */
  let membershipUnread = false

  /**
   * Whether someone is one of the repository's people: a member of its
   * workspace. Bitbucket tells only an admin who can write to a repository,
   * so membership, which only a group or a grant gives, stands in for it.
   * Where it can't be read, everyone counts as an outsider: what they say
   * still arrives, marked, and listening goes on.
   */
  const memberOf = (repository: Repository, uuid: string) =>
    http
      .cached(Schema.Unknown, `${api}/workspaces/${encodeURIComponent(repository.path[0] ?? '')}/members/${encodeURIComponent(uuid)}`)
      .pipe(
        Effect.as(true),
        Effect.catchIf(
          (error) => error.reason === 'not_found',
          () => Effect.succeed(false),
        ),
        Effect.catchIf(
          (error) => error.reason === 'forbidden',
          (error) =>
            membershipUnread
              ? Effect.succeed(false)
              : Effect.sync(() => {
                  membershipUnread = true
                }).pipe(
                  Effect.andThen(
                    Effect.logWarning(
                      `Bitbucket wouldn't say who is in the workspace, so everyone counts as an outsider: ${error.message}`,
                    ),
                  ),
                  Effect.as(false),
                ),
        ),
      )

  const commentOf = (comment: CommentAnswer, threadId: string, member: boolean): Comment => ({
    id: String(comment.id),
    author: personOf(comment.user),
    member,
    body: comment.content.raw ?? '',
    at: iso(comment.updated_on),
    url: comment.links?.html?.href ?? null,
    threadId,
    path: comment.inline?.path ?? null,
    line: comment.inline?.to ?? comment.inline?.from ?? null,
  })

  /** Verdicts since a cursor, from the activity, which is newest first: read until it is older. */
  const verdicts = (repository: Repository, number: number, cursor: string | null) =>
    Effect.gen(function* () {
      const found: Array<{ readonly verdict: Verdict; readonly said: typeof Said.Type }> = []
      let url: string | null | undefined = `${pull(repository, number)}/activity?pagelen=50`
      for (let page = 0; page < PAGES && url != null; page += 1) {
        const answer: { readonly values: ReadonlyArray<ActivityAnswer>; readonly next?: string | null | undefined } = yield* http.cached(
          Page(ActivityAnswer),
          url,
        )
        for (const entry of answer.values) {
          if (entry.approval !== undefined) found.push({ verdict: 'approved', said: entry.approval })
          if (entry.changes_requested !== undefined) found.push({ verdict: 'changes_requested', said: entry.changes_requested })
        }
        const last = answer.values.at(-1)
        const oldest = last?.approval?.date ?? last?.changes_requested?.date ?? last?.update?.date ?? last?.comment?.created_on
        url = cursor !== null && oldest !== undefined && iso(oldest) < cursor ? null : onApi(answer.next)
      }
      return found.filter(({ said }) => cursor === null || iso(said.date) >= cursor)
    })

  const pushTarget = (repository: Repository) =>
    Effect.map(options.credential, (credential) => ({
      url: `${web}/${repository.path.join('/')}.git`,
      // An API token signs git in as Bitbucket's own user for it; an access token, or OAuth's, as `x-token-auth`.
      header: `Authorization: Basic ${Buffer.from(
        `${credential.kind === 'basic' ? 'x-bitbucket-api-token-auth' : 'x-token-auth'}:${credential.token}`,
      ).toString('base64')}`,
    }))

  return {
    product,
    words: { noun: 'pull request', short: 'PR', prefix: '#' },
    capabilities: { drafts: true, checkLogs: true, threads: true, reviews: true, pictures: false, reopen: false, rerun: true },
    hosting: BITBUCKET_CLOUD_HOSTING,
    ...makeBitbucketCloudReleases({ http, repo }),
    account,
    repository: (path) =>
      Effect.gen(function* () {
        const answer = yield* http.cached(RepositoryAnswer, repo(path.slice(0, 2)))
        const workspace = answer.full_name.split('/')[0] ?? ''
        // The account's own permission: asked by the repository's name, which Bitbucket can search by, and matched by its full one.
        // Nothing waits on it, so a token that may not ask reads as one that can't push.
        const permissions = yield* http
          .cached(
            Permissions,
            `${api}/user/workspaces/${encodeURIComponent(workspace)}/permissions/repositories?q=${encodeURIComponent(`repository.name = ${quoted(answer.name)}`)}`,
          )
          .pipe(Effect.orElseSucceed(() => ({ values: [] })))
        const permission = permissions.values.find((found) => found.repository.full_name === answer.full_name)?.permission
        const main = answer.mainbranch?.name ?? 'main'
        const branch = answer.mainbranch == null ? {} : yield* http.cached(Strategies, branchOf(answer.full_name.split('/'), main))
        return {
          id: answer.uuid,
          path: answer.full_name.split('/'),
          defaultBranch: main,
          webUrl: answer.links.html.href,
          canPush: permission === 'write' || permission === 'admin',
          merges: mergesOf(branch.merge_strategies ?? [], branch.default_merge_strategy),
          parent: answer.parent == null ? null : { path: answer.parent.full_name.split('/') },
        }
      }),
    findChange,
    findChanges,
    openChange: (repository, change) =>
      Effect.gen(function* () {
        // One already open from the branch is the one: adopted, not duplicated, nor written over.
        const open = yield* findChange(repository, change.source, change.from)
        if (open !== null) return open
        return yield* http
          .json(PullAnswer, 'POST', `${repo(repository.path)}/pullrequests`, {
            title: change.title,
            description: change.body,
            source: {
              branch: { name: change.source },
              // From a fork: the branch is the fork's.
              ...(change.from === undefined ? {} : { repository: { full_name: change.from.path.join('/') } }),
            },
            destination: { branch: { name: change.target } },
            draft: change.draft,
          })
          .pipe(
            Effect.map((pull) => changeOf(repository, pull)),
            // Opened by someone else meanwhile: theirs is the one.
            Effect.catchIf(
              (error) => error.reason === 'rejected',
              (error) =>
                Effect.flatMap(findChange(repository, change.source, change.from), (found) =>
                  found === null ? Effect.fail(error) : Effect.succeed(found),
                ),
            ),
          )
      }),
    listChanges,
    allowance: () => http.allowance(),
    mergeRules: (repository, change) =>
      Effect.gen(function* () {
        // Branch restrictions only an admin may list: for anyone else, what they require stays unknown.
        const [now, restrictions] = yield* Effect.all(
          [
            http.cached(CloudParticipants, pull(repository, change.number)),
            http
              .cached(CloudRestrictions, `${repo(repository.path)}/branch-restrictions?pagelen=100`)
              .pipe(Effect.orElseSucceed(() => null)),
          ],
          { concurrency: 'unbounded' },
        )
        return cloudRulesOf({ target: change.target, pull: now, restrictions })
      }),
    change: (repository, number, ask) =>
      Effect.gen(function* () {
        const answer = yield* http.cached(PullAnswer, pull(repository, number))
        const read = yield* readChange(repository, number, answer)
        if (ask?.queue !== true || read.state !== 'open') return read
        const queue = yield* queueOn(repository, read.target)
        return { ...read, queued: queue === null ? false : yield* inQueue(repository, queue, number) }
      }),
    markReady: (repository, change) =>
      Effect.gen(function* () {
        const now = yield* http.json(PullAnswer, 'GET', pull(repository, change.number))
        // What it has is sent back with it, so nothing else changes: reviewers left out would be taken off.
        const ready = yield* http.json(PullAnswer, 'PUT', pull(repository, change.number), {
          title: now.title,
          description: now.description ?? '',
          reviewers: (now.reviewers ?? []).flatMap((reviewer) => (reviewer.uuid === undefined ? [] : [{ uuid: reviewer.uuid }])),
          ...(now.close_source_branch === undefined ? {} : { close_source_branch: now.close_source_branch }),
          draft: false,
        })
        return changeOf(repository, ready)
      }),
    merge: (repository, change, how) =>
      Effect.gen(function* () {
        if (how?.auto === true) return yield* noAutoMerge
        yield* postMerge(repository, change, how)
        return changeOf(repository, yield* onceDone(http.json(PullAnswer, 'GET', pull(repository, change.number))))
      }),
    // Bitbucket Cloud has no auto-merge. Its merge queue is read and left through its API, and entered by its merge.
    mergeWays: (repository, target) =>
      Effect.map(queueOn(repository, target), (queue) => ({
        queue: queue === null ? null : ('merge_queue' as const),
        autoMerge: false,
        server: null,
      })),
    // Its merge, on a branch whose queue takes pull requests, puts it in instead (a 202); again, on one in it, changes nothing.
    enqueue: (repository, change, how) =>
      Effect.gen(function* () {
        const queue = yield* queueOn(repository, change.target)
        if (queue === null) return yield* noQueue
        yield* postMerge(repository, change, how)
        const read = changeOf(repository, yield* onceDone(http.json(PullAnswer, 'GET', pull(repository, change.number))))
        return read.state === 'open' ? { ...read, queued: yield* onceDone(inQueue(repository, queue, change.number)) } : read
      }),
    // Taken out as Bitbucket does it, a moment later: one in no queue is left as it is.
    leaveQueue: (repository, change) =>
      Effect.gen(function* () {
        const queue = yield* queueOn(repository, change.target)
        if (queue === null || !(yield* inQueue(repository, queue, change.number))) return { ...change, queued: false }
        yield* http.json(
          Schema.Unknown,
          'DELETE',
          `${repo(repository.path)}/merge-queues/${encodeURIComponent(queue)}/queue/${change.number}`,
        )
        return { ...change, queued: false }
      }),
    branchHead: (repository, branch) =>
      Effect.map(
        http.json(Schema.Struct({ target: Schema.Struct({ hash: Schema.String }) }), 'GET', branchOf(repository, branch)),
        (answer) => answer.target.hash,
      ),
    // By the account Bitbucket links its author to, an app's user a bot; else as git names them.
    madeBy: (repository, sha) =>
      Effect.map(http.json(CommitAnswer, 'GET', `${repo(repository.path)}/commit/${encodeURIComponent(sha)}`), ({ author }) => {
        if (author.user != null) return personOf(author.user)
        if (author.raw === undefined) return null
        const named = authorFrom(author.raw)
        return authorAsCommitted(named, botName(named.name))
      }),
    // The commit is in the branch where it is where the two meet.
    contains: (repository, change, sha) =>
      change.headSha === null
        ? Effect.succeed(false)
        : Effect.map(
            http.json(
              Schema.Struct({ hash: Schema.String }),
              'GET',
              `${repo(repository.path)}/merge-base/${encodeURIComponent(change.headSha)}..${encodeURIComponent(sha)}`,
            ),
            (base) => sameCommit(base.hash, sha),
          ),
    // Bitbucket's word for closing one unmerged is declining it.
    closeChange: (repository, change) =>
      Effect.gen(function* () {
        const now = yield* http.json(PullAnswer, 'GET', pull(repository, change.number))
        if (now.state !== 'OPEN') return changeOf(repository, now)
        return changeOf(repository, yield* http.json(PullAnswer, 'POST', `${pull(repository, change.number)}/decline`))
      }),
    // What it has is sent back with it, as marking it ready does, so nothing but the title and description changes.
    editChange: (repository, change, edit) =>
      Effect.gen(function* () {
        const now = yield* http.json(PullAnswer, 'GET', pull(repository, change.number))
        const edited = yield* http.json(PullAnswer, 'PUT', pull(repository, change.number), {
          title: edit.title ?? now.title,
          description: edit.body ?? now.description ?? '',
          reviewers: (now.reviewers ?? []).flatMap((reviewer) => (reviewer.uuid === undefined ? [] : [{ uuid: reviewer.uuid }])),
          ...(now.close_source_branch === undefined ? {} : { close_source_branch: now.close_source_branch }),
          ...(now.draft === undefined ? {} : { draft: now.draft }),
          ...(edit.base === undefined ? {} : { destination: { branch: { name: edit.base } } }),
        })
        return changeOf(repository, edited)
      }),
    // Declining is final on Bitbucket Cloud: its pull requests have no reopening.
    reopenChange: (_repository, change) =>
      Effect.fail(noReopen(product, { noun: 'pull request', short: 'PR', prefix: '#' }, change.number)),
    deleteBranch: (repository, change) =>
      Effect.gen(function* () {
        const now = yield* http.json(PullAnswer, 'GET', pull(repository, change.number))
        if (now.state === 'OPEN') return yield* stillOpen(product, { noun: 'pull request', short: 'PR', prefix: '#' }, change.number)
        // Its branch is where it came from: a fork's, for one from a fork; a fork that is gone took it along.
        const on = now.source.repository === undefined ? repository.path : now.source.repository?.full_name.split('/')
        if (on === undefined) return
        yield* http.json(Schema.Unknown, 'DELETE', `${repo(on)}/refs/branches/${branchPath(now.source.branch.name)}`).pipe(
          Effect.catchIf(
            (error) => error.status === 404,
            () => Effect.void,
          ),
        )
      }),
    updateBranch: (repository, change, ask) =>
      updateInCopy({
        product,
        words: { noun: 'pull request', short: 'PR', prefix: '#' },
        repository,
        change,
        expectedHead: ask.expectedHead,
        read: Effect.map(http.json(PullAnswer, 'GET', pull(repository, change.number)), (answer) => changeOf(repository, answer)),
        fork: (path) => Effect.succeed({ ...repository, path }),
        pushTarget,
        ...(options.merge === undefined ? {} : { merge: options.merge }),
      }),
    checks: (repository, sha) =>
      Effect.map(http.cached(Statuses, `${repo(repository.path)}/commit/${encodeURIComponent(sha)}/statuses?pagelen=100`), (statuses) =>
        statuses.values.map((status): Check => {
          const build = pipelineOf(repository, status.url)
          return {
            // A Pipelines run by its build number, where its steps' logs are.
            id: build === undefined ? `status:${status.key}` : `pipeline:${build}`,
            name: status.name ?? status.key,
            state: statusState(status.state),
            url: status.url ?? null,
            summary: status.description != null && status.description !== '' ? status.description : null,
          }
        }),
      ),
    checkLog: (repository, check, whole = false) => {
      const match = /^pipeline:(\d+)$/.exec(check.id)
      if (match === null) return Effect.succeed(null)
      const run = `${repo(repository.path)}/pipelines/${match[1]}`
      return Effect.gen(function* () {
        const steps = yield* http.json(Steps, 'GET', `${run}/steps?pagelen=100`)
        const failed = steps.values.find((step) => step.state?.result?.name === 'FAILED' || step.state?.result?.name === 'ERROR')
        if (failed === undefined) return null
        // A finished step's log has moved to storage elsewhere; Bitbucket redirects there, and `text` follows without the token.
        const log = yield* http.text(`${run}/steps/${encodeURIComponent(failed.uuid)}/log`)
        return whole ? log : tail(log)
      })
    },
    // A pipeline runs again only whole, as a new one on the same commit and branch: not a step of its own.
    rerun: (repository, check) => {
      const match = /^pipeline:(\d+)$/.exec(check.id)
      if (match === null) return Effect.succeed(false)
      return Effect.gen(function* () {
        const run = yield* http.json(PipelineAnswer, 'GET', `${repo(repository.path)}/pipelines/${match[1]}`)
        yield* http.json(Schema.Unknown, 'POST', `${repo(repository.path)}/pipelines`, { target: run.target })
        return true
      })
    },
    activity: (repository, number, cursor) =>
      Effect.gen(function* () {
        // Read whole, to find each reply's thread; by ETag, so a quiet pull request costs little.
        const every = (yield* all(CommentAnswer, `${pull(repository, number)}/comments?pagelen=100`)).filter(
          (comment) => comment.deleted !== true && comment.pending !== true,
        )
        const parents = new Map(every.map((comment) => [comment.id, comment.parent?.id]))
        const rootOf = (id: number) => {
          let at = id
          // No deeper than there are comments, should an answer ever loop.
          for (
            let step = 0, parent = parents.get(at);
            step < parents.size && parent != null && parents.has(parent);
            step += 1, parent = parents.get(at)
          )
            at = parent
          return at
        }
        const fresh = every.filter((comment) => cursor === null || iso(comment.updated_on) >= cursor)
        const said = yield* verdicts(repository, number, cursor)
        // Asked once per author: whether they can write to the repository.
        const members = new Map<string, boolean>()
        for (const user of [...fresh.map((comment) => comment.user), ...said.map(({ said }) => said.user)])
          if (user?.uuid !== undefined && !members.has(user.uuid)) members.set(user.uuid, yield* memberOf(repository, user.uuid))
        const member = (user: User | null | undefined) => members.get(user?.uuid ?? '') === true
        const comments = fresh.map((comment) => commentOf(comment, String(rootOf(comment.id)), member(comment.user)))
        const reviews = said.map(({ verdict, said }): Review => ({
          id: `${verdict}:${said.user?.uuid ?? 'ghost'}:${said.date}`,
          author: personOf(said.user),
          member: member(said.user),
          verdict,
          body: '',
          at: iso(said.date),
          url: `${repository.webUrl}/pull-requests/${number}`,
        }))
        const at = [...comments.map((comment) => comment.at), ...reviews.map((review) => review.at)]
        const next = at.reduce((latest, one) => (one > latest ? one : latest), cursor ?? '')
        const byTime = <T extends { readonly at: string }>(items: ReadonlyArray<T>) => items.toSorted((a, b) => (a.at < b.at ? -1 : 1))
        return { comments: byTime(comments), reviews: byTime(reviews), cursor: next } satisfies Activity
      }),
    reply: (repository, number, reply) =>
      Effect.map(
        http.json(CommentAnswer, 'POST', `${pull(repository, number)}/comments`, {
          content: { raw: reply.body },
          ...(reply.threadId === null ? {} : { parent: { id: Number(reply.threadId) } }),
        }),
        // Althar's own reply: whether it counts as a member's doesn't matter, it is known by its receipt.
        (comment) => commentOf(comment, reply.threadId ?? String(comment.id), true),
      ),
    changeToReview: (repository, number) =>
      Effect.gen(function* () {
        const one = yield* http.json(PullAnswer, 'GET', pull(repository, number))
        const source = one.source.repository?.full_name
        return {
          ...changeOf(repository, one),
          fork: source === undefined || source === repository.path.join('/') ? null : source.split('/'),
          baseSha: one.destination.commit?.hash ?? null,
          member: source === undefined || one.author?.uuid === undefined ? false : yield* memberOf(repository, one.author.uuid),
        }
      }),
    postReview: (repository, number, review) => postHostReview(product, http, pull(repository, number), review, account),
    pushTarget,
    /*
     * Each workspace's repositories the account is a member of, all of them
     * last updated first: Bitbucket keeps no time of the last push, and lists
     * them a workspace at a time, since its list across workspaces went.
     */
    repositories: () =>
      Effect.gen(function* () {
        const found = yield* Effect.forEach(
          yield* workspaces,
          (workspace) =>
            pages(ReachedRepository, `${api}/repositories/${encodeURIComponent(workspace.slug)}?role=member&sort=-updated_on&pagelen=100`),
          { concurrency: 4 },
        )
        return found
          .flat()
          .map((one): ListedRepository => ({
            path: one.full_name.split('/'),
            description: one.description == null || one.description === '' ? null : one.description,
            private: one.is_private,
            pushedAt: one.updated_on ?? null,
            webUrl: one.links.html.href,
            archived: false,
          }))
          .toSorted((a, b) => (b.pushedAt ?? '').localeCompare(a.pushedAt ?? ''))
      }),
    // Every workspace the account is a member of, its own among them: Bitbucket keeps no repository outside one.
    owners: () =>
      Effect.map(workspaces, (found) =>
        found.map((workspace) => ({ id: workspace.slug, name: workspace.name, kind: 'workspace' as const })),
      ),
    /*
     * Empty: no README, so the project's own first commit is pushed as it is.
     * Bitbucket puts it in the workspace's oldest project, as none is named.
     */
    createRepository: (made) =>
      Effect.gen(function* () {
        const slug = slugOf(made.name)
        if (slug === '' || slug === '.' || slug === '..')
          return yield* new ConnectorFailed({
            product,
            reason: 'rejected',
            message: `“${made.name}” has no letters or digits for Bitbucket to make the repository’s slug of`,
          })
        const answer = yield* http
          .json(RepositoryAnswer, 'POST', repo([made.owner.id, slug]), {
            scm: 'git',
            name: made.name,
            is_private: made.private,
            ...(made.description === undefined || made.description === '' ? {} : { description: made.description }),
          })
          .pipe(
            // A workspace Bitbucket hides from the account is one it may not make a repository in.
            Effect.mapError((error) =>
              error.reason === 'not_found'
                ? new ConnectorFailed({
                    product,
                    reason: 'forbidden',
                    ...(error.status === undefined ? {} : { status: error.status }),
                    message: `The account may not make a repository in ${made.owner.name}`,
                  })
                : error,
            ),
          )
        // As `repository` reads an empty one: no main branch yet, so no branch's strategies either. The account made it, so may push to it.
        return {
          id: answer.uuid,
          path: answer.full_name.split('/'),
          defaultBranch: answer.mainbranch?.name ?? 'main',
          webUrl: answer.links.html.href,
          canPush: true,
          merges: mergesOf([]),
        } satisfies Repository
      }),
  }
}

/*
 * What a Bitbucket Cloud connection can do. An Atlassian API token is made
 * with scopes, and Bitbucket says which it was given only as it refuses a
 * call for one: so the scopes are learnt from refusals, and where nothing
 * Althar needs was refused, from a read Althar's token isn't made for. The
 * account's own permission on a repository is its workspace's to say.
 */

/** Bitbucket's refusal of a token without a scope: the scopes it was given, and those the call needs. */
const ScopesRefused = Schema.Struct({
  error: Schema.Struct({
    detail: Schema.Struct({
      granted: Schema.optional(Schema.Array(Schema.String)),
      required: Schema.optional(Schema.Array(Schema.String)),
    }),
  }),
})

/** Where an Atlassian account's API tokens are made and listed. */
const TOKENS = 'https://id.atlassian.com/manage-profile/security/api-tokens'

/** Bitbucket's permissions on a repository, the least first. */
const PERMISSIONS = ['read', 'write', 'admin']

/** A repository it sees, and the account's own permission there, where Bitbucket says. */
interface Found {
  readonly path: ReadonlyArray<string>
  readonly permission: string | null
}

export const accessBitbucketCloud: Access = (input) =>
  Effect.gen(function* () {
    const api = withoutTrailingSlashes(input.apiUrl)
    const ask = (url: string) => probe(input, url)
    const repo = (path: ReadonlyArray<string>) => `${api}/repositories/${path.map(encodeURIComponent).join('/')}`
    /** The scopes the token was given, once a refusal says. */
    const said: { granted: ReadonlyArray<string> | null } = { granted: null }
    /** Whether Bitbucket refused for a scope, as opposed to a rate limit; what it says it gave the token is kept. */
    const refusedForScope = (answer: Answer) => {
      if (answer.status !== 403 || limited(answer)) return false
      const granted = readAs(ScopesRefused, answer)?.error.detail.granted
      if (granted !== undefined) said.granted = granted
      return true
    }
    /** The scope a refused call needs and the token wasn't given, or else the one Althar knows it needs. */
    const missing = (answer: Answer, needed: string): AccessReason => {
      const detail = readAs(ScopesRefused, answer)?.error.detail
      const required = detail?.required ?? []
      const scope = required.find((name) => !(detail?.granted ?? []).includes(name)) ?? required[0] ?? needed
      return { kind: 'scope', scope, url: TOKENS }
    }

    const me = yield* ask(`${api}/user`)
    if (!answered(me))
      return {
        ...stopped([line('account', 'no', { reason: refusedForScope(me) ? missing(me, 'read:user:bitbucket') : refusalOf(me) })]),
        scopes: said.granted,
      }
    const user = readAs(User, me)
    if (user === undefined) return stopped([line('account', 'no', { reason: UNREADABLE })])
    const { id, login, name } = personOf(user)
    const lines: Array<AccessLine> = [line('account', 'ok', { fact: login })]

    const reachOf = (path: ReadonlyArray<string>) =>
      Effect.gen(function* () {
        const at = path.slice(0, 2)
        const answer = yield* ask(repo(at))
        if (!answered(answer))
          return {
            path,
            missed:
              answer.status === 404
                ? { kind: 'unseen', names: [path.join('/')], url: null }
                : refusedForScope(answer)
                  ? missing(answer, 'read:repository:bitbucket')
                  : failedOf(answer),
          } satisfies Reached<Found>
        const found = readAs(RepositoryAnswer, answer)
        if (found === undefined) return { path, missed: UNREADABLE } satisfies Reached<Found>
        // The account's own permission, asked as the adapter asks it: by the repository's name, matched by its full one.
        const workspace = found.full_name.split('/')[0] ?? ''
        const permissions = yield* ask(
          `${api}/user/workspaces/${encodeURIComponent(workspace)}/permissions/repositories?q=${encodeURIComponent(`repository.name = ${quoted(found.name)}`)}`,
        )
        refusedForScope(permissions)
        const permission = answered(permissions)
          ? readAs(Permissions, permissions)?.values.find((one) => one.repository.full_name === found.full_name)?.permission
          : undefined
        return { path, seen: { path: at, permission: permission ?? null } } satisfies Reached<Found>
      })
    const reached: ReadonlyArray<Reached<Found>> = yield* Effect.forEach(input.repositories, reachOf, { concurrency: 4 })
    const seen = seenOf(reached)
    // The least permission among the repositories it sees, of those Bitbucket said.
    const permission = PERMISSIONS.find((one) => seen.some((found) => found.permission === one)) ?? null
    if (reached.length > 0) lines.push(reachLine(reached, permission))

    const [first] = seen
    const pulls = first === undefined ? null : yield* ask(`${repo(first.path)}/pullrequests?pagelen=1`)
    const pipelines = first === undefined ? null : yield* ask(`${repo(first.path)}/pipelines/?pagelen=1`)
    const pullsRefused = pulls !== null && refusedForScope(pulls) ? missing(pulls, 'read:pullrequest:bitbucket') : null
    const pipelinesRefused = pipelines !== null && refusedForScope(pipelines) ? missing(pipelines, 'read:pipeline:bitbucket') : null
    // Nothing refused has said which scopes it was given: a read of the workspace's webhooks, which Althar's token isn't made for, does.
    const workspace = first?.path[0] ?? input.repositories[0]?.[0]
    if (said.granted === null && workspace !== undefined)
      refusedForScope(yield* ask(`${api}/workspaces/${encodeURIComponent(workspace)}/hooks`))
    const { granted } = said
    const scope = (name: string): AccessReason => ({ kind: 'scope', scope: name, url: TOKENS })
    const role: AccessReason | null = permission === 'read' ? { kind: 'role', role: 'read' } : null

    const pushLine = (): AccessLine => {
      if (role !== null) return line('push', 'no', { reason: role })
      if (granted !== null && !granted.includes('write:repository:bitbucket'))
        return line('push', 'no', { reason: scope('write:repository:bitbucket') })
      return permission === 'write' || permission === 'admin' ? line('push', 'ok') : line('push', 'unknown', { reason: UNSAID })
    }
    const changesLine = (): AccessLine => {
      if (pullsRefused !== null) return line('changes', 'no', { reason: pullsRefused })
      if (pulls !== null && troubled(pulls)) return line('changes', 'no', { reason: failedOf(pulls) })
      // Merging needs write, whatever the token was given.
      if (role !== null) return line('changes', 'no', { reason: role })
      if (granted === null) return line('changes', 'unknown', { reason: UNSAID })
      return granted.includes('write:pullrequest:bitbucket')
        ? line('changes', 'ok')
        : line('changes', 'no', { reason: scope('write:pullrequest:bitbucket') })
    }
    const checksLine = (): AccessLine => {
      if (pipelinesRefused !== null) return line('checks', 'no', { reason: pipelinesRefused })
      // Answered, or not found where a repository has Pipelines off.
      if (pipelines !== null)
        return answered(pipelines) || pipelines.status === 404
          ? line('checks', 'ok')
          : line('checks', 'no', { reason: failedOf(pipelines) })
      if (granted === null) return line('checks', 'unknown', { reason: UNSAID })
      return granted.includes('read:pipeline:bitbucket')
        ? line('checks', 'ok')
        : line('checks', 'no', { reason: scope('read:pipeline:bitbucket') })
    }
    lines.push(pushLine(), changesLine(), checksLine())

    return { account: { id, login, name }, lines, expiresAt: null, scopes: granted }
  })
