import { Effect, Schema } from 'effect'

import { type Access, type AccessReason, line } from '../../checks/access'
import { type AdapterOptions, authorizationOf } from '../../credentials/credential'
import { updateInCopy } from '../branchUpdate'
import { ConnectorFailed, nothingDone } from '../../http/errors'
import { DataCenterMerge, dataCenterRulesOf } from './bitbucketRules'
import { type Http, makeHttp, paged, withoutTrailingSlashes } from '../../http/http'
import { makeBitbucketDataCenterReleases } from './bitbucketDataCenterReleases'
import { postHostReview } from '../hostReviews'
import { authorAsCommitted, botName, mentioned, mentionedQuoted } from '../mentions'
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
  MergeMethod,
  Person,
  Repository,
  Review,
  Verdict,
} from '../../model/model'
import { answerOf, lacking, mergedForGood, notOurBuild, stillOpen } from '../../model/model'
import {
  answered,
  failedOf,
  probe,
  type Reached,
  reachLine,
  readAs,
  refusalOf,
  seenOf,
  serverLine,
  stopped,
  UNREADABLE,
  UNSAID,
} from '../../checks/probe'

/*
 * Bitbucket Data Center, on a company's own server: a code host of pull
 * requests over its REST API (`/rest/api/latest`), signed in with an HTTP
 * access token. A repository is `PROJECT/repo`, or `~user/repo` for a
 * person's own. Its checks are the build statuses of the head; it keeps no
 * logs of its own. Comments come from the pull request's activities, each
 * top-level one with its replies, so every reply finds its thread.
 */

/** A time of an answer, which is kept: one past what a time can be makes it an answer that can't be read. */
const Moment = Schema.Number.check(
  Schema.makeFilter((at: number) => (Number.isNaN(new Date(at).getTime()) ? 'Invalid time value' : undefined)),
)

const UserAnswer = Schema.Struct({
  id: Schema.Number,
  name: Schema.String,
  displayName: Schema.optional(Schema.NullOr(Schema.String)),
  // A service account, such as a project's access token, is SERVICE.
  type: Schema.optional(Schema.String),
})
type UserAnswer = typeof UserAnswer.Type

/**
 * A commit as Data Center reads one: its author as git names them, with the user it links them to beside, where it does
 * (`id`, `type`).
 */
const CommitAnswer = Schema.Struct({
  author: Schema.Struct({
    name: Schema.String,
    emailAddress: Schema.optional(Schema.NullOr(Schema.String)),
    id: Schema.optional(Schema.Number),
    displayName: Schema.optional(Schema.NullOr(Schema.String)),
    type: Schema.optional(Schema.String),
  }),
})

const RepositoryAnswer = Schema.Struct({
  id: Schema.Number,
  slug: Schema.String,
  name: Schema.String,
  project: Schema.Struct({ key: Schema.String }),
  links: Schema.optional(Schema.Struct({ self: Schema.optional(Schema.Array(Schema.Struct({ href: Schema.String }))) })),
  // The repository it was forked from, given only for a fork.
  origin: Schema.optional(
    Schema.NullOr(
      Schema.Struct({
        slug: Schema.String,
        project: Schema.Struct({ key: Schema.String }),
        // Its addresses to clone it by, over HTTP (with scm/) and SSH.
        links: Schema.optional(Schema.Struct({ clone: Schema.optional(Schema.Array(Schema.Struct({ href: Schema.String }))) })),
      }),
    ),
  ),
})

/** A repository the account can read, as a list of them says it, for choosing one to clone. */
const ReachedRepository = Schema.Struct({
  slug: Schema.String,
  project: Schema.Struct({ key: Schema.String }),
  description: Schema.optional(Schema.NullOr(Schema.String)),
  public: Schema.optional(Schema.Boolean),
  // Absent from a server older than 8.0, which archived none.
  archived: Schema.optional(Schema.Boolean),
  links: Schema.optional(Schema.Struct({ self: Schema.optional(Schema.Array(Schema.Struct({ href: Schema.String }))) })),
})

/** A project the account administers, which is what making a repository in it takes. */
const ProjectAnswer = Schema.Struct({ key: Schema.String, name: Schema.String })

/** The account as its server lists it: its slug names its own project. */
const Owner = Schema.Struct({
  name: Schema.String,
  slug: Schema.optional(Schema.String),
  displayName: Schema.optional(Schema.NullOr(Schema.String)),
})

const Strategy = Schema.Struct({ id: Schema.String, enabled: Schema.optional(Schema.Boolean) })

const Settings = Schema.Struct({
  mergeConfig: Schema.optional(
    Schema.Struct({
      // The one the repository's admins, or its project's, chose.
      defaultStrategy: Schema.optional(Schema.NullOr(Strategy)),
      strategies: Schema.optional(Schema.Array(Strategy)),
    }),
  ),
})

/** The strategies a repository has on, and the one it chose, if that is on. */
const strategiesOf = (settings: typeof Settings.Type) => {
  const chosen = settings.mergeConfig?.defaultStrategy
  return {
    enabled: (settings.mergeConfig?.strategies ?? []).filter((strategy) => strategy.enabled !== false).map((strategy) => strategy.id),
    chosen: chosen?.enabled === false ? undefined : chosen?.id,
  }
}

const RefAnswer = Schema.Struct({
  id: Schema.String,
  displayId: Schema.String,
  latestCommit: Schema.optional(Schema.NullOr(Schema.String)),
  repository: Schema.Struct({ slug: Schema.String, project: Schema.Struct({ key: Schema.String }) }),
})

const PullAnswer = Schema.Struct({
  id: Schema.Number,
  version: Schema.Number,
  title: Schema.String,
  description: Schema.optional(Schema.NullOr(Schema.String)),
  state: Schema.String,
  // Since 8.18.
  draft: Schema.optional(Schema.Boolean),
  fromRef: RefAnswer,
  toRef: RefAnswer,
  author: Schema.optional(Schema.NullOr(Schema.Struct({ user: UserAnswer }))),
  // Each reviewer, and how they left it: APPROVED, NEEDS_WORK, or UNAPPROVED.
  reviewers: Schema.optional(Schema.Array(Schema.Struct({ user: UserAnswer, status: Schema.optional(Schema.String) }))),
  links: Schema.optional(Schema.Struct({ self: Schema.optional(Schema.Array(Schema.Struct({ href: Schema.String }))) })),
  // Whether it would merge cleanly, as Data Center last worked it out: `current` false is from before a branch moved.
  properties: Schema.optional(
    Schema.Struct({
      mergeCommit: Schema.optional(Schema.Struct({ id: Schema.String })),
      mergeResult: Schema.optional(Schema.Struct({ outcome: Schema.String, current: Schema.optional(Schema.Boolean) })),
    }),
  ),
  updatedDate: Moment,
  // As it merged, too.
  closedDate: Schema.optional(Schema.NullOr(Moment)),
})
type PullAnswer = typeof PullAnswer.Type

/** Whether a pull request's merge result says it conflicts with its target: nothing where it is out of date or unknown. */
const conflictsOf = (result: { readonly outcome: string; readonly current?: boolean | undefined } | undefined) =>
  result === undefined || result.current === false || (result.outcome !== 'CONFLICTED' && result.outcome !== 'CLEAN')
    ? {}
    : { conflicts: result.outcome === 'CONFLICTED' }

/** Data Center's state for each a list can ask for: a declined pull request is closed. */
const LISTED_STATES = { open: 'OPEN', closed: 'DECLINED', merged: 'MERGED', all: 'ALL' } as const

/** How many pull requests a page of Data Center's list holds, at most. */
const LISTED_PAGE = 100

const Mergeability = Schema.Struct({
  canMerge: Schema.Boolean,
  vetoes: Schema.optional(
    Schema.Array(Schema.Struct({ summaryMessage: Schema.optional(Schema.String), detailedMessage: Schema.optional(Schema.String) })),
  ),
})

const BuildAnswer = Schema.Struct({
  key: Schema.String,
  name: Schema.optional(Schema.NullOr(Schema.String)),
  state: Schema.String,
  url: Schema.optional(Schema.NullOr(Schema.String)),
  description: Schema.optional(Schema.NullOr(Schema.String)),
})

/** A place in the diff. Data Center's answers give its path as text; its reference describes it in parts, so either is read. */
const Anchor = Schema.Struct({
  path: Schema.optional(Schema.NullOr(Schema.Union([Schema.String, Schema.Struct({ components: Schema.Array(Schema.String) })]))),
  line: Schema.optional(Schema.NullOr(Schema.Number)),
})
type Anchor = typeof Anchor.Type

interface CommentAnswer {
  readonly id: number
  readonly text?: string | null | undefined
  readonly author: UserAnswer
  readonly updatedDate: number
  readonly pending?: boolean | undefined
  readonly parent?: { readonly id: number } | null | undefined
  readonly anchor?: Anchor | null | undefined
  readonly comments?: ReadonlyArray<CommentAnswer> | undefined
}
const CommentAnswer: Schema.Codec<CommentAnswer, unknown> = Schema.Struct({
  id: Schema.Number,
  text: Schema.optional(Schema.NullOr(Schema.String)),
  author: UserAnswer,
  updatedDate: Moment,
  // A comment of a review not yet finished, which only its author sees.
  pending: Schema.optional(Schema.Boolean),
  // A reply's: the comment it answers.
  parent: Schema.optional(Schema.NullOr(Schema.Struct({ id: Schema.Number }))),
  // A top-level comment's place in the diff, when it has one.
  anchor: Schema.optional(Schema.NullOr(Anchor)),
  // Its replies, and theirs.
  comments: Schema.optional(Schema.Array(Schema.suspend((): Schema.Codec<CommentAnswer, unknown> => CommentAnswer))),
})

/** Where a comment sits: its thread, the top-level comment's id, and that comment's place in the diff. */
interface Thread {
  readonly id: string
  readonly path: string | null
  readonly line: number | null
}

const ActivityAnswer = Schema.Struct({
  id: Schema.Number,
  action: Schema.String,
  createdDate: Moment,
  user: UserAnswer,
  commentAction: Schema.optional(Schema.String),
  comment: Schema.optional(CommentAnswer),
  commentAnchor: Schema.optional(Schema.NullOr(Anchor)),
})

const Page = <A>(item: Schema.Codec<A, unknown>) =>
  Schema.Struct({
    values: Schema.Array(item),
    isLastPage: Schema.optional(Schema.Boolean),
    nextPageStart: Schema.optional(Schema.NullOr(Schema.Number)),
  })

const ListedPage = Page(PullAnswer)

/** How many pages of a hundred activities, or build statuses, are read. */
const PAGES = 10

/** How far up from a reply its thread's top-level comment is looked for. */
const DEPTH = 10

/** Data Center's strategies, in the order Althar prefers them, and the way each merges. */
const STRATEGIES: ReadonlyArray<readonly [string, MergeMethod]> = [
  ['squash', 'squash'],
  ['squash-ff-only', 'squash'],
  ['no-ff', 'merge'],
  // Fast-forward where it can, a merge commit where it can't.
  ['ff', 'merge'],
  ['rebase-no-ff', 'merge'],
  ['rebase-ff-only', 'rebase'],
  ['ff-only', 'rebase'],
]

/** How the repository lets pull requests be merged: the way it chose first, then in the order Althar prefers. */
export const mergesOf = (strategies: ReadonlyArray<string>, chosen?: string | null): ReadonlyArray<MergeMethod> => [
  ...new Set(
    [
      ...STRATEGIES.filter(([strategy]) => strategy === chosen && strategies.includes(strategy)),
      ...STRATEGIES.filter(([strategy]) => strategies.includes(strategy)),
    ].map(([, method]) => method),
  ),
]

/** The strategy Althar merges with: the one the repository chose, or else the first Althar prefers that it allows. */
export const strategyOf = (strategies: ReadonlyArray<string>, chosen?: string | null): string | undefined =>
  chosen != null && strategies.includes(chosen) ? chosen : STRATEGIES.find(([strategy]) => strategies.includes(strategy))?.[0]

/** Whether a version such as "8.19.1" is at least `wanted`, part by part. */
export const atLeast = (version: string, wanted: ReadonlyArray<number>): boolean => {
  const parts = version.split('.').map((part) => Number.parseInt(part, 10))
  for (const [index, want] of wanted.entries()) {
    const part = parts[index] ?? 0
    if (Number.isNaN(part) || part < want) return false
    if (part > want) return true
  }
  return true
}

/** Where an anchor is: its file's path and its line. */
const placeOf = (anchor: Anchor | null | undefined) => ({
  path: anchor?.path == null ? null : typeof anchor.path === 'string' ? anchor.path : anchor.path.components.join('/'),
  line: anchor?.line ?? null,
})

/** A build's state. */
export const buildState = (state: string): CheckState => {
  switch (state) {
    case 'SUCCESSFUL':
      return 'passed'
    case 'FAILED':
      return 'failed'
    case 'INPROGRESS':
      return 'running'
    case 'CANCELLED':
      return 'cancelled'
    default:
      return 'neutral'
  }
}

const personOf = (user: UserAnswer): Person => ({
  id: String(user.id),
  login: user.name,
  name: user.displayName ?? null,
  bot: user.type === 'SERVICE',
})

/** A time as the model keeps it: Data Center's are milliseconds. */
const iso = (at: number) => new Date(at).toISOString()

/**
 * What Bitbucket Data Center does its own way as a code host: a pull
 * request's head kept at `refs/pull-requests/<n>/from`, `scm/` before a
 * repository's path in its HTTPS addresses, its pages a project's or a
 * person's, and auto-merge that takes no version; and its calls past the
 * model, by REST, each write carrying the version it read. Its reviewers are
 * people by their names, which it replaces as a list.
 */
export const BITBUCKET_DC_HOSTING: Hosting = {
  service: 'Bitbucket',
  cli: null,
  // Its administrator's, taken as Bitbucket Cloud's.
  allowance: { hourly: 1_000, perMinute: false },
  changeRef: (number) => `refs/pull-requests/${number}/from`,
  refsKept: false,
  scm: true,
  page: (base, path) => {
    const [key = '', slug = ''] = path[0]?.toLowerCase() === 'scm' ? path.slice(1) : path
    return {
      path: [key, slug],
      url: key.startsWith('~') ? `${base}/users/${key.slice(1)}/repos/${slug}` : `${base}/projects/${key.toUpperCase()}/repos/${slug}`,
    }
  },
  teams: false,
  branchChecks: true,
  ownVerdicts: true,
  themedPictures: false,
  mergesAtHead: true,
  autoMergesAtHead: false,
  rerunsWhole: false,
  gitSignIn: null,
  // A user is mentioned by their name, quoted where it has more than a handle's letters: `@jane` or `@"jane.doe"`.
  mentions: (body, login) => mentioned(body, login) || mentionedQuoted(body, login),
  // None it knows: a bot that pushed to the pull request is one all the same.
  codingAgents: [],
  says: { queueButton: 'Add to merge queue', notRerun: null, tokenWrites: null },
  calls: {
    change: (repository, number) =>
      `/projects/${encodeURIComponent(repository.path[0] ?? '')}/repos/${encodeURIComponent(repository.path[1] ?? '')}/pull-requests/${number}`,
    reviewers: (api, at, reviewers) =>
      Effect.gen(function* () {
        const now = yield* api.request({ path: at })
        const current = yield* answerOf(
          'bitbucket_dc',
          Schema.Struct({
            version: Schema.Number,
            reviewers: Schema.Array(Schema.Struct({ user: Schema.Struct({ name: Schema.String }) })),
          }),
          now.body,
        )
        return {
          method: 'PUT',
          path: at,
          body: {
            version: current.version,
            reviewers: [...new Set([...current.reviewers.map((one) => one.user.name), ...reviewers])].map((name) => ({ user: { name } })),
          },
        }
      }),
    // A comment's state, at the version it was read.
    resolve: (api, at, _url, thread, resolved) =>
      Effect.gen(function* () {
        const path = `${at}/comments/${encodeURIComponent(thread)}`
        const current = yield* api.request({ path })
        const { version } = yield* answerOf('bitbucket_dc', Schema.Struct({ version: Schema.Number }), current.body)
        return { method: 'PUT', path, body: { version, state: resolved ? 'RESOLVED' : 'OPEN' } }
      }),
    draft: (api, at) =>
      Effect.gen(function* () {
        const raw = yield* api.request({ path: at })
        const { version } = yield* answerOf('bitbucket_dc', Schema.Struct({ version: Schema.Number }), raw.body)
        return { method: 'PUT', path: at, body: { version, draft: true } }
      }),
  },
}

export const makeBitbucketDataCenter = (options: AdapterOptions): CodeHost => {
  const product = 'bitbucket_dc' as const
  const api = withoutTrailingSlashes(options.apiUrl)
  const web = withoutTrailingSlashes(options.webUrl)
  // Build statuses have their own API, beside the main one.
  const rest = api.replace(/\/api\/[^/]+$/, '')
  const raw = makeHttp({ product, fetch: options.fetch, authorization: Effect.map(options.credential, authorizationOf) })

  /** Who the token signs in as: Data Center has no endpoint for it, but says so in a header of every answer. */
  const whoami = Effect.flatMap(raw.headers(`${api}/application-properties`), (headers) => {
    const name = headers.get('x-ausername')
    return name === null
      ? Effect.fail(new ConnectorFailed({ product, reason: 'unauthorized', message: 'Bitbucket signed no one in with the token' }))
      : Effect.succeed({ name, id: headers.get('x-auserid') })
  })

  /** Data Center's 401 is also its word for an account that may not do something: only a token that signs no one in is unauthorized. */
  const allowed = <A>(effect: Effect.Effect<A, ConnectorFailed>) =>
    Effect.catchIf(
      effect,
      (error) => error.status === 401,
      (error) =>
        Effect.flatMap(whoami, () =>
          Effect.fail(new ConnectorFailed({ product, reason: 'forbidden', status: 401, message: error.message })),
        ),
    )
  const http: Pick<Http, 'json' | 'cached'> = {
    json: (schema, method, url, body) => allowed(raw.json(schema, method, url, body)),
    cached: (schema, url) => allowed(raw.cached(schema, url)),
  }

  const repo = (project: string, slug: string) => `${api}/projects/${encodeURIComponent(project)}/repos/${encodeURIComponent(slug)}`
  /** A repository's page: its own link without `/browse`, or else under its project, a person's (`~user`) too. */
  const webOf = (answer: {
    readonly slug: string
    readonly project: { readonly key: string }
    readonly links?: typeof ReachedRepository.Type.links
  }) => answer.links?.self?.[0]?.href.replace(/\/browse\/?$/, '') ?? `${web}/projects/${answer.project.key}/repos/${answer.slug}`
  const base = (repository: Repository) => repo(repository.path[0] ?? '', repository.path[1] ?? '')
  const pull = (repository: Repository, number: number) => `${base(repository)}/pull-requests/${number}`

  /** The server's version, as it says; null where it doesn't. Read once a launch, as a server's version rarely changes under it. */
  let version: string | null | undefined
  const versionOf = Effect.suspend(() =>
    version !== undefined
      ? Effect.succeed(version)
      : raw.json(Schema.Struct({ version: Schema.String }), 'GET', `${api}/application-properties`).pipe(
          Effect.map((answer) => answer.version),
          Effect.orElseSucceed(() => null),
          Effect.tap((said) => Effect.sync(() => void (version = said))),
        ),
  )
  /** Whether the server merges a pull request by itself once it can: auto-merge, from 8.15. */
  const autoMerges = Effect.map(versionOf, (said) => said !== null && atLeast(said, [8, 15]))
  const noAutoMerge = new ConnectorFailed({
    product,
    reason: 'rejected',
    message: 'This Bitbucket Data Center has no auto-merge (from 8.15)',
  })
  /** Whether a pull request is set to merge by itself; null where the server couldn't say. */
  const autoMergeOf = (repository: Repository, number: number) =>
    http.json(Schema.Struct({ autoMergeEnabled: Schema.optional(Schema.Boolean) }), 'GET', `${pull(repository, number)}/auto-merge`).pipe(
      Effect.map((answer) => answer.autoMergeEnabled !== false),
      Effect.catchIf(
        (error) => error.status === 404,
        () => Effect.succeed(false),
      ),
      Effect.orElseSucceed(() => null),
    )

  /** Every page of a list, by `start`, within a bound. */
  const all = <A>(item: Schema.Codec<A, unknown>, url: string) =>
    Effect.gen(function* () {
      const found: Array<A> = []
      let start: number | null | undefined = 0
      for (let page = 0; page < PAGES && start != null; page += 1) {
        const answer: {
          readonly values: ReadonlyArray<A>
          readonly isLastPage?: boolean | undefined
          readonly nextPageStart?: number | null | undefined
        } = yield* http.cached(Page(item), `${url}?limit=100&start=${start}`)
        found.push(...answer.values)
        start = answer.isLastPage === false ? answer.nextPageStart : null
      }
      return found
    })

  const account: Effect.Effect<Account, ConnectorFailed> = Effect.gen(function* () {
    const me = yield* whoami
    // The name the header gives, found among the users for the rest; a service account may not be listed.
    const users = yield* http
      .json(Page(UserAnswer), 'GET', `${api}/users?filter=${encodeURIComponent(me.name)}&limit=100`)
      .pipe(Effect.orElseSucceed(() => ({ values: [] })))
    const user = users.values.find((found) => found.name.toLowerCase() === me.name.toLowerCase())
    return user === undefined
      ? { id: me.id ?? me.name, login: me.name, name: null }
      : { id: String(user.id), login: user.name, name: user.displayName ?? null }
  })

  const changeOf = (repository: Repository, answer: PullAnswer): ChangeRequest => ({
    // Numbers are only the repository's own, so the repository names it too.
    id: `${repository.id}:${answer.id}`,
    number: answer.id,
    title: answer.title,
    body: answer.description ?? '',
    url: answer.links?.self?.[0]?.href ?? `${repository.webUrl}/pull-requests/${answer.id}`,
    state: answer.state === 'MERGED' ? 'merged' : answer.state === 'OPEN' ? 'open' : 'closed',
    draft: answer.draft === true,
    source: answer.fromRef.displayId,
    target: answer.toRef.displayId,
    headSha: answer.fromRef.latestCommit ?? null,
    ...(answer.state === 'MERGED' && answer.properties?.mergeCommit !== undefined ? { mergeCommit: answer.properties.mergeCommit.id } : {}),
    author: answer.author == null ? null : personOf(answer.author.user),
    // Data Center counts neither lines nor files on a pull request.
    additions: null,
    deletions: null,
    changedFiles: null,
    updatedAt: iso(answer.updatedDate),
    ...conflictsOf(answer.properties?.mergeResult),
    // Where its branch is: the repository's own, or a fork's, by its project and slug.
    headRepository: within(repository, answer.fromRef) ? null : [answer.fromRef.repository.project.key, answer.fromRef.repository.slug],
  })

  /** A pull request as a list gives it: where its reviewers left it, and no word of its checks, which a list doesn't say. */
  const listedOf = (repository: Repository, answer: PullAnswer): ListedChange => {
    const said = answer.reviewers ?? []
    const fork = within(repository, answer.fromRef) ? null : answer.fromRef.repository.project.key
    return {
      ...changeOf(repository, answer),
      // Never read from a list: what it says is read with the pull request.
      body: '',
      forkOwner: fork,
      reviewDecision: said.some((one) => one.status === 'NEEDS_WORK')
        ? 'changes_requested'
        : said.some((one) => one.status === 'APPROVED')
          ? 'approved'
          : null,
      checks: null,
      ...(answer.closedDate == null ? {} : { endedAt: iso(answer.closedDate) }),
    }
  }

  /**
   * A repository's pull requests, newest change first: by author, and asking
   * the account to review, as Data Center filters by role; by words, as its
   * filter text finds them, kept to those with them in the title; and drafts,
   * which only some versions filter. Narrowed here, it reads page after page,
   * within a bound, until it has more than asked or the list ends: a first
   * page with none to keep doesn't hide those on the next.
   */
  const listChanges = (repository: Repository, query: ChangeQuery) =>
    Effect.gen(function* () {
      const limit = Math.min(Math.max(query.limit, 1), LISTED_PAGE)
      const author = query.author?.trim().replace(/^@/, '')
      const words = query.text?.trim().toLowerCase() ?? ''
      // Narrowed here as well as there: a page as full as it can be, so as many as asked are left.
      const narrowed = words !== '' || query.draft !== undefined
      const params = new URLSearchParams({
        state: LISTED_STATES[query.state],
        order: 'NEWEST',
        limit: String(narrowed ? LISTED_PAGE : limit),
      })
      if (author !== undefined && author !== '') {
        params.set('role.1', 'AUTHOR')
        params.set('username.1', author)
      }
      if (query.reviewRequested === true) {
        params.set('role.2', 'REVIEWER')
        params.set('username.2', (yield* whoami).name)
      }
      if (words !== '') params.set('filterText', words)
      const kept: Array<PullAnswer> = []
      let start: number | null | undefined = 0
      let ended = false
      for (let read = 0; read < (narrowed ? PAGES : 1) && start != null && kept.length <= limit; read += 1) {
        const page: typeof ListedPage.Type = yield* http.cached(
          ListedPage,
          `${base(repository)}/pull-requests?${params.toString()}&start=${start}`,
        )
        kept.push(
          ...page.values.filter(
            (answer) =>
              (words === '' || answer.title.toLowerCase().includes(words)) &&
              (query.draft === undefined || (answer.draft === true) === query.draft),
          ),
        )
        ended = page.isLastPage !== false
        start = ended ? null : page.nextPageStart
      }
      const found = kept.toSorted((a, b) => b.updatedDate - a.updatedDate)
      return {
        changes: found.slice(0, limit).map((answer) => listedOf(repository, answer)),
        more: found.length > limit || !ended,
      } satisfies ChangeList
    }).pipe(Effect.mapError(lacking('Repository read')))

  /** Whether this repository is the one a ref is in. */
  const within = (repository: Repository, ref: typeof RefAnswer.Type) =>
    ref.repository.project.key.toLowerCase() === (repository.path[0] ?? '').toLowerCase() && ref.repository.slug === repository.path[1]

  const findChanges = (repository: Repository, source: string, from?: Repository) =>
    Effect.map(
      http.json(
        Page(PullAnswer),
        'GET',
        // Outgoing from the repository the branch is on: a fork's, for one into the repository it was forked from.
        `${base(from ?? repository)}/pull-requests?at=${encodeURIComponent(`refs/heads/${source}`)}&direction=OUTGOING&state=OPEN`,
      ),
      (pulls) =>
        // Outgoing includes one from this branch to a fork's parent; only one into this repository counts.
        pulls.values
          .filter((answer) => answer.fromRef.id === `refs/heads/${source}` && within(repository, answer.toRef))
          .map((answer) => changeOf(repository, answer)),
    )

  const findChange = (repository: Repository, source: string, from?: Repository) =>
    Effect.map(findChanges(repository, source, from), (found) => found[0] ?? null)

  /** Whether someone can write to the repository, as Data Center's search of its users by permission says. */
  const memberOf = (repository: Repository, user: UserAnswer) =>
    Effect.map(
      http.cached(
        Page(UserAnswer),
        `${api}/users?filter=${encodeURIComponent(user.name)}&permission=REPO_WRITE&permission.projectKey=${encodeURIComponent(repository.path[0] ?? '')}&permission.repositorySlug=${encodeURIComponent(repository.path[1] ?? '')}&limit=100`,
      ),
      (users) => users.values.some((found) => found.id === user.id),
    )

  /** A thread's top-level comment, with all its replies, from one of them: by its parents, within a bound. Null for one since deleted. */
  const topOf = (repository: Repository, number: number, id: number) =>
    Effect.gen(function* () {
      const comment = (at: number) => http.json(CommentAnswer, 'GET', `${pull(repository, number)}/comments/${at}`)
      let top = yield* comment(id)
      for (let step = 0; step < DEPTH && top.parent != null; step += 1) top = yield* comment(top.parent.id)
      return top
    }).pipe(
      Effect.catchIf(
        (error) => error.reason === 'not_found',
        () => Effect.succeed(null),
      ),
    )

  const commentOf = (repository: Repository, number: number, comment: CommentAnswer, thread: Thread, member: boolean): Comment => ({
    id: String(comment.id),
    author: personOf(comment.author),
    member,
    body: comment.text ?? '',
    at: iso(comment.updatedDate),
    url: `${repository.webUrl}/pull-requests/${number}/overview?commentId=${comment.id}`,
    threadId: thread.id,
    path: thread.path,
    line: thread.line,
  })

  const pushTarget = (repository: Repository) =>
    Effect.map(options.credential, (credential) => ({
      url: `${web}/scm/${(repository.path[0] ?? '').toLowerCase()}/${repository.path[1] ?? ''}.git`,
      // Git takes an HTTP access token as the API does: a bearer header.
      header: `Authorization: ${authorizationOf(credential)}`,
    }))

  return {
    product,
    words: { noun: 'pull request', short: 'PR', prefix: '#' },
    capabilities: { drafts: true, checkLogs: false, threads: true, reviews: true, pictures: false, reopen: true, rerun: false },
    hosting: BITBUCKET_DC_HOSTING,
    ...makeBitbucketDataCenterReleases({
      http,
      base,
      rest,
      builds: (sha) => all(BuildAnswer, `${rest}/build-status/latest/commits/${encodeURIComponent(sha)}`),
      buildState,
    }),
    account,
    repository: (path) =>
      Effect.gen(function* () {
        // A link's `PROJECT/repo`, an SSH remote's `project/repo`, an HTTPS remote's `scm/project/repo`, perhaps under the server's own path.
        const [project = '', slug = ''] = path.slice(-2)
        const answer = yield* http.cached(RepositoryAnswer, repo(project, slug))
        const here = repo(answer.project.key, answer.slug)
        const branch = yield* http.cached(Schema.Struct({ displayId: Schema.String }), `${here}/default-branch`)
        // Whether the account can push: the repositories it may write to, by this one's name; no admin needed.
        const writable = yield* http.cached(
          Page(Schema.Struct({ id: Schema.Number })),
          `${api}/repos?projectkey=${encodeURIComponent(answer.project.key)}&name=${encodeURIComponent(answer.name)}&permission=REPO_WRITE&limit=100`,
        )
        const { enabled, chosen } = strategiesOf(yield* http.cached(Settings, `${here}/settings/pull-requests`))
        return {
          id: String(answer.id),
          path: [answer.project.key, answer.slug],
          defaultBranch: branch.displayId,
          webUrl: webOf(answer),
          canPush: writable.values.some((found) => found.id === answer.id),
          merges: mergesOf(enabled, chosen),
          parent:
            answer.origin == null
              ? null
              : {
                  path: [answer.origin.project.key, answer.origin.slug],
                  ...((answer.origin.links?.clone ?? []).length === 0
                    ? {}
                    : { addresses: (answer.origin.links?.clone ?? []).map((link) => link.href) }),
                },
        }
      }),
    findChange,
    findChanges,
    openChange: (repository, change) =>
      Effect.gen(function* () {
        // One already open from the branch is the one: adopted, not duplicated.
        const open = yield* findChange(repository, change.source, change.from)
        if (open !== null) return open
        const at = { slug: repository.path[1], project: { key: repository.path[0] } }
        const on = change.from === undefined ? at : { slug: change.from.path[1], project: { key: change.from.path[0] } }
        return yield* http
          .json(PullAnswer, 'POST', `${base(repository)}/pull-requests`, {
            title: change.title,
            description: change.body,
            fromRef: { id: `refs/heads/${change.source}`, repository: on },
            toRef: { id: `refs/heads/${change.target}`, repository: at },
            // A server older than 8.18 opens it ready.
            draft: change.draft,
          })
          .pipe(
            Effect.map((answer) => changeOf(repository, answer)),
            // Opened by someone else meanwhile, Data Center's 409: theirs is the one.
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
    allowance: () => raw.allowance(),
    change: (repository, number, ask) =>
      Effect.gen(function* () {
        const change = changeOf(repository, yield* http.cached(PullAnswer, pull(repository, number)))
        if (ask?.queue !== true || change.state !== 'open' || !(yield* autoMerges)) return change
        // Whether it is set to merge by itself: asked only where the server has auto-merge; unsaid where it couldn't say.
        const set = yield* autoMergeOf(repository, number)
        return set === null ? change : { ...change, autoMerge: set }
      }),
    mergeRules: (repository, change) =>
      Effect.gen(function* () {
        const url = pull(repository, change.number)
        const [now, merge] = yield* Effect.all([http.cached(PullAnswer, url), http.json(DataCenterMerge, 'GET', `${url}/merge`)], {
          concurrency: 'unbounded',
        })
        return dataCenterRulesOf({ reviewers: now.reviewers ?? [], merge })
      }),
    markReady: (repository, change) =>
      Effect.gen(function* () {
        const now = yield* http.json(PullAnswer, 'GET', pull(repository, change.number))
        if (now.draft !== true) return changeOf(repository, now)
        // At the version read, with what it has sent back, so nothing else changes: reviewers left out would be taken off.
        const ready = yield* http.json(PullAnswer, 'PUT', pull(repository, change.number), {
          version: now.version,
          title: now.title,
          description: now.description ?? '',
          reviewers: (now.reviewers ?? []).map((reviewer) => ({ user: { name: reviewer.user.name } })),
          draft: false,
        })
        return changeOf(repository, ready)
      }),
    merge: (repository, change, how) =>
      Effect.gen(function* () {
        const url = pull(repository, change.number)
        const now = yield* nothingDone(http.json(PullAnswer, 'GET', url))
        const head = now.fromRef.latestCommit ?? null
        // The head Althar last saw, or a 409 as GitHub's; the version read guards the moment between.
        if (change.headSha !== null && head !== null && head !== change.headSha)
          return yield* new ConnectorFailed({
            product,
            reason: 'rejected',
            status: 409,
            message: `The pull request moved on to ${head.slice(0, 12)} since ${change.headSha.slice(0, 12)} was seen`,
          })
        const { enabled, chosen } = strategiesOf(yield* nothingDone(http.cached(Settings, `${base(repository)}/settings/pull-requests`)))
        // The way asked for, where the repository allows one of its strategies; else the one it chose.
        const strategy =
          (how?.method === undefined
            ? undefined
            : STRATEGIES.find(([one, method]) => method === how.method && enabled.includes(one))?.[0]) ?? strategyOf(enabled, chosen)
        if (how?.auto === true) {
          if (!(yield* autoMerges)) return yield* noAutoMerge
          // Data Center merges it once its builds and merge checks pass, as it would by the button.
          yield* http.json(Schema.Unknown, 'POST', `${url}/auto-merge`, strategy === undefined ? {} : { strategyId: strategy })
          return { ...changeOf(repository, now), autoMerge: true }
        }
        const merged = yield* http
          .json(PullAnswer, 'POST', `${url}/merge?version=${now.version}`, strategy === undefined ? {} : { strategyId: strategy })
          .pipe(
            Effect.catchIf(
              (error) => error.status === 409,
              (error) =>
                Effect.gen(function* () {
                  // 409 is Data Center's word for a version out of date and for a merge it won't make: asking whether it can says which.
                  const can = yield* nothingDone(http.json(Mergeability, 'GET', `${url}/merge`))
                  if (can.canMerge) return yield* Effect.fail(error)
                  const why = (can.vetoes ?? []).flatMap((veto) => {
                    const words = veto.detailedMessage ?? veto.summaryMessage ?? ''
                    return words === '' ? [] : [words]
                  })
                  return yield* new ConnectorFailed({
                    product,
                    reason: 'rejected',
                    message: why.length > 0 ? why.join(' ') : error.message,
                  })
                }),
            ),
          )
        return changeOf(repository, merged)
      }),
    mergeWays: () =>
      Effect.gen(function* () {
        const version = yield* versionOf
        return { queue: null, autoMerge: yield* autoMerges, server: version === null ? null : `Bitbucket Data Center ${version}` } as const
      }),
    // Data Center has no merge queue: Althar's own line stands in, with auto-merge as its merge.
    enqueue: () => Effect.fail(new ConnectorFailed({ product, reason: 'rejected', message: 'Bitbucket Data Center has no merge queue' })),
    leaveQueue: (repository, change) =>
      Effect.gen(function* () {
        if (!(yield* autoMerges) || (yield* autoMergeOf(repository, change.number)) !== true) return { ...change, autoMerge: false }
        yield* http.json(Schema.Unknown, 'DELETE', `${pull(repository, change.number)}/auto-merge`).pipe(
          Effect.catchIf(
            (error) => error.status === 404,
            () => Effect.void,
          ),
        )
        return { ...change, autoMerge: false }
      }),
    branchHead: (repository, branch) =>
      Effect.gen(function* () {
        const answer = yield* http.json(
          Schema.Struct({ values: Schema.Array(Schema.Struct({ displayId: Schema.String, latestCommit: Schema.String })) }),
          'GET',
          `${base(repository)}/branches?filterText=${encodeURIComponent(branch)}&limit=100`,
        )
        const found = answer.values.find((one) => one.displayId === branch)
        if (found === undefined) return yield* new ConnectorFailed({ product, reason: 'not_found', message: `No branch ${branch}` })
        return found.latestCommit
      }),
    // By the user Data Center links its author to, a service account a bot; else as git names them.
    madeBy: (repository, sha) =>
      Effect.map(http.json(CommitAnswer, 'GET', `${base(repository)}/commits/${encodeURIComponent(sha)}`), ({ author }) =>
        author.id === undefined
          ? authorAsCommitted({ name: author.name, email: author.emailAddress ?? '' }, botName(author.name))
          : personOf({ id: author.id, name: author.name, displayName: author.displayName, type: author.type }),
      ),
    // No commit of `sha` that the branch lacks: it is in the branch already.
    contains: (repository, change, sha) =>
      change.headSha === null
        ? Effect.succeed(false)
        : Effect.map(
            http.json(
              Schema.Struct({ values: Schema.Array(Schema.Unknown) }),
              'GET',
              `${base(repository)}/commits?since=${encodeURIComponent(change.headSha)}&until=${encodeURIComponent(sha)}&limit=1`,
            ),
            (answer) => answer.values.length === 0,
          ),
    // Bitbucket's word for closing one unmerged is declining it: at the version read, as merging is.
    closeChange: (repository, change) =>
      Effect.gen(function* () {
        const now = yield* http.json(PullAnswer, 'GET', pull(repository, change.number))
        if (now.state !== 'OPEN') return changeOf(repository, now)
        return changeOf(
          repository,
          yield* http.json(PullAnswer, 'POST', `${pull(repository, change.number)}/decline?version=${now.version}`, {}),
        )
      }),
    reopenChange: (repository, change) =>
      Effect.gen(function* () {
        const now = yield* http.json(PullAnswer, 'GET', pull(repository, change.number))
        if (now.state === 'OPEN') return changeOf(repository, now)
        if (now.state === 'MERGED') return yield* mergedForGood(product, { noun: 'pull request', short: 'PR', prefix: '#' }, change.number)
        return changeOf(
          repository,
          yield* http.json(PullAnswer, 'POST', `${pull(repository, change.number)}/reopen?version=${now.version}`, {}),
        )
      }),
    // At the version read, with what it has sent back, as marking it ready does: reviewers left out would be taken off.
    editChange: (repository, change, edit) =>
      Effect.gen(function* () {
        const now = yield* http.json(PullAnswer, 'GET', pull(repository, change.number))
        const edited = yield* http.json(PullAnswer, 'PUT', pull(repository, change.number), {
          version: now.version,
          title: edit.title ?? now.title,
          description: edit.body ?? now.description ?? '',
          reviewers: (now.reviewers ?? []).map((reviewer) => ({ user: { name: reviewer.user.name } })),
          ...(now.draft === undefined ? {} : { draft: now.draft }),
          ...(edit.base === undefined ? {} : { toRef: { id: `refs/heads/${edit.base}`, repository: now.toRef.repository } }),
        })
        return changeOf(repository, edited)
      }),
    deleteBranch: (repository, change) =>
      Effect.gen(function* () {
        const now = yield* http.json(PullAnswer, 'GET', pull(repository, change.number))
        if (now.state === 'OPEN') return yield* stillOpen(product, { noun: 'pull request', short: 'PR', prefix: '#' }, change.number)
        // Its branch is where it came from, a fork's for one from a fork, and goes by the branch utilities, beside the main API.
        const on = now.fromRef.repository
        yield* http
          .json(
            Schema.Unknown,
            'DELETE',
            `${rest}/branch-utils/latest/projects/${encodeURIComponent(on.project.key)}/repos/${encodeURIComponent(on.slug)}/branches`,
            { name: now.fromRef.id, dryRun: false },
          )
          .pipe(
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
    checks: (_repository, sha) =>
      Effect.map(all(BuildAnswer, `${rest}/build-status/latest/commits/${encodeURIComponent(sha)}`), (builds) =>
        builds.map((build): Check => ({
          id: `status:${build.key}`,
          name: build.name ?? build.key,
          state: buildState(build.state),
          url: build.url ?? null,
          summary: build.description != null && build.description !== '' ? build.description : null,
        })),
      ),
    // A build's log is the build server's, which Althar isn't signed in to.
    checkLog: () => Effect.succeed(null),
    rerun: (_repository, check) => Effect.fail(notOurBuild(product, check)),
    activity: (repository, number, cursor) =>
      Effect.gen(function* () {
        const activities = yield* all(ActivityAnswer, `${pull(repository, number)}/activities`)
        // Each top-level comment's activity holds it as it is now, with every reply: one thread, at its place in the diff.
        const said: Array<{ readonly comment: CommentAnswer; readonly thread: Thread }> = []
        const walk = (comment: CommentAnswer, thread: Thread) => {
          if (comment.pending !== true) said.push({ comment, thread })
          for (const reply of comment.comments ?? []) walk(reply, thread)
        }
        for (const activity of activities)
          if (activity.action === 'COMMENTED' && activity.commentAction === 'ADDED' && activity.comment !== undefined)
            walk(activity.comment, { id: String(activity.comment.id), ...placeOf(activity.commentAnchor) })
        // A reply since the cursor in a thread begun before the activities read: its top-level comment is found from it, up.
        const known = new Set(said.map(({ comment }) => comment.id))
        for (const activity of activities)
          if (
            activity.action === 'COMMENTED' &&
            activity.commentAction === 'REPLIED' &&
            activity.comment !== undefined &&
            !known.has(activity.comment.id) &&
            (cursor === null || iso(activity.createdDate) >= cursor)
          ) {
            const top = yield* topOf(repository, number, activity.comment.id)
            if (top === null) continue
            const before = said.length
            walk(top, { id: String(top.id), ...placeOf(top.anchor) })
            for (const { comment } of said.slice(before)) known.add(comment.id)
          }
        const fresh = said.filter(({ comment }) => cursor === null || iso(comment.updatedDate) >= cursor)
        const verdicts = activities.flatMap((activity) => {
          const verdict: Verdict | undefined =
            activity.action === 'APPROVED' ? 'approved' : activity.action === 'REVIEWED' ? 'changes_requested' : undefined
          return verdict === undefined || (cursor !== null && iso(activity.createdDate) < cursor) ? [] : [{ verdict, activity }]
        })
        // Asked once per author: whether they can write to the repository.
        const members = new Map<number, boolean>()
        for (const user of [...fresh.map(({ comment }) => comment.author), ...verdicts.map(({ activity }) => activity.user)])
          if (!members.has(user.id)) members.set(user.id, yield* memberOf(repository, user))
        const comments = fresh.map(({ comment, thread }) =>
          commentOf(repository, number, comment, thread, members.get(comment.author.id) === true),
        )
        const reviews = verdicts.map(({ verdict, activity }): Review => ({
          id: String(activity.id),
          author: personOf(activity.user),
          member: members.get(activity.user.id) === true,
          verdict,
          body: '',
          at: iso(activity.createdDate),
          url: `${repository.webUrl}/pull-requests/${number}/overview`,
        }))
        const at = [...comments.map((comment) => comment.at), ...reviews.map((review) => review.at)]
        const next = at.reduce((latest, one) => (one > latest ? one : latest), cursor ?? '')
        const byTime = <T extends { readonly at: string }>(items: ReadonlyArray<T>) => items.toSorted((a, b) => (a.at < b.at ? -1 : 1))
        return { comments: byTime(comments), reviews: byTime(reviews), cursor: next } satisfies Activity
      }),
    reply: (repository, number, reply) =>
      Effect.map(
        http.json(CommentAnswer, 'POST', `${pull(repository, number)}/comments`, {
          text: reply.body,
          ...(reply.threadId === null ? {} : { parent: { id: Number(reply.threadId) } }),
        }),
        // Althar's own reply: whether it counts as a member's doesn't matter, it is known by its receipt.
        (comment) => commentOf(repository, number, comment, { id: reply.threadId ?? String(comment.id), path: null, line: null }, true),
      ),
    changeToReview: (repository, number) =>
      Effect.gen(function* () {
        const one = yield* http.json(PullAnswer, 'GET', pull(repository, number))
        const source = [one.fromRef.repository.project.key, one.fromRef.repository.slug]
        return {
          ...changeOf(repository, one),
          fork: source.join('/').toLowerCase() === repository.path.join('/').toLowerCase() ? null : source,
          baseSha: one.toRef.latestCommit ?? null,
          member: one.author == null ? false : yield* memberOf(repository, one.author.user),
        }
      }),
    postReview: (repository, number, review) => postHostReview(product, http, pull(repository, number), review, account),
    pushTarget,
    // Every repository the account can read, as far as `paged` follows: Data Center keeps no time of the last push to list them by.
    repositories: () =>
      paged(0, (start) =>
        Effect.map(http.json(Page(ReachedRepository), 'GET', `${api}/repos?permission=REPO_READ&limit=100&start=${start}`), (page) => ({
          items: page.values.map((found): ListedRepository => ({
            path: [found.project.key, found.slug],
            description: found.description == null || found.description === '' ? null : found.description,
            private: found.public !== true,
            pushedAt: null,
            webUrl: webOf(found),
            archived: found.archived === true,
          })),
          next: page.isLastPage === false && page.nextPageStart != null ? page.nextPageStart : undefined,
        })),
      ),
    /*
     * The account's own project (`~user`), then each project it administers:
     * Data Center makes a repository in a project only for its admins. One
     * of the account's own may be turned off on the server: refused then.
     */
    owners: () =>
      Effect.gen(function* () {
        const me = yield* whoami
        const [users, projects] = yield* Effect.all(
          [
            http
              .json(Page(Owner), 'GET', `${api}/users?filter=${encodeURIComponent(me.name)}&limit=100`)
              .pipe(Effect.orElseSucceed(() => ({ values: [] }))),
            paged(0, (start) =>
              Effect.map(
                http.json(Page(ProjectAnswer), 'GET', `${api}/projects?permission=PROJECT_ADMIN&limit=100&start=${start}`),
                (page) => ({
                  items: page.values,
                  next: page.isLastPage === false && page.nextPageStart != null ? page.nextPageStart : undefined,
                }),
              ),
            ),
          ],
          { concurrency: 2 },
        )
        const user = users.values.find((found) => found.name.toLowerCase() === me.name.toLowerCase())
        // Its own project's key is `~` and its slug, in upper case: the slug is its name, but for what an address can't hold.
        const own = `~${(user?.slug ?? me.name).toUpperCase()}`
        return [
          { id: own, name: user?.displayName ?? me.name, kind: 'user' as const },
          ...projects
            .filter((project) => project.key.toUpperCase() !== own)
            .map((project) => ({ id: project.key, name: project.name, kind: 'project' as const })),
        ]
      }),
    // Empty: Data Center makes none other, and takes its first push as it is.
    createRepository: (made) =>
      Effect.gen(function* () {
        const answer = yield* http
          .json(RepositoryAnswer, 'POST', `${api}/projects/${encodeURIComponent(made.owner.id)}/repos`, {
            name: made.name,
            scmId: 'git',
            public: !made.private,
            ...(made.description === undefined || made.description === '' ? {} : { description: made.description }),
          })
          .pipe(
            // A project Data Center hides from the account is one it may not make a repository in.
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
        const here = repo(answer.project.key, answer.slug)
        // Made, it stays made: what is read after is read as `repository` reads it, and taken as a new one is where the server won't say.
        const branch = yield* http
          .cached(Schema.Struct({ displayId: Schema.String }), `${here}/default-branch`)
          .pipe(Effect.orElseSucceed(() => ({ displayId: 'main' })))
        const settings = yield* http.cached(Settings, `${here}/settings/pull-requests`).pipe(Effect.orElseSucceed(() => ({})))
        const { enabled, chosen } = strategiesOf(settings)
        return {
          id: String(answer.id),
          path: [answer.project.key, answer.slug],
          defaultBranch: branch.displayId,
          webUrl: webOf(answer),
          // The account made it, so it may push to it.
          canPush: true,
          merges: mergesOf(enabled, chosen),
        } satisfies Repository
      }),
  }
}

/*
 * What a Bitbucket Data Center connection can do. Its server answers
 * first, and says who the token signs in as in a header. What an HTTP access
 * token itself may do can't be read: only an account that can't write to a
 * repository, which no token of it then can, is certain.
 */

export const accessBitbucketDataCenter: Access = (input) =>
  Effect.gen(function* () {
    const api = withoutTrailingSlashes(input.apiUrl)
    const ask = (url: string) => probe(input, url)

    const properties = yield* ask(`${api}/application-properties`)
    const server = serverLine('server', input.webUrl, properties)
    if (properties.status === 0) return stopped([server])
    const name = properties.headers.get('x-ausername')
    // The properties answer anyone: no one named in the header is a token the server didn't take.
    if (!answered(properties) || name === null)
      return stopped([server, line('account', 'no', { reason: answered(properties) ? { kind: 'refused' } : refusalOf(properties) })])
    const users = yield* ask(`${api}/users?filter=${encodeURIComponent(name)}&limit=100`)
    const user = (answered(users) ? readAs(Page(UserAnswer), users) : undefined)?.values.find(
      (found) => found.name.toLowerCase() === name.toLowerCase(),
    )
    const account =
      user === undefined
        ? { id: properties.headers.get('x-auserid') ?? name, login: name, name: null }
        : { id: String(user.id), login: user.name, name: user.displayName ?? null }

    const reached = yield* Effect.forEach(
      input.repositories,
      (path) =>
        Effect.gen(function* () {
          // A remote's path may say more than `PROJECT/repo`: the last two are the repository.
          const [project = '', slug = ''] = path.slice(-2)
          const answer = yield* ask(`${api}/projects/${encodeURIComponent(project)}/repos/${encodeURIComponent(slug)}`)
          if (!answered(answer))
            return {
              path,
              // Data Center's 401 is also its word for a repository the account may not see.
              missed:
                answer.status === 404 || answer.status === 401 || answer.status === 403
                  ? { kind: 'unseen', names: [path.join('/')], url: null }
                  : failedOf(answer),
            } satisfies Reached<boolean | null>
          const found = readAs(RepositoryAnswer, answer)
          if (found === undefined) return { path, missed: UNREADABLE } satisfies Reached<boolean | null>
          // Whether the account may write there, as the adapter asks: the repositories it may write to, by this one's name.
          const writable = yield* ask(
            `${api}/repos?projectkey=${encodeURIComponent(found.project.key)}&name=${encodeURIComponent(found.name)}&permission=REPO_WRITE&limit=100`,
          )
          const listed = answered(writable) ? readAs(Page(Schema.Struct({ id: Schema.Number })), writable) : undefined
          return { path, seen: listed === undefined ? null : listed.values.some((one) => one.id === found.id) } satisfies Reached<
            boolean | null
          >
        }),
      { concurrency: 4 },
    )
    const writes = seenOf(reached)
    const role: AccessReason = { kind: 'role', role: null }
    // The account can't write to one: neither can its token. Where it can, the token's own permission isn't said.
    const cannot = writes.includes(false)

    return {
      account,
      lines: [
        server,
        line('account', 'ok', { fact: account.login }),
        ...(reached.length > 0 ? [reachLine(reached, null)] : []),
        cannot ? line('push', 'no', { reason: role }) : line('push', 'unknown', { reason: UNSAID }),
        cannot ? line('changes', 'no', { reason: role }) : line('changes', 'unknown', { reason: UNSAID }),
      ],
      expiresAt: null,
      scopes: null,
    }
  })
