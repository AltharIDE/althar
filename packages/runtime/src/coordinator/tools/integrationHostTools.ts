import { type CallRefused, productInfo, reviewCommitMatches } from '@althar/connectors'
import { Effect, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../connections/connections'
import { Instance } from '../../store/instance/instance'
import { ReviewDraftClosed, ReviewDraftIncomplete, Reviews } from '../../workflow/reviews/reviews'
import { signed } from '../../connections/codeHosts/pullRequestWords'
import { placeOf } from '../../workflow/pullRequests/coordinatorPullRequests'
import type { FreshAction } from '../../connections/errands/errands'
import {
  cleaned,
  connected,
  connectionInput,
  ensureSuccess,
  integration,
  messageOr,
  refused,
  wordInput,
  Word,
  write,
} from './integrationSupport'
import { defineTool } from '../../store/tools/toolDefinition'
import { DraftChanged, NotFound } from '../../kit/errors/errors'
import { ActionNotPerformed } from '../../kit/errors/toolErrors'

const PullAsked = Schema.Struct({
  pull_request: Schema.Union([Schema.String, Schema.Number]),
  reviewers: Schema.optional(Schema.Array(Schema.String)),
  teams: Schema.optional(Schema.Array(Schema.String)),
  thread: Schema.optional(Schema.String),
  resolved: Schema.optional(Schema.Boolean),
  ...Word,
})
const ReviewAsked = Schema.Struct({
  pull_request: Schema.optional(Schema.Union([Schema.String, Schema.Number])),
  draft: Schema.optional(Schema.String),
  verdict: Schema.optional(Schema.Literals(['approve', 'request_changes', 'comment'])),
  body: Schema.optional(Schema.String),
  commit: Schema.optional(Schema.String),
  comments: Schema.optional(Schema.Array(Schema.Struct({ path: Schema.String, line: Schema.Number, body: Schema.String }))),
  ...Word,
})
const SearchPullsAsked = Schema.Struct({
  connection: Schema.optional(Schema.String),
  query: Schema.String,
  page: Schema.optional(Schema.Number),
  limit: Schema.optional(Schema.Number),
})

/** Explicit links can reach any repository the connection can see; bare numbers use the project's repository. */
const pullAt = (projectId: string, wanted: string | number) =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const value = String(wanted)
    const link = value.startsWith('https://')
      ? value
      : yield* Effect.gen(function* () {
          const place = yield* placeOf(projectId, value)
          return (yield* place.host.change(place.repository, place.number)).url
        })
    const found = yield* connections.resolve(link)
    if (found === null || found.ref.kind !== 'change' || found.host === undefined || found.api === undefined)
      return yield* refused('Give a pull request link on a connected host, or its number in this project.')
    const repository = yield* found.host.repository(found.ref.path)
    const change = yield* found.host.change(repository, found.ref.number)
    return { host: found.host, api: found.api, repository, change, base: found.host.hosting.calls.change(repository, change.number) }
  })

/** A call the host can't take as asked, refused by Althar in its own words, as any refusal of a tool's: the host said nothing. */
const asAlthar = (refusal: CallRefused) => Effect.fail(refused(refusal.message))

/** The code hosts' tools beside the trackers' (integrationTools.ts), each one definition. */
export const hostIntegrationTools = [
  defineTool({
    ...integration,
    name: 'search_pull_requests',
    description:
      'Searches GitHub pull requests across any repositories the connection can access, including an entire organisation. query is GitHub search syntax, e.g. org:acme is:open updated:>=2026-11-01; is:pr is added. Follow next_page with the same query and limit. GitHub Search has a 1000-result window: partition larger searches by created/updated dates. incomplete_results and window_exhausted never mean complete. GitLab uses global merge request search and pages it.',
    input: {
      type: 'object',
      properties: {
        connection: connectionInput,
        query: { type: 'string' },
        page: { type: 'integer', minimum: 1 },
        limit: { type: 'integer', minimum: 1, maximum: 100 },
      },
      required: ['query'],
    },
    decode: SearchPullsAsked,
    call: (asked) =>
      Effect.gen(function* () {
        const found = yield* connected(asked.connection, 'host')
        const page = asked.page ?? 1
        const limit = Math.min(100, Math.max(1, asked.limit ?? 100))
        if (!Number.isSafeInteger(page) || page < 1) return yield* refused('page must be a positive integer.')
        // Each host searches its own way, where it can: GitHub within its thousand matches, GitLab page by page.
        const search = productInfo(found.connection.product)?.hosting?.calls.search
        if (search === undefined)
          return yield* refused(
            'Use code_host_api to page this host’s repositories and pull requests; global search is available on GitHub and GitLab.',
          )
        return JSON.stringify(yield* search(found.api, asked.query, page, limit).pipe(Effect.catchTag('CallRefused', asAlthar)))
      }),
  }),
  defineTool({
    ...integration,
    name: 'request_pull_request_reviewers',
    description:
      'Requests reviewers on the person’s word. GitHub takes reviewer logins and team slugs; GitLab numeric user IDs; Bitbucket Cloud UUIDs, Data Center user names. A full pull_request link can be outside this project. Requires message or errand and leaves a receipt.',
    input: {
      type: 'object',
      properties: {
        pull_request: { type: ['string', 'number'] },
        reviewers: { type: 'array', items: { type: 'string' } },
        teams: { type: 'array', items: { type: 'string' } },
        ...wordInput,
      },
      required: ['pull_request'],
    },
    decode: PullAsked,
    call: (asked, access) =>
      Effect.gen(function* () {
        if ((asked.reviewers?.length ?? 0) + (asked.teams?.length ?? 0) === 0) return yield* refused('Name at least one reviewer or team.')
        const found = yield* pullAt(access.projectId, asked.pull_request)
        if (!found.host.hosting.teams && (asked.teams?.length ?? 0) > 0)
          return yield* refused('Team review requests are supported on GitHub; name individual reviewers on this host.')
        // Asked beside those asked for already, where the host replaces its list.
        const request = yield* found.host.hosting.calls
          .reviewers(found.api, found.base, asked.reviewers ?? [], asked.teams ?? [])
          .pipe(Effect.catchTag('CallRefused', asAlthar))
        return yield* write(
          'request_pull_request_reviewers',
          access,
          asked,
          found.change.url,
          { reviewers: asked.reviewers ?? [], teams: asked.teams ?? [] },
          found.api.request(request).pipe(Effect.flatMap(ensureSuccess)),
          found.host.change(found.repository, found.change.number).pipe(Effect.as({ state: 'ready' as const })),
        )
      }),
  }),
  defineTool({
    ...integration,
    name: 'resolve_review_thread',
    description:
      'Resolves or reopens a GitHub/GitLab review thread or a Bitbucket comment by its stable ID; resolved defaults to true. Requires the person’s message or errand and leaves a receipt. This resolves conversation, never approves code.',
    input: {
      type: 'object',
      properties: { pull_request: { type: ['string', 'number'] }, thread: { type: 'string' }, resolved: { type: 'boolean' }, ...wordInput },
      required: ['pull_request', 'thread'],
    },
    decode: PullAsked,
    call: (asked, access) =>
      Effect.gen(function* () {
        if (asked.thread === undefined) return yield* refused('Name the review thread ID.')
        const found = yield* pullAt(access.projectId, asked.pull_request)
        const resolved = asked.resolved ?? true
        // A thread named by an id the host reads anywhere is read first, to be this pull request's.
        const request = yield* found.host.hosting.calls
          .resolve(found.api, found.base, found.change.url, asked.thread, resolved)
          .pipe(Effect.catchTag('CallRefused', asAlthar))
        return yield* write(
          'resolve_review_thread',
          access,
          asked,
          `${found.change.url} thread ${asked.thread}`,
          { thread: asked.thread, resolved },
          found.api.request(request).pipe(Effect.flatMap(ensureSuccess)),
          found.host.change(found.repository, found.change.number).pipe(Effect.as({ state: 'ready' as const })),
        )
      }),
  }),
  defineTool({
    ...integration,
    name: 'mark_pull_request_draft',
    description:
      'Puts an open pull request back into draft on GitHub, GitLab or Bitbucket where drafts are supported. mark_ready does the reverse. Requires the person’s message or errand and leaves a receipt.',
    input: { type: 'object', properties: { pull_request: { type: ['string', 'number'] }, ...wordInput }, required: ['pull_request'] },
    decode: PullAsked,
    call: (asked, access) =>
      Effect.gen(function* () {
        const found = yield* pullAt(access.projectId, asked.pull_request)
        if (found.change.state !== 'open') return yield* refused('Only an open pull request can become a draft.')
        if (!found.host.capabilities.drafts) return yield* refused('This host’s version does not support drafts.')
        const request = yield* found.host.hosting.calls.draft(found.api, found.base, found.change)
        const read = found.host
          .change(found.repository, found.change.number)
          .pipe(
            Effect.map((now): FreshAction =>
              now.draft ? { state: 'done', answer: 'The pull request is already a draft.' } : { state: 'ready' },
            ),
          )
        return yield* write(
          'mark_pull_request_draft',
          access,
          asked,
          found.change.url,
          { draft: true },
          found.api.request(request).pipe(Effect.flatMap(ensureSuccess)),
          read,
        )
      }),
  }),
  defineTool({
    ...integration,
    // It drafts a review's own, so a review's lead has it too.
    inReview: true,
    name: 'post_review',
    description:
      'Posts a review the person asked for directly. To post an existing card, give draft (its ID), or omit it on a review task for its latest draft; optional verdict overrides its chosen or suggested verdict. The card is updated and the review task settles. For a new review without a card, give pull_request, verdict (approve/request_changes/comment), Markdown body and the exact commit SHA reviewed; optional comments address new-side paths and lines. The current head must match. An agent cannot approve its own work or a PR Althar opened. Requires the person’s message or errand and leaves a receipt.',
    input: {
      type: 'object',
      properties: {
        pull_request: { type: ['string', 'number'] },
        draft: { type: 'string' },
        verdict: { type: 'string', enum: ['approve', 'request_changes', 'comment'] },
        body: { type: 'string' },
        commit: { type: 'string' },
        comments: {
          type: 'array',
          items: {
            type: 'object',
            properties: { path: { type: 'string' }, line: { type: 'integer', minimum: 1 }, body: { type: 'string' } },
            required: ['path', 'line', 'body'],
          },
        },
        ...wordInput,
      },
      required: [],
    },
    decode: ReviewAsked,
    call: (asked, access) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        if (asked.draft !== undefined || (asked.pull_request === undefined && access.taskId !== null)) {
          if (asked.body !== undefined || asked.commit !== undefined || asked.comments !== undefined)
            return yield* refused(
              'Posting a draft uses the saved card. Change it with draft_review first; only verdict can be chosen here.',
            )
          const [draft] = yield* sql<{
            id: string
            url: string
            headCommit: string
            suggested: 'approve' | 'changes' | 'comment'
            verdict: 'approve' | 'changes' | 'comment' | null
            summary: string
            comments: string
          }>`
            SELECT id, url, head_commit, suggested, verdict, summary, comments FROM review_drafts
            WHERE project_id = ${access.projectId} AND (${asked.draft ?? null} IS NULL OR id = ${asked.draft ?? null})
              AND (${asked.draft ?? null} IS NOT NULL OR task_id = ${access.taskId}) ORDER BY created_at DESC, rowid DESC LIMIT 1`
          if (draft === undefined) return yield* refused('No review draft was found in this project.')
          const reviews = yield* Reviews
          // Posted already, it is as the person asked: its card says so, and nothing is sent.
          const posted = yield* reviews.posted(draft.id)
          if (posted !== null) return JSON.stringify(posted)
          const found = yield* pullAt(access.projectId, draft.url)
          const verdict = asked.verdict === 'request_changes' ? 'changes' : (asked.verdict ?? draft.verdict ?? draft.suggested)
          const own = yield* sql<{
            id: string
          }>`SELECT id FROM external_links WHERE kind = 'change' AND lower(url) = ${draft.url.toLowerCase()} LIMIT 1`
          const account = yield* found.host.account
          if (verdict === 'approve' && (own.length > 0 || found.change.author?.id === account.id))
            return yield* refused('An agent cannot approve its own work or a pull request Althar opened.')
          const actor = (yield* Instance).personId
          // Refused before its host is asked, nothing was posted: that is known.
          const unsent = (error: unknown) => new ActionNotPerformed({ message: messageOr(error, 'The review was not posted.') })
          const act = Effect.gen(function* () {
            yield* reviews.change(draft.id, { verdict }, actor).pipe(Effect.mapError(unsent))
            const card = yield* reviews
              .post(draft.id, actor)
              .pipe(
                Effect.mapError((error) =>
                  error instanceof ReviewDraftClosed ||
                  error instanceof ReviewDraftIncomplete ||
                  error instanceof DraftChanged ||
                  error instanceof NotFound
                    ? unsent(error)
                    : error,
                ),
              )
            if (card.state === 'failed') return yield* new ActionNotPerformed({ message: card.error ?? 'The host refused the review.' })
            if (card.state !== 'posted') return yield* refused(card.error ?? 'The review was not confirmed posted.')
            return JSON.stringify(card)
          })
          const read = found.host
            .change(found.repository, found.change.number)
            .pipe(
              Effect.flatMap((now) =>
                !reviewCommitMatches(draft.headCommit, now.headSha)
                  ? Effect.fail(refused('The head moved. Review the current commit and draft again before posting.'))
                  : Effect.succeed({ state: 'ready' as const, head: draft.headCommit }),
              ),
            )
          return yield* write(
            'post_review',
            access,
            asked,
            draft.url,
            { draft: draft.id, verdict, commit: draft.headCommit, summary: draft.summary, comments: draft.comments },
            act,
            read,
          )
        }
        if (asked.pull_request === undefined || asked.verdict === undefined || asked.body === undefined || asked.commit === undefined)
          return yield* refused('Give a draft ID, or pull_request, verdict, body and commit for a new review.')
        const { verdict, commit } = asked
        const found = yield* pullAt(access.projectId, asked.pull_request)
        if (!found.host.capabilities.reviews) return yield* refused('This host does not yet support posting reviews through its adapter.')
        const owned = yield* sql<{
          id: string
        }>`SELECT id FROM external_links WHERE kind = 'change' AND lower(url) = ${found.change.url.toLowerCase()} LIMIT 1`
        const account = yield* found.host.account
        if (asked.verdict === 'approve' && (owned.length > 0 || found.change.author?.id === account.id))
          return yield* refused('An agent cannot approve its own work or a pull request Althar opened.')
        if ((asked.comments ?? []).some((one) => !Number.isSafeInteger(one.line) || one.line < 1))
          return yield* refused('Review comment lines must be positive integers.')
        const pending = yield* sql<{
          id: string
        }>`SELECT id FROM review_drafts WHERE project_id = ${access.projectId} AND lower(url) = ${found.change.url.toLowerCase()} AND state IN ('pending', 'posting', 'uncertain') ORDER BY created_at DESC, rowid DESC LIMIT 1`
        if (pending[0] !== undefined)
          return yield* refused(
            `This pull request has review draft ${pending[0].id}; post_review with draft posts that card without leaving another review waiting.`,
          )
        const read = found.host
          .change(found.repository, found.change.number)
          .pipe(
            Effect.flatMap((now) =>
              !reviewCommitMatches(commit, now.headSha)
                ? Effect.fail(refused('The head moved. Review the current commit before posting.'))
                : Effect.succeed({ state: 'ready' as const, head: now.headSha ?? undefined }),
            ),
          )
        const { prose } = yield* cleaned
        const body = prose(asked.body)
        const comments = (asked.comments ?? []).map((one) => ({ ...one, body: prose(one.body) }))
        return yield* write(
          'post_review',
          access,
          asked,
          found.change.url,
          { verdict, body, commit, comments },
          found.host
            .postReview(found.repository, found.change.number, {
              event: verdict,
              body: signed(body, null),
              commit,
              comments,
            })
            .pipe(Effect.map(JSON.stringify)),
          read,
        )
      }),
  }),
]
