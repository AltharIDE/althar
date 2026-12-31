import { execFileSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { played, script } from '@althar/provider-adapters/testing'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Reviews } from '../../../src/workflow/reviews/reviews'
import { Sessions } from '../../../src/sessions/sessions'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import * as Runtime from '../../../src/runtime'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, fakeConnectors, HOST, hosted, notices, runtime, until } from '../../support/support'

/*
 * Reviews of someone else's pull request, at their edges: a lead started on
 * the model and effort the person chose, and a review posted once the
 * connection it would go through is gone.
 */

const withQueries = (github: FakeService) =>
  Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { connectors: fakeConnectors({ github }) })))

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Nine', '-c', 'user.email=nine@althar.test', ...args], { cwd })
    .toString()
    .trim()

/** Someone else's pull request: a commit on main, on the host only as the pull request's head. */
const pullRequest = (at: { readonly working: string; readonly bare: string }, github: FakeService) => {
  git(at.working, 'checkout', '-q', '--detach', 'main')
  writeFileSync(join(at.working, 'send.ts'), 'export const sendBack = () => 1\n')
  git(at.working, 'add', '.')
  git(at.working, 'commit', '-q', '-m', 'Send back')
  const head = git(at.working, 'rev-parse', 'HEAD')
  git(at.working, 'checkout', '-q', 'main')
  git(at.working, 'push', '-q', at.bare, `${head}:refs/pull/1/head`)
  return github.addPullRequest({ path: ['meridian', 'api'], title: 'Send back', author: 'ninemate', headSha: head })
}

/**
 * A pull request that merged with a merge commit: its head is in main's
 * history, after main moved on, so where it met main is not its head.
 */
const mergedPullRequest = (at: { readonly working: string; readonly bare: string }, github: FakeService) => {
  git(at.working, 'checkout', '-q', '--detach', 'main')
  const base = git(at.working, 'rev-parse', 'HEAD')
  writeFileSync(join(at.working, 'send.ts'), 'export const sendBack = () => 1\n')
  git(at.working, 'add', '.')
  git(at.working, 'commit', '-q', '-m', 'Send back')
  const head = git(at.working, 'rev-parse', 'HEAD')
  git(at.working, 'checkout', '-q', 'main')
  writeFileSync(join(at.working, 'README.md'), '# Meridian, later\n')
  git(at.working, 'commit', '-q', '-am', 'Later')
  const before = git(at.working, 'rev-parse', 'HEAD')
  git(at.working, 'merge', '-q', '--no-ff', head, '-m', 'Merge send back')
  const merged = git(at.working, 'rev-parse', 'HEAD')
  git(at.working, 'push', '-q', at.bare, `${head}:refs/pull/1/head`, 'main:refs/heads/main')
  const pull = github.addPullRequest({
    path: ['meridian', 'api'],
    title: 'Send back',
    author: 'ninemate',
    headSha: head,
    state: 'merged',
  })
  return { pull, head, base, before, merged }
}

/**
 * A pull request main only moved up to (a fast-forward), with another
 * commit on main after it: no merge commit, so the host's base is where its
 * change starts.
 */
const fastForwardedPullRequest = (at: { readonly working: string; readonly bare: string }, github: FakeService) => {
  git(at.working, 'checkout', '-q', '--detach', 'main')
  writeFileSync(join(at.working, 'send.ts'), 'export const sendBack = () => 1\n')
  git(at.working, 'add', '.')
  git(at.working, 'commit', '-q', '-m', 'Send back')
  const head = git(at.working, 'rev-parse', 'HEAD')
  const before = git(at.working, 'rev-parse', 'main')
  git(at.working, 'checkout', '-q', 'main')
  git(at.working, 'merge', '-q', '--ff-only', head)
  writeFileSync(join(at.working, 'later.ts'), 'export const later = 1\n')
  git(at.working, 'add', '.')
  git(at.working, 'commit', '-q', '-m', 'Later')
  git(at.working, 'push', '-q', at.bare, `${head}:refs/pull/1/head`, 'main:refs/heads/main')
  const pull = github.addPullRequest({
    path: ['meridian', 'api'],
    title: 'Send back',
    author: 'ninemate',
    headSha: head,
    baseSha: before,
    state: 'merged',
  })
  return { pull, head, before }
}

/** A connected GitHub and the repository opened as a project. */
const opened = (working: string) =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    const connection = yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    return { projectId: project.projectId as ProjectId, connectionId: connection.id, personId: instance.personId }
  })

describe('a review, at its edges', () => {
  it.live('starts its lead on the model and effort the person chose', () => {
    const at = hosted()
    const github = makeFakeService({ pushUrl: () => at.bare })
    github.addRepository(['meridian', 'api'])
    pullRequest(at, github)
    return Effect.gen(function* () {
      const { projectId } = yield* opened(at.working)
      const started = yield* (yield* Reviews).start({
        envelope: yield* Runtime.envelope('review.start', {}),
        projectId,
        pullRequest: '#1',
        lead: { agentId: 'claude-code', model: 'large', effort: 'high' },
      })
      const sql = yield* SqlClient.SqlClient
      const [session] = yield* until(
        sql<{
          model: string | null
          effort: string | null
        }>`SELECT model, effort FROM provider_sessions WHERE thread_id = ${started.threadId}`,
        (rows) => rows.length > 0,
      )
      assert.deepStrictEqual(session, { model: 'large', effort: 'high' })
    }).pipe(Effect.provide(withQueries(github)))
  })

  it.live('posts its lead’s words cleaned, though they waited since before drafts were, and the person’s as they typed them', () => {
    const at = hosted()
    const github = makeFakeService({ pushUrl: () => at.bare })
    github.addRepository(['meridian', 'api'])
    pullRequest(at, github)
    const signed = 'Fine: Authorization: Basic made-up-for-a-test\n\nCo-Authored-By: Claude <noreply@anthropic.com>'
    const [theirs, its] = ['c00000000001', 'c00000000002']
    const comment = (id: string) => ({ id, path: 'send.ts', line: 1, body: signed, severity: 'minor', kept: true })
    return Effect.gen(function* () {
      const { projectId, personId } = yield* opened(at.working)
      const reviews = yield* Reviews
      const started = yield* reviews.start({
        envelope: yield* Runtime.envelope('review.start', {}),
        projectId,
        pullRequest: '#1',
        lead: { agentId: 'claude-code', model: null },
      })
      const lead: ToolAccess = { role: 'lead', projectId, threadId: started.threadId, sessionId: 'none', taskId: started.taskId }
      yield* (yield* Sessions).stop(started.threadId)
      const sql = yield* SqlClient.SqlClient
      const drafted = Effect.gen(function* () {
        yield* callTool(lead, 'draft_review', { verdict: 'comment', summary: 'Fine.' })
        const [draft] = yield* sql<{ id: string }>`SELECT id FROM review_drafts WHERE task_id = ${started.taskId} ORDER BY rowid DESC`
        const id = draft?.id ?? ''
        yield* sql`UPDATE review_drafts SET summary = ${signed}, comments = ${JSON.stringify([comment(theirs), comment(its)])} WHERE id = ${id}`
        return id
      })
      const draftId = yield* drafted
      yield* reviews.change(draftId, { verdict: 'comment', comments: [{ id: theirs, body: `Mine. ${signed}` }] }, personId)
      yield* reviews.change(draftId, { comments: [{ id: its, kept: true }] }, personId)
      yield* reviews.post(draftId, personId)
      const [posted] = github.reviewsPosted
      assert.match(posted?.review.body ?? '', /^Fine: Authorization: Basic \[REDACTED\]\n\n<sub>/)
      assert.deepStrictEqual(
        posted?.review.comments.map((one) => one.body),
        [`Mine. ${signed}`, 'Fine: Authorization: Basic [REDACTED]'],
      )
      // Kept as it went.
      const [kept] = yield* sql<{ summary: string }>`SELECT summary FROM review_drafts WHERE id = ${draftId}`
      assert.strictEqual(kept?.summary, 'Fine: Authorization: Basic [REDACTED]')
    }).pipe(Effect.provide(withQueries(github)))
  })

  it.live('isn’t posted once the connection it goes through is gone, and says so', () => {
    const at = hosted()
    const github = makeFakeService({ pushUrl: () => at.bare })
    github.addRepository(['meridian', 'api'])
    pullRequest(at, github)
    return Effect.gen(function* () {
      const { projectId, connectionId, personId } = yield* opened(at.working)
      const reviews = yield* Reviews
      const started = yield* reviews.start({
        envelope: yield* Runtime.envelope('review.start', {}),
        projectId,
        pullRequest: '#1',
        lead: { agentId: 'claude-code', model: null },
      })
      const lead: ToolAccess = { role: 'lead', projectId, threadId: started.threadId, sessionId: 'none', taskId: started.taskId }
      // Its lead stopped, the draft is nobody's in particular.
      yield* (yield* Sessions).stop(started.threadId)
      assert.match(yield* callTool(lead, 'draft_review', { verdict: 'approve', summary: 'Fine.' }), /^Drafted/)
      // Called from no task, it says it is a review's.
      assert.strictEqual(
        yield* callTool({ ...lead, taskId: null }, 'draft_review', { verdict: 'approve', summary: 'Fine.' }),
        'This task doesn’t review someone else’s pull request: draft_review is for one that does.',
      )
      const sql = yield* SqlClient.SqlClient
      const [draft] = yield* sql<{ id: string }>`SELECT id FROM review_drafts WHERE task_id = ${started.taskId}`
      yield* (yield* Connections).remove(connectionId, personId)
      const card = yield* reviews.post(draft?.id ?? '', personId)
      assert.deepInclude(card, { state: 'failed', error: 'The connection to GitHub is gone. Connect it again, then try again.' })
      assert.lengthOf(github.reviewsPosted, 0)
    }).pipe(Effect.provide(withQueries(github)))
  })

  it.live('says it couldn’t make a copy of the code to read where its folder can’t be written, and starts no lead', () => {
    const at = hosted()
    const github = makeFakeService({ pushUrl: () => at.bare })
    github.addRepository(['meridian', 'api'])
    pullRequest(at, github)
    return Effect.gen(function* () {
      const { projectId } = yield* opened(at.working)
      // A file where the review's folder in the project's folder of worktrees would go, so its copy can't be made there.
      const other = yield* (yield* Projects).createTask({ envelope: yield* Runtime.envelope('task.create', {}), projectId, title: 'Other' })
      const sql = yield* SqlClient.SqlClient
      const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${other.taskId}`
      writeFileSync(join(dirname(dirname(folder?.path ?? '')), 'review-1-send-back'), '')
      const started = yield* (yield* Reviews).start({
        envelope: yield* Runtime.envelope('review.start', {}),
        projectId,
        pullRequest: '#1',
        lead: { agentId: 'claude-code', model: null },
      })
      assert.deepInclude(started, { already: false, leading: false })
      assert.include(
        (yield* notices(started.threadId)).map((notice) => notice.title),
        'Althar couldn’t make a copy of the pull request #1’s code to read.',
      )
      const [copy] = yield* sql<{ state: string }>`SELECT state FROM folders WHERE task_id = ${started.taskId}`
      assert.strictEqual(copy?.state, 'failed')
      assert.lengthOf(yield* sql`SELECT id FROM provider_sessions WHERE thread_id = ${started.threadId}`, 0)
    }).pipe(Effect.provide(withQueries(github)))
  })

  it.live('is listed as reviewed before once its task is over, for the coordinator to start another', () => {
    const at = hosted()
    const github = makeFakeService({ pushUrl: () => at.bare })
    github.addRepository(['meridian', 'api'])
    pullRequest(at, github)
    return Effect.gen(function* () {
      const { projectId } = yield* opened(at.working)
      const started = yield* (yield* Reviews).start({
        envelope: yield* Runtime.envelope('review.start', {}),
        projectId,
        pullRequest: '#1',
        lead: { agentId: 'claude-code', model: null },
      })
      yield* (yield* Tasks).abandon({
        envelope: yield* Runtime.envelope('task.abandon', { taskId: started.taskId }),
        taskId: started.taskId,
      })
      const coordinator: ToolAccess = {
        role: 'coordinator',
        projectId,
        threadId: yield* (yield* Coordinator).thread(projectId),
        sessionId: 'coordinator-session',
        taskId: null,
      }
      const found = yield* callTool(coordinator, 'find_pull_requests', {})
      assert.include(found, `task ${started.slug} reviewed it before`)
      assert.notInclude(found, 'reviews it already')
    }).pipe(Effect.provide(withQueries(github)))
  })

  it.live('reads a pull request whose history never meets its base from where the base is', () => {
    const at = hosted()
    const github = makeFakeService({ pushUrl: () => at.bare })
    github.addRepository(['meridian', 'api'])
    // A head with a history of its own, as an import of another repository is.
    git(at.working, 'checkout', '-q', '--orphan', 'imported')
    writeFileSync(join(at.working, 'send.ts'), 'export const sendBack = () => 1\n')
    git(at.working, 'add', '.')
    git(at.working, 'commit', '-q', '-m', 'Import')
    const head = git(at.working, 'rev-parse', 'HEAD')
    git(at.working, 'checkout', '-q', '-f', 'main')
    git(at.working, 'push', '-q', at.bare, `${head}:refs/pull/1/head`)
    github.addPullRequest({ path: ['meridian', 'api'], title: 'Import', author: 'ninemate', headSha: head })
    const main = git(at.working, 'rev-parse', 'main')
    return Effect.gen(function* () {
      const { projectId } = yield* opened(at.working)
      const started = yield* (yield* Reviews).start({
        envelope: yield* Runtime.envelope('review.start', {}),
        projectId,
        pullRequest: '#1',
        lead: { agentId: 'claude-code', model: null },
      })
      const sql = yield* SqlClient.SqlClient
      const [copy] = yield* sql<{ state: string; baseCommit: string | null }>`
        SELECT state, base_commit FROM folders WHERE task_id = ${started.taskId}`
      assert.deepStrictEqual(copy, { state: 'ready', baseCommit: main })
    }).pipe(Effect.provide(withQueries(github)))
  })

  it.live('reads a merged change as it landed, not main’s own changes as reverted', () => {
    const at = hosted()
    const github = makeFakeService({ pushUrl: () => at.bare })
    github.addRepository(['meridian', 'api'])
    const { head, base } = mergedPullRequest(at, github)
    return Effect.gen(function* () {
      const { projectId } = yield* opened(at.working)
      const started = yield* (yield* Reviews).start({
        envelope: yield* Runtime.envelope('review.start', {}),
        projectId,
        pullRequest: '#1',
        lead: { agentId: 'claude-code', model: null },
        afterMerge: true,
      })
      const sql = yield* SqlClient.SqlClient
      const [reviewed] = yield* sql<{ head: string; baseCommit: string }>`
        SELECT json_extract(snapshot, '$.head') AS head, json_extract(snapshot, '$.baseCommit') AS baseCommit
        FROM external_links WHERE task_id = ${started.taskId} AND kind = 'review'`
      // Its head against where it met main before the merge: main's own later work is not part of the change.
      assert.deepStrictEqual([reviewed?.head, reviewed?.baseCommit], [head, base])
      const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${started.taskId}`
      assert.strictEqual(git(folder?.path ?? '', 'rev-parse', 'HEAD'), head)
      // Only what the pull request brought: main's own README change before the merge is not a reversion.
      assert.deepStrictEqual(git(folder?.path ?? '', 'diff', '--name-only', base).split('\n'), ['send.ts'])
    }).pipe(Effect.provide(withQueries(github)))
  })

  it.live('gives the lead of a merged pull request’s review the repository’s instructions as main stood before the merge', () => {
    const at = hosted()
    writeFileSync(join(at.working, 'REVIEW.md'), 'Every migration needs a down step.\n')
    git(at.working, 'add', 'REVIEW.md')
    git(at.working, 'commit', '-q', '-m', 'Review rules')
    const github = makeFakeService({ pushUrl: () => at.bare })
    github.addRepository(['meridian', 'api'])
    // A pull request that dropped the rule its review would hold it to, merged: main has it now.
    git(at.working, 'checkout', '-q', '--detach', 'main')
    writeFileSync(join(at.working, 'REVIEW.md'), 'Down steps are optional.\n')
    git(at.working, 'commit', '-q', '-am', 'Loosen the rules')
    const head = git(at.working, 'rev-parse', 'HEAD')
    git(at.working, 'checkout', '-q', 'main')
    git(at.working, 'merge', '-q', '--no-ff', head, '-m', 'Merge loosen')
    git(at.working, 'push', '-q', at.bare, `${head}:refs/pull/1/head`, 'main:refs/heads/main')
    github.addPullRequest({ path: ['meridian', 'api'], title: 'Loosen', author: 'ninemate', headSha: head, state: 'merged' })
    const agent = script({ lead: [[{ call: 'draft_review', input: { verdict: 'comment', summary: 'It drops a rule.' } }]] })
    return Effect.gen(function* () {
      const { projectId } = yield* opened(at.working)
      const started = yield* (yield* Reviews).start({
        envelope: yield* Runtime.envelope('review.start', {}),
        projectId,
        pullRequest: '#1',
        lead: { agentId: 'claude-code', model: null },
        afterMerge: true,
      })
      const cards = Effect.map(Effect.orDie((yield* Queries).thread(started.threadId)), (snapshot) =>
        snapshot.items.flatMap((item) => (item.kind === 'review_draft' ? [item.content] : [])),
      )
      const [card] = yield* until(cards, (all) => all.length > 0)
      played(agent)
      const brief = agent.given[0]?.prompt ?? ''
      assert.include(brief, 'REVIEW.md on main:\n> Every migration needs a down step.')
      assert.notInclude(brief, 'Down steps are optional')
      assert.deepStrictEqual(
        card?.instructions?.map((file) => [file.path, file.branch, file.cut]),
        [['REVIEW.md', 'main', false]],
      )
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', { script: agent }, { connectors: fakeConnectors({ github }) }))),
      ),
    )
  })

  it.live('reads a fast-forwarded change from the host’s base before the merge', () => {
    const at = hosted()
    const github = makeFakeService({ pushUrl: () => at.bare })
    github.addRepository(['meridian', 'api'])
    const { head, before } = fastForwardedPullRequest(at, github)
    return Effect.gen(function* () {
      const { projectId } = yield* opened(at.working)
      const started = yield* (yield* Reviews).start({
        envelope: yield* Runtime.envelope('review.start', {}),
        projectId,
        pullRequest: '#1',
        lead: { agentId: 'claude-code', model: null },
        afterMerge: true,
      })
      const sql = yield* SqlClient.SqlClient
      const [reviewed] = yield* sql<{ head: string; baseCommit: string }>`
        SELECT json_extract(snapshot, '$.head') AS head, json_extract(snapshot, '$.baseCommit') AS baseCommit
        FROM external_links WHERE task_id = ${started.taskId} AND kind = 'review'`
      // No merge commit: its head is read from the host's base before the fast-forward.
      assert.deepStrictEqual([reviewed?.head, reviewed?.baseCommit], [head, before])
      const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${started.taskId}`
      assert.strictEqual(git(folder?.path ?? '', 'rev-parse', 'HEAD'), head)
      // The commit main made after it is not part of the change.
      assert.deepStrictEqual(git(folder?.path ?? '', 'diff', '--name-only', before).split('\n'), ['send.ts'])
    }).pipe(Effect.provide(withQueries(github)))
  })
})
