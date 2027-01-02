import { variablesOf } from '../stub'
import { field, said, type Service, serving, shaOf, textOf } from './service'

/** A pull request as GitHub holds one, with what its queue and its auto-merge say of it. */
interface Pull {
  readonly number: number
  readonly source: string
  title: string
  body: string
  draft: boolean
  merged: boolean
  queued: boolean
  autoMerge: boolean
}

const YOU = { id: 5, login: 'you', name: 'You', type: 'User' }
const AT = '2026-10-01T09:00:00Z'
const WEB = 'https://github.com/meridian/api'

/**
 * GitHub with one repository, meridian/api: its pull requests, the tags,
 * releases and runs of its Actions, and an issue. With `queue`, its default
 * branch merges through a merge queue; with `autoMerge`, it allows GitHub's
 * own, which a pull request waits on.
 */
export const githubService = (options: { readonly queue?: boolean; readonly autoMerge?: boolean } = {}): Service => {
  const pulls: Array<Pull> = []
  const comments: Array<{ readonly id: number; body: string }> = []
  const tags = new Map<string, string>()
  const releases: Array<{ readonly id: number; readonly tag: string; draft: boolean }> = []
  const runs: Array<{ readonly id: number; readonly tag: string; status: string; conclusion: string | null; readonly waits: Set<number> }> =
    []
  let head = shaOf('main')

  const open = (source: string, title: string, body: string, draft: boolean) => {
    const pull: Pull = { number: pulls.length + 1, source, title, body, draft, merged: false, queued: false, autoMerge: false }
    pulls.push(pull)
    return pull
  }
  const pullAnswer = (pull: Pull) => ({
    id: pull.number,
    node_id: `PR_${pull.number}`,
    number: pull.number,
    title: pull.title,
    body: pull.body,
    html_url: `${WEB}/pull/${pull.number}`,
    state: pull.merged ? 'closed' : 'open',
    draft: pull.draft,
    merged_at: pull.merged ? AT : null,
    head: { ref: pull.source, sha: shaOf(pull.source), repo: { full_name: 'meridian/api' } },
    base: { ref: 'main', sha: head, repo: { full_name: 'meridian/api' } },
    user: YOU,
    author_association: 'OWNER',
    additions: 1,
    deletions: 0,
    changed_files: 1,
    auto_merge: pull.autoMerge ? {} : null,
    updated_at: AT,
  })
  const pullAt = (number: unknown) => pulls.find((pull) => pull.number === Number(number))
  const commentAnswer = (comment: { readonly id: number; readonly body: string }) => ({
    ...comment,
    user: YOU,
    author_association: 'OWNER',
    created_at: AT,
    updated_at: AT,
    html_url: `${WEB}/pull/1#issuecomment-${comment.id}`,
  })
  const releaseAnswer = (release: (typeof releases)[number]) => ({
    id: release.id,
    tag_name: release.tag,
    name: `Althar ${release.tag}`,
    draft: release.draft,
    html_url: `${WEB}/releases/tag/${release.tag}`,
    assets: [{ name: 'Althar-arm64.dmg', size: 1024, browser_download_url: `${WEB}/releases/download/${release.tag}/Althar-arm64.dmg` }],
  })
  const runAnswer = (run: (typeof runs)[number]) => ({
    id: run.id,
    name: 'release',
    head_branch: run.tag,
    head_sha: tags.get(run.tag) ?? null,
    status: run.status,
    conclusion: run.conclusion,
    html_url: `${WEB}/actions/runs/${run.id}`,
  })
  const runAt = (id: unknown) => runs.find((run) => run.id === Number(id))
  const issue = {
    id: 31,
    node_id: 'I_31',
    number: 31,
    title: 'Rate-limit refunds like charges',
    body: 'They skip it.',
    html_url: `${WEB}/issues/31`,
    repository_url: 'https://api.github.com/repos/meridian/api',
    state: 'open',
    assignees: [YOU],
    labels: [{ name: 'payments' }],
    comments: 0,
    created_at: AT,
    updated_at: AT,
  }

  /** GraphQL, by what each query or mutation names. */
  const graphql = (query: string, variables: Readonly<Record<string, unknown>>) => {
    const pull = pullAt(variables.number ?? (typeof variables.id === 'string' ? variables.id.replace('PR_', '') : undefined))
    const pinned = variables.head === undefined || (pull !== undefined && variables.head === shaOf(pull.source))
    const data = (repository: unknown) => ({ json: { data: { repository } } })
    if (query.includes('mergeQueue(branch'))
      return data({ autoMergeAllowed: options.autoMerge === true, mergeQueue: options.queue === true ? { id: 'MQ_1' } : null })
    if (pull === undefined) return data({ pullRequest: null })
    if (query.includes('isMergeQueueEnabled'))
      return data({
        pullRequest: { isMergeQueueEnabled: options.queue === true, isInMergeQueue: pull.queued, timelineItems: { nodes: [] } },
      })
    if (query.includes('mergeStateStatus'))
      return data({
        autoMergeAllowed: options.autoMerge === true,
        pullRequest: { mergeStateStatus: 'BLOCKED', autoMergeRequest: pull.autoMerge ? { enabledAt: AT } : null },
      })
    if (!pinned) return { json: { data: null, errors: [{ type: 'UNPROCESSABLE', message: 'The head commit isn’t the one expected' }] } }
    if (query.includes('enqueuePullRequest')) pull.queued = true
    if (query.includes('dequeuePullRequest')) pull.queued = false
    if (query.includes('enablePullRequestAutoMerge')) pull.autoMerge = true
    if (query.includes('disablePullRequestAutoMerge')) pull.autoMerge = false
    if (query.includes('markPullRequestReadyForReview')) pull.draft = false
    return { json: { data: {} } }
  }

  const repo = '/repos/meridian/api'
  return serving(
    { apiUrl: 'https://api.github.com', webUrl: 'https://github.com' },
    [
      ['GET', '/user', () => said(YOU)],
      ['GET', '/user/orgs', () => said([{ login: 'meridian' }])],
      ['GET', '/user/repos', () => said([{ full_name: 'meridian/api', private: true, pushed_at: AT, html_url: WEB }])],
      [
        'GET',
        repo,
        () =>
          said({
            id: 7,
            full_name: 'meridian/api',
            default_branch: 'main',
            html_url: WEB,
            permissions: { push: true },
            allow_squash_merge: true,
          }),
      ],
      ['POST', '/graphql', (_, sent) => graphql(textOf(sent, 'query'), (variablesOf(sent) ?? {}) as Readonly<Record<string, unknown>>)],
      [
        'GET',
        `${repo}/pulls`,
        (_, sent) => said(pulls.filter((pull) => new URL(sent.url).searchParams.get('head') === `meridian:${pull.source}`).map(pullAnswer)),
      ],
      [
        'POST',
        `${repo}/pulls`,
        (_, sent) => {
          const source = textOf(sent, 'head')
          if (pulls.some((pull) => pull.source === source))
            return said(
              { message: 'Validation Failed', errors: [{ message: `A pull request already exists for meridian:${source}.` }] },
              422,
            )
          return said(pullAnswer(open(source, textOf(sent, 'title'), textOf(sent, 'body'), field(sent, 'draft') === true)), 201)
        },
      ],
      [
        'GET',
        `${repo}/pulls/*`,
        ([number]) => {
          const pull = pullAt(number)
          return said(pull && pullAnswer(pull))
        },
      ],
      [
        'PUT',
        `${repo}/pulls/*/merge`,
        ([number], sent) => {
          const pull = pullAt(number)
          if (pull === undefined || textOf(sent, 'sha') !== shaOf(pull.source))
            return said({ message: 'Head branch was modified. Review and try the merge again.' }, 409)
          pull.merged = true
          head = shaOf(`merged ${pull.number}`)
          return said({ merged: true, sha: head })
        },
      ],
      ['GET', `${repo}/pulls/*/comments`, () => said([])],
      ['GET', `${repo}/pulls/*/reviews`, () => said([])],
      ['POST', `${repo}/pulls/*/reviews`, () => said({ id: 80, html_url: `${WEB}/pull/1#pullrequestreview-80` })],
      ['GET', `${repo}/issues/*/comments`, () => said(comments.map(commentAnswer))],
      [
        'POST',
        `${repo}/issues/*/comments`,
        (_, sent) => {
          const comment = { id: comments.length + 1, body: textOf(sent, 'body') }
          comments.push(comment)
          return said(commentAnswer(comment), 201)
        },
      ],
      [
        'PATCH',
        `${repo}/issues/comments/*`,
        ([id], sent) => {
          const comment = comments.find((comment) => comment.id === Number(id))
          if (comment !== undefined) comment.body = textOf(sent, 'body')
          return said(comment && commentAnswer(comment))
        },
      ],
      [
        'POST',
        'https://uploads.github.com/user-attachments/assets',
        () => said({ url: 'https://github.com/user-attachments/assets/11d6d1ac' }, 201),
      ],
      [
        'GET',
        `${repo}/commits/*/check-runs`,
        () => said({ check_runs: [{ id: 1, name: 'test', status: 'completed', conclusion: 'success' }] }),
      ],
      ['GET', `${repo}/commits/*/status`, () => said({ statuses: [] })],
      ['GET', `${repo}/branches/*`, () => said({ commit: { sha: head } })],
      ['GET', `${repo}/compare/*`, () => said({ behind_by: 0 })],
      ['GET', `${repo}/commits/*`, ([ref = '']) => said({ sha: ref === 'main' ? head : tags.get(ref) })],
      [
        'GET',
        `${repo}/git/ref/tags/*`,
        ([name = '']) => said(tags.has(name) ? { object: { sha: tags.get(name), type: 'commit' } } : undefined),
      ],
      [
        'POST',
        `${repo}/git/refs`,
        (_, sent) => {
          tags.set(textOf(sent, 'ref').replace('refs/tags/', ''), textOf(sent, 'sha'))
          return said({ ref: field(sent, 'ref') }, 201)
        },
      ],
      [
        'PATCH',
        `${repo}/git/refs/tags/*`,
        ([name = ''], sent) => {
          tags.set(name, textOf(sent, 'sha'))
          return said({})
        },
      ],
      [
        'DELETE',
        `${repo}/git/refs/tags/*`,
        ([name = '']) => (tags.delete(name) ? { status: 204 } : said({ message: 'Reference does not exist' }, 422)),
      ],
      ['GET', `${repo}/releases`, () => said(releases.map(releaseAnswer))],
      [
        'PATCH',
        `${repo}/releases/*`,
        ([id]) => {
          const release = releases.find((release) => release.id === Number(id))
          if (release !== undefined) release.draft = false
          return said(release && releaseAnswer(release))
        },
      ],
      [
        'GET',
        `${repo}/actions/runs`,
        (_, sent) => said({ workflow_runs: runs.filter((run) => run.tag === new URL(sent.url).searchParams.get('branch')).map(runAnswer) }),
      ],
      [
        'GET',
        `${repo}/actions/runs/*`,
        ([id]) => {
          const run = runAt(id)
          return said(run && runAnswer(run))
        },
      ],
      [
        'GET',
        `${repo}/actions/runs/*/pending_deployments`,
        ([id]) =>
          said(
            [...(runAt(id)?.waits ?? [])].map((gate) => ({
              environment: { id: gate, name: gate === 1 ? 'release' : 'production' },
              current_user_can_approve: gate === 1,
            })),
          ),
      ],
      [
        'POST',
        `${repo}/actions/runs/*/pending_deployments`,
        ([id]) => {
          runAt(id)?.waits.delete(1)
          return said([])
        },
      ],
      [
        'POST',
        `${repo}/actions/runs/*/rerun-failed-jobs`,
        ([id]) => {
          const run = runAt(id)
          if (run !== undefined) Object.assign(run, { status: 'queued', conclusion: null })
          return said({}, 201)
        },
      ],
      ['GET', `${repo}/issues/*`, () => said(issue)],
      ['GET', '/issues', () => said([issue])],
    ],
    {
      ready: (number) => void open(`althar/ready-${number}`, 'Retry refunds', '', false),
      draft: (tag) => void releases.push({ id: releases.length + 1, tag, draft: true }),
      startRun: (tag) => void runs.push({ id: runs.length + 1, tag, status: 'waiting', conclusion: null, waits: new Set([1, 2]) }),
      failedRun: (tag) => void runs.push({ id: runs.length + 1, tag, status: 'completed', conclusion: 'failure', waits: new Set() }),
    },
  )
}
