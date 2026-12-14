import { existsSync, statSync, writeFileSync } from 'node:fs'
import { basename, join } from 'node:path'

import { makeFakeService } from '@althar/connectors/testing'
import { BUILT, BUILT_SETTLED, DESCRIBED, script } from '@althar/provider-adapters/testing'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Artifacts } from '../../../src/store/artifacts/artifacts'
import { Changes } from '../../../src/workflow/changes/changes'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Policies } from '../../../src/policy/policies'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Runs } from '../../../src/workflow/runs/runs'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { HOST, hosted, items, promptsGot, pushLog, repository, turns, until } from '../../support/support'

import { runtimeWith, connect, ask, cards, git, withoutReview } from '../../support/changesSupport'

/*
 * A task that ends in a pull request (docs/plans/integrations.md): when its
 * steps are done, Althar commits what the lead left, pushes the branch to
 * the code host (here, a bare repository in its place), and opens a draft
 * pull request on it (here, the fake service); then it listens. What people
 * say arrives in the thread and reaches the lead; failed checks too; a merge
 * settles the task.
 */

/**
 * The evidence files each of the reviewer's prompts since the `from`th named, by their names and sizes: by their absolute paths,
 * a Windows one (`D:\…`) too, where a reviewer reads them.
 */
const evidenceTold = (from: number) =>
  promptsGot
    .slice(from)
    .filter((got) => got.agentId === 'codex')
    .map((got) =>
      [...got.text.matchAll(/^- [^\n]*: ((?:\/|[A-Za-z]:\\)[^\n]+)$/gm)].map(
        ([, path = '']) => `${basename(path)} (${statSync(path).size} bytes)`,
      ),
    )
    .filter((named) => named.length > 0)

describe('a task that ends in a pull request', () => {
  it.live('works a task’s ending out once, as the project says, else by its host, and on its branch where no host is known', () => {
    const { working } = hosted()
    const github = makeFakeService({ pushUrl: () => working })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const projects = yield* Projects
      const policies = yield* Policies
      const changes = yield* Changes
      const instance = yield* Instance
      const onHost = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      const local = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      // Before it is connected, github.test is no host Althar knows: the branch, whatever the project asks.
      yield* policies.set(onHost.projectId, { end: 'ready' }, instance.personId)
      assert.isNull(yield* changes.endFor(onHost.projectId))
      yield* connect('github', HOST)
      assert.strictEqual(yield* changes.endFor(onHost.projectId), 'ready')
      yield* policies.set(onHost.projectId, { end: null }, instance.personId)
      assert.strictEqual(yield* changes.endFor(onHost.projectId), 'draft')
      yield* policies.set(onHost.projectId, { end: 'none' }, instance.personId)
      assert.strictEqual(yield* changes.endFor(onHost.projectId), 'none')
      // Kept on this Mac needs no host, Althar's or any.
      yield* policies.set(onHost.projectId, { end: 'here' }, instance.personId)
      assert.strictEqual(yield* changes.endFor(onHost.projectId), 'here')
      yield* policies.set(local.projectId, { end: 'here' }, instance.personId)
      assert.strictEqual(yield* changes.endFor(local.projectId), 'here')
      // No host Althar knows: a project that wants a pull request still ends on the branch, as it always has.
      yield* policies.set(local.projectId, { end: 'ready' }, instance.personId)
      assert.isNull(yield* changes.endFor(local.projectId))
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('ends as the project says where the plan doesn’t: its branch alone, though the host is connected', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projects = yield* Projects
      const plans = yield* Plans
      const policies = yield* Policies
      const instance = yield* Instance
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      yield* policies.set(project.projectId, { end: 'none' }, instance.personId)
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Push it',
        description: '[lead:finish] [lead:edit]',
        draft: true,
      })
      const planId = yield* plans.propose({
        projectId: project.projectId as ProjectId,
        taskId: created.taskId,
        steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
        end: null,
      })
      yield* plans.start(planId, instance.personId)
      yield* until(cards(project.projectId), (all) => all[0]?.phase === 'ready')
      assert.lengthOf(github.changes, 0)
      assert.include(git(bare, 'ls-tree', '--name-only', created.branch), 'change.txt')
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('keeps the work on this Mac where the project says so, though the host is connected: nothing is pushed', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projects = yield* Projects
      const plans = yield* Plans
      const policies = yield* Policies
      const instance = yield* Instance
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      yield* policies.set(project.projectId, { end: 'here' }, instance.personId)
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Keep it',
        description: '[lead:finish] [lead:edit]',
        draft: true,
      })
      const planId = yield* plans.propose({
        projectId: project.projectId as ProjectId,
        taskId: created.taskId,
        steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
        end: null,
      })
      yield* plans.start(planId, instance.personId)
      yield* until(cards(project.projectId), (all) => all[0]?.phase === 'ready')
      assert.lengthOf(github.changes, 0)
      // Its work is committed on its branch here, and the remote has never heard of it.
      assert.notInclude(git(bare, 'branch', '--list'), created.branch)
      assert.include(git(working, 'ls-tree', '--name-only', created.branch), 'change.txt')
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('asks the person when it can’t reach the host, and carries on once it can', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const projects = yield* Projects
      const plans = yield* Plans
      const runs = yield* Runs
      const instance = yield* Instance
      const queries = yield* Queries
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Add a retry',
        description: '[lead:finish] [lead:edit]',
        draft: true,
      })
      const planId = yield* plans.propose({
        projectId: project.projectId as ProjectId,
        taskId: created.taskId,
        steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
        startsIn: Duration.zero,
        end: 'draft',
      })
      yield* plans.start(planId, instance.personId)
      // Nothing reaches the repository's host: the step waits on the person.
      const [call] = yield* until(
        Effect.map(queries.thread(created.threadId), (snapshot) => snapshot.attention),
        (attention) => attention.length === 1,
      )
      assert.deepInclude(call?.stuck, { step: 'publish', why: 'not_connected' })
      // Meanwhile something is left in the worktree: Althar doesn't commit it, and says so.
      const sql = yield* SqlClient.SqlClient
      const [workspace] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${created.taskId}`
      writeFileSync(join(workspace?.path ?? '', 'notes.txt'), 'later\n')
      // Connected, and asked to try again, it opens the pull request.
      yield* connect('github', HOST)
      yield* runs.answerStuck({
        envelope: yield* Runtime.envelope('attention.answer_stuck', {}),
        attentionId: call?.id ?? '',
        answer: { kind: 'retry', agentId: 'claude-code' },
      })
      const [ready] = yield* until(cards(project.projectId), (all) => all[0]?.phase === 'ready')
      assert.strictEqual(ready?.change?.number, 1)
      const published = (yield* items(ready?.threadId ?? '')).find((item) => item.kind === 'step_result' && item.content.step === 'publish')
      assert.strictEqual(published?.content.summary, "Opened draft pull request #1. Left out what the lead didn't commit: `notes.txt`.")
      assert.notInclude(git(bare, 'ls-tree', '--name-only', created.branch), 'notes.txt')
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('keeps the reviewer once a real review passed and the ending waits on the person, and still changes the lead', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const projects = yield* Projects
      const plans = yield* Plans
      const runs = yield* Runs
      const instance = yield* Instance
      const queries = yield* Queries
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Add a retry',
        description: '[lead:finish] [lead:edit] [review:pass]',
        draft: true,
      })
      const team = (lead: string, review: string) => [
        { key: 'implement' as const, agentId: lead, model: null, skipped: false },
        { key: 'review' as const, agentId: review, model: null, skipped: false },
      ]
      const planId = yield* plans.propose({
        projectId: project.projectId as ProjectId,
        taskId: created.taskId,
        steps: team('claude-code', 'codex'),
        reason: null,
        actorId: instance.personId,
        startsIn: Duration.zero,
        end: 'draft',
      })
      yield* plans.start(planId, instance.personId)
      // The review runs and passes; then nothing reaches the host, so the ending (a real publish step) waits on the person.
      const [call] = yield* until(
        Effect.map(queries.thread(created.threadId), (snapshot) => snapshot.attention),
        (attention) => attention.length === 1,
      )
      assert.deepInclude(call?.stuck, { step: 'publish', why: 'not_connected' })
      const thread = yield* items(created.threadId)
      assert.isTrue(thread.some((item) => item.kind === 'step_result' && item.content.step === 'review' && item.content.verdict === 'pass'))
      // The run isn't over, yet its review is done: another reviewer reads what ships next, and the lead still changes.
      assert.strictEqual((yield* cards(project.projectId))[0]?.reviewerChange, 'next_ship')
      const reviewer = yield* runs.changeTeam({
        taskId: created.taskId,
        steps: team('claude-code', 'claude-code'),
        actorId: instance.personId,
      })
      assert.deepStrictEqual([reviewer.review?.step?.agentId, reviewer.review?.when], ['claude-code', 'next_ship'])
      const lead = yield* runs.changeTeam({ taskId: created.taskId, steps: team('codex', 'claude-code'), actorId: instance.personId })
      assert.deepStrictEqual([lead.lead?.step.agentId, lead.review], ['codex', undefined])
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('asks the person to sign in again, not to connect, when the host’s sign-in is lost, and carries on once they have', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const projects = yield* Projects
      const plans = yield* Plans
      const runs = yield* Runs
      const instance = yield* Instance
      const queries = yield* Queries
      const sql = yield* SqlClient.SqlClient
      // Connected, until the keychain lost the token and the connection said it needs signing in again.
      const connection = yield* connect('github', HOST)
      yield* sql`UPDATE connections SET state = 'reauth_required' WHERE id = ${connection.id}`
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Add a retry',
        description: '[lead:finish] [lead:edit]',
        draft: true,
      })
      const planId = yield* plans.propose({
        projectId: project.projectId as ProjectId,
        taskId: created.taskId,
        steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
        startsIn: Duration.zero,
        end: 'draft',
      })
      yield* plans.start(planId, instance.personId)
      const [call] = yield* until(
        Effect.map(queries.thread(created.threadId), (snapshot) => snapshot.attention),
        (attention) => attention.length === 1,
      )
      // It says the sign-in is lost, in the words for a refused one, not that nothing is connected, nor an error's name.
      assert.deepInclude(call?.stuck, {
        step: 'publish',
        why: 'failed_to_start',
        detail: "GitHub no longer takes Althar's sign-in. Sign in to it again.",
      })
      // Signed in again, and asked to try again, it opens the pull request.
      yield* connect('github', HOST)
      yield* runs.answerStuck({
        envelope: yield* Runtime.envelope('attention.answer_stuck', {}),
        attentionId: call?.id ?? '',
        answer: { kind: 'retry', agentId: 'claude-code' },
      })
      const [ready] = yield* until(cards(project.projectId), (all) => all[0]?.phase === 'ready')
      assert.strictEqual(ready?.change?.number, 1)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live(
    'asks to sign in again for a fork’s branch too, and once they have, pushes it to the fork and opens the pull request upstream',
    () => {
      const { working, bare } = hosted(['you', 'api'])
      git(working, 'remote', 'add', 'upstream', `${HOST}/meridian/api.git`)
      const { bare: upstream } = hosted(['meridian', 'api'])
      // What took a push, not what Althar fetched from: it fetches the branch a pull request goes into to look for conflicts.
      const pushes = pushLog()
      pushes.watch(bare, 'you/api')
      pushes.watch(upstream, 'meridian/api')
      const github = makeFakeService({ pushUrl: (path) => (path.join('/') === 'meridian/api' ? upstream : bare) })
      github.addRepository(['you', 'api'])
      github.addRepository(['meridian', 'api'], 'trunk')
      return Effect.gen(function* () {
        const projects = yield* Projects
        const plans = yield* Plans
        const runs = yield* Runs
        const instance = yield* Instance
        const queries = yield* Queries
        const sql = yield* SqlClient.SqlClient
        // Connected, until the keychain lost the token and the connection said it needs signing in again.
        const connection = yield* connect('github', HOST)
        yield* sql`UPDATE connections SET state = 'reauth_required' WHERE id = ${connection.id}`
        const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
        const [repository] = yield* projects.repositories(project.projectId)
        yield* projects.setRepository({ projectId: project.projectId, repositoryId: repository?.id ?? '', changeTarget: 'upstream' })
        const created = yield* projects.createTask({
          envelope: yield* Runtime.envelope('task.create', {}),
          projectId: project.projectId,
          title: 'Add a retry',
          description: '[lead:finish] [lead:edit]',
          draft: true,
        })
        const planId = yield* plans.propose({
          projectId: project.projectId as ProjectId,
          taskId: created.taskId,
          steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
          reason: null,
          actorId: instance.personId,
          startsIn: Duration.zero,
          end: 'draft',
        })
        yield* plans.start(planId, instance.personId)
        const [call] = yield* until(
          Effect.map(queries.thread(created.threadId), (snapshot) => snapshot.attention),
          (attention) => attention.length === 1,
        )
        // It says the sign-in is lost, in the words for a refused one, not that nothing is connected, nor an error's name.
        assert.deepInclude(call?.stuck, {
          step: 'publish',
          why: 'failed_to_start',
          detail: "GitHub no longer takes Althar's sign-in. Sign in to it again.",
        })
        // Signed in again, and asked to try again, it opens the pull request.
        yield* connect('github', HOST)
        yield* runs.answerStuck({
          envelope: yield* Runtime.envelope('attention.answer_stuck', {}),
          attentionId: call?.id ?? '',
          answer: { kind: 'retry', agentId: 'claude-code' },
        })
        const [ready] = yield* until(cards(project.projectId), (all) => all[0]?.phase === 'ready')
        assert.strictEqual(ready?.change?.url, 'https://github.com/meridian/api/pull/1')
        assert.strictEqual(github.forkOf(1), 'you/api')
        assert.strictEqual(github.changes[0]?.target, 'trunk')
        // Nothing was pushed while the sign-in was lost.
        assert.deepStrictEqual(pushes.pushedTo(), ['you/api'])
      }).pipe(Effect.provide(runtimeWith({ github })))
    },
  )

  it.live('asks the lead to commit or clear away what it left, before its step is done', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    // Nothing scripted: it keeps what Althar answered the lead's calls.
    const agent = script()
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(
        working,
        'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit] [lead:scratch]',
      )
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      // Told its scratch file wasn't committed, the lead deleted it; what was pushed is what it committed, and nothing was left out.
      const [told] = agent.answered.filter((one) => one.call === 'finish_step' && one.refused)
      assert.include(told?.answer, "These aren't committed: `scratch.log`.")
      const published = (yield* items(ready?.threadId ?? '')).find((item) => item.kind === 'step_result' && item.content.step === 'publish')
      assert.strictEqual(published?.content.summary, 'Opened draft pull request #1.')
      const sql = yield* SqlClient.SqlClient
      const [workspace] = yield* sql<{ path: string; branch: string }>`SELECT path, branch FROM workspaces`
      assert.isFalse(existsSync(join(workspace?.path ?? '', 'scratch.log')))
      assert.deepStrictEqual(git(bare, 'ls-tree', '--name-only', workspace?.branch ?? '').split('\n'), ['README.md', 'change.txt'])
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('keeps the evidence the lead hands, its screenshot uncommitted, and describes it in the pull request', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(
        working,
        'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit] [lead:evidence]',
      )
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      const queries = yield* Queries
      const thread = yield* queries.thread(ready?.threadId ?? '')
      const implement = thread.items.find((item) => item.kind === 'step_result' && item.content.step === 'implement')
      assert(implement?.kind === 'step_result')
      const [shot, tests] = implement.content.evidence
      // The screenshot is kept as a picture an agent hands back is: by its digest, in the store.
      assert.strictEqual(shot?.kind, 'screenshot')
      assert.strictEqual(shot?.caption, 'The retry button after a failed checkout')
      assert.match(shot?.picture?.digest ?? '', /^[0-9a-f]{64}$/)
      assert.deepStrictEqual([shot?.picture?.width, shot?.picture?.height], [480, 300])
      assert.isNotNull(yield* (yield* Artifacts).read(shot?.picture?.digest ?? ''))
      assert.deepStrictEqual(tests, {
        kind: 'test_run',
        caption: 'The checkout tests',
        picture: null,
        command: 'bun test checkout',
        exit: 0,
        text: 'checkout.test.ts\n  ✓ retries once\n\n1 passed\n',
        dropped: 0,
      })
      assert.deepStrictEqual(implement.content.unverified, ['Not tried against the real payment provider: no sandbox account'])
      // Its screenshot needn't be committed, isn't pushed, and isn't part of what the task changed.
      assert.deepStrictEqual(
        thread.task.files.map((file) => file.path),
        ['change.txt'],
      )
      const published = thread.items.find((item) => item.kind === 'step_result' && item.content.step === 'publish')
      assert.strictEqual(published?.kind === 'step_result' ? published.content.summary : null, 'Opened draft pull request #1.')
      const sql = yield* SqlClient.SqlClient
      const [workspace] = yield* sql<{ branch: string }>`SELECT branch FROM workspaces`
      assert.deepStrictEqual(git(bare, 'ls-tree', '--name-only', workspace?.branch ?? '').split('\n'), ['README.md', 'change.txt'])
      // The evidence is the person's, in Althar: the pull request is described as the lead wrote it, with none of it.
      assert.strictEqual(github.changes[0]?.body, `${DESCRIBED}\n\nOpened by [Althar](https://github.com/AltharIDE/althar).`)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('lets the reviewer read the evidence, and keeps it across settling, which needn’t hand the screenshot again', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    const asked = promptsGot.length
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(
        working,
        'Add a retry. [coordinator:plan] [lead:finish] [lead:edit] [lead:evidence] [lead:set-aside] [review:findings]',
      )
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      const all = yield* items(ready?.threadId ?? '')
      const results = all.flatMap((item) => (item.kind === 'step_result' ? [item.content] : []))
      // The reviewer's brief named the screenshot, which isn't in its copy, and the run's output, each where it can read it.
      const [named] = evidenceTold(asked)
      assert.lengthOf(named ?? [], 2)
      assert.match(named?.join(', ') ?? '', /^1-retry\.png \(\d+ bytes\), 2-test_run\.txt \(\d+ bytes\)$/)
      // Settling, the lead handed a new run and an empty list of what it couldn't show, not its screenshot again: Althar took it.
      const settled = results.find((result) => result.step === 'settle')
      assert.deepStrictEqual(settled?.unverified, [])
      assert.strictEqual(results.find((result) => result.step === 'publish')?.summary, 'Opened draft pull request #1.')
      // The pull request has none of what it showed, settling or not.
      const body = withoutReview(github.changes[0]?.body ?? '')
      assert.isTrue(body.startsWith(DESCRIBED))
      assert.notInclude(body, 'The heading test')
      assert.notInclude(body, 'exit 0')
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live(
    'says what the task built as it ended, a settling that changed the work saying it again, and keeps it out of the description',
    () => {
      const { working, bare } = hosted()
      const github = makeFakeService({ pushUrl: () => bare })
      github.addRepository(['meridian', 'api'])
      // Nothing scripted: it keeps what Althar answered the lead's calls.
      const agent = script()
      return Effect.gen(function* () {
        yield* connect('github', HOST)
        // Settling commits a fix but leaves what it built unsaid, until Althar asks for it again.
        const projectId = yield* ask(
          working,
          'Add a retry. [coordinator:plan] [lead:finish] [lead:edit] [lead:built-unsaid] [review:findings]',
        )
        const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
        const results = (yield* items(ready?.threadId ?? '')).flatMap((item) => (item.kind === 'step_result' ? [item.content] : []))
        assert.deepStrictEqual(
          results.map((result) => [result.step, result.built ?? null]),
          [
            ['implement', BUILT],
            ['review', null],
            ['settle', BUILT_SETTLED],
            ['review', null],
            ['publish', null],
          ],
        )
        // Asked for it again as its settling changed the work.
        const settled = agent.answered.filter((one) => one.call === 'finish_step' && one.refused).map((one) => one.answer)
        assert.isTrue(settled.some((answer) => answer.startsWith('Settling changed the work, so say again what the task has built')))
        // That is the person's; the pull request has the description the lead wrote for its reviewer.
        const body = withoutReview(github.changes[0]?.body ?? '')
        assert.isTrue(body.startsWith(DESCRIBED))
        assert.notInclude(body, BUILT_SETTLED)
        assert.notInclude(body, BUILT)
      }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
    },
  )

  it.live('gives a reviewer carrying on to another round the evidence the lead handed settling', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    const asked = promptsGot.length
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      // Settling commits a fix, so the review looks again, in the same session.
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan] [lead:finish] [lead:edit] [lead:evidence] [review:findings]')
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      const reviews = (yield* items(ready?.threadId ?? '')).flatMap((item) =>
        item.kind === 'step_result' && item.content.step === 'review' ? [String(item.content.summary)] : [],
      )
      assert.lengthOf(reviews, 2)
      // The second round was told of the run the lead handed settling, written out for it then, beside what the first was.
      const [first, second] = evidenceTold(asked)
      assert.deepStrictEqual(
        first?.map((one) => one.replace(/ \(.*/, '')),
        ['1-retry.png', '2-test_run.txt'],
      )
      assert.match(second?.join(', ') ?? '', /^1-retry\.png \(\d+ bytes\), 2-test_run\.txt \(\d+ bytes\), 3-test_run\.txt \(\d+ bytes\)$/)
      const sql = yield* SqlClient.SqlClient
      const [sessions] = yield* sql<{ n: number }>`
        SELECT count(*) AS n FROM provider_sessions s JOIN threads t ON t.id = s.thread_id WHERE t.kind = 'step' AND t.node_key = 'review'`
      assert.strictEqual(sessions?.n, 1)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('goes on without its pull request when the person says so', () => {
    const { working } = hosted()
    return Effect.gen(function* () {
      const projects = yield* Projects
      const plans = yield* Plans
      const runs = yield* Runs
      const instance = yield* Instance
      const queries = yield* Queries
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Add a retry',
        description: '[lead:finish] [lead:edit]',
        draft: true,
      })
      const planId = yield* plans.propose({
        projectId: project.projectId as ProjectId,
        taskId: created.taskId,
        steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
        startsIn: Duration.zero,
        end: 'draft',
      })
      yield* plans.start(planId, instance.personId)
      const [call] = yield* until(
        Effect.map(queries.thread(created.threadId), (snapshot) => snapshot.attention),
        (attention) => attention.length === 1,
      )
      // Its lead's last turn over, its files kept as it ended: one still ending is at work, and going on is refused then.
      yield* until(turns(created.threadId), (rows) => rows.every((row) => !['pending', 'delivered'].includes(row.state)))
      yield* runs.answerStuck({
        envelope: yield* Runtime.envelope('attention.answer_stuck', {}),
        attentionId: call?.id ?? '',
        answer: { kind: 'abandon' },
      })
      const [ready] = yield* until(cards(project.projectId), (all) => all[0]?.phase === 'ready')
      assert.isNull(ready?.change)
    }).pipe(Effect.provide(runtimeWith({})))
  })

  it.live('leaves a task whose lead is at work open when the person goes on without its pull request', () => {
    const { working } = hosted()
    return Effect.gen(function* () {
      const projects = yield* Projects
      const plans = yield* Plans
      const runs = yield* Runs
      const sessions = yield* Sessions
      const instance = yield* Instance
      const queries = yield* Queries
      const sql = yield* SqlClient.SqlClient
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Add a retry',
        description: '[lead:finish] [lead:edit]',
        draft: true,
      })
      const planId = yield* plans.propose({
        projectId: project.projectId as ProjectId,
        taskId: created.taskId,
        steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
        startsIn: Duration.zero,
        end: 'draft',
      })
      yield* plans.start(planId, instance.personId)
      const [call] = yield* until(
        Effect.map(queries.thread(created.threadId), (snapshot) => snapshot.attention),
        (attention) => attention.length === 1,
      )
      // The person writes again, and the lead starts another round before the pull request opens.
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', { threadId: created.threadId }),
        threadId: created.threadId,
        body: 'Log each retry too. [lead:hang]',
      })
      // The person's own turn under way, not the plan's still keeping its files as it ends.
      yield* until(turns(created.threadId), (rows) => rows.length >= 2 && rows.at(-1)?.state === 'delivered')
      yield* until(
        Effect.map(sessions.running(created.threadId), (one) => Option.exists(one, (running) => running.turnRunning)),
        (running) => running,
      )
      const refused = yield* Effect.flip(
        runs.answerStuck({
          envelope: yield* Runtime.envelope('attention.answer_stuck', {}),
          attentionId: call?.id ?? '',
          answer: { kind: 'abandon' },
        }),
      )
      assert.deepInclude(refused, { _tag: 'ToolRefused' })
      const [task] = yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${created.taskId}`
      assert.strictEqual(task?.state, 'open')
    }).pipe(Effect.provide(runtimeWith({})))
  })
})
