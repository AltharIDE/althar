import { Clock, Effect, Schema } from 'effect'

import {
  type Access,
  type AccessInput,
  type AccessLine,
  type AccessNeed,
  type AccessReason,
  line,
  type RepositoryAccess,
} from '../../checks/access'
import { type AdapterOptions, authorizationOf } from '../../credentials/credential'
import { mergeInCopy } from '../branchCopy'
import { authorAsCommitted, botName, mentioned } from '../mentions'
import { ConnectorFailed, nothingDone, onceDone } from '../../http/errors'
import { makeHttp, paged, withoutTrailingSlashes } from '../../http/http'
import { makeGitHubReleases } from './githubReleases'
import { mergeRulesOf, mergeRulesQuery, NEWER_FIELDS, NO_RULESETS, PullRulesAnswer, RulesetsAnswer, rulesetsOf } from './githubRules'
import type {
  Account,
  Activity,
  ChangeList,
  ChangeQuery,
  ChangeRequest,
  ChangeToReview,
  Check,
  CheckState,
  Choice,
  ChosenField,
  CodeHost,
  Comment,
  Container,
  Hosting,
  Issue,
  IssueComment,
  IssueField,
  IssuePage,
  IssueQuery,
  ListedChange,
  ListedRepository,
  MergeMethod,
  MergeRules,
  Person,
  BranchUpdate,
  Repository,
  Review,
  ReviewEvent,
  StatusCategory,
  Tracker,
  TrackerCapabilities,
  Verdict,
} from '../../model/model'
import {
  answerOf,
  branchPath,
  cantChange,
  cantFind,
  cantTake,
  filtersOf,
  inIssueState,
  issueMatches,
  lacking,
  leftAsItIs,
  mergedForGood,
  noPictures,
  notOpen,
  pageAt,
  plainPage,
  stillOpen,
  unchangeable,
  unfindable,
} from '../../model/model'
import {
  type Answer,
  answered,
  failedOf,
  limited,
  probe,
  pushAnswer,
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
 * GitHub, and GitHub Enterprise Server: a code host over its REST API (and
 * GraphQL for the two things REST can't do, marking a draft ready and
 * resolving a thread), and a tracker of its issues. An instance's API is at
 * `/api/v3`, its GraphQL at `/api/graphql`.
 */

const User = Schema.Struct({
  id: Schema.Number,
  login: Schema.String,
  name: Schema.optional(Schema.NullOr(Schema.String)),
  type: Schema.optional(Schema.String),
})
type User = typeof User.Type

/** A repository GitHub names in another's answer, a fork's parent or source: its path, and the addresses to clone it by. */
const repositoryAt = (named: {
  readonly full_name: string
  readonly clone_url?: string | undefined
  readonly ssh_url?: string | undefined
}) => {
  const addresses = [named.clone_url, named.ssh_url].filter((address) => address !== undefined)
  return { path: named.full_name.split('/'), ...(addresses.length === 0 ? {} : { addresses }) }
}

const RepositoryAnswer = Schema.Struct({
  id: Schema.Number,
  full_name: Schema.String,
  default_branch: Schema.String,
  html_url: Schema.String,
  // Whether it is a fork, and the repository it was forked from, which GitHub gives on a read of the repository alone.
  fork: Schema.optional(Schema.Boolean),
  // A fork of a fork's root, as `source`; each with the addresses to clone it by.
  parent: Schema.optional(
    Schema.Struct({ full_name: Schema.String, clone_url: Schema.optional(Schema.String), ssh_url: Schema.optional(Schema.String) }),
  ),
  source: Schema.optional(
    Schema.Struct({ full_name: Schema.String, clone_url: Schema.optional(Schema.String), ssh_url: Schema.optional(Schema.String) }),
  ),
  permissions: Schema.optional(Schema.Struct({ push: Schema.optional(Schema.Boolean) })),
  // Said only to someone who can push; anyone else can't merge anyway.
  allow_squash_merge: Schema.optional(Schema.Boolean),
  allow_merge_commit: Schema.optional(Schema.Boolean),
  allow_rebase_merge: Schema.optional(Schema.Boolean),
})

const PullAnswer = Schema.Struct({
  merge_commit_sha: Schema.optional(Schema.NullOr(Schema.String)),
  id: Schema.Number,
  node_id: Schema.String,
  number: Schema.Number,
  title: Schema.String,
  body: Schema.optional(Schema.NullOr(Schema.String)),
  html_url: Schema.String,
  state: Schema.String,
  draft: Schema.optional(Schema.Boolean),
  merged_at: Schema.optional(Schema.NullOr(Schema.String)),
  maintainer_can_modify: Schema.optional(Schema.Boolean),
  // The repository each side is on: a fork's, for a branch from one; null where the fork is gone.
  head: Schema.Struct({
    ref: Schema.String,
    sha: Schema.String,
    repo: Schema.optional(Schema.NullOr(Schema.Struct({ full_name: Schema.String }))),
  }),
  base: Schema.Struct({
    ref: Schema.String,
    sha: Schema.optional(Schema.String),
    repo: Schema.optional(Schema.NullOr(Schema.Struct({ full_name: Schema.String }))),
  }),
  user: Schema.optional(Schema.NullOr(User)),
  author_association: Schema.optional(Schema.String),
  additions: Schema.optional(Schema.Number),
  deletions: Schema.optional(Schema.Number),
  changed_files: Schema.optional(Schema.Number),
  // Worked out in the background: null until GitHub has, and said only when one pull request is read.
  mergeable: Schema.optional(Schema.NullOr(Schema.Boolean)),
  mergeable_state: Schema.optional(Schema.NullOr(Schema.String)),
  // Auto-merge as it stands: null where it is off, said only when one pull request is read.
  auto_merge: Schema.optional(Schema.NullOr(Schema.Unknown)),
  updated_at: Schema.String,
})
type PullAnswer = typeof PullAnswer.Type

/** How far a commit is behind the base it is compared with, in commits. */
const Behind = Schema.Struct({ behind_by: Schema.Number })

const CheckRuns = Schema.Struct({
  check_runs: Schema.Array(
    Schema.Struct({
      id: Schema.Number,
      name: Schema.String,
      status: Schema.String,
      check_suite: Schema.optional(Schema.Struct({ id: Schema.Number })),
      started_at: Schema.optional(Schema.NullOr(Schema.String)),
      completed_at: Schema.optional(Schema.NullOr(Schema.String)),
      conclusion: Schema.optional(Schema.NullOr(Schema.String)),
      html_url: Schema.optional(Schema.NullOr(Schema.String)),
      details_url: Schema.optional(Schema.NullOr(Schema.String)),
      output: Schema.optional(Schema.Struct({ title: Schema.optional(Schema.NullOr(Schema.String)) })),
      app: Schema.optional(Schema.NullOr(Schema.Struct({ slug: Schema.optional(Schema.String) }))),
    }),
  ),
})
type CheckRun = (typeof CheckRuns.Type)['check_runs'][number]

/** One check run, with what it reported beyond its title. */
const CheckRunAnswer = Schema.Struct({
  output: Schema.optional(
    Schema.Struct({ summary: Schema.optional(Schema.NullOr(Schema.String)), text: Schema.optional(Schema.NullOr(Schema.String)) }),
  ),
})

const CombinedStatus = Schema.Struct({
  statuses: Schema.Array(
    Schema.Struct({
      id: Schema.Number,
      context: Schema.String,
      state: Schema.String,
      target_url: Schema.optional(Schema.NullOr(Schema.String)),
      description: Schema.optional(Schema.NullOr(Schema.String)),
    }),
  ),
})

const CommentAnswer = Schema.Struct({
  id: Schema.Number,
  user: Schema.NullOr(User),
  author_association: Schema.optional(Schema.String),
  body: Schema.optional(Schema.NullOr(Schema.String)),
  updated_at: Schema.String,
  html_url: Schema.optional(Schema.NullOr(Schema.String)),
  path: Schema.optional(Schema.String),
  line: Schema.optional(Schema.NullOr(Schema.Number)),
  original_line: Schema.optional(Schema.NullOr(Schema.Number)),
  in_reply_to_id: Schema.optional(Schema.Number),
})
type CommentAnswer = typeof CommentAnswer.Type

const ReviewAnswer = Schema.Struct({
  id: Schema.Number,
  user: Schema.NullOr(User),
  author_association: Schema.optional(Schema.String),
  body: Schema.optional(Schema.NullOr(Schema.String)),
  state: Schema.String,
  submitted_at: Schema.optional(Schema.NullOr(Schema.String)),
  html_url: Schema.optional(Schema.NullOr(Schema.String)),
})

const IssueAnswer = Schema.Struct({
  id: Schema.Number,
  node_id: Schema.String,
  number: Schema.Number,
  title: Schema.String,
  body: Schema.optional(Schema.NullOr(Schema.String)),
  html_url: Schema.String,
  state: Schema.String,
  state_reason: Schema.optional(Schema.NullOr(Schema.String)),
  assignees: Schema.optional(Schema.NullOr(Schema.Array(User))),
  labels: Schema.optional(
    Schema.Array(Schema.Union([Schema.String, Schema.Struct({ name: Schema.optional(Schema.NullOr(Schema.String)) })])),
  ),
  milestone: Schema.optional(Schema.NullOr(Schema.Struct({ number: Schema.Number, title: Schema.String }))),
  // GitHub's issue types, an organisation's; Enterprise Server before them says nothing of one.
  type: Schema.optional(Schema.NullOr(Schema.Struct({ name: Schema.String }))),
  // How many comments it has.
  comments: Schema.optional(Schema.Number),
  pull_request: Schema.optional(Schema.Unknown),
  repository_url: Schema.optional(Schema.String),
  updated_at: Schema.String,
  created_at: Schema.optional(Schema.String),
})
type IssueAnswer = typeof IssueAnswer.Type

/** A comment on an issue, as GitHub lists them: who wrote it, what it says, and when. */
const IssueCommentAnswer = Schema.Struct({
  user: Schema.NullOr(User),
  body: Schema.optional(Schema.NullOr(Schema.String)),
  created_at: Schema.String,
})

/** Whether GitHub says an author can write to the repository: its owner, a member of its organisation, or a collaborator. */
const memberOf = (association: string | undefined) => association === 'OWNER' || association === 'MEMBER' || association === 'COLLABORATOR'

const personOf = (user: User | null | undefined): Person =>
  user == null
    ? { id: 'ghost', login: 'ghost', name: null, bot: false }
    : { id: String(user.id), login: user.login, name: user.name ?? null, bot: user.type === 'Bot' || user.login.endsWith('[bot]') }

/** The repository a pull request's branch is on, as `headRepository` says it; undefined where GitHub doesn't say. */
const headRepositoryOf = (pull: PullAnswer): ReadonlyArray<string> | null | undefined => {
  const head = pull.head.repo
  const base = pull.base.repo?.full_name.toLowerCase()
  return head === undefined ? undefined : head === null ? [] : head.full_name.toLowerCase() === base ? null : head.full_name.split('/')
}

const changeOf = (pull: PullAnswer): ChangeRequest => ({
  id: pull.node_id,
  number: pull.number,
  title: pull.title,
  body: pull.body ?? '',
  url: pull.html_url,
  state: pull.merged_at != null ? 'merged' : pull.state === 'open' ? 'open' : 'closed',
  draft: pull.draft === true,
  source: pull.head.ref,
  target: pull.base.ref,
  headSha: pull.head.sha,
  ...(pull.merged_at != null && pull.merge_commit_sha != null ? { mergeCommit: pull.merge_commit_sha } : {}),
  author: pull.user == null ? null : personOf(pull.user),
  additions: pull.additions ?? null,
  deletions: pull.deletions ?? null,
  changedFiles: pull.changed_files ?? null,
  updatedAt: pull.updated_at,
  ...(headRepositoryOf(pull) === undefined ? {} : { headRepository: headRepositoryOf(pull) }),
  ...(pull.maintainer_can_modify === undefined ? {} : { maintainerEdits: pull.maintainer_can_modify }),
  ...(pull.auto_merge === undefined ? {} : { autoMerge: pull.auto_merge !== null }),
  // Not mergeable, or `dirty`, is GitHub's way of saying the merge conflicts.
  ...(pull.mergeable === false || pull.mergeable_state === 'dirty'
    ? { conflicts: true }
    : pull.mergeable === true
      ? { conflicts: false }
      : {}),
})

/**
 * A pull request to review, whoever opened it: whether GitHub names its
 * author one of the repository's people, and the fork its branch is on (one
 * GitHub no longer has is a fork all the same, with no path).
 */
const toReviewOf = (pull: PullAnswer): ChangeToReview => ({
  ...changeOf(pull),
  member: memberOf(pull.author_association),
  fork: headRepositoryOf(pull) ?? null,
  baseSha: pull.base.sha ?? null,
})

/**
 * A pull request as GitHub's search lists it, over GraphQL: REST's list
 * says nothing of reviews or checks, and its search nothing of branches,
 * where this says all of them in one call.
 */
const ListedAnswer = Schema.Struct({
  id: Schema.String,
  number: Schema.Number,
  title: Schema.String,
  url: Schema.String,
  state: Schema.String,
  isDraft: Schema.Boolean,
  headRefName: Schema.String,
  baseRefName: Schema.String,
  headRefOid: Schema.optional(Schema.NullOr(Schema.String)),
  isCrossRepository: Schema.optional(Schema.Boolean),
  headRepositoryOwner: Schema.optional(Schema.NullOr(Schema.Struct({ login: Schema.String }))),
  author: Schema.optional(
    Schema.NullOr(
      Schema.Struct({
        __typename: Schema.optional(Schema.String),
        login: Schema.String,
        databaseId: Schema.optional(Schema.NullOr(Schema.Number)),
        name: Schema.optional(Schema.NullOr(Schema.String)),
      }),
    ),
  ),
  reviewDecision: Schema.optional(Schema.NullOr(Schema.String)),
  // MERGEABLE, CONFLICTING, or UNKNOWN while GitHub works it out.
  mergeable: Schema.optional(Schema.NullOr(Schema.String)),
  commits: Schema.optional(
    Schema.Struct({
      nodes: Schema.Array(
        Schema.NullOr(
          Schema.Struct({ commit: Schema.Struct({ statusCheckRollup: Schema.NullOr(Schema.Struct({ state: Schema.String })) }) }),
        ),
      ),
    }),
  ),
  updatedAt: Schema.String,
  // As it merged, too.
  closedAt: Schema.optional(Schema.NullOr(Schema.String)),
})
type ListedAnswer = typeof ListedAnswer.Type

const SearchAnswer = Schema.Struct({
  // An issue the search found has none of a pull request's fields: it is left out.
  search: Schema.Struct({ issueCount: Schema.Number, nodes: Schema.Array(Schema.Unknown) }),
})

const SEARCH = `query($q: String!, $n: Int!) {
  search(query: $q, type: ISSUE, first: $n) {
    issueCount
    nodes {
      ... on PullRequest {
        id number title url state isDraft headRefName baseRefName headRefOid updatedAt closedAt
        isCrossRepository headRepositoryOwner { login }
        author { __typename login ... on User { databaseId name } ... on Bot { databaseId } }
        reviewDecision mergeable
        commits(last: 1) { nodes { commit { statusCheckRollup { state } } } }
      }
    }
  }
}`

/** A login GitHub could give: letters, digits and hyphens; an app's ends in `[bot]`. */
const LOGIN = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})(\[bot\])?$/

/**
 * What GitHub's search is asked for a repository's pull requests: newest
 * change first, narrowed as the query says. Each word of the text is
 * quoted, so none of it is read as a qualifier; an app is its author as
 * `app/name`. Undefined for an author no login could be.
 */
export const searchOf = (path: ReadonlyArray<string>, query: ChangeQuery): string | undefined => {
  const author = query.author?.trim().replace(/^@/, '')
  if (author !== undefined && author !== '' && !LOGIN.test(author)) return undefined
  const words = (query.text ?? '')
    .replaceAll('"', ' ')
    .split(/\s+/)
    .filter((word) => word !== '')
  return [
    `repo:${path.join('/')}`,
    'is:pr',
    { open: 'is:open', closed: 'is:closed is:unmerged', merged: 'is:merged', all: '' }[query.state],
    author === undefined || author === '' ? '' : `author:${author.endsWith('[bot]') ? `app/${author.slice(0, -'[bot]'.length)}` : author}`,
    query.reviewRequested === true ? 'review-requested:@me' : '',
    query.draft === undefined ? '' : `draft:${query.draft}`,
    query.updatedUntil === undefined ? '' : `updated:<=${query.updatedUntil.replace(/\.\d+Z$/, 'Z')}`,
    ...words.map((word) => `"${word}"`),
    words.length === 0 ? '' : 'in:title',
    'sort:updated-desc',
  ]
    .filter((word) => word !== '')
    .join(' ')
}

const listedOf = (pull: ListedAnswer): ListedChange => {
  const rollup = pull.commits?.nodes[0]?.commit.statusCheckRollup?.state
  const author = pull.author
  return {
    id: pull.id,
    number: pull.number,
    title: pull.title,
    // Never read from a list: what it says is read with the pull request, where it is marked as its author's.
    body: '',
    url: pull.url,
    state: pull.state === 'MERGED' ? 'merged' : pull.state === 'OPEN' ? 'open' : 'closed',
    draft: pull.isDraft,
    source: pull.headRefName,
    target: pull.baseRefName,
    headSha: pull.headRefOid ?? null,
    author:
      author == null
        ? null
        : author.__typename === 'Bot'
          ? { id: String(author.databaseId ?? author.login), login: `${author.login}[bot]`, name: null, bot: true }
          : { id: String(author.databaseId ?? author.login), login: author.login, name: author.name ?? null, bot: false },
    additions: null,
    deletions: null,
    changedFiles: null,
    updatedAt: pull.updatedAt,
    // Left out while GitHub hasn't worked it out (UNKNOWN).
    ...(pull.mergeable === 'CONFLICTING' ? { conflicts: true } : pull.mergeable === 'MERGEABLE' ? { conflicts: false } : {}),
    forkOwner: pull.isCrossRepository === true ? (pull.headRepositoryOwner?.login ?? null) : null,
    reviewDecision:
      pull.reviewDecision === 'APPROVED'
        ? 'approved'
        : pull.reviewDecision === 'CHANGES_REQUESTED'
          ? 'changes_requested'
          : pull.reviewDecision === 'REVIEW_REQUIRED'
            ? 'review_required'
            : null,
    checks:
      rollup === 'SUCCESS'
        ? 'passed'
        : rollup === 'FAILURE' || rollup === 'ERROR'
          ? 'failed'
          : rollup === 'PENDING' || rollup === 'EXPECTED'
            ? 'running'
            : null,
    ...(pull.closedAt == null ? {} : { endedAt: pull.closedAt }),
  }
}

/** What GitHub calls each verdict a review can post. */
const EVENTS: Readonly<Record<ReviewEvent, string>> = { approve: 'APPROVE', request_changes: 'REQUEST_CHANGES', comment: 'COMMENT' }

/** What GitHub answers a merge: whether it merged, and its commit. */
const MergeAnswer = Schema.Struct({ merged: Schema.optional(Schema.Boolean), sha: Schema.optional(Schema.NullOr(Schema.String)) })

/** Queue membership, the removal reason, and candidate commits. A removal's beforeCommit is not necessarily a merge-group build. */
const QUEUE = `query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      isMergeQueueEnabled
      isInMergeQueue
      mergeQueueEntry { enqueuedAt headCommit { oid } }
      timelineItems(last: 1, itemTypes: [REMOVED_FROM_MERGE_QUEUE_EVENT]) { nodes { ... on RemovedFromMergeQueueEvent { reason createdAt beforeCommit { oid } } } }
    }
  }
}`

const QueueAnswer = Schema.Struct({
  repository: Schema.NullOr(
    Schema.Struct({
      pullRequest: Schema.NullOr(
        Schema.Struct({
          isMergeQueueEnabled: Schema.Boolean,
          isInMergeQueue: Schema.Boolean,
          mergeQueueEntry: Schema.optional(
            Schema.NullOr(
              Schema.Struct({
                enqueuedAt: Schema.optional(Schema.String),
                headCommit: Schema.optional(Schema.NullOr(Schema.Struct({ oid: Schema.optional(Schema.NullOr(Schema.String)) }))),
              }),
            ),
          ),
          timelineItems: Schema.Struct({
            nodes: Schema.Array(
              Schema.NullOr(
                Schema.Struct({
                  reason: Schema.optional(Schema.NullOr(Schema.String)),
                  createdAt: Schema.optional(Schema.String),
                  beforeCommit: Schema.optional(Schema.NullOr(Schema.Struct({ oid: Schema.optional(Schema.NullOr(Schema.String)) }))),
                }),
              ),
            ),
          }),
        }),
      ),
    }),
  ),
})

/** Puts a pull request in its merge queue, only at the head Althar last saw where it saw one. */
const ENQUEUE = `mutation($id: ID!, $head: GitObjectID) {
  enqueuePullRequest(input: { pullRequestId: $id, expectedHeadOid: $head }) { mergeQueueEntry { position } }
}`

/** Takes a pull request out of its merge queue before it merges. */
const DEQUEUE = `mutation($id: ID!) {
  dequeuePullRequest(input: { id: $id }) { mergeQueueEntry { id } }
}`

/** Whether a branch merges through a merge queue, which GraphQL alone says, and whether its repository allows auto-merge. */
const BRANCH_QUEUE = `query($owner: String!, $name: String!, $branch: String!) {
  repository(owner: $owner, name: $name) { autoMergeAllowed mergeQueue(branch: $branch) { id } }
}`

const BranchQueueAnswer = Schema.Struct({
  repository: Schema.NullOr(
    Schema.Struct({
      autoMergeAllowed: Schema.optional(Schema.Boolean),
      mergeQueue: Schema.NullOr(Schema.Struct({ id: Schema.String })),
    }),
  ),
})

/** Where a pull request stands for merging, as GitHub sums it up, and whether its auto-merge is on. */
const AUTO_MERGE_STATE = `query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    autoMergeAllowed
    pullRequest(number: $number) { mergeStateStatus autoMergeRequest { enabledAt } }
  }
}`

const AutoMergeStateAnswer = Schema.Struct({
  repository: Schema.NullOr(
    Schema.Struct({
      autoMergeAllowed: Schema.optional(Schema.Boolean),
      pullRequest: Schema.NullOr(
        Schema.Struct({
          mergeStateStatus: Schema.optional(Schema.String),
          autoMergeRequest: Schema.optional(Schema.NullOr(Schema.Unknown)),
        }),
      ),
    }),
  ),
})

/**
 * Where GitHub would merge a pull request now, its hooks and its optional checks aside: `gh pr merge --auto` merges these
 * at once rather than turning auto-merge on, which GitHub refuses for them, and so do T3 Code and Orca.
 */
const MERGEABLE_NOW: ReadonlySet<string> = new Set(['CLEAN', 'HAS_HOOKS', 'UNSTABLE'])

/** Turns GitHub's auto-merge on, only at the head Althar read: it merges once the branch's rules are met. */
const ENABLE_AUTO_MERGE = `mutation($id: ID!, $head: GitObjectID, $method: PullRequestMergeMethod) {
  enablePullRequestAutoMerge(input: { pullRequestId: $id, expectedHeadOid: $head, mergeMethod: $method }) {
    pullRequest { autoMergeRequest { enabledAt } }
  }
}`

/** Turns it off before it merges. */
const DISABLE_AUTO_MERGE = `mutation($id: ID!) {
  disablePullRequestAutoMerge(input: { pullRequestId: $id }) { pullRequest { id } }
}`

const GRAPHQL_METHODS: Readonly<Record<MergeMethod, string>> = { merge: 'MERGE', squash: 'SQUASH', rebase: 'REBASE' }

const BranchAnswer = Schema.Struct({ commit: Schema.Struct({ sha: Schema.String }) })
const ProtectionAnswer = Schema.Struct({ protected: Schema.optional(Schema.Boolean) })
const CompareAnswer = Schema.Struct({ behind_by: Schema.Number })
/** A commit as GitHub reads one: the account it links its author to, by the address, and its author as git names them. */
const CommitAnswer = Schema.Struct({
  author: Schema.optional(Schema.NullOr(User)),
  commit: Schema.Struct({ author: Schema.optional(Schema.NullOr(Schema.Struct({ name: Schema.String, email: Schema.String }))) }),
})
/** The address GitHub gives an app's commits: `41898282+github-actions[bot]@users.noreply.github.com`. */
const APP_ADDRESS = /\[bot\]@users\.noreply\./i

/** Why GitHub's merge queue took a pull request out, in Althar's words: its checks there failed, it conflicted, someone took it out, or it merged. */
export const leftQueueOf = (reason: string | null | undefined): NonNullable<ChangeRequest['leftQueue']> | null => {
  switch (reason?.toLowerCase()) {
    case undefined:
    case '':
      return null
    case 'merged':
      return 'merged'
    case 'failed_checks':
      return 'checks'
    case 'merge_conflict':
      return 'conflict'
    case 'manual':
      return 'removed'
    default:
      return 'other'
  }
}

const PostedAnswer = Schema.Struct({ id: Schema.Number, html_url: Schema.optional(Schema.NullOr(Schema.String)) })

/** A check run's state from its status and conclusion. */
export const checkRunState = (status: string, conclusion: string | null | undefined): CheckState => {
  if (status !== 'completed') return status === 'in_progress' ? 'running' : 'queued'
  switch (conclusion) {
    case 'success':
      return 'passed'
    case 'skipped':
      return 'skipped'
    case 'cancelled':
      return 'cancelled'
    case 'neutral':
    case 'stale':
      return 'neutral'
    default:
      return 'failed'
  }
}

const statusState = (state: string): CheckState => (state === 'success' ? 'passed' : state === 'pending' ? 'running' : 'failed')

const verdictOf = (state: string): Verdict | undefined =>
  state === 'APPROVED' ? 'approved' : state === 'CHANGES_REQUESTED' ? 'changes_requested' : state === 'COMMENTED' ? 'commented' : undefined

/** How much of a failed check's log an agent reads: its end, where the failure is. */
const LOG_LINES = 150
const LOG_CHARACTERS = 12_000

export const tail = (log: string): string => {
  const lines = log.trimEnd().split('\n').slice(-LOG_LINES).join('\n')
  return lines.length > LOG_CHARACTERS ? lines.slice(-LOG_CHARACTERS) : lines
}

/** What every call to GitHub's API carries: its media type, and the version of the API it is written against. */
const HEADERS = { accept: 'application/vnd.github+json', 'x-github-api-version': '2022-11-28' }

/** What GitHub says of a picture it took for a repository's conversations: where it is served from. */
const AssetAnswer = Schema.Struct({ url: Schema.String })

/** `owner/repo#12`: the ref GitHub's issues go by. */
const issueRef = /^([^/\s]+)\/([^#\s]+)#(\d+)$/

/**
 * What GitHub is as a tracker: it has no links, nor a status of its own for
 * work under way; it changes all but the fields GitHub's issues haven't
 * (`NO_FIELD`), files one with its people, milestone and type, and takes
 * several people on an issue.
 */
export const GITHUB_TRACKING: TrackerCapabilities = {
  links: false,
  starts: false,
  changes: ['status', 'close', 'assignee', 'labels', 'project', 'milestone', 'parent', 'type', 'title', 'description'],
  creates: ['assignee', 'milestone', 'type'],
  assignees: 'many',
  // Its issue search narrows by each it has; issues by number Althar reads one by one. It has no priority or cycle.
  finds: {
    text: 'search',
    labels: 'search',
    status: 'search',
    project: 'search',
    milestone: 'search',
    assignee: 'search',
    parent: 'search',
    updatedSince: 'search',
    keys: 'after',
  },
  repositories: true,
  gaps: { due: 'GitHub’s issues have no due date' },
}
const TRACKING = GITHUB_TRACKING

/** How many of a search's matches GitHub gives, however it is paged. */
const SEARCHED = 1000

/**
 * What GitHub does its own way as a code host: its CLI's sign-in, its
 * 5,000 requests an hour, a pull request's head kept at `refs/pull/<n>/head`,
 * teams among reviewers, no verdict from a pull request's own author, and
 * `<picture>` drawn in a description; and its calls past the model, by REST,
 * and GraphQL for a review thread and a draft, which REST can't do.
 */
export const GITHUB_HOSTING: Hosting = {
  service: 'GitHub',
  // A token gh signed in with is its OAuth app's, which no other way in gives.
  cli: { tool: 'gh', tokens: 'gho_' },
  allowance: { hourly: 5_000, perMinute: false },
  changeRef: (number) => `refs/pull/${number}/head`,
  refsKept: true,
  scm: false,
  page: plainPage,
  teams: true,
  branchChecks: true,
  ownVerdicts: false,
  themedPictures: true,
  mergesAtHead: true,
  // Its auto-merge checks the head only as it is turned on: a later push by a writer leaves it on, so it merges that head.
  autoMergesAtHead: false,
  rerunsWhole: false,
  gitSignIn: ['gh auth login', 'gh auth setup-git'],
  // An app is mentioned by its name, its login without `[bot]`: `@claude` asks `claude[bot]`.
  mentions: (body, login) => mentioned(body, login.replace(/\[bot\]$/i, '')),
  // Asked by `@claude`, `@copilot`, `@codex`, `@cursor` and the like on a pull request, these push a fix to it.
  codingAgents: [
    'claude[bot]',
    'Copilot',
    'copilot-swe-agent[bot]',
    'codex',
    'chatgpt-codex-connector[bot]',
    'cursor[bot]',
    'devin-ai-integration[bot]',
    'google-labs-jules[bot]',
  ],
  says: {
    queueButton: 'Merge when ready',
    notRerun: 'only a GitHub Actions job runs again from Althar, and it comes from another service',
    tokenWrites: (owner) => `a fine-grained token’s Contents: Read and write, made for ${owner}`,
  },
  calls: {
    change: (repository, number) => `/repos/${repository.path.map(encodeURIComponent).join('/')}/pulls/${number}`,
    reviewers: (_api, at, reviewers, teams) =>
      Effect.succeed({ method: 'POST', path: `${at}/requested_reviewers`, body: { reviewers, team_reviewers: teams } }),
    resolve: (api, _at, url, thread, resolved) =>
      Effect.gen(function* () {
        const target = yield* api.request({
          query: 'query($id: ID!) { node(id: $id) { ... on PullRequestReviewThread { pullRequest { url } } } }',
          variables: { id: thread },
        })
        const parsed = yield* answerOf(
          'github',
          Schema.Struct({ node: Schema.NullOr(Schema.Struct({ pullRequest: Schema.Struct({ url: Schema.String }) })) }),
          target.body,
        )
        if (parsed.node?.pullRequest.url.toLowerCase() !== url.toLowerCase())
          return yield* cantTake('github', 'That review thread belongs to another pull request.')
        return {
          query: `mutation($id: ID!) { result: ${resolved ? 'resolve' : 'unresolve'}ReviewThread(input: { threadId: $id }) { thread { id isResolved } } }`,
          variables: { id: thread },
        }
      }),
    draft: (api, at) =>
      Effect.gen(function* () {
        const raw = yield* api.request({ path: at })
        const { node_id } = yield* answerOf('github', Schema.Struct({ node_id: Schema.String }), raw.body)
        return {
          query: 'mutation($id: ID!) { result: convertPullRequestToDraft(input: { pullRequestId: $id }) { pullRequest { id isDraft } } }',
          variables: { id: node_id },
        }
      }),
    // Its issue search, narrowed to pull requests; it gives a thousand matches at most, so a larger search is split by dates.
    search: (api, query, page, limit) =>
      Effect.gen(function* () {
        if ((page - 1) * limit >= SEARCHED)
          return yield* cantTake(
            'github',
            'GitHub Search returns at most 1000 matches per query. Split by created or updated dates and search each range.',
          )
        const result = yield* api.request({
          path: `/search/issues?q=${encodeURIComponent(`is:pr ${query}`)}&sort=updated&order=desc&per_page=${limit}&page=${page}`,
        })
        const body = yield* answerOf(
          'github',
          Schema.Struct({
            total_count: Schema.Number,
            incomplete_results: Schema.Boolean,
            items: Schema.Array(Schema.Record(Schema.String, Schema.Unknown)),
          }),
          result.body,
        )
        const more = page * limit < body.total_count
        return {
          ...body,
          next_page: more && page * limit < SEARCHED ? page + 1 : null,
          window_exhausted: more && page * limit >= SEARCHED,
          partition_required: body.total_count > SEARCHED || body.incomplete_results,
        }
      }),
  },
}

/** Why GitHub refuses a field its issues haven't, in words an agent can pass on: a project board's fields are the board's own. */
const NO_FIELD: Partial<Record<IssueField, string>> = {
  priority: 'GitHub’s issues have no priority; a project board’s field is the board’s own',
  cycle: 'GitHub’s issues have no cycles; a project board’s iteration field is the board’s own',
  estimate: 'GitHub’s issues have no estimate; a project board’s number field is the board’s own',
  components: 'GitHub’s issues have no components; labels are the nearest it has',
  due: 'GitHub’s issues have no due date; a project board’s date field is the board’s own',
}

/** Why an issue isn't taken out of its parent: GitHub's REST API says nothing of an issue's parent to take it from. */
const PARENT_KEPT = 'it can put a GitHub issue under another, but not yet take one out of its parent'

/** The project boards of a repository's owner, a user's or an organisation's, and whether each is closed: GraphQL alone lists them. */
const PROJECTS = `query($owner: String!) {
  repositoryOwner(login: $owner) {
    ... on ProjectV2Owner { projectsV2(first: 100) { nodes { id number title closed } } }
  }
}`

const ProjectsAnswer = Schema.Struct({
  repositoryOwner: Schema.NullOr(
    Schema.Struct({
      projectsV2: Schema.optional(
        Schema.Struct({
          nodes: Schema.Array(
            Schema.NullOr(Schema.Struct({ id: Schema.String, number: Schema.Number, title: Schema.String, closed: Schema.Boolean })),
          ),
        }),
      ),
    }),
  ),
})

/** Puts an issue on a project board; one already on it is the item it has. */
const ADD_TO_PROJECT = `mutation($project: ID!, $content: ID!) {
  addProjectV2ItemById(input: { projectId: $project, contentId: $content }) { item { id } }
}`

/** The project boards an issue is on, by its item on each. */
const PROJECT_ITEMS = `query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    issue(number: $number) { projectItems(first: 100) { nodes { id project { id } } } }
  }
}`

const ProjectItemsAnswer = Schema.Struct({
  repository: Schema.NullOr(
    Schema.Struct({
      issue: Schema.NullOr(
        Schema.Struct({
          projectItems: Schema.Struct({
            nodes: Schema.Array(Schema.NullOr(Schema.Struct({ id: Schema.String, project: Schema.Struct({ id: Schema.String }) }))),
          }),
        }),
      ),
    }),
  ),
})

/** Takes an issue's item off a project board. */
const DELETE_PROJECT_ITEM = `mutation($project: ID!, $item: ID!) {
  deleteProjectV2Item(input: { projectId: $project, itemId: $item }) { deletedItemId }
}`

/** An organisation's issue type, and whether it is turned on. */
const IssueTypeAnswer = Schema.Struct({ name: Schema.String, is_enabled: Schema.optional(Schema.Boolean) })

/** An issue's statuses on GitHub: open, or closed as done or as not planned, by the state reason each closes with. */
const ISSUE_STATES: ReadonlyArray<Choice> = [
  { id: 'open', name: 'Open', also: ['reopened'] },
  { id: 'completed', name: 'Closed', also: ['done', 'completed'] },
  { id: 'not_planned', name: 'Closed as not planned', also: ['not planned', 'cancelled', 'canceled'] },
]

/** The category each of GitHub's statuses is read as, by its id in `ISSUE_STATES`. */
const STATUS_CATEGORIES: Readonly<Record<string, StatusCategory>> = { open: 'todo', completed: 'done', not_planned: 'cancelled' }

/** How GitHub's search finds each set of its statuses, by their ids in `ISSUE_STATES`' order: all three need nothing. */
const STATUS_SEARCH: Readonly<Record<string, string>> = {
  open: 'is:open',
  // Closed without a reason is done, as an issue reads.
  completed: 'is:closed -reason:"not planned"',
  not_planned: 'is:closed reason:"not planned"',
  'open completed': '-reason:"not planned"',
  'open not_planned': '-reason:completed',
  'completed not_planned': 'is:closed',
  'open completed not_planned': '',
}

/** Two names alike, in any case. */
const same = (a: string | null | undefined, b: string) => a != null && a.trim().toLowerCase() === b.trim().toLowerCase()

/** Which of GitHub's statuses a query finds, by their ids: those its state allows, of those its status names or categories pick. */
export const statusesOf = (query: Pick<IssueQuery, 'state' | 'status'>): ReadonlyArray<string> =>
  ISSUE_STATES.filter((state) => {
    const category = STATUS_CATEGORIES[state.id] ?? 'todo'
    const status = query.status
    return (
      inIssueState(query.state, category) &&
      (status === undefined ||
        status.names.length + status.categories.length === 0 ||
        status.categories.includes(category) ||
        status.names.some((name) => [state.name, ...(state.also ?? [])].some((one) => same(one, name))))
    )
  }).map((state) => state.id)

/** The `owner/repo#12` a key or ref names, `#12` in the container's repository; none where it names no GitHub issue. */
export const issueRefOf = (typed: string, container?: string): string | undefined => {
  const key = typed.trim()
  if (issueRef.test(key)) return key
  const number = /^#(\d+)$/.exec(key)?.[1]
  return number === undefined || container === undefined ? undefined : `${container}#${number}`
}

/** What a search names that GitHub's API alone says: the assignee's login, and the project board's `owner/number`; null for none. */
export interface IssueSearchResolved {
  readonly assignee?: string | null
  readonly project?: string | null
}

/** A value of a search's qualifier, quoted, so none of it is read as another. */
const quoted = (value: string) => `"${value.replaceAll('"', ' ').replace(/\s+/g, ' ').trim()}"`

/**
 * What GitHub's search is asked for issues: issues alone, in a repository,
 * or else those that involve the account, as GitHub has no bound of its own;
 * narrowed as the query says, by what was `resolved` of it. Each word of the
 * text is quoted, so none of it is read as a qualifier. Null where it can
 * find none: no status of GitHub's is asked for, or no one, or no board, goes
 * by the name, or the parent is no GitHub issue.
 */
export const issueSearchOf = (query: IssueQuery, login: string, resolved: IssueSearchResolved = {}): string | null => {
  const statuses = STATUS_SEARCH[statusesOf(query).join(' ')]
  const parent = query.parent === undefined ? '' : issueRefOf(query.parent, query.container)
  const assignee =
    typeof query.assignee === 'string'
      ? resolved.assignee === undefined
        ? query.assignee.trim().replace(/^@/, '')
        : resolved.assignee
      : ''
  const project = query.project === undefined ? '' : resolved.project
  if (statuses === undefined || parent === undefined || assignee === null || project == null) return null
  const words = (query.text ?? '')
    .replaceAll('"', ' ')
    .split(/\s+/)
    .filter((word) => word !== '')
  return [
    'is:issue',
    // Those assigned to the account are bound already.
    query.container !== undefined ? `repo:${query.container}` : query.mine === true ? '' : `involves:${login}`,
    statuses,
    query.mine === true ? 'assignee:@me' : '',
    query.assignee === null ? 'no:assignee' : assignee === '' ? '' : `assignee:${assignee}`,
    ...(query.labels ?? []).map((label) => `label:${quoted(label)}`),
    query.milestone === undefined ? '' : `milestone:${quoted(query.milestone)}`,
    project === '' ? '' : `project:${project}`,
    parent === '' ? '' : `parent-issue:${parent}`,
    query.updatedSince === undefined ? '' : `updated:>=${query.updatedSince.trim()}`,
    ...words.map((word) => `"${word}"`),
    words.length === 0 ? '' : 'in:title,body',
  ]
    .filter((word) => word !== '')
    .join(' ')
}

/** How far GitHub's search reads: its first thousand results. */
const SEARCH_REACH = 1000

/** The page a cursor says, from the first. */
export const pageOfCursor = (cursor: string | undefined): number => {
  const page = Number(cursor)
  return Number.isInteger(page) && page >= 1 ? page : 1
}

/** A page of nothing. */
const NOTHING: IssuePage = { issues: [], next: null }

/** `owner/repo`: a repository, where an issue is filed. */
const repositoryRef = /^([^/\s]+)\/([^/#\s]+)$/

/** A repository the account is on, and whether an issue can be filed there. */
const Listed = Schema.Struct({
  full_name: Schema.String,
  has_issues: Schema.optional(Schema.Boolean),
  archived: Schema.optional(Schema.Boolean),
})

/** A repository the account can reach, as a list of them says it, for choosing one to clone. */
const ReachedRepository = Schema.Struct({
  full_name: Schema.String,
  description: Schema.optional(Schema.NullOr(Schema.String)),
  private: Schema.Boolean,
  pushed_at: Schema.optional(Schema.NullOr(Schema.String)),
  html_url: Schema.String,
  archived: Schema.optional(Schema.Boolean),
  // Disabled by GitHub's staff, as for a billing or legal hold: not listed to clone, as it can't be.
  disabled: Schema.optional(Schema.Boolean),
})

/** How many repositories the account has of its own, as GitHub says to it: private ones only where the token may know. */
const OwnCounts = Schema.Struct({
  public_repos: Schema.Number,
  owned_private_repos: Schema.optional(Schema.NullOr(Schema.Number)),
})

/** One of the account's own, as a list of them says: whether it is private is all that is counted. */
const OwnRepository = Schema.Struct({ private: Schema.Boolean })

/** A repository a token reaches, by its owner: a fine-grained token's are all one owner's. */
const OwnedRepository = Schema.Struct({ owner: Schema.Struct({ login: Schema.String }) })

/** An organization the account is a member of. */
const Organization = Schema.Struct({ login: Schema.String })

/**
 * A repository as GitHub answers for one: read, or just made. Its
 * merge settings are said only to someone who can push.
 */
const repositoryOf = (answer: typeof RepositoryAnswer.Type): Repository => ({
  id: String(answer.id),
  path: answer.full_name.split('/'),
  defaultBranch: answer.default_branch,
  webUrl: answer.html_url,
  canPush: answer.permissions?.push ?? false,
  merges: [
    ...(answer.allow_squash_merge === true ? (['squash'] as const) : []),
    ...(answer.allow_merge_commit !== false ? (['merge'] as const) : []),
    ...(answer.allow_rebase_merge === true ? (['rebase'] as const) : []),
  ],
  ...(answer.parent !== undefined
    ? {
        // GitHub gives the root of a fork's forks as its source: its parent, for a fork of a repository that is none.
        parent: { ...repositoryAt(answer.parent), source: repositoryAt(answer.source ?? answer.parent) },
      }
    : answer.fork === false
      ? { parent: null }
      : {}),
})

/**
 * How long a listing is kept: a GraphQL search is a POST, with no ETag to ask
 * "anything new?" by, so the same search again within a minute is answered
 * from memory, and a coordinator asking twice costs GitHub nothing more.
 */
export const LISTING_KEPT_MS = 60_000

/**
 * How long a branch found to have no merge queue is taken to have none: its
 * pull requests aren't asked about one meanwhile, so a repository without a
 * queue costs one GraphQL call an hour per branch, and one that turns its
 * queue on is heard within the hour. One with a queue is asked each turn.
 */
export const NO_QUEUE_KEPT_MS = 60 * 60_000

/** How long whether a branch's classic protection requires it up to date is kept: an admin's setting, read once an hour. */
export const STRICT_KEPT_MS = 60 * 60_000

export const makeGitHub = (options: AdapterOptions): CodeHost & Tracker => {
  const product = 'github' as const
  const api = withoutTrailingSlashes(options.apiUrl)
  /** Enterprise Server: its API is under its own address, at /api/v3. */
  const server = api.endsWith('/api/v3')
  const graphqlUrl = server ? `${api.slice(0, -'/v3'.length)}/graphql` : `${api}/graphql`
  /*
   * Where a picture for a conversation is uploaded: GitHub's uploads host,
   * beside its own (github.com's, or a ghe.com tenant's), as its own CLI
   * attaches one (gh 2.99, --attach). Enterprise Server takes none.
   */
  const uploads = server ? null : `https://uploads.${new URL(options.webUrl).host}/user-attachments/assets`
  /** Listings by their search, with when each was asked. */
  const listings = new Map<string, { readonly at: number; readonly list: ChangeList }>()
  /** Whether each `owner/name branch` merges through a merge queue, as GitHub last said, and when. */
  const queues = new Map<string, { readonly at: number; readonly enabled: boolean }>()
  // Successful removal lookups are immutable, scoped to this connection, and bounded.
  const removedBuilds = new Map<string, string>()
  const http = makeHttp({
    product,
    fetch: options.fetch,
    authorization: Effect.map(options.credential, authorizationOf),
    headers: HEADERS,
    // GitHub leaves a 304 out of what it counts against the account.
    freeWhenUnchanged: true,
  })
  const repo = (repository: Repository | ReadonlyArray<string>) =>
    `${api}/repos/${('path' in repository ? repository.path : repository).map(encodeURIComponent).join('/')}`

  // Kept within this connection, so answers never cross hosts or credentials.
  const permissions = new Map<string, { at: number; member: boolean }>()
  let warnedPermissions = false
  const writerOf = (repository: Repository, user: User | null, association: string | undefined) =>
    Effect.gen(function* () {
      if (memberOf(association)) return true
      if (user === null || personOf(user).bot) return false
      const key = `${repo(repository)}/${user.login}`.toLowerCase()
      const now = yield* Clock.currentTimeMillis
      const kept = permissions.get(key)
      if (kept !== undefined && now - kept.at < 300_000) return kept.member
      const member = yield* http
        .json(
          Schema.Struct({ permission: Schema.String }),
          'GET',
          `${repo(repository)}/collaborators/${encodeURIComponent(user.login)}/permission`,
        )
        .pipe(
          Effect.map((answer) => ['admin', 'maintain', 'write'].includes(answer.permission)),
          Effect.catchTag('ConnectorFailed', (error) => {
            return Effect.gen(function* () {
              if (error.status !== 404 && !warnedPermissions) {
                warnedPermissions = true
                yield* Effect.logWarning('GitHub repository permission lookup failed; falling back to author association')
              }
              return false
            })
          }),
        )
      // Discard expired entries as new authors arrive, keeping the cache bounded by recent activity.
      for (const [oldKey, value] of permissions) if (now - value.at >= 300_000) permissions.delete(oldKey)
      permissions.set(key, { at: now, member })
      return member
    })

  const account: Effect.Effect<Account, ConnectorFailed> = Effect.map(http.json(User, 'GET', `${api}/user`), (user) => ({
    id: String(user.id),
    login: user.login,
    name: user.name ?? null,
  }))

  /** Where a pull request stands with its target branch's merge queue, as GraphQL alone says: asked only where that matters. */
  const queueOf = (repository: Repository, number: number, target: string) =>
    Effect.gen(function* () {
      const answer = yield* http.graphql(QueueAnswer, graphqlUrl, QUEUE, { owner: repository.path[0], name: repository.path[1], number })
      const pull = answer.repository?.pullRequest
      if (pull == null)
        return yield* new ConnectorFailed({
          product,
          reason: 'not_found',
          message: `No pull request #${number} in ${repository.path.join('/')}`,
        })
      queues.set(queueKey(repository, target), { at: yield* Clock.currentTimeMillis, enabled: pull.isMergeQueueEnabled })
      return pull
    })

  /** Where a pull request stands for merging, as GitHub sums it up, and its auto-merge. */
  const mergeStateOf = (repository: Repository, number: number) =>
    Effect.gen(function* () {
      const answer = yield* http.graphql(AutoMergeStateAnswer, graphqlUrl, AUTO_MERGE_STATE, {
        owner: repository.path[0],
        name: repository.path[1],
        number,
      })
      const pull = answer.repository?.pullRequest
      if (pull == null)
        return yield* new ConnectorFailed({
          product,
          reason: 'not_found',
          message: `No pull request #${number} in ${repository.path.join('/')}`,
        })
      return { ...pull, autoMergeAllowed: answer.repository?.autoMergeAllowed === true }
    })

  /**
   * GitHub's auto-merge, as `gh pr merge --auto` asks it (and T3 Code and Orca): one GitHub would merge now merges at once,
   * at the head read; any other has auto-merge turned on at that head, and GitHub merges it once the branch's rules are met.
   */
  const autoMerge = (repository: Repository, change: ChangeRequest, method?: MergeMethod) =>
    Effect.gen(function* () {
      const state = yield* nothingDone(mergeStateOf(repository, change.number))
      // Asked only where `mergeWays` said it may: one turned off since is refused, never merged plainly instead.
      if (!state.autoMergeAllowed)
        return yield* new ConnectorFailed({ product, reason: 'rejected', message: `${repository.path.join('/')} doesn’t allow auto-merge` })
      if (MERGEABLE_NOW.has(state.mergeStateStatus ?? '')) return yield* mergePlain(repository, change, method)
      yield* http.graphql(Schema.Unknown, graphqlUrl, ENABLE_AUTO_MERGE, {
        id: change.id,
        head: change.headSha,
        method: GRAPHQL_METHODS[method ?? repository.merges[0] ?? 'merge'],
      })
      const { conflicts: _, ...seen } = change
      return { ...seen, state: 'open', autoMerge: true, updatedAt: new Date(yield* Clock.currentTimeMillis).toISOString() } as const
    })

  /** A direct merge, pinned to the head the person saw. GitHub remains the authority on every branch rule. */
  const mergePlain = (repository: Repository, change: ChangeRequest, method?: MergeMethod) =>
    Effect.gen(function* () {
      const answer = yield* http.json(MergeAnswer, 'PUT', `${repo(repository)}/pulls/${change.number}/merge`, {
        merge_method: method ?? repository.merges[0] ?? 'merge',
        ...(change.headSha === null ? {} : { sha: change.headSha }),
      })
      const { conflicts: _, ...seen } = change
      if (answer.merged === true)
        return {
          ...seen,
          state: 'merged',
          draft: false,
          queued: false,
          updatedAt: new Date(yield* Clock.currentTimeMillis).toISOString(),
        } as const
      return changeOf(yield* onceDone(http.json(PullAnswer, 'GET', `${repo(repository)}/pulls/${change.number}`)))
    })
  /**
   * Validate a removal's candidate against merge-group workflow runs for this
   * PR's queue branch. Otherwise use the newest such build containing the PR
   * head as a parent, no later than the removal. Never mistake its PR checks
   * for the queue build. Bounded to the latest 100 merge-group workflow runs;
   * a missing build or refused lookup is reported explicitly by the caller.
   */
  const mergeGroupShaOf = (
    repository: Repository,
    number: number,
    target: string,
    headSha: string | null,
    candidate: string | null,
    removedAt?: string,
    enqueuedAt?: string,
  ) =>
    Effect.gen(function* () {
      const listed = (query: string) =>
        http.json(
          Schema.Struct({
            workflow_runs: Schema.Array(
              Schema.Struct({
                head_sha: Schema.String,
                head_branch: Schema.NullOr(Schema.String),
                event: Schema.String,
                created_at: Schema.String,
              }),
            ),
          }),
          'GET',
          `${repo(repository)}/actions/runs?event=merge_group&${query}exclude_pull_requests=true`,
        )
      const ours = (run: { readonly head_branch: string | null; readonly event: string }) =>
        run.event === 'merge_group' &&
        run.head_branch?.replace(/^refs\/heads\//, '').startsWith(`gh-readonly-queue/${target}/pr-${number}-`) === true
      // The candidate first, by its own commit: a handful of runs. A busy repository's latest 100, each run's whole record, can
      // take GitHub longer than it is given to answer (#1327's did), and the candidate is the build as a rule. GitHub out of
      // reach or busy for that question alone, the candidate stands, provisionally: it is never kept as confirmed, so the next
      // read asks again. Answered without it, it is no build of this pull request's, and only the wider search can name one.
      if (candidate !== null && candidate !== headSha) {
        const own = yield* listed(`head_sha=${encodeURIComponent(candidate)}&per_page=20&`).pipe(
          Effect.map((runs) => (runs.workflow_runs.some(ours) ? ('confirmed' as const) : ('not ours' as const))),
          Effect.catchIf(
            (error) => error.reason === 'unreachable' || error.reason === 'rate_limited',
            () => Effect.succeed('unanswered' as const),
          ),
        )
        if (own !== 'not ours') return { sha: candidate, provisional: own === 'unanswered' }
      }
      const within = removedAt ?? enqueuedAt
      const runs = yield* listed(
        `per_page=100&${within === undefined ? '' : `created=${encodeURIComponent(`${removedAt === undefined ? '>=' : '<='}${within}`)}&`}`,
      )
      const matching = runs.workflow_runs.filter(
        (run) =>
          ours(run) &&
          (removedAt === undefined || run.created_at <= removedAt) &&
          (enqueuedAt === undefined || run.created_at >= enqueuedAt) &&
          run.head_sha !== headSha,
      )
      if (candidate !== null && matching.some((run) => run.head_sha === candidate)) return { sha: candidate, provisional: false }
      const seen = new Set<string>()
      for (const run of matching.toSorted((a, b) => b.created_at.localeCompare(a.created_at))) {
        if (seen.has(run.head_sha)) continue
        seen.add(run.head_sha)
        const parents = yield* http.json(
          Schema.Struct({ parents: Schema.Array(Schema.Struct({ sha: Schema.String })) }),
          'GET',
          `${repo(repository)}/commits/${encodeURIComponent(run.head_sha)}`,
        )
        if (parents.parents.some((parent) => parent.sha === headSha || parent.sha === candidate))
          return { sha: run.head_sha, provisional: false }
      }
      return { sha: null as string | null, provisional: false }
    })

  /** Whether a commit is the merge GitHub's update-branch made from `from`: two parents, the first of them `from`, the second `base` where given. */
  /** Whether `later` is `earlier` or comes after it (each a commit or a branch, as a path): `compare` counts what `earlier` has that `later` hasn't. */
  const after = (repository: Repository, earlier: string, later: string) =>
    Effect.map(http.json(Behind, 'GET', `${repo(repository)}/compare/${earlier}...${later}`), (compared) => compared.behind_by === 0)
  const madeFrom = (repository: Repository, change: ChangeRequest & { readonly headSha: string }, from: string, base?: string) =>
    Effect.gen(function* () {
      const made = yield* http.json(
        Schema.Struct({ parents: Schema.Array(Schema.Struct({ sha: Schema.String })) }),
        'GET',
        `${repo(repository)}/commits/${encodeURIComponent(change.headSha)}`,
      )
      const [first, merged] = made.parents.map((parent) => parent.sha)
      if (made.parents.length !== 2 || first !== from || merged === undefined) return false
      if (base === undefined || merged === base) return true
      // The target moved on before GitHub merged it in the background: it merged the target's newer head, which comes after
      // the one asked for and is on the target still. A merge of another branch is neither.
      return (
        (yield* after(repository, encodeURIComponent(base), encodeURIComponent(merged))) &&
        (yield* after(repository, encodeURIComponent(merged), branchPath(change.target)))
      )
    })
  const queueKey = (repository: Repository, target: string) => `${repository.path.join('/')} ${target}`

  /** Whether this server knows `refUpdateRule`: false once it said it doesn't, as an older Enterprise Server does. */
  let readsRule = true
  /** Whether each `owner/name branch` must be up to date before merging, as its classic protection last said, and when. */
  const stricts = new Map<string, { readonly at: number; readonly strict: boolean | null }>()
  /**
   * Whether a branch's classic protection requires it up to date before a
   * merge: only an admin may read it, so for anyone else it is null, unknown.
   * Kept an hour per branch, so it costs one call an hour, whoever reads it.
   */
  const strictOf = (repository: Repository, target: string) =>
    Effect.gen(function* () {
      const key = queueKey(repository, target)
      const now = yield* Clock.currentTimeMillis
      const kept = stricts.get(key)
      if (kept !== undefined && now - kept.at < STRICT_KEPT_MS) return kept.strict
      const said = yield* http
        .json(
          Schema.Struct({ strict: Schema.optional(Schema.Boolean) }),
          'GET',
          `${repo(repository)}/branches/${branchPath(target)}/protection/required_status_checks`,
        )
        .pipe(
          Effect.map((checks) => ({ strict: checks.strict ?? null, kept: true })),
          // To an admin, a branch with no required checks says so; to anyone else, GitHub says only Not Found, or Forbidden:
          // either is kept. A failure on the way (limited, unreachable, a server's error) isn't, so the next read asks again.
          Effect.catch((error) =>
            Effect.succeed({
              strict: error.status === 404 && /not enabled|not protected/i.test(error.message) ? false : null,
              kept: error.reason === 'not_found' || error.reason === 'forbidden',
            }),
          ),
        )
      if (said.kept) stricts.set(key, { at: now, strict: said.strict })
      return said.strict
    })

  /** A branch as a pull request's head names it: with its owner, the fork's where it is on one. */
  const headOf = (repository: Repository, source: string, from?: Repository) => `${(from ?? repository).path[0]}:${source}`

  const findChanges = (repository: Repository, source: string, from?: Repository) =>
    Effect.map(
      http.json(
        Schema.Array(PullAnswer),
        'GET',
        `${repo(repository)}/pulls?state=open&head=${encodeURIComponent(headOf(repository, source, from))}`,
      ),
      (pulls) => pulls.map((pull) => changeOf(pull)),
    )

  const findChange = (repository: Repository, source: string, from?: Repository) =>
    Effect.map(findChanges(repository, source, from), (found) => found[0] ?? null)

  const commentOf = (comment: CommentAnswer, review: boolean): Comment => ({
    id: String(comment.id),
    author: personOf(comment.user),
    member: memberOf(comment.author_association),
    body: comment.body ?? '',
    at: comment.updated_at,
    url: comment.html_url ?? null,
    // A reply to a line's comment goes to the thread's first comment.
    threadId: review ? String(comment.in_reply_to_id ?? comment.id) : null,
    path: comment.path ?? null,
    line: comment.line ?? comment.original_line ?? null,
  })

  const issueOf = (issue: IssueAnswer, owner: string, name: string): Issue => ({
    id: String(issue.id),
    ref: `${owner}/${name}#${issue.number}`,
    key: `#${issue.number}`,
    title: issue.title,
    body: issue.body ?? '',
    url: issue.html_url,
    status:
      issue.state === 'open'
        ? { name: 'Open', category: 'todo' }
        : issue.state_reason === 'not_planned' || issue.state_reason === 'duplicate'
          ? { name: 'Closed as not planned', category: 'cancelled' }
          : { name: 'Closed', category: 'done' },
    priority: null,
    assignees: (issue.assignees ?? []).map(personOf),
    labels: (issue.labels ?? []).flatMap((label) => {
      const name = typeof label === 'string' ? label : label.name
      return name == null ? [] : [name]
    }),
    container: `${owner}/${name}`,
    updatedAt: issue.updated_at,
    ...(issue.created_at === undefined ? {} : { createdAt: issue.created_at }),
    // Absent where GitHub says nothing of them, as Enterprise Server before issue types.
    ...(issue.milestone === undefined
      ? {}
      : { milestone: issue.milestone === null ? null : { id: String(issue.milestone.number), name: issue.milestone.title } }),
    ...(issue.type === undefined ? {} : { type: issue.type?.name ?? null }),
  })

  /** An issue GitHub listed, in the repository its `repository_url` names. */
  const listedIssueOf = (issue: IssueAnswer, container?: string) => {
    const [owner = '', name = ''] = container?.split('/') ?? issue.repository_url?.split('/').slice(-2) ?? []
    return issueOf(issue, owner, name)
  }

  /** `owner/name` as a repository, or the words for what isn't one. */
  const parseRepository = (container: string) => {
    const match = repositoryRef.exec(container)
    return match === null
      ? Effect.fail(new ConnectorFailed({ product, reason: 'not_found', message: `Not a GitHub repository: ${container}` }))
      : Effect.succeed({ owner: match[1] ?? '', name: match[2] ?? '' })
  }

  const parseRef = (ref: string) => {
    const match = issueRef.exec(ref)
    return match === null
      ? Effect.fail(new ConnectorFailed({ product, reason: 'not_found', message: `Not a GitHub issue: ${ref}` }))
      : Effect.succeed({ owner: match[1] ?? '', name: match[2] ?? '', number: Number(match[3]) })
  }

  /** Every page of a repository's list, a hundred at a time: a page short of a hundred is the last. */
  const everyPage = <A>(schema: Schema.Codec<A, unknown>, url: string) =>
    paged(1, (page) =>
      Effect.map(http.json(Schema.Array(schema), 'GET', `${url}${url.includes('?') ? '&' : '?'}per_page=100&page=${page}`), (items) => ({
        items,
        next: items.length < 100 ? undefined : page + 1,
      })),
    )

  /** Every page of one of a pull request's lists, from its first page's URL, by ETag as it is asked again: a short page is the last. */
  const everyHundred = <A>(schema: Schema.Codec<A, unknown>, url: string) =>
    paged(1, (page) =>
      Effect.map(http.cached(Schema.Array(schema), page === 1 ? url : `${url}${url.includes('?') ? '&' : '?'}page=${page}`), (items) => ({
        items,
        next: items.length < 100 ? undefined : page + 1,
      })),
    )

  /** What a field of an issue in a repository can be set to: the same for one filed there already as for one about to be. */
  const choicesOf = (owner: string, name: string, field: ChosenField) =>
    Effect.gen(function* () {
      const at = repo([owner, name])
      switch (field) {
        case 'status':
          return ISSUE_STATES
        case 'labels':
          return (yield* everyPage(Schema.Struct({ name: Schema.String }), `${at}/labels`)).map((label): Choice => ({
            id: label.name,
            name: label.name,
          }))
        // Those GitHub lets it be assigned to: the repository's people.
        case 'assignee':
          return (yield* everyPage(User, `${at}/assignees`)).map((user): Choice => ({
            id: user.login,
            name: user.name ?? user.login,
            also: [user.login],
          }))
        // A milestone, still open, is where GitHub groups an issue's work.
        case 'milestone':
          return (yield* everyPage(Schema.Struct({ number: Schema.Number, title: Schema.String }), `${at}/milestones?state=open`)).map(
            (milestone): Choice => ({ id: String(milestone.number), name: milestone.title }),
          )
        // The owner's boards still open: a repository's issue goes on any of its owner's.
        case 'project': {
          const answer = yield* http.graphql(ProjectsAnswer, graphqlUrl, PROJECTS, { owner })
          return (answer.repositoryOwner?.projectsV2?.nodes ?? []).flatMap((project): ReadonlyArray<Choice> =>
            project === null || project.closed ? [] : [{ id: project.id, name: project.title }],
          )
        }
        // An organisation's types, those turned on; a user has none, and GitHub says it has no such organisation.
        case 'type':
          return yield* http.json(Schema.Array(IssueTypeAnswer), 'GET', `${api}/orgs/${encodeURIComponent(owner)}/issue-types`).pipe(
            Effect.map((types) =>
              types.flatMap((type): ReadonlyArray<Choice> => (type.is_enabled === false ? [] : [{ id: type.name, name: type.name }])),
            ),
            Effect.catchIf(
              (error) => error.reason === 'not_found',
              () =>
                Effect.fail(
                  cantChange(
                    product,
                    'type',
                    `GitHub’s issue types are an organisation’s, and ${owner} isn’t one: its repositories’ issues have none`,
                  ),
                ),
            ),
          )
        case 'cycle':
        case 'components':
          return yield* cantChange(product, field, NO_FIELD[field] ?? '')
      }
    })

  /** Puts an issue on a project board, by the issue's node id; one already on it stays as it is. */
  const onBoard = (at: string, project: Choice) =>
    Effect.gen(function* () {
      const { node_id } = yield* http.json(IssueAnswer, 'GET', at)
      yield* http.graphql(Schema.Unknown, graphqlUrl, ADD_TO_PROJECT, { project: project.id, content: node_id })
    })

  /** Takes an issue off every project board it is on. */
  const offBoards = (owner: string, name: string, number: number) =>
    Effect.gen(function* () {
      const answer = yield* http.graphql(ProjectItemsAnswer, graphqlUrl, PROJECT_ITEMS, { owner, name, number })
      for (const item of answer.repository?.issue?.projectItems.nodes ?? [])
        if (item !== null) yield* http.graphql(Schema.Unknown, graphqlUrl, DELETE_PROJECT_ITEM, { project: item.project.id, item: item.id })
    })

  const changeIssue: Tracker['update'] = (issue, wanted) =>
    Effect.gen(function* () {
      const refused = unchangeable(TRACKING, wanted)
      if (refused !== undefined) return yield* cantChange(product, refused, NO_FIELD[refused] ?? 'GitHub’s issues haven’t the field')
      if (wanted.parent === null) return yield* cantChange(product, 'parent', PARENT_KEPT)
      const { owner, name, number } = yield* parseRef(issue.ref)
      // A parent that isn't a GitHub issue is said before anything changes.
      const parent = wanted.parent === undefined ? undefined : yield* parseRef(wanted.parent.ref)
      const at = `${repo([owner, name])}/issues/${number}`
      // Open, or closed with a reason: done, or not planned.
      const state = wanted.close === true && wanted.status === undefined ? 'completed' : wanted.status?.id
      const edit = {
        ...(wanted.title === undefined ? {} : { title: wanted.title }),
        ...(wanted.description === undefined ? {} : { body: wanted.description }),
        ...(state === undefined ? {} : state === 'open' ? { state: 'open' } : { state: 'closed', state_reason: state }),
        // Everyone off at once; people put on or taken off go one way each, below, so others stay.
        ...(wanted.assignee === null ? { assignees: [] } : {}),
        ...(wanted.milestone === undefined ? {} : { milestone: wanted.milestone === null ? null : Number(wanted.milestone.id) }),
        ...(wanted.type === undefined ? {} : { type: wanted.type.name }),
      }
      if (Object.keys(edit).length > 0) yield* http.json(Schema.Unknown, 'PATCH', at, edit)
      // One already on, or already off, is left as it is.
      const people = wanted.assignee ?? { add: [], remove: [] }
      if (people.add.length > 0)
        yield* http.json(Schema.Unknown, 'POST', `${at}/assignees`, { assignees: people.add.map((person) => person.id) })
      if (people.remove.length > 0)
        yield* http.json(Schema.Unknown, 'DELETE', `${at}/assignees`, { assignees: people.remove.map((person) => person.id) })
      const add = wanted.labels?.add ?? []
      if (add.length > 0) yield* http.json(Schema.Unknown, 'POST', `${at}/labels`, { labels: add.map((label) => label.name) })
      // One already off is nothing to take off.
      for (const label of wanted.labels?.remove ?? [])
        yield* http.json(Schema.Unknown, 'DELETE', `${at}/labels/${encodeURIComponent(label.name)}`).pipe(
          Effect.catchIf(
            (error) => error.reason === 'not_found',
            () => Effect.void,
          ),
        )
      // A board is one more it is on: GitHub's issue can be on several, and the others stay.
      if (wanted.project !== undefined) yield* wanted.project === null ? offBoards(owner, name, number) : onBoard(at, wanted.project)
      // Under the parent, in place of any it had; the parent may be in another of the owner's repositories.
      if (parent !== undefined)
        yield* http
          .json(Schema.Unknown, 'POST', `${repo([parent.owner, parent.name])}/issues/${parent.number}/sub_issues`, {
            sub_issue_id: Number(issue.id),
            replace_parent: true,
          })
          .pipe(
            // One under it already is where it was asked to be.
            Effect.catchIf(
              (error) => error.reason === 'rejected' && /duplicate sub-issues/i.test(error.message),
              () => Effect.void,
            ),
          )
      return issueOf(yield* http.json(IssueAnswer, 'GET', at), owner, name)
    })

  /** The files a pull request's branch would conflict in with its base, found by merging in a copy; none where that can't be done. */
  const filesConflicting = (repository: Repository, now: PullAnswer) =>
    Effect.gen(function* () {
      const headPath = (now.head.repo?.full_name ?? repository.path.join('/')).split('/')
      const [into, from] = yield* Effect.all([pushTarget({ ...repository, path: headPath }), pushTarget(repository)])
      const merged = yield* (options.merge ?? mergeInCopy)({
        into: { target: into, branch: now.head.ref, head: now.head.sha },
        from: { target: from, branch: now.base.ref },
        push: false,
      })
      return merged.outcome === 'conflict' ? merged.files : []
    }).pipe(Effect.orElseSucceed((): ReadonlyArray<string> => []))

  /** The web address without trailing slashes, trimmed by hand: a pattern for it backtracks on a long run of them. */
  const webBase = (() => {
    let end = options.webUrl.length
    while (end > 0 && options.webUrl[end - 1] === '/') end--
    return options.webUrl.slice(0, end)
  })()

  const pushTarget = (repository: Repository) =>
    Effect.map(options.credential, (credential) => ({
      url: `${webBase}/${repository.path.join('/')}.git`,
      header: `Authorization: Basic ${Buffer.from(`x-access-token:${credential.token}`).toString('base64')}`,
    }))

  /*
   * An issue's latest comments, oldest first. GitHub lists them oldest first,
   * a hundred to a page at most, so the issue's count of them says which
   * pages hold the latest: at most two, for at most a hundred.
   */
  const issueComments: Tracker['comments'] = (issue, limit) =>
    Effect.gen(function* () {
      const { owner, name, number } = yield* parseRef(issue.ref)
      const at = `${repo([owner, name])}/issues/${number}`
      const wanted = Math.min(Math.max(Math.floor(limit), 0), 100)
      const count = (yield* http.json(IssueAnswer, 'GET', at)).comments ?? 0
      if (wanted === 0 || count === 0) return []
      const first = Math.floor((count - Math.min(wanted, count)) / 100) + 1
      const last = Math.ceil(count / 100)
      const pages = yield* Effect.forEach(
        Array.from({ length: last - first + 1 }, (_, index) => first + index),
        (page) => http.json(Schema.Array(IssueCommentAnswer), 'GET', `${at}/comments?per_page=100&page=${page}`),
      )
      return pages
        .flat()
        .slice(-wanted)
        .map((comment): IssueComment => ({
          author: comment.user === null ? null : personOf(comment.user),
          body: comment.body ?? '',
          at: comment.created_at,
        }))
    })

  /** Who an assignee is in a repository, by login: the one of its people whose login or name it is; null where none is. */
  const assigneeIn = (owner: string, name: string, typed: string) =>
    Effect.map(
      choicesOf(owner, name, 'assignee'),
      (people) => people.find((person) => same(person.id, typed) || same(person.name, typed))?.id ?? null,
    )

  /** The owner's project board of a name; null where it has none. */
  const boardNamed = (owner: string, title: string) =>
    Effect.map(
      http.graphql(ProjectsAnswer, graphqlUrl, PROJECTS, { owner }),
      (answer) =>
        (answer.repositoryOwner?.projectsV2?.nodes ?? []).find((project) => project !== null && same(project.title, title)) ?? null,
    )

  /** The owner's project board of a name, as `owner/number`; null where it has none. */
  const boardOf = (owner: string, title: string) =>
    Effect.map(boardNamed(owner, title), (board) => (board === null ? null : `${owner}/${board.number}`))

  /**
   * Of issues read by number, those on the owner's board of the name and
   * those under the parent, where asked: an issue GitHub reads by number says
   * neither, so the board's items of each, and the parent's sub-issues, are
   * asked for instead.
   */
  const onBoardAndUnder = (issues: ReadonlyArray<Issue>, query: IssueQuery) =>
    Effect.gen(function* () {
      let kept = issues
      if (query.parent !== undefined) {
        const { owner, name, number } = yield* parseRef(issueRefOf(query.parent, query.container) ?? '')
        const children = yield* everyPage(IssueAnswer, `${repo([owner, name])}/issues/${number}/sub_issues`)
        const under = new Set(children.map((child) => listedIssueOf(child).ref.toLowerCase()))
        kept = kept.filter((issue) => under.has(issue.ref.toLowerCase()))
      }
      if (query.project !== undefined && kept.length > 0) {
        const { owner } = yield* parseRepository(query.container ?? '')
        const board = yield* boardNamed(owner, query.project)
        if (board === null) return []
        const on = yield* Effect.forEach(
          kept,
          (issue) =>
            Effect.gen(function* () {
              const { owner: at, name, number } = yield* parseRef(issue.ref)
              const answer = yield* http.graphql(ProjectItemsAnswer, graphqlUrl, PROJECT_ITEMS, { owner: at, name, number })
              return (answer.repository?.issue?.projectItems.nodes ?? []).some((item) => item?.project.id === board.id)
            }),
          { concurrency: 4 },
        )
        kept = kept.filter((_, index) => on[index] === true)
      }
      return kept
    })

  /** Issues by number, which GitHub's search can't find: each read on its own, narrowed as the query says, and paged. */
  const findByKeys = (query: IssueQuery) =>
    Effect.gen(function* () {
      const refs = new Set<string>()
      for (const key of query.keys ?? []) {
        const ref = issueRefOf(key, query.container)
        if (ref === undefined)
          return yield* cantFind(
            product,
            /^#\d+$/.test(key.trim())
              ? `${key} is a number in a repository: say which, or as owner/repo${key.trim()}`
              : `Not a GitHub issue: ${key}`,
          )
        refs.add(ref)
      }
      const me = query.mine === true ? yield* account : undefined
      const read = yield* Effect.forEach(
        [...refs],
        (ref) =>
          Effect.gen(function* () {
            const { owner, name, number } = yield* parseRef(ref)
            const found = yield* http.json(IssueAnswer, 'GET', `${repo([owner, name])}/issues/${number}`)
            // A pull request is no issue.
            return found.pull_request === undefined ? [issueOf(found, owner, name)] : []
          }).pipe(
            Effect.catchIf(
              (error) => error.reason === 'not_found',
              () => Effect.succeed([]),
            ),
          ),
        { concurrency: 4 },
      )
      // The board and the parent asked of each on their own; the rest as the issue reads.
      const { project: _project, parent: _parent, ...rest } = query
      return pageAt(
        yield* onBoardAndUnder(
          read.flat().filter((issue) => issueMatches(issue, rest, me)),
          query,
        ),
        query,
      )
    })

  const findIssues: Tracker['find'] = (query) =>
    Effect.gen(function* () {
      const refused = unfindable(TRACKING, query)
      if (refused.length > 0) return yield* cantFind(product, `GitHub’s issues have no ${refused.join(' or ')} to find them by`)
      const repository = query.container === undefined ? undefined : yield* parseRepository(query.container)
      if (query.parent !== undefined && issueRefOf(query.parent, query.container) === undefined)
        return yield* cantFind(
          product,
          query.container === undefined && /^#\d+$/.test(query.parent.trim())
            ? `${query.parent} is a number in a repository: say which, or as owner/repo${query.parent.trim()}`
            : `Not a GitHub issue: ${query.parent}`,
        )
      if (query.project !== undefined && repository === undefined)
        return yield* cantFind(product, 'A GitHub project board is its owner’s: say the repository whose owner’s board it is')
      if (filtersOf(query).includes('keys')) return yield* findByKeys(query)
      if (statusesOf(query).length === 0) return NOTHING
      const typed = typeof query.assignee === 'string' ? query.assignee.trim().replace(/^@/, '') : undefined
      const resolved: IssueSearchResolved = {
        ...(typed === undefined || repository === undefined
          ? {}
          : { assignee: yield* assigneeIn(repository.owner, repository.name, typed) }),
        ...(query.project === undefined || repository === undefined ? {} : { project: yield* boardOf(repository.owner, query.project) }),
      }
      const login = query.container === undefined && query.mine !== true ? (yield* account).login : ''
      const q = issueSearchOf(query, login, resolved)
      if (q === null) return NOTHING
      const page = pageOfCursor(query.cursor)
      const n = Math.min(Math.max(Math.floor(query.limit), 1), 100)
      const search = new URLSearchParams({ q, sort: 'updated', order: 'desc', per_page: String(n) })
      if (page > 1) search.set('page', String(page))
      const { items, total_count } = yield* http.json(
        Schema.Struct({ total_count: Schema.Number, items: Schema.Array(IssueAnswer) }),
        'GET',
        `${api}/search/issues?${search.toString()}`,
      )
      return {
        issues: items.filter((issue) => issue.pull_request === undefined).map((issue) => listedIssueOf(issue, query.container)),
        next: page * n < Math.min(total_count, SEARCH_REACH) ? String(page + 1) : null,
      }
    })

  return {
    product,
    ...makeGitHubReleases({ http, repo }),
    words: { noun: 'pull request', short: 'PR', prefix: '#' },
    capabilities: {
      pictureLimit: 10_000_000,
      drafts: true,
      checkLogs: true,
      threads: true,
      reviews: true,
      pictures: uploads !== null,
      reopen: true,
      rerun: true,
      ...TRACKING,
    },
    hosting: GITHUB_HOSTING,
    account,
    repository: (path) => Effect.map(http.json(RepositoryAnswer, 'GET', repo(path)), repositoryOf),
    findChange,
    findChanges,
    openChange: (repository, change) =>
      http
        .json(PullAnswer, 'POST', `${repo(repository)}/pulls`, {
          title: change.title,
          body: change.body,
          head: change.from === undefined ? change.source : headOf(repository, change.source, change.from),
          base: change.target,
          draft: change.draft,
        })
        .pipe(
          Effect.map(changeOf),
          // One already open from the branch is the one: adopted, not duplicated.
          Effect.catchIf(
            (error) => error.reason === 'rejected' && /already exists/i.test(error.message),
            (error) =>
              Effect.flatMap(findChange(repository, change.source, change.from), (found) =>
                found === null ? Effect.fail(error) : Effect.succeed(found),
              ),
          ),
        ),
    change: (repository, number, ask) =>
      Effect.gen(function* () {
        const change = changeOf(yield* http.cached(PullAnswer, `${repo(repository)}/pulls/${number}`))
        if (ask?.queue !== true || change.state !== 'open') return change
        // Its branch known to have no queue, it is in none: out of one it was in, retargeted, or since the queue was turned off.
        const outside: ChangeRequest = { ...change, queued: false, leftQueue: null }
        // Asked only where its branch has a queue, or may: one found without, a while ago, isn't asked again until it's due.
        const known = queues.get(queueKey(repository, change.target))
        if (known !== undefined && !known.enabled && (yield* Clock.currentTimeMillis) - known.at < NO_QUEUE_KEPT_MS) return outside
        const queue = yield* queueOf(repository, number, change.target).pipe(
          Effect.catch((error) =>
            known?.enabled === true
              ? Effect.fail(error)
              : // Where GitHub refuses the question itself, as a GitHub Enterprise without queues does, it isn't asked again for a
                // while. Failing otherwise (unreachable, rate limited), the next turn asks again. Either way the read stands
                // without, saying nothing of a queue: listening isn't stopped by a question it didn't need.
                error.reason === 'rejected' || error.reason === 'forbidden'
                ? Effect.map(Clock.currentTimeMillis, (at) => {
                    queues.set(queueKey(repository, change.target), { at, enabled: false })
                    return null
                  })
                : Effect.succeed(null),
          ),
        )
        if (queue === null) return change
        if (!queue.isMergeQueueEnabled) return outside
        // The merge-group commit the queue judged: while in the queue, its current entry's head; after it left, the removal's before commit.
        const removed = queue.timelineItems.nodes.at(-1)
        const candidate = queue.isInMergeQueue ? (queue.mergeQueueEntry?.headCommit?.oid ?? null) : (removed?.beforeCommit?.oid ?? null)
        // A candidate that is the pull request's own head isn't a queue build: fall back to the merge-group workflow runs, else none.
        const key = `${repo(repository)} ${number} ${removed?.createdAt ?? ''} ${candidate ?? ''}`
        const knownBuild = queue.isInMergeQueue ? undefined : removedBuilds.get(key)
        const build =
          knownBuild !== undefined
            ? { queueSha: knownBuild, provisional: false, queueError: null }
            : (queue.isInMergeQueue && candidate !== change.headSha) || (!queue.isInMergeQueue && leftQueueOf(removed?.reason) !== 'checks')
              ? { queueSha: queue.isInMergeQueue ? candidate : null, provisional: false, queueError: null }
              : yield* mergeGroupShaOf(
                  repository,
                  number,
                  change.target,
                  change.headSha,
                  candidate,
                  queue.isInMergeQueue ? undefined : removed?.createdAt,
                  queue.isInMergeQueue ? queue.mergeQueueEntry?.enqueuedAt : undefined,
                ).pipe(
                  Effect.map((found) => ({
                    queueSha: found.sha,
                    provisional: found.provisional,
                    queueError:
                      found.sha === null ? 'No matching merge-group build was found among the latest 100 merge-group workflow runs.' : null,
                  })),
                  Effect.catch((error) =>
                    Effect.succeed({
                      queueSha: null,
                      provisional: false,
                      queueError: `GitHub couldn't identify the merge-group build (${error.reason}${error.status === undefined ? '' : `, ${error.status}`}): ${error.message}`,
                    }),
                  ),
                )
        // Only a build GitHub confirmed is kept: one taken while it couldn't answer is asked about again on the next read.
        if (!queue.isInMergeQueue && build.queueSha !== null && !build.provisional) {
          removedBuilds.set(key, build.queueSha)
          if (removedBuilds.size > 100) removedBuilds.delete(removedBuilds.keys().next().value!)
        }
        return {
          ...change,
          queued: queue.isInMergeQueue,
          leftQueue: leftQueueOf(removed?.reason),
          queueSha: build.queueSha,
          queueError: build.queueError,
          ...(build.provisional ? { queueUnconfirmed: true } : {}),
        }
      }),
    listChanges: (repository, query) =>
      Effect.gen(function* () {
        const q = searchOf(repository.path, query)
        if (q === undefined)
          return yield* Effect.fail(new ConnectorFailed({ product, reason: 'rejected', message: `Not a GitHub login: ${query.author}` }))
        const n = Math.min(Math.max(query.limit, 1), 100)
        const key = `${n} ${q}`
        const now = yield* Clock.currentTimeMillis
        const kept = listings.get(key)
        if (kept !== undefined && now - kept.at < LISTING_KEPT_MS) return kept.list
        const { search } = yield* http
          .graphql(SearchAnswer, graphqlUrl, SEARCH, { q, n })
          .pipe(Effect.mapError(lacking('repo (a fine-grained token’s Pull requests: Read)')))
        const changes = search.nodes.flatMap((node) => {
          const pull = Schema.decodeUnknownOption(ListedAnswer)(node)
          return pull._tag === 'Some' ? [listedOf(pull.value)] : []
        })
        const list: ChangeList = { changes, more: search.issueCount > changes.length }
        // A search asked a minute ago or more is asked again, so it goes, rather than stay for each cursor or query once asked.
        for (const [asked, listing] of listings) if (now - listing.at >= LISTING_KEPT_MS) listings.delete(asked)
        listings.set(key, { at: now, list })
        return list
      }),
    mergeRules: (repository, change) =>
      Effect.gen(function* () {
        const variables = { owner: repository.path[0], name: repository.path[1], number: change.number }
        const ask = (full: boolean) => http.graphql(PullRulesAnswer, graphqlUrl, mergeRulesQuery(full), variables)
        // An Enterprise Server too old to know the newer fields is asked without them from then on. Its branch's rulesets, by
        // ETag, alongside: one a server has none of, or won't say, adds nothing; GitHub's BLOCKED still shows.
        const [answer, rulesets] = yield* Effect.all(
          [
            readsRule
              ? ask(true).pipe(
                  Effect.catchIf(
                    (error) => error.reason === 'rejected' && NEWER_FIELDS.test(error.message),
                    () => {
                      readsRule = false
                      return ask(false)
                    },
                  ),
                )
              : ask(false),
            http.cached(RulesetsAnswer, `${repo(repository)}/rules/branches/${branchPath(change.target)}`).pipe(
              Effect.map(rulesetsOf),
              Effect.catchIf(
                (error) => error.reason === 'not_found' || error.reason === 'forbidden' || error.reason === 'rejected',
                () => Effect.succeed(NO_RULESETS),
              ),
            ),
          ],
          { concurrency: 'unbounded' },
        )
        const pull = answer.repository?.pullRequest
        if (pull == null)
          return yield* new ConnectorFailed({
            product,
            reason: 'not_found',
            message: `No pull request #${change.number} in ${repository.path.join('/')}`,
          })
        const rule = pull.baseRef?.refUpdateRule ?? null
        // Required up to date where its rulesets or GitHub say; else as classic protection says, which only an admin reads, and
        // where there are no required checks, or no protection, it needs nothing.
        const said = rulesets.strict || pull.mergeStateStatus === 'BEHIND'
        const classic =
          said || (readsRule && (rule === null || (rule.requiredStatusCheckContexts ?? []).length === 0))
            ? false
            : yield* strictOf(repository, change.target)
        const strict = said ? true : classic
        const behind =
          strict === false || change.headSha === null
            ? null
            : yield* http
                .cached(CompareAnswer, `${repo(repository)}/compare/${branchPath(change.target)}...${encodeURIComponent(change.headSha)}`)
                .pipe(
                  Effect.map((compared) => compared.behind_by),
                  Effect.orElseSucceed(() => null),
                )
        return mergeRulesOf({ pull, rulesets, behind, strict: classic, merges: repository.merges }) satisfies MergeRules
      }),
    // REST, not the search: its list has an ETag, so a quiet repository answers 304 for nothing.
    openChanges: (repository) =>
      Effect.map(
        http.cached(Schema.Array(PullAnswer), `${repo(repository)}/pulls?state=open&sort=updated&direction=desc&per_page=100`),
        (pulls) =>
          pulls.map((pull): ListedChange => {
            const change = changeOf(pull)
            return {
              ...change,
              forkOwner: change.headRepository == null ? null : (change.headRepository[0] ?? ''),
              reviewDecision: null,
              checks: null,
            }
          }),
      ).pipe(Effect.mapError(lacking('repo (a fine-grained token’s Pull requests: Read)'))),
    allowance: () => http.allowance(),
    markReady: (repository, change) =>
      http
        .graphql(
          Schema.Unknown,
          graphqlUrl,
          'mutation($id: ID!) { markPullRequestReadyForReview(input: { pullRequestId: $id }) { pullRequest { id } } }',
          { id: change.id },
        )
        .pipe(Effect.andThen(Effect.map(http.json(PullAnswer, 'GET', `${repo(repository)}/pulls/${change.number}`), changeOf))),
    // Merged, as GitHub answers, it is: read back at once, it can still say open for a moment, and reading it takes as long again.
    merge: (repository, change, how) =>
      Effect.gen(function* () {
        // GitHub's own auto-merge, as Althar's line's merge where the repository allows it (ADR-081): GitHub has the last
        // word on its rules, the required checks it expects included, and merges with this Mac asleep.
        if (how?.auto === true) return yield* autoMerge(repository, change, how.method)
        const { conflicts: _, ...seen } = change
        // A merge queue is the branch's normal way to merge, even where this account may bypass it. Ask before trying a
        // direct merge: an admin's successful merge would otherwise skip the queue. Never use a listening turn's cached no.
        const queue = yield* queueOf(repository, change.number, change.target).pipe(
          // Older Enterprise Servers have no merge-queue fields. Other lookup failures must not become a direct merge.
          Effect.catchIf(
            (error) =>
              server &&
              error.reason === 'rejected' &&
              error.message.includes('isMergeQueueEnabled') &&
              /doesn't exist|cannot query field/i.test(error.message),
            () => Effect.succeed(null),
          ),
          nothingDone,
        )
        if (queue?.isMergeQueueEnabled) {
          if (!queue.isInMergeQueue) yield* http.graphql(Schema.Unknown, graphqlUrl, ENQUEUE, { id: change.id, head: change.headSha })
          return { ...seen, state: 'open', queued: true, updatedAt: new Date(yield* Clock.currentTimeMillis).toISOString() } as const
        }
        return yield* mergePlain(repository, change, how?.method).pipe(
          // The queue may have been turned on since the read above. GitHub refuses a direct merge (405): ask again and
          // put it in the queue, which merges it once the queue's checks pass.
          Effect.catchIf(
            (error) => error.status === 405,
            (refused) =>
              Effect.gen(function* () {
                const queue = yield* queueOf(repository, change.number, change.target).pipe(Effect.mapError(() => refused))
                if (!queue.isMergeQueueEnabled) return yield* Effect.fail(refused)
                if (!queue.isInMergeQueue) yield* http.graphql(Schema.Unknown, graphqlUrl, ENQUEUE, { id: change.id, head: change.headSha })
                return { ...seen, state: 'open', queued: true, updatedAt: new Date(yield* Clock.currentTimeMillis).toISOString() } as const
              }),
          ),
        )
      }),
    mergeWithoutQueue: (repository, change) =>
      Effect.gen(function* () {
        const answer = yield* http
          .graphql(
            Schema.Struct({
              repository: Schema.NullOr(
                Schema.Struct({ pullRequest: Schema.NullOr(Schema.Struct({ viewerCanMergeAsAdmin: Schema.Boolean })) }),
              ),
            }),
            graphqlUrl,
            `query($owner: String!, $name: String!, $number: Int!) {
            repository(owner: $owner, name: $name) { pullRequest(number: $number) { viewerCanMergeAsAdmin } }
          }`,
            { owner: repository.path[0], name: repository.path[1], number: change.number },
          )
          .pipe(nothingDone)
        if (answer.repository?.pullRequest?.viewerCanMergeAsAdmin !== true)
          return yield* new ConnectorFailed({
            product,
            reason: 'forbidden',
            message: 'GitHub does not allow you to bypass this merge queue. Use the merge queue instead.',
          })
        // No queue fallback: a refusal must not silently change the action the person chose.
        return yield* mergePlain(repository, change)
      }),
    mergeWays: (repository, target) =>
      Effect.gen(function* () {
        const answer = yield* http
          .graphql(BranchQueueAnswer, graphqlUrl, BRANCH_QUEUE, { owner: repository.path[0], name: repository.path[1], branch: target })
          .pipe(
            // A GitHub Enterprise Server without merge queues refuses the question itself: it has none.
            Effect.catchIf(
              (error) => error.reason === 'rejected',
              () => Effect.succeed(null),
            ),
          )
        const enabled = answer?.repository?.mergeQueue != null
        queues.set(queueKey(repository, target), { at: yield* Clock.currentTimeMillis, enabled })
        // A queue merges each in turn by itself; elsewhere GitHub's auto-merge is the line's merge where the repository allows it.
        return {
          queue: enabled ? 'merge_queue' : null,
          autoMerge: !enabled && answer?.repository?.autoMergeAllowed === true,
          server: null,
        } as const
      }),
    // Only at the head Althar read: GitHub refuses to queue a head that moved since.
    enqueue: (repository, change) =>
      Effect.gen(function* () {
        const queue = yield* nothingDone(queueOf(repository, change.number, change.target))
        if (!queue.isMergeQueueEnabled)
          return yield* new ConnectorFailed({ product, reason: 'rejected', message: `${change.target} has no merge queue` })
        if (!queue.isInMergeQueue) yield* http.graphql(Schema.Unknown, graphqlUrl, ENQUEUE, { id: change.id, head: change.headSha })
        return { ...change, state: 'open', queued: true, leftQueue: null } as const
      }),
    leaveQueue: (repository, change) =>
      Effect.gen(function* () {
        const queue = yield* queueOf(repository, change.number, change.target)
        if (queue.isInMergeQueue) yield* http.graphql(Schema.Unknown, graphqlUrl, DEQUEUE, { id: change.id })
        // Auto-merge on, as Althar's line or anyone turned it on: off, so it doesn't merge.
        const autoMergeOff = Effect.gen(function* () {
          if ((yield* mergeStateOf(repository, change.number)).autoMergeRequest != null)
            yield* http.graphql(Schema.Unknown, graphqlUrl, DISABLE_AUTO_MERGE, { id: change.id })
        })
        // Out of the queue already, a refusal here isn't one of what was asked: where it stands now isn't known.
        yield* queue.isInMergeQueue
          ? autoMergeOff.pipe(
              Effect.mapError(
                (error) =>
                  new ConnectorFailed({
                    product,
                    reason: 'invalid_response',
                    message: `It left the merge queue, but whether its auto-merge is off couldn’t be read: ${error.message}`,
                  }),
              ),
            )
          : autoMergeOff
        return { ...change, queued: false, autoMerge: false }
      }),
    branchHead: (repository, branch) =>
      Effect.map(http.json(BranchAnswer, 'GET', `${repo(repository)}/branches/${branchPath(branch)}`), (answer) => answer.commit.sha),
    isProtected: (repository, branch) =>
      Effect.map(
        http.json(ProtectionAnswer, 'GET', `${repo(repository)}/branches/${branchPath(branch)}`),
        (answer) => answer.protected === true,
      ),
    // Behind by nothing: every commit of `sha` is in the branch already.
    contains: (repository, change, sha) =>
      change.headSha === null
        ? Effect.succeed(false)
        : Effect.map(
            http.json(
              CompareAnswer,
              'GET',
              `${repo(repository)}/compare/${encodeURIComponent(sha)}...${encodeURIComponent(change.headSha)}`,
            ),
            (answer) => answer.behind_by === 0,
          ),
    // By the account GitHub links its author's address to; an address it links none to is an app's where it is one's.
    madeBy: (repository, sha) =>
      Effect.map(http.json(CommitAnswer, 'GET', `${repo(repository)}/commits/${encodeURIComponent(sha)}`), (made) =>
        made.author != null
          ? personOf(made.author)
          : made.commit.author == null
            ? null
            : authorAsCommitted(made.commit.author, botName(made.commit.author.name) || APP_ADDRESS.test(made.commit.author.email)),
      ),
    madeFrom: (repository, change, from, base) =>
      change.headSha === null ? Effect.succeed(false) : madeFrom(repository, { ...change, headSha: change.headSha }, from, base),
    closeChange: (repository, change) =>
      Effect.gen(function* () {
        const now = yield* http.json(PullAnswer, 'GET', `${repo(repository)}/pulls/${change.number}`)
        if (now.state !== 'open') return changeOf(now)
        return changeOf(yield* http.json(PullAnswer, 'PATCH', `${repo(repository)}/pulls/${change.number}`, { state: 'closed' }))
      }),
    reopenChange: (repository, change) =>
      Effect.gen(function* () {
        const now = yield* http.json(PullAnswer, 'GET', `${repo(repository)}/pulls/${change.number}`)
        if (now.state === 'open') return changeOf(now)
        if (changeOf(now).state === 'merged')
          return yield* mergedForGood(product, { noun: 'pull request', short: 'PR', prefix: '#' }, change.number)
        return changeOf(yield* http.json(PullAnswer, 'PATCH', `${repo(repository)}/pulls/${change.number}`, { state: 'open' }))
      }),
    // Only what is given is sent: GitHub leaves the rest as it is.
    editChange: (repository, change, edit) =>
      Effect.map(
        http.json(PullAnswer, 'PATCH', `${repo(repository)}/pulls/${change.number}`, {
          ...(edit.title === undefined ? {} : { title: edit.title }),
          ...(edit.body === undefined ? {} : { body: edit.body }),
          ...(edit.base === undefined ? {} : { base: edit.base }),
        }),
        changeOf,
      ),
    deleteBranch: (repository, change) =>
      Effect.gen(function* () {
        const now = yield* http.json(PullAnswer, 'GET', `${repo(repository)}/pulls/${change.number}`)
        if (now.state === 'open') return yield* stillOpen(product, { noun: 'pull request', short: 'PR', prefix: '#' }, change.number)
        // Its branch is where its head is: a fork's, for one from a fork; a fork that is gone took it along.
        const on = now.head.repo?.full_name
        if (on == null) return
        const branch = branchPath(now.head.ref)
        yield* http.json(Schema.Unknown, 'DELETE', `${repo(on.split('/'))}/git/refs/heads/${branch}`).pipe(
          // GitHub answers 422 for a branch already gone, but for the default branch, a validation or throttling too: only one
          // GitHub then says isn't there is gone, and any other refusal is said.
          Effect.catchIf(
            (error) => error.status === 422,
            (refused) =>
              http.json(Schema.Unknown, 'GET', `${repo(on.split('/'))}/git/ref/heads/${branch}`).pipe(
                Effect.andThen(Effect.fail(refused)),
                Effect.catchIf(
                  (error) => error.reason === 'not_found',
                  () => Effect.void,
                ),
              ),
          ),
        )
      }),
    updateBranch: (repository, change, ask) =>
      Effect.gen(function* () {
        const at = `${repo(repository)}/pulls/${change.number}`
        const now = yield* http.json(PullAnswer, 'GET', at)
        const seen = changeOf(now)
        if (seen.state !== 'open')
          return yield* notOpen(product, { noun: 'pull request', short: 'PR', prefix: '#' }, change.number, seen.state)
        // A push since the caller read it: not merged unseen. GitHub checks it too (`expected_head_sha`), for a push in between.
        if (now.head.sha !== ask.expectedHead) return { outcome: 'moved', head: now.head.sha } satisfies BranchUpdate
        const compared = yield* http.json(
          Behind,
          'GET',
          `${repo(repository)}/compare/${encodeURIComponent(now.base.ref)}...${encodeURIComponent(now.head.sha)}`,
        )
        if (compared.behind_by === 0) return { outcome: 'current' } satisfies BranchUpdate
        const own = seen.headRepository === null || seen.headRepository === undefined
        // Its merge, not a rebase: GitHub's update-branch does either, as it is told.
        const done = yield* http
          .json(Schema.Unknown, 'PUT', `${at}/update-branch`, { expected_head_sha: ask.expectedHead, update_method: 'merge' })
          .pipe(
            Effect.map((): BranchUpdate | null => null),
            Effect.catchIf(
              (error) => error.reason === 'rejected' || error.reason === 'forbidden',
              (error): Effect.Effect<BranchUpdate, ConnectorFailed> => {
                if (/merge conflict/i.test(error.message))
                  // GitHub says only that it conflicts: the files are read in a copy of Althar's own, which pushes nothing.
                  return filesConflicting(repository, now).pipe(Effect.map((files) => ({ outcome: 'conflict', files })))
                if (/expected head sha|head sha didn/i.test(error.message))
                  return Effect.map(http.json(PullAnswer, 'GET', at), (read) => ({ outcome: 'moved', head: read.head.sha }))
                // A fork's branch that GitHub won't let the account push to: the author didn't allow maintainers to, or the fork is private.
                if (!own) return Effect.succeed({ outcome: 'no_access', reason: error.message })
                return Effect.fail(error)
              },
            ),
          )
        if (done !== null) return done
        // GitHub answers 202 and merges in the background: the branch may not have moved yet.
        const after = yield* http.json(PullAnswer, 'GET', at)
        return { outcome: 'updated', head: after.head.sha === now.head.sha ? null : after.head.sha } satisfies BranchUpdate
      }),
    checks: (repository, sha, ask) =>
      Effect.gen(function* () {
        const at = `${repo(repository)}/commits/${encodeURIComponent(sha)}`
        // A fine-grained token is given no check runs, and GitHub refuses them: the commit's statuses are read alone.
        const runs = yield* paged(1, (page) =>
          Effect.map(http.cached(CheckRuns, `${at}/check-runs?per_page=100${page === 1 ? '' : `&page=${page}`}`), (answer) => ({
            items: answer.check_runs,
            next: answer.check_runs.length < 100 ? undefined : page + 1,
          })),
        ).pipe(
          Effect.catchIf(
            (error) => error.reason === 'forbidden' && ask?.strict !== true,
            () => Effect.succeed<ReadonlyArray<CheckRun>>([]),
          ),
        )
        // Every page of the combined status: it holds the latest status GitHub has for each context, a hundred at a time.
        const statuses = yield* paged(1, (page) =>
          Effect.map(http.cached(CombinedStatus, `${at}/status?per_page=100${page === 1 ? '' : `&page=${page}`}`), (answer) => ({
            items: answer.statuses,
            next: answer.statuses.length < 100 ? undefined : page + 1,
          })),
        )
        const workflows = yield* runs.some((run) => run.app?.slug === 'github-actions' && run.check_suite !== undefined)
          ? http
              .cached(
                Schema.Struct({
                  workflow_runs: Schema.Array(Schema.Struct({ check_suite_id: Schema.Number, name: Schema.NullOr(Schema.String) })),
                }),
                `${repo(repository)}/actions/runs?${/^[0-9a-f]{40,64}$/i.test(sha) ? 'head_sha' : 'branch'}=${encodeURIComponent(sha)}&per_page=100`,
              )
              .pipe(Effect.orElseSucceed(() => ({ workflow_runs: [] })))
          : Effect.succeed({ workflow_runs: [] })
        const fromRuns: ReadonlyArray<Check> = runs.map((run) => ({
          id: `run:${run.id}:${run.app?.slug ?? ''}`,
          name: run.name,
          ...(run.started_at === undefined ? {} : { startedAt: run.started_at }),
          ...(run.completed_at === undefined ? {} : { completedAt: run.completed_at }),
          ...(run.check_suite === undefined
            ? {}
            : { workflow: workflows.workflow_runs.find((workflow) => workflow.check_suite_id === run.check_suite?.id)?.name ?? null }),
          state: checkRunState(run.status, run.conclusion),
          url: run.html_url ?? run.details_url ?? null,
          summary: run.output?.title ?? null,
        }))
        const fromStatuses: ReadonlyArray<Check> = statuses.map((status) => ({
          id: `status:${status.id}`,
          name: status.context,
          state: statusState(status.state),
          url: status.target_url ?? null,
          summary: status.description ?? null,
        }))
        return [...fromRuns, ...fromStatuses]
      }),
    checkLog: (repository, check, whole = false) => {
      // Only GitHub Actions keeps logs Althar can read: a check run's id is its job's. GitHub answers with a redirect to the log in
      // its storage, signed for a minute, which `text` follows without the token. Refused, or gone once kept long enough, it fails.
      const match = /^run:(\d+):github-actions$/.exec(check.id)
      if (match === null) return Effect.succeed(null)
      return http.text(`${repo(repository)}/actions/jobs/${match[1]}/logs`).pipe(Effect.map((log) => (whole ? log : tail(log))))
    },
    checkAnnotations: (repository, check) => {
      const match = /^run:(\d+):/.exec(check.id)
      if (match === null) return Effect.succeed([])
      return http
        .json(
          Schema.Array(
            Schema.Struct({
              path: Schema.String,
              start_line: Schema.Number,
              message: Schema.String,
              title: Schema.optional(Schema.NullOr(Schema.String)),
              annotation_level: Schema.optional(Schema.NullOr(Schema.String)),
            }),
          ),
          'GET',
          `${repo(repository)}/check-runs/${match[1]}/annotations?per_page=100`,
        )
        .pipe(
          Effect.map((rows) =>
            rows.map((row) => ({
              path: row.path,
              line: row.start_line,
              message: row.message,
              ...(row.title == null || row.title === '' ? {} : { title: row.title }),
              ...(row.annotation_level == null ? {} : { level: row.annotation_level }),
            })),
          ),
        )
    },
    checkSteps: (repository, check) => {
      // Only a GitHub Actions job has steps to read; a check run's id is its job's.
      const match = /^run:(\d+):github-actions$/.exec(check.id)
      if (match === null) return Effect.succeed(null)
      return http
        .json(
          Schema.Struct({
            steps: Schema.optional(
              Schema.NullOr(
                Schema.Array(Schema.Struct({ name: Schema.String, conclusion: Schema.optional(Schema.NullOr(Schema.String)) })),
              ),
            ),
          }),
          'GET',
          `${repo(repository)}/actions/jobs/${match[1]}`,
        )
        .pipe(Effect.map((job) => (job.steps ?? []).map((step) => ({ name: step.name, conclusion: step.conclusion ?? null }))))
    },
    checkWorkflow: (repository, check) =>
      Effect.gen(function* () {
        // A job's workflow file, as it was at the commit the job ran on: its run's own path, read at that commit.
        const match = /^run:(\d+):github-actions$/.exec(check.id)
        if (match === null) return null
        const job = yield* http.json(
          Schema.Struct({ run_id: Schema.Number, head_sha: Schema.String }),
          'GET',
          `${repo(repository)}/actions/jobs/${match[1]}`,
        )
        const run = yield* http.json(Schema.Struct({ path: Schema.String }), 'GET', `${repo(repository)}/actions/runs/${job.run_id}`)
        // A called workflow's run names its caller's file with the ref after it: the file is before the "@".
        const path = run.path.split('@')[0] ?? run.path
        const file = yield* http.json(
          Schema.Struct({ content: Schema.optional(Schema.String), encoding: Schema.optional(Schema.String) }),
          'GET',
          `${repo(repository)}/contents/${path.split('/').map(encodeURIComponent).join('/')}?ref=${encodeURIComponent(job.head_sha)}`,
        )
        if (file.content === undefined || file.encoding !== 'base64') return null
        return { path, text: Buffer.from(file.content, 'base64').toString('utf8') }
      }),
    checkArtifacts: (repository, check) =>
      Effect.gen(function* () {
        const match = /^run:(\d+):github-actions$/.exec(check.id)
        if (match === null) return []
        const job = yield* http.json(Schema.Struct({ run_id: Schema.Number }), 'GET', `${repo(repository)}/actions/jobs/${match[1]}`)
        const result = yield* http.json(
          Schema.Struct({
            artifacts: Schema.Array(
              Schema.Struct({ id: Schema.Number, name: Schema.String, size_in_bytes: Schema.Number, expired: Schema.Boolean }),
            ),
          }),
          'GET',
          `${repo(repository)}/actions/runs/${job.run_id}/artifacts?per_page=100`,
        )
        return result.artifacts
          .filter((row) => !row.expired)
          .map((row) => ({ id: String(row.id), name: row.name, size: row.size_in_bytes }))
      }),
    checkArtifact: (repository, id, maxBytes) =>
      http.bytes(`${repo(repository)}/actions/artifacts/${encodeURIComponent(id)}/zip`, maxBytes),
    checkReport: (repository, check) => {
      // A check run from another service (CodeQL, CircleCI's app) keeps its log there, but says what it found in its output.
      const match = /^run:(\d+):/.exec(check.id)
      if (match === null) return Effect.succeed(null)
      return Effect.map(http.json(CheckRunAnswer, 'GET', `${repo(repository)}/check-runs/${match[1]}`), (run) => {
        const said = [run.output?.summary, run.output?.text].filter((part) => part != null && part.trim() !== '').join('\n\n')
        return said === '' ? null : tail(said)
      })
    },
    rerun: (repository, check) => {
      // Only a GitHub Actions job runs again from here: its check run's id is the job's.
      const match = /^run:(\d+):github-actions$/.exec(check.id)
      if (match === null) return Effect.succeed(false)
      return http.json(Schema.Unknown, 'POST', `${repo(repository)}/actions/jobs/${match[1]}/rerun`).pipe(Effect.as(true))
    },
    activity: (repository, number, cursor) =>
      Effect.gen(function* () {
        const at = `${repo(repository)}/pulls/${number}`
        const since = cursor === null ? '' : `&since=${encodeURIComponent(cursor)}`
        // Asked by ETag: a quiet pull request answers 304, which GitHub doesn't count against the rate limit.
        const conversation = yield* everyHundred(CommentAnswer, `${repo(repository)}/issues/${number}/comments?per_page=100${since}`)
        const lines = yield* everyHundred(CommentAnswer, `${at}/comments?per_page=100${since}`)
        const reviews = yield* everyHundred(ReviewAnswer, `${at}/reviews?per_page=100`)
        const comments: Comment[] = []
        for (const [rows, inline] of [
          [conversation, false],
          [lines, true],
        ] as const) {
          for (const row of rows) {
            comments.push({ ...commentOf(row, inline), member: yield* writerOf(repository, row.user, row.author_association) })
          }
        }
        const reviewed: Review[] = []
        for (const review of reviews) {
          const verdict = verdictOf(review.state)
          const at = review.submitted_at
          if (verdict === undefined || at == null || (cursor !== null && at < cursor)) continue
          // A "commented" review is its line comments, which come as comments; its own body only when it has one.
          if (verdict === 'commented' && (review.body ?? '') === '') continue
          reviewed.push({
            id: String(review.id),
            author: personOf(review.user),
            member: yield* writerOf(repository, review.user, review.author_association),
            verdict,
            body: review.body ?? '',
            at,
            url: review.html_url ?? null,
          })
        }
        const all = [...comments.map((comment) => comment.at), ...reviewed.map((review) => review.at)]
        const next = all.reduce((latest, at) => (at > latest ? at : latest), cursor ?? '')
        const byTime = <T extends { readonly at: string }>(items: ReadonlyArray<T>) => items.toSorted((a, b) => (a.at < b.at ? -1 : 1))
        return { comments: byTime(comments), reviews: byTime(reviewed), cursor: next } satisfies Activity
      }),
    reply: (repository, number, reply) =>
      reply.threadId === null
        ? Effect.map(http.json(CommentAnswer, 'POST', `${repo(repository)}/issues/${number}/comments`, { body: reply.body }), (comment) =>
            commentOf(comment, false),
          )
        : Effect.map(
            http.json(CommentAnswer, 'POST', `${repo(repository)}/pulls/${number}/comments/${reply.threadId}/replies`, {
              body: reply.body,
            }),
            (comment) => commentOf(comment, true),
          ),
    changeToReview: (repository, number) => Effect.map(http.json(PullAnswer, 'GET', `${repo(repository)}/pulls/${number}`), toReviewOf),
    postReview: (repository, number, review) =>
      Effect.map(
        http.json(PostedAnswer, 'POST', `${repo(repository)}/pulls/${number}/reviews`, {
          ...(review.commit === null ? {} : { commit_id: review.commit }),
          body: review.body,
          event: EVENTS[review.event],
          // On the change as it now reads: the right side of its diff.
          comments: review.comments.map((comment) => ({ path: comment.path, line: comment.line, side: 'RIGHT', body: comment.body })),
        }),
        (posted) => ({ id: String(posted.id), url: posted.html_url ?? null }),
      ),
    uploadPicture: (repository, picture) =>
      Effect.gen(function* () {
        if (uploads === null) return yield* noPictures(product)
        // By the repository's own number, so it is served to those who can see the repository: its id, as GitHub gave it.
        const query = new URLSearchParams({ name: picture.name, content_type: picture.mediaType, repository_id: repository.id })
        const asset = yield* http.upload(AssetAnswer, `${uploads}?${query.toString()}`, picture.bytes, 'application/octet-stream')
        // It is shown by its address in a comment anyone with the repository reads: never one off GitHub's own.
        const at = URL.parse(asset.url)
        if (
          at === null ||
          at.protocol !== 'https:' ||
          !(at.host === new URL(options.webUrl).host || at.host.endsWith('.githubusercontent.com'))
        )
          return yield* new ConnectorFailed({
            product,
            reason: 'invalid_response',
            message: `GitHub gave the picture an address off GitHub: ${asset.url}`,
          })
        return asset.url
      }).pipe(
        // GitHub answers a token that can't write to the repository as if it weren't there.
        Effect.mapError((error) =>
          error.reason === 'not_found'
            ? new ConnectorFailed({
                product,
                reason: 'forbidden',
                ...(error.status === undefined ? {} : { status: error.status }),
                message: 'Uploading a picture needs write access to the repository',
              })
            : error,
        ),
      ),
    editComment: (repository, _number, commentId, body) =>
      Effect.map(
        http.json(CommentAnswer, 'PATCH', `${repo(repository)}/issues/comments/${encodeURIComponent(commentId)}`, { body }),
        (comment) => commentOf(comment, false),
      ),
    pushTarget,
    // Its own, its collaborations and its organizations', last pushed to first; a page short of a hundred is the last. One
    // disabled by GitHub's staff, as for a billing or legal hold, can't be cloned, and isn't listed; one archived can, and is.
    repositories: () =>
      paged(1, (page) =>
        Effect.map(
          http.json(
            Schema.Array(ReachedRepository),
            'GET',
            `${api}/user/repos?per_page=100&sort=pushed&affiliation=owner,collaborator,organization_member&page=${page}`,
          ),
          (repositories) => ({
            items: repositories.flatMap((found): ReadonlyArray<ListedRepository> =>
              found.disabled === true
                ? []
                : [
                    {
                      path: found.full_name.split('/'),
                      description: found.description == null || found.description === '' ? null : found.description,
                      private: found.private,
                      pushedAt: found.pushed_at ?? null,
                      webUrl: found.html_url,
                      archived: found.archived === true,
                    },
                  ],
            ),
            next: repositories.length < 100 ? undefined : page + 1,
          }),
        ),
      ),
    /*
     * Whether it lists all the account reaches. A classic token, or an OAuth
     * app's, says its scopes, and without `repo` reaches the public ones
     * alone. A fine-grained token reaches one owner's repositories, those it
     * was given, and Althar's app those it is installed on: never all an
     * account in organizations or on others' repositories has, so they say
     * so, the token with the owner it is for. Any other says nothing of what
     * it was given: the account's own it lists are counted against those
     * GitHub says it has, public ones always, private ones where it says.
     */
    reach: () =>
      Effect.gen(function* () {
        const credential = yield* options.credential
        const web = withoutTrailingSlashes(options.webUrl)
        if (credential.token.startsWith('ghu_'))
          return { limited: { by: 'app' as const, url: `${web}/settings/installations`, owner: null } }
        if (credential.token.startsWith('github_pat_')) {
          // Whose it is says more, where it can be read; limited all the same where it can't.
          const [first] = yield* http
            .json(Schema.Array(OwnedRepository), 'GET', `${api}/user/repos?per_page=1`)
            .pipe(Effect.orElseSucceed((): ReadonlyArray<typeof OwnedRepository.Type> => []))
          return { limited: { by: 'token' as const, url: `${web}/settings/personal-access-tokens`, owner: first?.owner.login ?? null } }
        }
        const limited = { by: 'token' as const, url: `${web}/settings/tokens`, owner: null }
        const me = yield* http.request('GET', `${api}/user`)
        const said = me.headers.get('x-oauth-scopes')
        if (said !== null)
          return {
            limited: said
              .split(',')
              .map((scope) => scope.trim())
              .includes('repo')
              ? null
              : limited,
          }
        const counts = Schema.decodeUnknownOption(OwnCounts)(me.body)
        if (counts._tag === 'None') return { limited: null }
        const own = yield* paged(1, (page) =>
          Effect.map(
            http.json(Schema.Array(OwnRepository), 'GET', `${api}/user/repos?per_page=100&affiliation=owner&page=${page}`),
            (repositories) => ({ items: repositories, next: repositories.length < 100 ? undefined : page + 1 }),
          ),
        )
        const hidden = own.filter((one) => one.private).length
        const fewer =
          own.length - hidden < counts.value.public_repos ||
          (counts.value.owned_private_repos != null && hidden < counts.value.owned_private_repos)
        return { limited: fewer ? limited : null }
      }),
    /*
     * The account, then each organization it is a member of. Whether a member
     * may make repositories is the organization's setting, which GitHub says
     * only to its owners, one organization a call: one that doesn't let it is
     * listed, and refuses the repository as forbidden.
     */
    owners: () =>
      Effect.gen(function* () {
        const [me, organizations] = yield* Effect.all(
          [
            account,
            paged(1, (page) =>
              Effect.map(http.json(Schema.Array(Organization), 'GET', `${api}/user/orgs?per_page=100&page=${page}`), (found) => ({
                items: found,
                next: found.length < 100 ? undefined : page + 1,
              })),
            ),
          ],
          { concurrency: 2 },
        )
        return [
          { id: me.login, name: me.login, kind: 'user' as const },
          ...organizations.map((organization) => ({ id: organization.login, name: organization.login, kind: 'organization' as const })),
        ]
      }),
    // Empty: no README, licence or .gitignore, so the project's own first commit is pushed as it is.
    createRepository: (made) =>
      http
        .json(
          RepositoryAnswer,
          'POST',
          made.owner.kind === 'user' ? `${api}/user/repos` : `${api}/orgs/${encodeURIComponent(made.owner.id)}/repos`,
          {
            name: made.name,
            private: made.private,
            ...(made.description === undefined || made.description === '' ? {} : { description: made.description }),
            auto_init: false,
          },
        )
        .pipe(
          // The account made it, so it may push to it, whatever the answer says.
          Effect.map((answer) => ({ ...repositoryOf(answer), canPush: true })),
          // An organization GitHub hides from the account is one it may not make a repository in.
          Effect.mapError((error) =>
            error.reason === 'not_found' && made.owner.kind !== 'user'
              ? new ConnectorFailed({
                  product,
                  reason: 'forbidden',
                  ...(error.status === undefined ? {} : { status: error.status }),
                  message: `The account may not make a repository in ${made.owner.name}`,
                })
              : error,
          ),
        ),
    issue: (ref) =>
      Effect.gen(function* () {
        const { owner, name, number } = yield* parseRef(ref)
        const issue = yield* http.json(IssueAnswer, 'GET', `${repo([owner, name])}/issues/${number}`)
        return issueOf(issue, owner, name)
      }),
    mine: (options = {}) =>
      Effect.gen(function* () {
        const limit = options.limit ?? 50
        const me = yield* account
        const issues =
          options.container === undefined
            ? yield* http.json(Schema.Array(IssueAnswer), 'GET', `${api}/issues?filter=assigned&state=open&sort=updated&per_page=${limit}`)
            : yield* http.json(
                Schema.Array(IssueAnswer),
                'GET',
                `${repo(options.container.split('/'))}/issues?assignee=${encodeURIComponent(me.login)}&state=open&sort=updated&per_page=${limit}`,
              )
        return issues.filter((issue) => issue.pull_request === undefined).map((issue) => listedIssueOf(issue, options.container))
      }),
    find: findIssues,
    comments: issueComments,
    comment: (issue, body) =>
      Effect.gen(function* () {
        const { owner, name, number } = yield* parseRef(issue.ref)
        yield* http.json(Schema.Unknown, 'POST', `${repo([owner, name])}/issues/${number}/comments`, { body })
      }),
    // GitHub's issues have no links: the pull request's mention of the issue links the two.
    link: () => Effect.void,
    // An issue is open or closed: a project board's Status is that board's own, so a started one is left as it is.
    start: (issue) => Effect.succeed(leftAsItIs(issue)),
    // The repositories the account is on, last pushed to first; one archived, or with its issues turned off, takes none.
    containers: () =>
      Effect.map(
        // A page short of a hundred is the last.
        paged(1, (page) =>
          Effect.map(http.json(Schema.Array(Listed), 'GET', `${api}/user/repos?per_page=100&sort=pushed&page=${page}`), (repositories) => ({
            items: repositories,
            next: repositories.length < 100 ? undefined : page + 1,
          })),
        ),
        (repositories) =>
          repositories
            .filter((repository) => repository.has_issues !== false && repository.archived !== true)
            .map((repository): Container => ({ id: repository.full_name, key: repository.full_name, name: repository.full_name })),
      ),
    create: (container, issue) =>
      Effect.gen(function* () {
        const { owner, name } = yield* parseRepository(container)
        const people = issue.fields?.assignee?.add ?? []
        const milestone = issue.fields?.milestone
        const type = issue.fields?.type
        /*
         * GitHub sets labels, people and a milestone only for someone who can
         * push, and drops them silently for anyone else; it makes the labels
         * the repository lacks.
         */
        const filed = yield* http.json(IssueAnswer, 'POST', `${repo([owner, name])}/issues`, {
          title: issue.title,
          body: issue.body,
          ...(issue.labels.length === 0 ? {} : { labels: issue.labels }),
          ...(people.length === 0 ? {} : { assignees: people.map((person) => person.id) }),
          ...(milestone == null ? {} : { milestone: Number(milestone.id) }),
          ...(type === undefined ? {} : { type: type.name }),
        })
        return issueOf(filed, owner, name)
      }),
    choices: (issue, field) => Effect.flatMap(parseRef(issue.ref), ({ owner, name }) => choicesOf(owner, name, field)),
    choicesIn: (container, field) => Effect.flatMap(parseRepository(container), ({ owner, name }) => choicesOf(owner, name, field)),
    update: changeIssue,
  }
}

/*
 * What a GitHub connection can do. GitHub tells three kinds of token
 * apart by what it says of them: Althar's GitHub App signs in by the device
 * flow; a classic token, or an OAuth app's such as gh's, comes with its
 * scopes in a header; a fine-grained token comes with none, and its
 * permissions can't be read at all. Of those, only refusing a read shows:
 * pull requests, issues, statuses and Actions are each asked of a
 * repository it sees, and a write is said to be unknown.
 */

/** GitHub's page for a classic token, filled in: what it is for, and the scopes Althar uses, check runs included. */
export const classicTokenPage = (webUrl: string): string =>
  `${withoutTrailingSlashes(webUrl)}/settings/tokens/new?${new URLSearchParams({ description: 'Althar', scopes: 'repo,workflow' }).toString()}`

/** Where a person's tokens are listed: fine-grained ones on github.com; on a company's own server, which may predate them, classic ones. */
const tokensPage = (web: string) => (web === 'https://github.com' ? `${web}/settings/personal-access-tokens` : `${web}/settings/tokens`)

/** GitHub's time a token runs out (`2027-01-08 00:00:00 UTC`, `2023-03-08 13:28:54 +0100`) as an ISO time; null when it isn't one. */
export const expiryOf = (said: string | null): string | null => {
  const match = /^(\d{4}-\d{2}-\d{2}) (\d{2}:\d{2}:\d{2}) (UTC|[+-]\d{2}:?\d{2})$/.exec(said?.trim() ?? '')
  if (match === null) return null
  const [, date = '', time = '', zone = ''] = match
  const at = Date.parse(`${date}T${time}${zone === 'UTC' ? 'Z' : `${zone.slice(0, 3)}:${zone.slice(-2)}`}`)
  return Number.isNaN(at) ? null : new Date(at).toISOString()
}

/** Where Althar's GitHub App is installed for the person signed in: on which owner, and on all its repositories or some. */
const Installations = Schema.Struct({
  installations: Schema.Array(
    Schema.Struct({
      id: Schema.Number,
      account: Schema.NullOr(Schema.Struct({ login: Schema.String })),
      repository_selection: Schema.String,
    }),
  ),
})

/** How many pages of a hundred an App's installations, or an installation's repositories, are asked for at most. */
const PAGES_ASKED = 20

/** Why the App's reach there isn't known: its installations, or the repositories of one, run past what is asked for. */
const TOO_MANY: AccessReason = {
  kind: 'failed',
  message: 'GitHub lists more of where Althar is installed than Althar reads, so whether it reaches this isn’t known',
}

/** The repositories an installation of some is let into. */
const InstallationRepositories = Schema.Struct({ repositories: Schema.Array(Schema.Struct({ full_name: Schema.String })) })

/** A repository it sees: its owner as GitHub spells it, whether the account may push there (GitHub says so only to some), and its default branch. */
interface Found {
  readonly path: ReadonlyArray<string>
  readonly owner: string
  readonly push: boolean | undefined
  readonly branch: string
}

export const accessGitHub: Access = (input: AccessInput) =>
  Effect.gen(function* () {
    const api = withoutTrailingSlashes(input.apiUrl)
    const web = withoutTrailingSlashes(input.webUrl)
    const ask = (url: string) => probe(input, url, { headers: HEADERS })
    const repo = (path: ReadonlyArray<string>) => `${api}/repos/${path.map(encodeURIComponent).join('/')}`

    const me = yield* ask(`${api}/user`)
    if (!answered(me)) return stopped([line('account', 'no', { reason: refusalOf(me) })])
    const user = readAs(User, me)
    if (user === undefined) return stopped([line('account', 'no', { reason: UNREADABLE })])
    const said = me.headers.get('x-oauth-scopes')
    const scopes =
      said === null
        ? null
        : said
            .split(',')
            .map((scope) => scope.trim())
            .filter((scope) => scope !== '')
    const kind = input.auth === 'device_flow' ? 'app' : scopes === null ? 'fine' : 'classic'
    // Where a token is put right: a classic one in the list of classic tokens.
    const settings = kind === 'classic' ? `${web}/settings/tokens` : tokensPage(web)

    /** Every page of a list GitHub gives a hundred at a time, or why it couldn't be read. */
    const everyPage = <A, B>(url: (page: number) => string, schema: Schema.Codec<A, unknown>, items: (read: A) => ReadonlyArray<B>) =>
      Effect.gen(function* () {
        const all: Array<B> = []
        for (let page = 1; page <= PAGES_ASKED; page++) {
          const answer = yield* ask(url(page))
          if (!answered(answer)) return { reason: failedOf(answer) } as const
          const read = readAs(schema, answer)
          if (read === undefined) return { reason: UNREADABLE } as const
          all.push(...items(read))
          // A page short of a hundred is the last.
          if (items(read).length < 100) return { items: all, complete: true } as const
        }
        // More than it asks for: what isn't among them may be on a page it didn't ask.
        return { items: all, complete: false } as const
      })

    /*
     * Where the App is installed, asked of GitHub itself: a repository's own answer can't say, since GitHub shows a public
     * one to any token, and hides a private one for more reasons than the App's absence. An installation on some of an
     * owner's repositories names them.
     */
    const askedOwners = new Set(input.repositories.map((path) => (path[0] ?? '').toLowerCase()))
    const installs =
      kind !== 'app' || input.repositories.length === 0
        ? undefined
        : yield* everyPage(
            (page) => `${api}/user/installations?per_page=100&page=${page}`,
            Installations,
            (read) => read.installations,
          )
    const chosen = new Map<
      number,
      { readonly items: ReadonlyArray<string>; readonly complete: boolean } | { readonly reason: AccessReason }
    >()
    if (installs !== undefined && 'items' in installs)
      for (const install of installs.items)
        if (install.repository_selection !== 'all' && askedOwners.has((install.account?.login ?? '').toLowerCase()))
          chosen.set(
            install.id,
            yield* everyPage(
              (page) => `${api}/user/installations/${install.id}/repositories?per_page=100&page=${page}`,
              InstallationRepositories,
              (read) => read.repositories.map((repository) => repository.full_name.toLowerCase()),
            ),
          )
    /** Whether the App reaches a repository: yes, no, or why GitHub didn't say; yes for any token not the App's. */
    const coverageOf = (path: ReadonlyArray<string>): 'yes' | 'no' | AccessReason => {
      if (installs === undefined) return 'yes'
      if ('reason' in installs) return installs.reason
      const install = installs.items.find((one) => (one.account?.login ?? '').toLowerCase() === (path[0] ?? '').toLowerCase())
      if (install === undefined) return installs.complete ? 'no' : TOO_MANY
      if (install.repository_selection === 'all') return 'yes'
      const repositories = chosen.get(install.id)
      if (repositories === undefined || 'reason' in repositories) return repositories?.reason ?? UNREADABLE
      if (repositories.items.includes(path.join('/').toLowerCase())) return 'yes'
      return repositories.complete ? 'no' : TOO_MANY
    }
    const notInstalled = (owner: string): AccessReason => ({
      kind: 'not_installed',
      owner,
      url: input.appSlug === undefined ? null : `${web}/apps/${input.appSlug}/installations/new`,
    })

    const reachOf = (path: ReadonlyArray<string>) =>
      Effect.map(ask(repo(path)), (answer): Reached<Found> => {
        const owner = path[0] ?? ''
        const coverage = coverageOf(path)
        if (coverage === 'no') return { path, missed: notInstalled(owner) }
        if (coverage !== 'yes') return { path, missed: coverage }
        if (answered(answer)) {
          const found = readAs(RepositoryAnswer, answer)
          return found === undefined
            ? { path, missed: UNREADABLE }
            : {
                path,
                seen: { path, owner: found.full_name.split('/')[0] ?? owner, push: found.permissions?.push, branch: found.default_branch },
              }
        }
        // The App is installed there, so a repository it doesn't see is one that isn't there for this account.
        if (answer.status === 404)
          return { path, missed: { kind: 'unseen', names: [path.join('/')], url: kind === 'app' ? null : settings } }
        if (answer.status === 403 && !limited(answer)) {
          const sso = /^required; url=(\S+)/.exec(answer.headers.get('x-github-sso') ?? '')?.[1]
          if (sso !== undefined) return { path, missed: { kind: 'sso', owner, url: sso } }
          if (/OAuth App access restrictions/i.test(answer.message)) return { path, missed: { kind: 'restricted', owner } }
        }
        return { path, missed: failedOf(answer) }
      })

    /** A line a classic token's `repo` scope decides. */
    const byScope = (need: AccessNeed) =>
      scopes?.includes('repo') === true ? line(need, 'ok') : line(need, 'no', { reason: { kind: 'scope', scope: 'repo', url: settings } })

    /** Why a fine-grained token's read was refused, by the permission its page names; null where it wasn't. */
    const refusedFor = (answer: Answer, permission: string): AccessReason | null =>
      troubled(answer) ? failedOf(answer) : answer.status === 403 ? { kind: 'permission', permission, url: settings } : null

    /** A fine-grained token's line for a write, from a read of the same permission: no where it was refused, and unknown otherwise. */
    const writeOf = (need: AccessNeed, url: string, permission: string) =>
      Effect.map(ask(url), (answer) => {
        const reason = refusedFor(answer, permission)
        return reason === null ? line(need, 'unknown', { reason: UNSAID }) : line(need, 'no', { reason })
      })

    /** A fine-grained token's checks: check runs, which GitHub gives it none of, then the commit's statuses and Actions' runs. */
    const checksOf = (found: Found) =>
      Effect.gen(function* () {
        const head = `${repo(found.path)}/commits/${encodeURIComponent(found.branch)}`
        const runs = yield* ask(`${head}/check-runs?per_page=1`)
        if (troubled(runs)) return line('checks', 'no', { reason: failedOf(runs) })
        if (runs.status === 403) return line('checks', 'no', { reason: { kind: 'no_check_runs', url: classicTokenPage(web) } })
        const statuses = refusedFor(yield* ask(`${head}/status`), 'Commit statuses')
        if (statuses !== null) return line('checks', 'no', { reason: statuses })
        const actions = refusedFor(yield* ask(`${repo(found.path)}/actions/runs?per_page=1`), 'Actions')
        return actions === null ? line('checks', 'ok') : line('checks', 'no', { reason: actions })
      })

    const lines: Array<AccessLine> = [line('account', 'ok', { fact: user.login })]
    const reached = yield* Effect.forEach(input.repositories, reachOf, { concurrency: 4 })
    const seen = seenOf(reached)
    const owners = [...new Set(seen.map((found) => found.owner))].join(', ')
    if (reached.length > 0) lines.push(reachLine(reached, owners === '' ? null : owners))
    const [first] = seen
    // The App's permissions are its registration's, so they hold wherever it is installed; where it reaches none of the
    // repositories, nothing is known of them yet.
    const appLine = (need: AccessNeed) =>
      seen.length > 0 || input.repositories.length === 0 ? line(need, 'ok') : line(need, 'unknown', { reason: UNSAID })

    // Each repository it sees, asked as git asks before a push, signed in as a push is: a public one reads with any token,
    // and GitHub's own answers say what the account may do, not what this token may, so only this shows a token kept to
    // reading, or made for another owner.
    const authorization =
      input.credential.kind === 'bearer'
        ? `Basic ${Buffer.from(`x-access-token:${input.credential.token}`).toString('base64')}`
        : authorizationOf(input.credential)
    // Only where a task's work is pushed: a fork's own, never the repository it came from, which it only reads.
    const pushedTo = input.pushes?.map((path) => path.join('/').toLowerCase())
    const destinations = pushedTo === undefined ? seen : seen.filter((found) => pushedTo.includes(found.path.join('/').toLowerCase()))
    const scopeless = kind === 'classic' && scopes?.includes('repo') !== true
    // Each one's own outcome: the account's role there, a classic token's scope, then what git's question was answered.
    const outcomes = yield* Effect.forEach(
      destinations,
      (found): Effect.Effect<RepositoryAccess> => {
        const path = found.path.join('/')
        // What GitHub said of the account there, kept apart from what it didn't say.
        const accountPush = found.push ?? null
        if (found.push === false)
          return Effect.succeed({ path, state: 'no', reason: { kind: 'role', role: null, names: [path] }, accountPush })
        if (scopeless) return Effect.succeed({ path, state: 'no', reason: { kind: 'scope', scope: 'repo', url: settings }, accountPush })
        return Effect.map(pushAnswer(input.fetch, `${web}/${path}.git`, authorization), (answer): RepositoryAccess => {
          if (answer === 'no')
            return { path, state: 'no', reason: { kind: 'no_push', names: [path], url: kind === 'app' ? null : settings }, accountPush }
          return answer === 'yes' || kind !== 'fine' ? { path, state: 'ok', reason: null } : { path, state: 'unknown', reason: UNSAID }
        })
      },
      { concurrency: 4 },
    )
    const repositories = outcomes.length === 0 ? {} : { repositories: outcomes }
    const refusedBy = (kinds: ReadonlyArray<AccessReason['kind']>) =>
      outcomes.filter((one) => one.state === 'no' && one.reason !== null && kinds.includes(one.reason.kind))
    const byRole = refusedBy(['role'])
    const byToken = refusedBy(['no_push'])
    // Where GitHub says the account itself may not push, no token of it may: which repositories, by their owner and name.
    if (byRole.length > 0)
      lines.push(line('push', 'no', { reason: { kind: 'role', role: null, names: byRole.map((one) => one.path) }, ...repositories }))
    // A classic token without repo says so by its scope, which is what puts it right.
    else if (scopeless) lines.push({ ...byScope('push'), ...repositories })
    else if (byToken.length > 0)
      lines.push(
        line('push', 'no', {
          reason: { kind: 'no_push', names: byToken.map((one) => one.path), url: kind === 'app' ? null : settings },
          ...repositories,
        }),
      )
    // The App's push is its registration's, but where it reaches none of the repositories, nothing is known of them yet.
    else if (kind === 'app' && seen.length === 0 && input.repositories.length > 0)
      lines.push(line('push', 'unknown', { reason: UNSAID, ...repositories }))
    else if (kind !== 'fine' || (outcomes.length > 0 && outcomes.every((one) => one.state === 'ok')))
      lines.push(line('push', 'ok', repositories))
    else lines.push(line('push', 'unknown', { reason: UNSAID, ...repositories }))

    if (kind === 'classic') lines.push(byScope('changes'), byScope('checks'), byScope('issues'))
    else if (kind === 'app') lines.push(appLine('changes'), appLine('checks'), appLine('issues'))
    else if (first === undefined)
      lines.push(...(['changes', 'checks', 'issues'] as const).map((need) => line(need, 'unknown', { reason: UNSAID })))
    else
      lines.push(
        yield* writeOf('changes', `${repo(first.path)}/pulls?per_page=1&state=all`, 'Pull requests'),
        yield* checksOf(first),
        yield* writeOf('issues', `${repo(first.path)}/issues?per_page=1`, 'Issues'),
      )

    return {
      account: { id: String(user.id), login: user.login, name: user.name ?? null },
      lines,
      expiresAt: expiryOf(me.headers.get('github-authentication-token-expiration')),
      scopes,
      reached: reached.flatMap((one) => ('seen' in one ? [one.path.join('/')] : [])),
    }
  })
