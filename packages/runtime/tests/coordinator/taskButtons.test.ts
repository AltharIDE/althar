import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { makeFakeService } from '@althar/connectors/testing'
import { Ids, newId, type ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Coordinator } from '../../src/coordinator/coordinator'
import { CantMerge, PushRefused } from '../../src/kit/errors/errors'
import { Instance } from '../../src/store/instance/instance'
import { Projects } from '../../src/workspace/projects/projects'
import * as Runtime from '../../src/runtime'
import { cantMerge, planMoved, pushMoved, pushRefused, quoted, TaskActions, type TaskAskContent } from '../../src/coordinator/taskActions'
import { Plans } from '../../src/workflow/plans/plans'
import { addItem } from '../../src/store/threads/threads'
import type { ToolAccess } from '../../src/agents/tools/toolServer'
import { callTool, HOST, hosted, notices, repository, runtime, until } from '../support/support'

import { ask, cards, connect, git, pushByHand, runtimeWith, tipOf } from '../support/changesSupport'
import { turn } from '../support/coordinatorTurns'
import { identify, isoAfter } from '@althar/testing'

/*
 * The buttons of a task's Change card and menu, as tools (ADR-097, "Matching the window"): the coordinator, or a lead,
 * pushes, opens, follows and resolves as the person's buttons do, at once, with a line in both threads, and where a
 * button would do nothing, says why in the window's words.
 */

const titles = (threadId: string) => Effect.map(notices(threadId), (rows) => rows.map((row) => row['title'] ?? ''))

/** A task with its draft pull request open on the fake host, its pushes waiting on the person's press. */
const opened = () => {
  const { working, bare } = hosted()
  const tip = tipOf(bare)
  const github = makeFakeService({ pushUrl: () => bare, headOf: () => tip() })
  github.addRepository(['meridian', 'api'])
  identify(working, 'Fake', 'fake@althar.test')
  const ready = Effect.gen(function* () {
    yield* connect('github', HOST)
    const projectId = yield* ask(
      working,
      'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]',
      pushByHand,
    )
    const [card] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0]?.change != null)
    const sql = yield* SqlClient.SqlClient
    const [task] = yield* sql<{ id: string; slug: string; title: string; threadId: string; path: string; branch: string }>`
      SELECT k.id, k.slug, k.title, t.id AS thread_id, w.path, w.branch
      FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' JOIN folders w ON w.task_id = k.id
      WHERE k.id = ${card?.taskId ?? ''}`
    if (task === undefined) return assert.fail('no task')
    const coordinatorThread = yield* (yield* Coordinator).thread(projectId)
    const coordinator: ToolAccess = { role: 'coordinator', projectId, threadId: coordinatorThread, taskId: null, sessionId: 'none' }
    const lead: ToolAccess = { role: 'lead', projectId, threadId: task.threadId, taskId: task.id, sessionId: 'none' }
    return { projectId, task, coordinator, lead, url: card?.change?.url ?? '' }
  })
  return { bare, github, ready }
}

describe('a task’s buttons, as tools', () => {
  it.live('push, open, follow and skip its review as the Change card does, with a line in both threads', () => {
    const { bare, github, ready } = opened()
    return Effect.gen(function* () {
      const { projectId, task, coordinator, url } = yield* ready
      assert.match(yield* callTool(coordinator, 'push_task', { task: task.slug, head: 'nope' }), /head is a commit's hash/)

      // Push: up to the head read, a plain push, said in both threads with the why.
      git(task.path, 'commit', '-q', '--allow-empty', '-m', 'Step 1')
      const [seen] = yield* until(cards(projectId), (all) => all[0]?.change?.unpushed === 1)
      const head = seen?.change?.localHead ?? ''
      assert.match(
        yield* callTool(coordinator, 'push_task', { task: task.slug, head, why: 'the person asked' }),
        new RegExp(`^Pushed ${task.slug}'s branch up to ${head.slice(0, 7)} to ${url}: a plain push, nothing forced`),
      )
      // Credited as every push is, so by its subject: the commit is on the host.
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', task.branch), 'Step 1')
      assert.include(yield* titles(coordinator.threadId), 'Pushed “Add a retry” to its pull request: the person asked')
      assert.include(yield* titles(task.threadId), 'The coordinator pushed its commits to its pull request: the person asked')

      // What the window would refuse, refused in its words: a tagged error carries no message of its own.
      assert.strictEqual(
        yield* callTool(coordinator, 'open_task_pull_request', { task: task.slug }),
        'Nothing changed for add-a-retry: The task already has its pull request.',
      )
      assert.match(
        yield* callTool(coordinator, 'push_task_branch', { task: task.slug }),
        /^Nothing changed for add-a-retry: Its repositories have no remote to push to/,
      )
      assert.match(yield* callTool(coordinator, 'move_to_front', { task: task.slug }), /^Nothing changed: .* isn't in Up next/)
      // Heads named, as read_task shows them: the same, as its branch's work is in its pull request.
      assert.match(
        yield* callTool(coordinator, 'push_task_branch', { task: task.slug, heads: [{ repository: 'api', head: 'abc1234' }] }),
        /^Nothing changed for add-a-retry: Its repositories have no remote to push to/,
      )

      assert.match(yield* callTool(coordinator, 'skip_review', { task: task.slug }), /^Skipped add-a-retry's review/)
      assert.include(yield* titles(task.threadId), 'The coordinator skipped this task’s review')

      assert.match(
        yield* callTool(coordinator, 'stop_following', { task: task.slug, pull_request: url }),
        /no longer follows .*attach_pull_request follows it again/,
      )
      assert.include(yield* titles(task.threadId), `The coordinator stopped following ${url}`)
      assert.include(yield* titles(coordinator.threadId), `“Add a retry” no longer follows ${url}`)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('open the pull request of a task stopped before its work was over only in a turn the person asks it in', () => {
    const { github, ready } = opened()
    return Effect.gen(function* () {
      const { task, coordinator: asked } = yield* ready
      const sql = yield* SqlClient.SqlClient
      const [session] = yield* sql<{ id: string }>`
        SELECT id FROM provider_sessions WHERE thread_id = ${asked.threadId} ORDER BY started_at DESC LIMIT 1`
      const coordinator = { ...asked, sessionId: session?.id ?? '' }
      yield* sql`UPDATE runs SET state = 'suspended' WHERE task_id = ${task.id}`
      const refused = /^add-a-retry’s work was cut short: .* only as the person asks/
      assert.match(yield* callTool(coordinator, 'open_task_pull_request', { task: task.slug }), refused)
      yield* turn(coordinator, ['The checks of main went green.', 'news'])
      assert.match(yield* callTool(coordinator, 'open_task_pull_request', { task: task.slug }), refused)
      yield* turn(coordinator, ['Open its pull request.', 'socket'])
      assert.match(yield* callTool(coordinator, 'open_task_pull_request', { task: task.slug }), refused)
      // Asked by the person, it is their press, which looks further: its pull request is open already.
      yield* turn(coordinator, ['Open its pull request as it is.', 'window'])
      assert.strictEqual(
        yield* callTool(coordinator, 'open_task_pull_request', { task: task.slug }),
        'Nothing changed for add-a-retry: The task already has its pull request.',
      )
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('resolve conflicts now or set how, from its own lead too, and refuse a call they can’t read', () => {
    const { github, ready } = opened()
    return Effect.gen(function* () {
      const { task, coordinator, lead } = yield* ready
      // Its own lead names no task: it is its own, and its line says its lead did it.
      assert.match(
        yield* callTool(lead, 'resolve_conflicts', { automatically: false, why: 'the person resolves them' }),
        /^add-a-retry resolves conflicts only when asked now\. Its thread has a line/,
      )
      assert.include(yield* titles(task.threadId), 'Its lead set this task to resolve conflicts only when asked: the person resolves them')
      assert.match(yield* callTool(lead, 'move_to_front', {}), /^Nothing changed: add-a-retry isn't in Up next/)
      assert.strictEqual(
        yield* callTool(lead, 'start_anyway', {}),
        'Nothing changed: nothing of add-a-retry waits for a place among the agents at work.',
      )

      const both = yield* callTool(coordinator, 'resolve_conflicts', { task: task.slug, automatically: null, now: true })
      assert.include(both, 'resolves conflicts as its project says now.')
      assert.include(both, 'lead is asked to resolve its conflict')
      assert.match(yield* callTool(coordinator, 'resolve_conflicts', { task: task.slug, automatically: true }), /automatically now/)
      assert.notInclude(yield* callTool(coordinator, 'resolve_conflicts', { task: task.slug, automatically: true }), 'is asked to resolve')
      assert.match(yield* callTool(coordinator, 'resolve_conflicts', { task: task.slug }), /^add-a-retry's lead is asked to resolve/)
      assert.include(yield* titles(coordinator.threadId), 'Asked “Add a retry” to resolve its conflicts')

      // The coordinator names the task; one the project hasn't, and a call missing what it needs, are refused.
      assert.strictEqual(yield* callTool(coordinator, 'move_to_front', {}), 'Name the task, by its slug as list_tasks shows it.')
      assert.match(yield* callTool(coordinator, 'skip_review', { task: 'nope' }), /^This project has no task nope/)
      assert.match(yield* callTool(coordinator, 'stop_following', { task: task.slug }), /^Althar couldn't read that: .*pull_request/s)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })
})

describe('settle_task, from a lead', () => {
  it.live('settles another task, but a review’s lead settles only its own review, which is done once its draft is posted', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const projects = yield* Projects
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const projectId = project.projectId as ProjectId
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const coordinator: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
      const quick = (title: string) =>
        Effect.gen(function* () {
          yield* callTool(coordinator, 'start_task', { title, description: '[lead:finish]', lead: { agent: 'codex' } })
          const [task] = yield* sql<{ taskId: string; threadId: string; slug: string }>`
            SELECT k.id AS task_id, k.slug, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            WHERE k.project_id = ${projectId} AND k.title = ${title}`
          if (task === undefined) return assert.fail('no task')
          return task
        })
      const one = yield* quick('Sketch the settings')
      const other = yield* quick('Read the logs')
      const lead: ToolAccess = { role: 'lead', projectId, threadId: other.threadId, sessionId: 'none', taskId: other.taskId }
      assert.match(
        yield* callTool(lead, 'settle_task', { task: one.slug, how: 'keep', why: 'the person asked' }),
        /^Kept sketch-the-settings for later/,
      )
      assert.include(yield* titles(one.threadId), 'The lead of “Read the logs” kept this task for later: the person asked')

      // Made a review of a pull request: its lead settles only it; with nothing drafted to post, as where its draft couldn't be
      // saved (DEV-315), done settles it (one with a draft waits for it to be posted, as packages/runtime/tests/workflow/reviews/reviews.test.ts has it).
      const at = new Date().toISOString()
      yield* sql`INSERT INTO external_links ${sql.insert({
        id: 'xlink_a5500000000000000000000000000002',
        projectId,
        taskId: other.taskId,
        connectionId: null,
        product: 'github',
        kind: 'review',
        externalId: 'meridian/api#7',
        ref: 'meridian/api#7',
        key: 'meridian/api#7',
        url: 'https://github.com/meridian/api/pull/7',
        snapshot: '{}',
        createdAt: at,
        updatedAt: at,
      })}`
      assert.strictEqual(
        yield* callTool(lead, 'settle_task', { task: one.slug, how: 'discard' }),
        'A review’s lead settles only its own review.',
      )
      assert.match(yield* callTool(coordinator, 'settle_task', { task: other.slug, how: 'done' }), /^Marked read-the-logs done/)
    }).pipe(Effect.provide(runtime())),
  )
})

describe('a coordinator’s card asking to move a task, made before moves went at once', () => {
  /** A card as the coordinator made one, still open in its thread. */
  const card = (
    projectId: ProjectId,
    threadId: string,
    task: { taskId: string; threadId: string; slug: string },
    move: TaskAskContent['move'],
    more: Partial<TaskAskContent> = {},
  ) =>
    Effect.gen(function* () {
      const content: TaskAskContent = {
        taskId: task.taskId,
        threadId: task.threadId,
        slug: task.slug,
        title: 'Sketch it',
        move,
        why: null,
        state: 'open',
        said: null,
        ...more,
      }
      const itemId = yield* newId(Ids.threadItem)
      yield* addItem({ projectId, threadId }, 'task_ask', content, { id: itemId })
      return itemId
    })
  const stateOf = (itemId: string) =>
    Effect.gen(function* () {
      const [row] = yield* (yield* SqlClient.SqlClient)<{ content: string }>`SELECT content FROM thread_items WHERE id = ${itemId}`
      return JSON.parse(row?.content ?? '{}') as TaskAskContent
    })

  it.live('does the move on yes, as the person’s press, does nothing on no, and a second press is the first', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const actions = yield* TaskActions
      const { personId } = yield* Instance
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const projectId = project.projectId as ProjectId
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId,
        title: 'Sketch it',
        description: 'Look.',
        draft: true,
      })
      const [row] = yield* (yield* SqlClient.SqlClient)<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${created.taskId}`
      const task = { taskId: created.taskId, threadId: created.threadId, slug: row?.slug ?? '' }

      const no = yield* card(projectId, threadId, task, 'discard')
      yield* actions.answer(no, false, personId)
      assert.strictEqual((yield* stateOf(no)).state, 'declined')

      const yes = yield* card(projectId, threadId, task, 'discard')
      yield* actions.answer(yes, true, personId)
      assert.deepInclude(yield* stateOf(yes), { state: 'done' })
      assert.include(yield* titles(task.threadId), 'You discarded this task, from the coordinator’s card.')
      // Pressed again, nothing more happens.
      yield* actions.answer(yes, true, personId)
      assert.lengthOf(
        (yield* titles(task.threadId)).filter((title) => title.startsWith('You discarded')),
        1,
      )

      // A move that no longer applies is moot, with why; a card that isn't there is nothing.
      const moot = yield* card(projectId, threadId, task, 'discard')
      yield* actions.answer(moot, true, personId)
      assert.deepInclude(yield* stateOf(moot), { state: 'moot', said: `${task.slug} is discarded already.` })
      yield* actions.answer('item_none', true, personId)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('restarts only the plan its card showed: one changed since is moot, and says why', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const plans = yield* Plans
      const actions = yield* TaskActions
      const sql = yield* SqlClient.SqlClient
      const { personId, coordinatorId } = yield* Instance
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const projectId = project.projectId as ProjectId
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const made = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId,
        title: 'Sketch it',
        description: '[lead:finish]',
        draft: true,
      })
      const [row] = yield* sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${made.taskId}`
      const task = { taskId: made.taskId, threadId: made.threadId, slug: row?.slug ?? '' }
      const steps = (agentId: string) => [{ key: 'implement' as const, agentId, model: null, skipped: false }]
      const proposed = (agentId: string) =>
        plans.propose({ projectId, taskId: made.taskId, steps: steps(agentId), reason: null, actorId: coordinatorId, held: true })
      const stateOfPlan = (id: string) =>
        Effect.map(sql<{ state: string }>`SELECT state FROM task_plans WHERE id = ${id}`, ([plan]) => plan?.state)

      /** A card made at a time before, or after, all that was done to the plan. */
      const madeAt = (itemId: string, at: string) => sql`UPDATE thread_items SET created_at = ${at} WHERE id = ${itemId}`

      yield* proposed('codex')
      const stale = yield* card(projectId, threadId, task, 'restart')
      yield* madeAt(stale, '2020-01-01T00:00:00.000Z')
      const changed = yield* proposed('claude-code')
      yield* actions.answer(stale, true, personId)
      assert.deepInclude(yield* stateOf(stale), { state: 'moot', said: planMoved(task.slug) })
      assert.strictEqual(yield* stateOfPlan(changed), 'proposed')

      const fresh = yield* card(projectId, threadId, task, 'restart')
      yield* madeAt(fresh, isoAfter(60_000))
      yield* actions.answer(fresh, true, personId)
      assert.deepInclude(yield* stateOf(fresh), { state: 'done' })
      assert.strictEqual(yield* stateOfPlan(changed), 'accepted')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('pushes only the commit its card showed: one the branch moved from is moot, as is one that names none', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const actions = yield* TaskActions
      const sql = yield* SqlClient.SqlClient
      const { personId } = yield* Instance
      const root = repository()
      identify(root, 'Fake', 'fake@althar.test')
      const remote = mkdtempSync(join(tmpdir(), 'althar-remote-'))
      git(remote, 'init', '-q', '--bare', '-b', 'main')
      git(root, 'remote', 'add', 'origin', remote)
      git(root, 'push', '-q', '-u', 'origin', 'main')
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
      const projectId = project.projectId as ProjectId
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const made = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId,
        title: 'Add a retry',
      })
      const [row] = yield* sql<{ taskSlug: string; slug: string; path: string }>`
        SELECT k.slug AS task_slug, b.slug, w.path FROM tasks k JOIN folders w ON w.task_id = k.id
        JOIN repository_bindings b ON b.id = w.binding_id WHERE k.id = ${made.taskId}`
      const task = { taskId: made.taskId, threadId: made.threadId, slug: row?.taskSlug ?? '' }
      const repositoryOf = row?.slug ?? ''
      git(row?.path ?? '', 'commit', '-q', '--allow-empty', '-m', 'Retry')
      const heads = (head: string) => ({ heads: [{ repository: repositoryOf, head }] })
      const merge = yield* card(projectId, threadId, task, 'merge_here', heads(git(row?.path ?? '', 'rev-parse', 'HEAD').trim()))
      yield* actions.answer(merge, true, personId)
      assert.deepInclude(yield* stateOf(merge), { state: 'done' })
      const seen = git(root, 'rev-parse', 'main').trim()
      const before = git(remote, 'rev-parse', 'main').trim()

      // The person's own commit since: the card never showed it.
      git(root, 'commit', '-q', '--allow-empty', '-m', 'Own')
      const moved = yield* card(projectId, threadId, task, 'push_here', heads(seen))
      const unnamed = yield* card(projectId, threadId, task, 'push_here')
      for (const itemId of [moved, unnamed]) {
        yield* actions.answer(itemId, true, personId)
        assert.deepInclude(yield* stateOf(itemId), { state: 'moot', said: pushMoved(task.slug) })
      }
      assert.strictEqual(git(remote, 'rev-parse', 'main').trim(), before)

      const now = git(root, 'rev-parse', 'main').trim()
      const shown = yield* card(projectId, threadId, task, 'push_here', heads(now))
      yield* actions.answer(shown, true, personId)
      assert.deepInclude(yield* stateOf(shown), { state: 'done' })
      assert.strictEqual(git(remote, 'rev-parse', 'main').trim(), now)
    }).pipe(Effect.provide(runtime())),
  )
})

describe('what an agent is told when a merge or push doesn’t go', () => {
  it('says each reason a branch can’t merge here, and each a push is refused', () => {
    const merge = (why: CantMerge['why'], more: Partial<{ into: string; files: ReadonlyArray<string>; change: string }> = {}) =>
      cantMerge('fix-it', new CantMerge({ taskId: 't', why, detail: 'the checkout', ...more }))
    assert.match(merge('pull_request'), /merge_pull_request merges it/)
    assert.strictEqual(merge('settled'), 'fix-it is settled already.')
    assert.match(merge('changed'), /isn’t at the head you read/)
    assert.strictEqual(
      merge('conflicts', { into: 'main', files: ['a.ts', 'b.ts'] }),
      'fix-it conflicts with main (a.ts, b.ts). Its lead can resolve it: tell the person.',
    )
    assert.match(merge('resolving'), /^fix-it conflicts with its default branch, and its lead is resolving it/)
    assert.match(merge('busy', { files: [] }), /^its default branch is checked out in the checkout with changes in the way\./)
    assert.match(merge('untracked', { files: ['x'] }), /changes in the way \(x\)/)
    assert.match(merge('submodule'), /^A submodule the merge moves/)
    assert.strictEqual(merge('unreadable'), 'Althar couldn’t read a checkout: the checkout')
    assert.match(merge('moved'), /moved while it merged: nothing was merged/)
    assert.strictEqual(merge('missing'), 'fix-it has no the checkout here to merge into.')
    assert.strictEqual(merge('nothing', { into: 'main' }), 'fix-it has nothing to merge: its work is already in main.')
    assert.match(merge('astray', { into: 'main', change: 'PR #2' }), /^PR #2 goes into the checkout on its host, not main/)
    assert.match(merge('astray'), /^Its pull request goes into the checkout on its host, not its default branch/)

    assert.match(
      pushRefused(new PushRefused({ taskId: 't', why: 'behind', remote: 'origin/main' })),
      /^origin\/main has commits this Mac doesn’t/,
    )
    assert.strictEqual(
      pushRefused(new PushRefused({ taskId: 't', why: 'refused', remote: 'origin/main', said: 'hook said no' })),
      'origin/main didn’t take the push (refused): hook said no. Nothing is forced.',
    )
    assert.strictEqual(
      pushRefused(new PushRefused({ taskId: 't', why: 'denied', remote: 'origin/main' })),
      'origin/main didn’t take the push (denied). Nothing is forced.',
    )
  })

  it('quotes the person in one line, cut short past 140 characters', () => {
    assert.strictEqual(quoted('  stop\n the   task '), '“stop the task”')
    const long = quoted('a'.repeat(200))
    assert.strictEqual(long.length, 142)
    assert.isTrue(long.endsWith('…”'))
  })
})
