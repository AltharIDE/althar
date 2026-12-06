import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { chmodSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { AutomationDefinition } from '@althar/contracts'
import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { identify, removeTree } from '@althar/testing'
import { holds } from '@althar/provider-adapters/testing'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Clock, Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { AutomationRefused, Automations } from '../../../src/workflow/tasks/automations'
import { Changes } from '../../../src/workflow/changes/changes'
import type { AutomationOptions } from '../../../src/store/instance/config'
import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Runs } from '../../../src/workflow/runs/runs'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import * as Runtime from '../../../src/runtime'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, fakeConnectors, HOST, hosted, repository, runtime, until, withWork } from '../../support/support'

/*
 * The lead's pull request tools at their refusals and rarer answers (change_lead's and the automations' own edges follow
 * below): which commit a check is read on, what a rerun says of a pull request that is closed or whose checks still run,
 * what a push says when nothing is committed, and what the card is told when the checks aren't failing.
 */

const runtimeWith = (github: FakeService, listenEvery = Duration.hours(1)) =>
  Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { connectors: fakeConnectors({ github }), listenEvery })))

const tipOf = (bare: string) => () => {
  try {
    return execFileSync('git', ['rev-parse', 'althar/add-a-retry'], { cwd: bare }).toString().trim()
  } catch {
    return null
  }
}

const commit = (worktree: string, file: string) => {
  writeFileSync(join(worktree, file), `${file}\n`)
  execFileSync('git', ['add', '-A'], { cwd: worktree })
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', 'commit', '-qm', `Add ${file}`], { cwd: worktree })
}

const withPullRequest = (working: string, opened = false) =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const projects = yield* Projects
    const coordinator = yield* Coordinator
    const queries = yield* Queries
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const threadId = yield* coordinator.thread(project.projectId)
    const body = 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]'
    yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
    const cards = Effect.map(queries.coordinator(project.projectId), (snapshot) =>
      snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : [])),
    )
    const [ready] = yield* until(cards, (all) => (opened || all[0]?.phase === 'ready') && all[0]?.change != null)
    const taskId = ready?.taskId ?? ''
    const lead: ToolAccess = {
      role: 'lead',
      projectId: project.projectId as ProjectId,
      threadId: ready?.threadId ?? '',
      sessionId: 'none',
      taskId,
    }
    const sql = yield* SqlClient.SqlClient
    const [workspace] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${taskId}`
    return { lead, worktree: workspace?.path ?? '', taskId }
  })

const setup = (checks: () => Parameters<FakeService['setChecks']>[1], product: 'github' | 'gitlab' | 'bitbucket_cloud' = 'github') => {
  const { working, bare } = hosted()
  const github = makeFakeService({ product, pushUrl: () => bare, headOf: tipOf(bare), checksFor: checks })
  github.addRepository(['meridian', 'api'])
  return { working, bare, github }
}

describe('read_check_log and read_checks on a task’s pull request', () => {
  it.live('say a merge-queue build is none where there is no queue, and refuse a name that two checks share', () => {
    const { working, github } = setup(() => [
      { name: 'Test', state: 'failed', log: 'one' },
      { name: 'test', state: 'passed', log: 'two' },
      { name: 'lint', state: 'passed', log: 'three' },
    ])
    return Effect.gen(function* () {
      const { lead } = yield* withPullRequest(working, true)
      assert.strictEqual(yield* callTool(lead, 'read_check_log', { check: 'lint', queue: true }), 'PR #1 has no merge-queue build to read.')
      assert.strictEqual(
        yield* callTool(lead, 'read_check_log', { check: 'test' }),
        'That check name is ambiguous. Use its unique id from read_checks.',
      )
      assert.strictEqual(
        yield* callTool(lead, 'read_check_log', { check: 'nope' }),
        'PR #1 has no check called "nope". Its checks: Test, test, lint.',
      )
      assert.include(yield* callTool(lead, 'read_check_log', { check: 'lint' }), "Lines 1 to 1 of 1 of lint's log on PR #1")
      assert.include(yield* callTool(lead, 'read_check_log', { check: 'lint', from_line: 1 }), 'three')
      const refused = yield* callTool(lead, 'read_check_log', { check: 5 })
      assert.include(refused, "Althar couldn't read that")
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('refuse naming both a queue and a ref, read where no queue build is, and read the head or a named ref otherwise', () => {
    const { working, github } = setup(() => [{ name: 'lint', state: 'passed', log: 'ok' }])
    return Effect.gen(function* () {
      const { lead } = yield* withPullRequest(working)
      assert.strictEqual(yield* callTool(lead, 'read_checks', { queue: true, ref: 'main' }), 'Choose queue or ref, not both.')
      assert.strictEqual(yield* callTool(lead, 'read_checks', { queue: true }), 'PR #1 has no merge-queue build to read.')
      assert.strictEqual(
        yield* callTool(lead, 'read_checks', { pull_request: 'web#3' }),
        "This task's pull requests are api#1. Name one of those.",
      )
      assert.include(yield* callTool(lead, 'read_checks', {}), 'lint')
      assert.include(yield* callTool(lead, 'read_checks', { ref: 'main' }), 'Checks on main')
      assert.include(yield* callTool(lead, 'read_checks', { check: 'lint', tail: 1 }), 'ok')
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('rerun_check on a pull request that has ended or still runs', () => {
  it.live('say a merged pull request’s checks don’t run again, and that running checks leave nothing to run', () => {
    let checks: Parameters<FakeService['setChecks']>[1] = [
      { name: 'build', state: 'running' },
      { name: 'queue', state: 'queued' },
      { name: 'lint', state: 'passed' },
    ]
    const { working, github } = setup(() => checks)
    return Effect.gen(function* () {
      const { lead } = yield* withPullRequest(working, true)
      assert.strictEqual(
        yield* callTool(lead, 'rerun_check', {}),
        "None of PR #1's checks failed, and some still run, so there's nothing to run again. Name one with check to run it again all the same.",
      )
      assert.strictEqual(
        yield* callTool(lead, 'rerun_check', { check: 'queue' }),
        "queue on PR #1 is still waiting to run, so there's nothing to run again yet.",
      )
      assert.strictEqual(
        yield* callTool(lead, 'rerun_check', { check: ' ' }),
        "None of PR #1's checks failed, and some still run, so there's nothing to run again. Name one with check to run it again all the same.",
      )
      checks = []
      assert.strictEqual(yield* callTool(lead, 'rerun_check', { check: 'build' }), 'PR #1 has no check called "build". Its checks: none.')
      github.mergeByHand(1)
      assert.strictEqual(yield* callTool(lead, 'rerun_check', {}), "PR #1 is merged, so its checks don't run again.")
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('a task’s pull request on another host', () => {
  for (const product of ['gitlab', 'bitbucket_cloud'] as const)
    it.live(`says on ${product} which checks can't be run again from Althar, and where a branch is read`, () => {
      const { working, github } = setup(
        () => [
          { name: 'pipeline', state: 'failed', url: 'https://ci.example/1', rerun: false },
          { name: 'quiet', state: 'failed', rerun: false },
        ],
        product,
      )
      return Effect.gen(function* () {
        const { lead, worktree } = yield* withPullRequest(working, true)
        const again = yield* callTool(lead, 'rerun_check', {})
        // Each host's own reason, as its adapter says it: a Bitbucket pipeline does run again, a check that isn't one doesn't.
        const why =
          product === 'gitlab'
            ? "only a pipeline's job runs again from Althar, and it isn't one"
            : 'only a Bitbucket pipeline runs again from Althar, and it isn’t one'
        assert.include(again, `pipeline can't be run again here: ${why}. The person can run it again from its page: https://ci.example/1`)
        assert.include(again, `quiet can't be run again here: ${why}. Ask the person to run it again where it ran.`)
        const branch = yield* callTool(lead, 'read_checks', { ref: 'main' })
        if (product === 'gitlab') assert.isString(branch)
        else assert.include(branch, 'Checks on main')
        assert.isString(yield* callTool(lead, 'read_checks', { ref: 'nowhere' }))
        assert.isString(yield* callTool(lead, 'read_default_branch_checks', {}))
        yield* Effect.promise(() => removeTree(worktree))
        assert.isString(yield* callTool(lead, 'read_default_branch_checks', {}))
        assert.isString(yield* callTool(lead, 'read_checks', { ref: 'main' }))
      }).pipe(Effect.provide(runtimeWith(github)))
    })
})

describe('hand_checks_to_person', () => {
  it.live('wants a reason, strips code marks from it, and says the checks must be failing now', () => {
    const { working, github } = setup(() => [{ name: 'lint', state: 'passed' }])
    return Effect.gen(function* () {
      const { lead } = yield* withPullRequest(working)
      assert.strictEqual(
        yield* callTool(lead, 'hand_checks_to_person', { why: ' ` ` ' }),
        'Say why in why: one short line the person reads on the card.',
      )
      assert.strictEqual(
        yield* callTool(lead, 'hand_checks_to_person', { why: 'Fails on `main` too', fix: 'Decide `which`.' }),
        "The checks on PR #1 aren't failing now, so there's nothing to bring to the person.",
      )
      assert.strictEqual(
        yield* callTool(lead, 'hand_checks_to_person', { why: 'x', pull_request: 'web#3' }),
        "This task's pull requests are api#1. Name one of those.",
      )
      assert.include(yield* callTool(lead, 'hand_checks_to_person', { why: 5 }), "Althar couldn't read that")
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('brings failing checks to the person with the reason and what would fix them, in plain words', () => {
    const { working, github } = setup(() => [{ name: 'test', state: 'failed', log: 'FAIL' }])
    return Effect.gen(function* () {
      const { lead, taskId } = yield* withPullRequest(working, true)
      yield* until((yield* Changes).ofTask(taskId), (all) => all[0]?.checks?.outcome === 'failed')
      const said = yield* callTool(lead, 'hand_checks_to_person', { why: 'Fails on `main` too.', fix: 'Fix `main` first' })
      assert.strictEqual(
        said,
        'The person sees it on the task\'s card: "Fails on main too. Fix main first" Leave the branch as it is for these checks: they\'ll tell you what to do.',
      )
      const plain = yield* callTool(lead, 'hand_checks_to_person', { why: 'Times out' })
      assert.include(plain, '"Times out"')
    }).pipe(Effect.provide(runtimeWith(github, Duration.millis(100))))
  })
})

describe('edit_pull_request, reply_on_pull_request and push_to_pull_request at their refusals', () => {
  it.live('name the task’s own pull request where another is named that isn’t its, and refuse an unreadable input', () => {
    const { working, github } = setup(() => [])
    return Effect.gen(function* () {
      const { lead } = yield* withPullRequest(working)
      assert.strictEqual(
        yield* callTool(lead, 'edit_pull_request', { title: 'New', pull_request: 'web#3' }),
        "This task's pull request is PR #1. Leave pull_request out for it, or name another of the project's by its link or number.",
      )
      assert.include(yield* callTool(lead, 'edit_pull_request', { title: 4 }), "Althar couldn't read that")
      assert.include(yield* callTool(lead, 'reply_on_pull_request', { body: 4 }), "Althar couldn't read that")
      assert.include(yield* callTool(lead, 'push_to_pull_request', { pull_request: [] }), "Althar couldn't read that")
      assert.strictEqual(
        yield* callTool(lead, 'push_to_pull_request', { pull_request: 'web#3' }),
        "This task's pull request is PR #1. Leave pull_request out, or name it so.",
      )
      // A pull request of the project's that isn't the task's goes the way the coordinator's tools take it.
      assert.isString(yield* callTool(lead, 'edit_pull_request', { title: 'New', pull_request: '77' }))
      assert.isString(yield* callTool(lead, 'reply_on_pull_request', { body: 'Hi', pull_request: '#77' }))
      assert.isString(yield* callTool(lead, 'edit_pull_request', { title: 'Same', pull_request: 'api#1' }))
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('say nothing new is there to push, and what isn’t committed yet', () => {
    const { working, github } = setup(() => [])
    return Effect.gen(function* () {
      const { lead, worktree } = yield* withPullRequest(working)
      assert.match(yield* callTool(lead, 'push_to_pull_request', {}), /^PR #1 already has every commit on the branch/)
      writeFileSync(join(worktree, 'loose.txt'), 'loose\n')
      assert.match(
        yield* callTool(lead, 'push_to_pull_request', { pull_request: '1' }),
        /nothing new to push\. What you changed isn't committed yet \(loose\.txt\): commit it, then ask again\.$/,
      )
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('ask the person once for commits, and ask again for more', () => {
    const { working, bare, github } = setup(() => [])
    return Effect.gen(function* () {
      const { lead, worktree } = yield* withPullRequest(working, true)
      yield* Effect.sleep('1100 millis')
      commit(worktree, 'first.txt')
      writeFileSync(join(worktree, 'loose2.txt'), 'loose\n')
      const asked = yield* callTool(lead, 'push_to_pull_request', {})
      assert.match(asked, /^Pushed 1 commit to PR #1: this project pushes what you commit by itself\./)
      assert.include(asked, "Not included, since they aren't committed: loose2.txt.")
      // The remote turns pushes down: the person is asked, with why, once, and again for what comes after.
      const hook = join(bare, 'hooks', 'pre-receive')
      writeFileSync(hook, '#!/bin/sh\nexit 1\n')
      chmodSync(hook, 0o755)
      yield* Effect.sleep('1100 millis')
      commit(worktree, 'again.txt')
      const declined = yield* callTool(lead, 'push_to_pull_request', {})
      assert.match(declined, /^Asked the person to push 1 commit to PR #1\./)
      assert.match(yield* callTool(lead, 'push_to_pull_request', {}), /^Already asked the person to push 1 commit to PR #1/)
      yield* Effect.sleep('1100 millis')
      commit(worktree, 'second.txt')
      assert.match(yield* callTool(lead, 'push_to_pull_request', {}), /^Asked the person to push 2 commits to PR #1\./)
      // Closed on the host, it has nothing to push to.
      github.mergeByHand(1)
      assert.match(yield* callTool(lead, 'push_to_pull_request', {}), /^PR #1 is merged, so there's nothing to push to\./)
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

/* ---- The plan changes a task's run takes: how it ends, who leads and who reviews ---- */

const planned = (working: string) => {
  identify(working, 'Fake', 'fake@althar.test')
  return working
}

const withHeldLead = (working: string, github: FakeService, slow: ReturnType<typeof holds>) =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const projects = yield* Projects
    const coordinator = yield* Coordinator
    const queries = yield* Queries
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: planned(working) })
    const threadId = yield* coordinator.thread(project.projectId)
    const body = `Add a retry. [coordinator:plan] ${withWork('[lead:slowly] [lead:finish] [lead:edit] [review:pass]', true)}`
    yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
    const [card] = yield* until(
      Effect.map(queries.coordinator(project.projectId), (snapshot) =>
        snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : [])),
      ),
      (all) => all[0]?.phase === 'running',
    )
    return { projectId: project.projectId as ProjectId, taskId: card?.taskId ?? '', threadId: card?.threadId ?? '', github, slow }
  })

const planParameters = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [plan] = yield* sql<{ parameters: string }>`
      SELECT parameters FROM task_plans WHERE task_id = ${taskId} AND state IN ('proposed', 'accepted') ORDER BY proposed_at DESC LIMIT 1`
    return JSON.parse(plan?.parameters ?? '{}') as Record<string, unknown> & {
      steps: ReadonlyArray<{ key: string; agentId: string; model: string | null; skipped: boolean }>
    }
  })

const withGithub = (working: string, bare: string) => {
  const github = makeFakeService({ pushUrl: () => bare })
  github.addRepository(['meridian', 'api'])
  return github
}

const lasting = (github: FakeService, slow: ReturnType<typeof holds>) =>
  Queries.layer.pipe(
    Layer.provideMerge(runtime(':memory:', { holds: slow }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) })),
  )

describe('how a task ends, changed at any time', () => {
  it.live('keeps a pull request as it is when the task steps back to its branch, and reads it whole when it steps forward again', () => {
    const { working, bare } = hosted()
    const github = withGithub(working, bare)
    const slow = holds()
    return Effect.gen(function* () {
      const task = yield* withHeldLead(working, github, slow)
      const instance = yield* Instance
      const runs = yield* Runs
      const reshape = (input: Omit<Parameters<Runs['Service']['reshape']>[0], 'taskId' | 'actorId'>) =>
        runs.reshape({ taskId: task.taskId, actorId: instance.personId, ...input })
      const before = yield* planParameters(task.taskId)
      // Nothing asked: nothing changed, and how it ended is said.
      assert.deepStrictEqual(yield* reshape({}), { was: 'draft' })
      assert.deepStrictEqual(yield* reshape({ end: 'draft' }), { was: 'draft' })
      assert.deepStrictEqual(yield* reshape({ end: 'draft', chosen: false }), { was: 'draft' })
      // Staying here: its pull request is kept as it is, and what ships is marked as staying.
      assert.deepStrictEqual(yield* reshape({ end: 'here', chosen: true }), { was: 'draft' })
      const here = yield* planParameters(task.taskId)
      assert.deepInclude(here, { here: true, keptOpen: true, endChosen: true })
      assert.isFalse('end' in here && here.end !== null)
      // A change of its size alone leaves the ending and the mark.
      assert.deepStrictEqual(yield* reshape({ smallChange: true }), { was: 'here' })
      assert.deepInclude(yield* planParameters(task.taskId), { here: true, keptOpen: true, smallChange: true })
      // Back in a pull request: its next review reads the whole change, from where it was marked.
      assert.deepStrictEqual(yield* reshape({ end: 'ready' }), { was: 'here' })
      const again = yield* planParameters(task.taskId)
      assert.deepInclude(again, { end: 'ready' })
      assert.isString(again.reviewsFrom)
      assert.isUndefined(again.here)
      // Onto its branch with the ending left as the person's choice, then on a branch of its own.
      assert.deepStrictEqual(yield* reshape({ end: 'none', chosen: false }), { was: 'ready' })
      assert.deepInclude(yield* planParameters(task.taskId), { end: 'none', keptOpen: true })
      assert.isUndefined((yield* planParameters(task.taskId)).endChosen)
      assert.deepStrictEqual(yield* reshape({ end: 'none', chosen: true }), { was: 'none' })
      assert.deepInclude(yield* planParameters(task.taskId), { endChosen: true })
      assert.isDefined(before.steps)
      slow.open('[lead:slowly]')
    }).pipe(Effect.provide(lasting(github, slow)))
  })

  it.live('puts a reviewer after the merge on the plan, and takes it off with null, and refuses a task gone or abandoned', () => {
    const { working, bare } = hosted()
    const github = withGithub(working, bare)
    const slow = holds()
    return Effect.gen(function* () {
      const task = yield* withHeldLead(working, github, slow)
      const instance = yield* Instance
      const runs = yield* Runs
      const refusal = (taskId: string) =>
        Effect.map(Effect.flip(runs.reshape({ taskId, end: 'none', actorId: instance.personId })), (error) => ({
          tag: (error as { _tag?: string })._tag,
          why: (error as { why?: string }).why,
        }))
      assert.deepStrictEqual(yield* refusal('task_missing'), { tag: 'NotFound', why: undefined })
      yield* runs.reshape({
        taskId: task.taskId,
        afterMerge: { key: 'review', agentId: 'codex', model: null, skipped: false },
        actorId: instance.personId,
      })
      const fast = yield* planParameters(task.taskId)
      assert.deepInclude(fast, { reviewAfterMerge: true, smallChange: false })
      assert.deepStrictEqual(
        fast.steps.filter((step) => step.key === 'review').map((step) => [step.agentId, step.skipped]),
        [['codex', true]],
      )
      // Asked for again alongside a size, then taken back before it ships.
      yield* runs.reshape({ taskId: task.taskId, afterMerge: null, smallChange: true, actorId: instance.personId })
      const back = yield* planParameters(task.taskId)
      assert.deepInclude(back, { smallChange: true })
      assert.isUndefined(back.reviewAfterMerge)
      yield* runs.reshape({ taskId: task.taskId, afterMerge: null, actorId: instance.personId })
      yield* (yield* Tasks).abandon({ envelope: yield* Runtime.envelope('task.abandon', { taskId: task.taskId }), taskId: task.taskId })
      assert.deepStrictEqual(yield* refusal(task.taskId), { tag: 'TaskRefused', why: 'abandoned' })
      slow.open('[lead:slowly]')
    }).pipe(Effect.provide(lasting(github, slow)))
  })
})

describe('the team of a task, changed while its lead works', () => {
  const step = (key: 'implement' | 'review', agentId: string, model: string | null = null, skipped = false, effort?: string) => ({
    key,
    agentId,
    model,
    ...(effort === undefined ? {} : { effort }),
    skipped,
  })

  it.live('changes the lead’s model alone, adds a review and takes it off, and changes the model of a review it has', () => {
    const { working, bare } = hosted()
    const github = withGithub(working, bare)
    const slow = holds()
    return Effect.gen(function* () {
      const task = yield* withHeldLead(working, github, slow)
      const instance = yield* Instance
      const runs = yield* Runs
      const team = (steps: ReadonlyArray<ReturnType<typeof step>>, atShip?: boolean) =>
        runs.changeTeam({ taskId: task.taskId, steps, actorId: instance.personId, ...(atShip === undefined ? {} : { atShip }) })
      assert.deepStrictEqual(yield* team([step('implement', 'claude-code')]), {})
      assert.deepStrictEqual(yield* team([step('implement', 'claude-code', null)]), {})
      const unknown = yield* Effect.flip(runs.changeTeam({ taskId: 'task_nope', steps: [], actorId: instance.personId }))
      assert.strictEqual((unknown as { _tag?: string })._tag, 'NotFound')
      const effort = yield* team([step('implement', 'claude-code', null, false, 'high')])
      assert.strictEqual(effort.lead?.step.effort, 'high')
      assert.isUndefined(effort.review)
      const first = yield* planParameters(task.taskId)
      const reviewing = first.steps.find((one) => one.key === 'review')
      // The review taken off, then a review of another model put on, then the same one again.
      if (reviewing !== undefined && !reviewing.skipped) {
        const off = yield* team([step('implement', 'claude-code'), step('review', reviewing.agentId, reviewing.model, true)])
        assert.isNull(off.review?.step)
      }
      const on = yield* team([step('implement', 'claude-code'), step('review', 'codex', 'large')], true)
      assert.strictEqual(on.review?.step?.agentId, 'codex')
      assert.strictEqual(on.review?.when, 'now')
      const same = yield* team([step('implement', 'claude-code'), step('review', 'codex', 'large')])
      assert.deepStrictEqual(same, {})
      const other = yield* team([step('review', 'codex', 'small')])
      assert.strictEqual(other.review?.step?.model, 'small')
      slow.open('[lead:slowly]')
    }).pipe(Effect.provide(lasting(github, slow)))
  })

  it.live('refuses a task abandoned or without a lead, and declines an offered review once', () => {
    const { working, bare } = hosted()
    const github = withGithub(working, bare)
    const slow = holds()
    return Effect.gen(function* () {
      const task = yield* withHeldLead(working, github, slow)
      const instance = yield* Instance
      const runs = yield* Runs
      const sql = yield* SqlClient.SqlClient
      const events = () =>
        sql<{ one: number }>`
          SELECT 1 AS one FROM record_events WHERE aggregate_id = ${task.taskId} AND type = 'task.review_offer_declined'`
      assert.lengthOf(yield* events(), 0)
      yield* runs.declineReview(task.taskId, instance.personId)
      yield* runs.declineReview(task.taskId, instance.personId)
      assert.lengthOf(yield* events(), 1)
      const missing = yield* Effect.flip(runs.declineReview('task_nope', instance.personId))
      assert.strictEqual((missing as { _tag?: string })._tag, 'NotFound')
      assert.strictEqual(yield* runs.reviewerChange(task.taskId), 'now')
      yield* sql`UPDATE task_plans SET state = 'replaced' WHERE task_id = ${task.taskId}`
      const none = yield* Effect.flip(runs.changeTeam({ taskId: task.taskId, steps: [], actorId: instance.personId }))
      assert.deepInclude(none, { _tag: 'TaskRefused', why: 'no_lead' })
      const noPlan = yield* Effect.flip(runs.reshape({ taskId: task.taskId, end: 'none', actorId: instance.personId }))
      assert.deepInclude(noPlan, { _tag: 'TaskRefused', why: 'no_lead' })
      yield* sql`UPDATE task_plans SET state = 'accepted' WHERE task_id = ${task.taskId}`
      yield* (yield* Tasks).abandon({ envelope: yield* Runtime.envelope('task.abandon', { taskId: task.taskId }), taskId: task.taskId })
      const gone = yield* Effect.flip(runs.changeTeam({ taskId: task.taskId, steps: [], actorId: instance.personId }))
      assert.deepInclude(gone, { _tag: 'TaskRefused', why: 'abandoned' })
      slow.open('[lead:slowly]')
    }).pipe(Effect.provide(lasting(github, slow)))
  })

  it.live('makes a change to a run under way, with its review and ending, and says whether one was under way', () => {
    const { working, bare } = hosted()
    const github = withGithub(working, bare)
    const slow = holds()
    return Effect.gen(function* () {
      const task = yield* withHeldLead(working, github, slow)
      const instance = yield* Instance
      const runs = yield* Runs
      const sql = yield* SqlClient.SqlClient
      const review = { key: 'review' as const, agentId: 'codex', model: null, skipped: false }
      assert.isTrue(yield* runs.makeChange(task.taskId, review, 'ready', instance.personId))
      assert.deepInclude(yield* planParameters(task.taskId), { end: 'ready' })
      assert.isTrue(yield* runs.makeChange(task.taskId, null, null, instance.personId))
      assert.isUndefined((yield* planParameters(task.taskId)).steps.find((one) => one.key === 'review'))
      const graphs = yield* sql<{ cause: string }>`SELECT cause FROM execution_graph_revisions WHERE cause = 'patch'`
      assert.isAbove(graphs.length, 0)
      // None under way once its runs have ended.
      slow.open('[lead:slowly]')
      yield* until(
        sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${task.taskId}`,
        (rows) => rows.length > 0 && rows.every((row) => row.state !== 'running' && row.state !== 'suspended'),
      )
      assert.isFalse(yield* runs.makeChange(task.taskId, null, 'none', instance.personId))
    }).pipe(Effect.provide(lasting(github, slow)))
  })
})

/* ---- Automations: a run's end read from its task, a run left starting, and the cards that ask ---- */

const LONDON = 'Europe/London'

const clockAt = (iso: string) => {
  let ahead = Date.parse(iso) - Date.now()
  const now = () => Date.now() + ahead
  const layer = Layer.effect(
    Clock.Clock,
    Clock.clockWith((live) =>
      Effect.succeed<Clock.Clock>({
        currentTimeMillisUnsafe: now,
        currentTimeMillis: Effect.sync(now),
        currentTimeNanosUnsafe: () => BigInt(now()) * 1_000_000n,
        currentTimeNanos: Effect.sync(() => BigInt(now()) * 1_000_000n),
        monotonicTimeNanosUnsafe: () => live.monotonicTimeNanosUnsafe(),
        monotonicTimeNanos: live.monotonicTimeNanos,
        sleep: (duration) => live.sleep(duration),
      }),
    ),
  )
  const options: AutomationOptions = { zone: () => LONDON, tick: Duration.millis(100), settle: Duration.zero, stagger: false }
  return {
    now,
    options,
    set: (to: string) => void (ahead = Date.parse(to) - Date.now()),
    on: <A, E, R>(layered: Layer.Layer<A, E, R>) => layered.pipe(Layer.provideMerge(layer)),
  }
}

/** Release notes every weekday at 9:00, by a lead that never reports, so its run goes on until the test ends it. */
const GOING: AutomationDefinition = {
  name: 'Release notes',
  prompt: 'Write release notes from what merged this week.',
  schedule: { every: 'week', days: [1, 2, 3, 4, 5], at: '09:00' },
  zone: LONDON,
  lead: { agentId: 'codex', model: null },
  work: { kind: 'task', review: null, end: null },
  allowEverything: true,
  minutes: 45,
  late: 'once',
}

const openedHere = Effect.gen(function* () {
  const projects = yield* Projects
  const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  return project.projectId as ProjectId
})

const occurrencesOf = (automationId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ cause: string; slot: string; state: string; reason: string | null; taskId: string | null }>`
      SELECT cause, slot, state, reason, task_id FROM automation_occurrences WHERE automation_id = ${automationId} ORDER BY fired_at, rowid`
  })

describe('a run of an automation that its task ends', () => {
  it.live('says its task failed, was stopped or was abandoned, and made something where it succeeded', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* openedHere
      const automationId = yield* automations.make({ projectId, definition: GOING, on: true, actorId: instance.personId })
      const next = (count: number) =>
        Effect.gen(function* () {
          yield* automations.runNow(automationId, instance.personId)
          const rows = yield* until(occurrencesOf(automationId), (all) => all.length === count && all[count - 1]?.state === 'running')
          return rows[count - 1]?.taskId ?? ''
        })
      const ended = (count: number, state: string) =>
        until(occurrencesOf(automationId), (all) => all.length === count && all[count - 1]?.state === state)
      const first = yield* next(1)
      yield* sql`UPDATE runs SET state = 'failed' WHERE task_id = ${first}`
      assert.strictEqual((yield* ended(1, 'failed'))[0]?.reason, 'Its task failed.')
      const second = yield* next(2)
      yield* sql`UPDATE runs SET state = 'cancelled' WHERE task_id = ${second}`
      assert.strictEqual((yield* ended(2, 'failed'))[1]?.reason, 'Its task was stopped.')
      const third = yield* next(3)
      yield* sql`UPDATE runs SET state = 'succeeded' WHERE task_id = ${third}`
      assert.strictEqual((yield* ended(3, 'made'))[2]?.reason, null)
      const fourth = yield* next(4)
      yield* (yield* Tasks).abandon({ envelope: yield* Runtime.envelope('task.abandon', { taskId: fourth }), taskId: fourth })
      assert.strictEqual((yield* ended(4, 'failed'))[3]?.reason, 'Its task was abandoned.')
      // Two failures and a success between: not paused by them.
      assert.strictEqual((yield* automations.read(automationId)).state, 'on')
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })
})

/** A run Althar was closed during: its occurrence says it runs, its task was made as a draft, and nothing planned it. */
const leftDrafted = (automationId: string, projectId: ProjectId, occurrenceId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`INSERT INTO automation_occurrences ${sql.insert({
      id: occurrenceId,
      projectId,
      automationId,
      definition: 1,
      cause: 'now',
      slot: `now:${occurrenceId}`,
      state: 'starting',
      dueAt: '2026-10-21T08:00:00.000Z',
      firedAt: '2026-10-21T08:00:01.000Z',
    })}`
    const projects = yield* Projects
    const created = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', { occurrence: occurrenceId }),
      projectId,
      title: 'Release notes',
      description: 'A run.',
      draft: true,
      request: 'Write release notes.',
      plain: true,
      occurrence: occurrenceId,
    })
    return created.taskId
  })

const OCCURRENCE = `occ_${'0'.repeat(31)}1`

describe('a run whose task Althar left a draft', () => {
  it.live('starts its plan where its agent can take it, and on another plan where only another can', () => {
    const clock = clockAt('2026-10-21T10:00:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* openedHere
      const automationId = yield* automations.make({ projectId, definition: GOING, actorId: instance.personId })
      const taskId = yield* leftDrafted(automationId, projectId, OCCURRENCE)
      // Its agent is signed out, so the plan it was given is one of another's; the occurrence says so once.
      const [made] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'running' && rows[0]?.reason !== null)
      assert.match(made?.reason ?? '', /^Fake codex is signed out, so its lead ran on Fake /)
      const [plan] = yield* until(
        sql<{ state: string }>`SELECT state FROM task_plans WHERE task_id = ${taskId}`,
        (plans) => plans.length > 0,
      )
      assert.isString(plan?.state)
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options, signedOut: ['codex'] }))))
  })

  it.live('stops its task and skips the run where no agent could take it, and plans it where its automation is gone', () => {
    const clock = clockAt('2026-10-21T10:00:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* openedHere
      const automationId = yield* automations.make({ projectId, definition: GOING, actorId: instance.personId })
      const taskId = yield* leftDrafted(automationId, projectId, OCCURRENCE)
      const [skipped] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'skipped')
      assert.match(skipped?.reason ?? '', /signed out/)
      const [task] = yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${taskId}`
      assert.isString(task?.state)
    }).pipe(
      Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options, signedOut: ['claude-code', 'codex', 'opencode'] }))),
    )
  })

  it.live('plans it as it was defined where nothing stops it, and where its automation was deleted meanwhile', () => {
    const clock = clockAt('2026-10-21T10:00:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* openedHere
      const automationId = yield* automations.make({ projectId, definition: GOING, actorId: instance.personId })
      const taskId = yield* leftDrafted(automationId, projectId, OCCURRENCE)
      const plans = sql<{ state: string }>`SELECT state FROM task_plans WHERE task_id = ${taskId}`
      yield* until(plans, (rows) => rows.length > 0)
      // A second, whose automation is deleted by the time the clock looks: its definition still plans it.
      const gone = yield* automations.make({ projectId, definition: GOING, actorId: instance.personId })
      const other = yield* leftDrafted(gone, projectId, `occ_${'0'.repeat(31)}2`)
      yield* automations.remove(gone, instance.personId)
      yield* until(sql<{ state: string }>`SELECT state FROM task_plans WHERE task_id = ${other}`, (rows) => rows.length > 0)
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })
})

describe('a run Althar was closed while starting', () => {
  const left = (automationId: string, projectId: string, slot: string, id: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* sql`INSERT INTO automation_occurrences ${sql.insert({
        id,
        projectId,
        automationId,
        definition: 1,
        cause: 'schedule',
        slot,
        state: 'starting',
        dueAt: '2026-10-21T08:00:00.000Z',
        firedAt: '2026-10-21T08:00:01.000Z',
      })}`
    })

  const twice = (signedOut: ReadonlyArray<string>) => {
    const clock = clockAt('2026-10-21T10:00:00Z')
    const database = join(mkdtempSync(join(tmpdir(), 'althar-automations-')), 'althar.sqlite')
    return Effect.gen(function* () {
      const made = yield* Effect.gen(function* () {
        const automations = yield* Automations
        const instance = yield* Instance
        const projectId = yield* openedHere
        const on = yield* automations.make({ projectId, definition: GOING, on: true, actorId: instance.personId })
        yield* left(on, projectId, '2026-10-21T09:00', OCCURRENCE)
        return on
      }).pipe(Effect.provide(clock.on(runtime(database, {}, { automations: clock.options }))))
      return yield* Effect.gen(function* () {
        return yield* until(occurrencesOf(made), (rows) => rows[0]?.state !== 'starting' && rows[0]?.state !== undefined)
      }).pipe(Effect.provide(clock.on(runtime(database, {}, { automations: clock.options, signedOut }))))
    })
  }

  it.live('starts on another plan where its agent is signed out', () =>
    Effect.gen(function* () {
      const [row] = yield* twice(['codex'])
      assert.match(row?.reason ?? '', /^Fake codex is signed out, so its lead ran on Fake /)
    }),
  )

  it.live('is skipped, with why, where no agent is signed in', () =>
    Effect.gen(function* () {
      const [row] = yield* twice(['claude-code', 'codex', 'opencode'])
      assert.deepInclude(row, { state: 'skipped' })
      assert.match(row?.reason ?? '', /signed out/)
    }),
  )
})

describe('the cards an automation keeps in the coordinator’s thread', () => {
  it.live('shows what changed and puts it back, answers an ask once, and ignores a card that is gone or asks nothing', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* openedHere
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const automationId = yield* automations.propose({ projectId, threadId, definition: GOING, actorId: instance.personId })
      const cards = () =>
        sql<{ id: string; content: string }>`SELECT id, content FROM thread_items WHERE kind = 'automation' ORDER BY rowid`
      const [proposed] = yield* cards()
      assert.strictEqual(JSON.parse(proposed?.content ?? '{}').state, 'proposed')
      // An answer on a card that asks nothing, and on none, changes nothing.
      yield* automations.turnOn(automationId, instance.personId, proposed?.id)
      yield* automations.turnOn(automationId, instance.personId, 'item_missing')
      assert.strictEqual(JSON.parse((yield* cards())[0]?.content ?? '{}').ask, null)
      assert.strictEqual(JSON.parse((yield* cards())[0]?.content ?? '{}').state, 'on')
      // Nothing to put back where a card shows no change; none where there is no card.
      yield* automations.undo(proposed?.id ?? '', instance.personId)
      const missing = yield* Effect.flip(automations.undo('item_missing', instance.personId))
      assert.strictEqual((missing as { _tag?: string })._tag, 'NotFound')
      // The coordinator changes it, so what it was is on its card; undoing puts that back where it stood.
      const wider = { ...GOING, prompt: 'Write more release notes.', minutes: 60 }
      assert.deepStrictEqual(yield* automations.changeFor({ automationId, threadId, definition: wider, actorId: instance.personId }), {
        again: true,
      })
      assert.strictEqual((yield* automations.read(automationId)).state, 'proposed')
      const changed = (yield* cards()).at(-1)
      assert.strictEqual(JSON.parse(changed?.content ?? '{}').wasState, 'on')
      yield* automations.undo(changed?.id ?? '', instance.personId)
      const undone = yield* automations.read(automationId)
      assert.deepInclude(undone, { state: 'on' })
      assert.strictEqual(undone.definition.prompt, GOING.prompt)
      // A shorter time alone keeps it as it stands.
      assert.deepStrictEqual(
        yield* automations.changeFor({ automationId, threadId, definition: { ...GOING, minutes: 30 }, actorId: instance.personId }),
        { again: false },
      )
      // Paused by the person, then widened so it needs turning on again: put back, it is paused as it was.
      yield* automations.pause(automationId, instance.personId)
      yield* automations.changeFor({ automationId, threadId, definition: wider, actorId: instance.personId })
      assert.strictEqual((yield* automations.read(automationId)).state, 'proposed')
      const widened = (yield* cards()).at(-1)
      yield* automations.undo(widened?.id ?? '', instance.personId)
      assert.strictEqual((yield* automations.read(automationId)).state, 'paused')
      // Asked to resume or to run: answered once, the card says so.
      yield* automations.ask({ automationId, threadId, what: 'resume' })
      yield* automations.ask({ automationId, threadId, what: 'run' })
      const asks = (yield* cards()).slice(-2)
      yield* automations.turnOn(automationId, instance.personId, asks[0]?.id)
      assert.deepStrictEqual(JSON.parse(asks[0]?.content ?? '{}').ask, { what: 'resume', done: false })
      assert.deepStrictEqual(JSON.parse((yield* cards()).at(-2)?.content ?? '{}').ask, { what: 'resume', done: true })
      yield* automations.runNow(automationId, instance.personId, asks[1]?.id)
      assert.deepStrictEqual(JSON.parse((yield* cards()).at(-1)?.content ?? '{}').ask, { what: 'run', done: true })
      // A run done, and what the person asked for twice is one change.
      yield* automations.setPostsReviews(automationId, true, instance.personId)
      yield* automations.setPostsReviews(automationId, true, instance.personId)
      assert.isTrue((yield* automations.read(automationId)).postsReviews)
      yield* automations.setPostsReviews(automationId, false, instance.personId)
      assert.isFalse((yield* automations.read(automationId)).postsReviews)
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('says no automation by that name, finds one by name or id, and lists those of a project that can be read', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* openedHere
      const first = yield* automations.make({ projectId, definition: GOING, actorId: instance.personId })
      const refused = yield* Effect.flip(automations.find(projectId, 'Nothing'))
      assert.instanceOf(refused, AutomationRefused)
      assert.strictEqual(
        (refused as AutomationRefused).message,
        'The project has no automation called Nothing. list_automations lists them.',
      )
      assert.strictEqual((yield* automations.find(projectId, ' release NOTES ')).id, first)
      assert.strictEqual((yield* automations.find(projectId, first)).id, first)
      const missing = yield* Effect.flip(automations.read('auto_missing'))
      assert.strictEqual((missing as { _tag?: string })._tag, 'NotFound')
      assert.strictEqual((yield* automations.list(projectId)).length, 1)
      yield* automations.remove(first, instance.personId)
      assert.lengthOf(yield* automations.list(projectId), 0)
      // Paused, one says who paused it and why.
      const second = yield* automations.make({ projectId, definition: GOING, on: true, actorId: instance.personId })
      yield* automations.pause(second, instance.personId)
      yield* automations.pause(second, instance.personId)
      const [paused] = yield* automations.list(projectId)
      assert.deepInclude(paused, { state: 'paused', pausedBy: 'person', pauseReason: null })
      yield* sql`UPDATE automations SET state = 'paused', paused_by = 'itself', pause_reason = 'Its last 3 runs failed.' WHERE id = ${second}`
      const [itself] = yield* automations.list(projectId)
      assert.deepInclude(itself, { pausedBy: 'itself', pauseReason: 'Its last 3 runs failed.' })
      yield* automations.setAllPaused(true)
      assert.isTrue((yield* automations.read(second)).allPaused)
      yield* automations.setAllPaused(false)
      assert.isFalse(yield* automations.allPaused)
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })
})

/* ---- More of Automations: what stops a run, how a lead is placed, and what can't be read ---- */

describe('what keeps an automation’s run from starting', () => {
  it.live('refuses a project that is gone, and runs a lead with its effort', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const missing = yield* Effect.flip(automations.make({ projectId: 'proj_missing', definition: GOING, actorId: instance.personId }))
      assert.strictEqual((missing as { _tag?: string })._tag, 'NotFound')
      const projectId = yield* openedHere
      const automationId = yield* automations.make({
        projectId,
        definition: { ...GOING, lead: { agentId: 'codex', model: null, effort: 'high' } },
        actorId: instance.personId,
      })
      yield* automations.runNow(automationId, instance.personId)
      const [run] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'running')
      const [plan] = yield* sql<{ parameters: string }>`SELECT parameters FROM task_plans WHERE task_id = ${run?.taskId ?? ''}`
      assert.strictEqual(JSON.parse(plan?.parameters ?? '{}').steps[0].effort, 'high')
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('places a review on another plan where its agent is signed out, and skips a run whose reviewer none can take', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    const reviewed = (agentId: string): AutomationDefinition => ({
      ...GOING,
      lead: { agentId: 'claude-code', model: null },
      work: { kind: 'task', review: { agentId, model: null }, end: null },
    })
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const projectId = yield* openedHere
      const automationId = yield* automations.make({ projectId, definition: reviewed('codex'), actorId: instance.personId })
      yield* automations.runNow(automationId, instance.personId)
      const [ran] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'running')
      assert.match(ran?.reason ?? '', /^Fake codex is signed out, so its review ran on Fake /)
      const wide = (yield* automations.read(automationId)).definition
      assert.strictEqual(wide.work.kind, 'task')
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options, signedOut: ['codex'] }))))
  })
})

describe('an automation that can’t be read or whose time is unknown', () => {
  it.live('is left out of the list, says so when read, and has no time on its card', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* openedHere
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const good = yield* automations.make({ projectId, definition: GOING, actorId: instance.personId })
      const broken = yield* automations.propose({
        projectId,
        threadId,
        definition: { ...GOING, name: 'Broken' },
        actorId: instance.personId,
      })
      yield* sql`UPDATE automation_definitions SET parts = '{}' WHERE automation_id = ${broken}`
      assert.deepStrictEqual(
        (yield* automations.list(projectId)).map((one) => one.id),
        [good],
      )
      const refused = (yield* Effect.flip(automations.read(broken))) as AutomationRefused
      assert.strictEqual(refused.message, "“Broken” can't be read; make it again.")
      yield* automations.turnOn(broken, instance.personId)
      const [card] = yield* sql<{ content: string }>`SELECT content FROM thread_items WHERE kind = 'automation'`
      assert.deepInclude(JSON.parse(card?.content ?? '{}'), { state: 'on', nextAt: null })
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('puts back a proposal that was only changed, which stood as it was', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* openedHere
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const automationId = yield* automations.propose({ projectId, threadId, definition: GOING, actorId: instance.personId })
      const wider = { ...GOING, prompt: 'Write more.', minutes: 90 }
      assert.deepStrictEqual(yield* automations.changeFor({ automationId, threadId, definition: wider, actorId: instance.personId }), {
        again: false,
      })
      const cards = yield* sql<{ id: string }>`SELECT id FROM thread_items WHERE kind = 'automation' ORDER BY rowid`
      yield* automations.undo(cards[1]?.id ?? '', instance.personId)
      const back = yield* automations.read(automationId)
      assert.deepInclude(back, { state: 'proposed' })
      assert.strictEqual(back.definition.prompt, GOING.prompt)
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('keeps the streak of failed slots across a slot that found nothing', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* openedHere
      const automationId = yield* automations.make({ projectId, definition: GOING, on: true, actorId: instance.personId })
      const fail = (count: number) =>
        Effect.gen(function* () {
          yield* automations.runNow(automationId, instance.personId)
          const rows = yield* until(occurrencesOf(automationId), (all) => all.length === count && all[count - 1]?.state === 'running')
          yield* sql`UPDATE runs SET state = 'failed' WHERE task_id = ${rows[count - 1]?.taskId ?? ''}`
          yield* until(occurrencesOf(automationId), (all) => all[count - 1]?.state === 'failed')
        })
      yield* fail(1)
      yield* sql`UPDATE automation_occurrences SET state = 'nothing' WHERE automation_id = ${automationId}`
      yield* fail(2)
      assert.strictEqual((yield* automations.read(automationId)).state, 'on')
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })
})

describe('the review of a task under way, skipped', () => {
  it.live('is skipped once, says nothing for a task that has none, and leaves a card saying so', () => {
    const { working, bare } = hosted()
    const github = withGithub(working, bare)
    const slow = holds()
    return Effect.gen(function* () {
      const task = yield* withHeldLead(working, github, slow)
      const runs = yield* Runs
      const sql = yield* SqlClient.SqlClient
      const skip = (taskId: string) =>
        Effect.gen(function* () {
          yield* runs.skipReview({ envelope: yield* Runtime.envelope('task.skip_review', { taskId }), taskId })
        })
      yield* skip('task_missing')
      const [before] = yield* sql<{ parameters: string }>`SELECT parameters FROM runs WHERE task_id = ${task.taskId}`
      assert.isTrue(
        JSON.parse(before?.parameters ?? '{}').steps.some((one: { key: string; skipped: boolean }) => one.key === 'review' && !one.skipped),
      )
      yield* skip(task.taskId)
      const [after] = yield* sql<{ parameters: string }>`SELECT parameters FROM runs WHERE task_id = ${task.taskId}`
      assert.isTrue(
        JSON.parse(after?.parameters ?? '{}').steps.every((one: { key: string; skipped: boolean }) => one.key !== 'review' || one.skipped),
      )
      // Skipped already, with no round at work: nothing more to do.
      yield* skip(task.taskId)
      slow.open('[lead:slowly]')
    }).pipe(Effect.provide(lasting(github, slow)))
  })
})

describe('a task that has no plan, and a plan that has none of what is changed', () => {
  it.live('makes no change to a task with no plan or run, and says none was under way', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    return Effect.gen(function* () {
      const instance = yield* Instance
      const projectId = yield* openedHere
      const created = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId,
        title: 'Alone',
        description: 'No plan.',
        draft: true,
        request: 'Do it.',
        plain: true,
      })
      const runs = yield* Runs
      assert.isFalse(yield* runs.makeChange(created.taskId, null, 'draft', instance.personId))
      assert.isFalse(
        yield* runs.makeChange('task_missing', { key: 'review', agentId: 'codex', model: null, skipped: false }, null, instance.personId),
      )
      const refused = yield* Effect.flip(runs.reshape({ taskId: created.taskId, end: 'ready', actorId: instance.personId }))
      assert.deepInclude(refused, { _tag: 'TaskRefused', why: 'no_lead' })
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('keeps a review after the merge when only the size changes, and a plan with none ends as it was', () => {
    const { working, bare } = hosted()
    const github = withGithub(working, bare)
    const slow = holds()
    return Effect.gen(function* () {
      const task = yield* withHeldLead(working, github, slow)
      const instance = yield* Instance
      const runs = yield* Runs
      const reshape = (input: Omit<Parameters<Runs['Service']['reshape']>[0], 'taskId' | 'actorId'>) =>
        runs.reshape({ taskId: task.taskId, actorId: instance.personId, ...input })
      yield* reshape({ smallChange: false })
      const sized = yield* planParameters(task.taskId)
      assert.deepInclude(sized, { smallChange: false })
      assert.isUndefined(sized.reviewAfterMerge)
      assert.isUndefined(sized.here)
      yield* reshape({ afterMerge: { key: 'review', agentId: 'codex', model: 'large', skipped: false } })
      yield* reshape({ smallChange: true })
      const kept = yield* planParameters(task.taskId)
      assert.deepInclude(kept, { reviewAfterMerge: true, smallChange: true })
      // Staying here and then going back to ending where it did: a pull request opened again is not marked.
      assert.deepStrictEqual(yield* reshape({ end: 'here' }), { was: 'draft' })
      assert.deepStrictEqual(yield* reshape({ end: 'draft', chosen: true }), { was: 'here' })
      const again = yield* planParameters(task.taskId)
      assert.deepInclude(again, { end: 'draft', endChosen: true, reviewAfterMerge: true })
      assert.isUndefined(again.here)
      slow.open('[lead:slowly]')
    }).pipe(Effect.provide(lasting(github, slow)))
  })
})

/** A repository on a fake host of `product`, with one pull request by a teammate, #1, whose head is there to review. */
const reviewable = (product: 'github' | 'gitlab') => {
  const at = hosted()
  const host = makeFakeService({ product, pushUrl: () => at.bare })
  host.addRepository(['meridian', 'api'])
  const git = (...args: Array<string>) =>
    execFileSync('git', ['-c', 'user.name=Nine', '-c', 'user.email=nine@althar.test', ...args], { cwd: at.working })
      .toString()
      .trim()
  git('checkout', '-q', '--detach', 'main')
  writeFileSync(join(at.working, 'send.ts'), 'export const sendBack = () => 1\n')
  git('add', '.')
  git('commit', '-q', '-m', 'Send back')
  const head = git('rev-parse', 'HEAD')
  git('checkout', '-q', 'main')
  const opened = host.addPullRequest({ path: ['meridian', 'api'], title: 'Send back', author: 'ninemate', body: '', headSha: head })
  const ref = product === 'github' ? `refs/pull/${opened.number}/head` : `refs/merge-requests/${opened.number}/head`
  git('push', '-q', at.bare, `${head}:${ref}`)
  return { at, host, head }
}

describe('read_checks in a review of someone else’s pull request', () => {
  for (const product of ['github', 'gitlab'] as const)
    it.live(`reads only the pull request it reviews, its head or a named commit, on ${product}`, () => {
      const clock = clockAt('2026-10-21T07:59:00Z')
      const { at, host, head } = reviewable(product)
      return Effect.gen(function* () {
        const automations = yield* Automations
        const instance = yield* Instance
        const connections = yield* Connections
        yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
        const projects = yield* Projects
        const projectId = (yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: at.working }))
          .projectId as ProjectId
        const automationId = yield* automations.make({
          projectId,
          definition: {
            ...GOING,
            lead: { agentId: 'claude-code', model: null },
            prompt: 'Review it. [lead:hang-once]',
            work: { kind: 'review' },
          },
          actorId: instance.personId,
        })
        yield* automations.runNow(automationId, instance.personId)
        const rows = yield* until(occurrencesOf(automationId), (all) => all.some((row) => row.taskId !== null))
        const taskId = rows.find((row) => row.taskId !== null)?.taskId ?? ''
        const sql = yield* SqlClient.SqlClient
        const [thread] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${taskId} AND kind = 'task'`
        const lead: ToolAccess = { role: 'lead', projectId, threadId: thread?.id ?? '', sessionId: 'none', taskId }
        assert.strictEqual(
          yield* callTool(lead, 'read_checks', { pull_request: 'other#9' }),
          'This task reads only the pull request it reviews.',
        )
        assert.isString(yield* callTool(lead, 'read_checks', { pull_request: '1' }))
        assert.isString(yield* callTool(lead, 'read_checks', { pull_request: 'api#1', ref: head }))
        assert.strictEqual(yield* callTool(lead, 'read_checks', { queue: true }), 'No commit to read checks for.')
        const branch = yield* callTool(lead, 'read_checks', { ref: 'main' })
        if (product === 'gitlab') assert.strictEqual(branch, 'Resolving a GitLab branch needs a worktree; use a commit SHA.')
        else assert.include(branch, 'Checks on main')
        assert.strictEqual(host.product, product)
        // A review has no plan of its own, so there is no lead to change.
        const runs = yield* Runs
        const noLead = yield* Effect.flip(
          runs.changeTeam({
            taskId,
            steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
            actorId: instance.personId,
          }),
        )
        assert.deepInclude(noLead, { _tag: 'TaskRefused', why: 'no_lead' })
      }).pipe(
        Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options, connectors: fakeConnectors({ github: host }) }))),
      )
    })
})
