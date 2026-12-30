import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, join } from 'node:path'

import type { ActorId, ProjectId, WorksIn } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { holds } from '@althar/provider-adapters/testing'
import { Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { RuntimeConfig } from '../../../src/store/instance/config'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { LeftBehind } from '../../../src/workflow/tasks/leftBehind'
import {
  type CheckoutConsent,
  checkoutKey,
  giveBackSpot,
  holderOf,
  localTakenFor,
  moveToWorktree,
  place,
  type Placed,
  placeBroughtBack,
  spotsOf,
} from '../../../src/workspace/worktrees/local'
import { Busy } from '../../../src/workflow/busy/busy'
import { Policies } from '../../../src/policy/policies'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Runs } from '../../../src/workflow/runs/runs'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import { callTool, notices, repository, runtime, until } from '../../support/support'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'

/*
 * Local tasks (ADR-091): a task that works in the person's own checkout
 * rather than a worktree of its own. It takes the checkout as its first step
 * begins, on a branch of its own; one task holds it at a time; Althar asks
 * before it switches a checkout with uncommitted changes or on a branch of
 * the person's, and never stashes, resets or cleans; settled, the checkout
 * goes back to the branch it was on.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd })
    .toString()
    .trim()

const withQueries = () => Queries.layer.pipe(Layer.provideMerge(runtime()))
/** Plans that wait to be started, rather than starting on their own as the test goes on. */
const planning = () =>
  Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { localEvery: Duration.hours(1), countdown: Duration.hours(1) })))
/** As above, with what waits for a checkout looked at only when something wakes it: the test gives checkouts back itself. */
const byHand = () => Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { localEvery: Duration.hours(1) })))

const opened = (root: string) =>
  Effect.gen(function* () {
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
    return project.projectId as ProjectId
  })

const drafted = (projectId: ProjectId, title: string, worksIn: WorksIn = 'checkout', repositories?: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    return yield* (yield* Projects).createTask({
      envelope: yield* Runtime.envelope('task.create', { title }),
      projectId,
      title,
      draft: true,
      worksIn,
      ...(repositories === undefined ? {} : { repositories }),
    })
  })

/** The person's answer to what placing a task asked: for that checkout, as it was then (Runs keeps it so). */
const answered = (asked: Placed, answer: CheckoutConsent['answer']): ReadonlyArray<CheckoutConsent> =>
  asked.kind === 'asks' ? [{ ...asked.seen, holdup: asked.ask.holdup, answer }] : []

/** The task's one folder, as Local reads it. */
const spotOf = (taskId: string) =>
  Effect.map(spotsOf(taskId), ([one]) => {
    if (one === undefined) throw new Error('No folder')
    return one
  })

/** Settles a task as merging it would: done, now, without stopping its agents (`merged` does that too). */
const settle = (taskId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql`UPDATE tasks SET state = 'done', settled_at = ${new Date().toISOString()} WHERE id = ${taskId}`,
  )

const branchOf = (root: string) => git(root, 'branch', '--show-current')
const titles = (threadId: string) => Effect.map(notices(threadId), (said) => said.map((one) => one.title))

describe('a task working Local', () => {
  it.live('makes no worktree as a draft, takes the checkout on a branch of its own, and gives it back once settled', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      const task = yield* drafted(projectId, 'Fix the login')
      const planned = yield* spotOf(task.taskId)
      assert.deepInclude(planned, { kind: 'checkout', state: 'preparing', path: planned.repository })
      assert.strictEqual(branchOf(root), 'main')

      assert.deepStrictEqual(yield* place(task.taskId, 'checkout'), { kind: 'ready' })
      const taken = yield* spotOf(task.taskId)
      assert.deepInclude(taken, { state: 'ready', returnsTo: 'main' })
      assert.strictEqual(branchOf(root), taken.branch)
      assert.strictEqual(git(root, 'rev-parse', 'HEAD'), git(root, 'rev-parse', 'main'))

      yield* settle(task.taskId)
      assert.strictEqual(yield* giveBackSpot(yield* spotOf(task.taskId)), 'back')
      assert.strictEqual(branchOf(root), 'main')
      assert.notStrictEqual((yield* spotOf(task.taskId)).returnedAt, null)
      // Its branch stays, with whatever it committed.
      assert.include(git(root, 'branch', '--list', taken.branch), taken.branch)
      assert.deepStrictEqual(yield* titles(task.threadId), [`${taken.name}: checked out ${taken.branch}`, `${taken.name} is back on main`])
    }).pipe(Effect.provide(byHand()))
  })

  it.live('waits while another task holds the checkout, and takes it once that one is settled and gone back', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      const first = yield* drafted(projectId, 'Dark mode')
      const second = yield* drafted(projectId, 'Fix the login')
      yield* place(first.taskId, 'checkout')
      assert.deepStrictEqual(yield* place(second.taskId, 'checkout'), {
        kind: 'taken',
        by: { taskId: first.taskId, title: 'Dark mode' },
      })
      assert.strictEqual((yield* spotOf(second.taskId)).state, 'preparing')

      // Settled, its checkout goes back as the next one asks for it.
      yield* settle(first.taskId)
      assert.deepStrictEqual(yield* place(second.taskId, 'checkout'), { kind: 'ready' })
      assert.strictEqual(branchOf(root), (yield* spotOf(second.taskId)).branch)
      assert.strictEqual((yield* spotOf(second.taskId)).returnsTo, 'main')
    }).pipe(Effect.provide(byHand()))
  })

  it.live('asks about uncommitted changes, never switching under them, and waits until they are committed', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      const task = yield* drafted(projectId, 'Fix the login')
      writeFileSync(join(root, 'README.md'), '# Mine\n')
      writeFileSync(join(root, 'notes.txt'), 'todo\n')
      const asked = yield* place(task.taskId, 'checkout')
      assert.deepInclude(asked, { kind: 'asks' })
      if (asked.kind !== 'asks') return
      // Only what git tracks is a change: the untracked file is counted, and holds nothing back (DEV-322).
      assert.deepInclude(asked.ask, { holdup: 'changes', files: ['README.md'], branch: 'main', base: 'main' })
      assert.deepStrictEqual(asked.ask.untracked, { count: 1, folders: [] })
      assert.strictEqual(branchOf(root), 'main')
      assert.strictEqual(git(root, 'stash', 'list'), '')

      // Waiting, as the person answered: nothing switches until they commit.
      const waiting = answered(asked, 'wait')
      assert.deepInclude(yield* place(task.taskId, 'checkout', waiting), { kind: 'changes' })
      assert.strictEqual(git(root, 'diff', '--name-only'), 'README.md')
      assert.strictEqual(git(root, 'ls-files', '--others', '--exclude-standard'), 'notes.txt')
      git(root, 'add', '.')
      git(root, 'commit', '-q', '-m', 'Mine')
      assert.deepStrictEqual(yield* place(task.taskId, 'checkout', waiting), { kind: 'ready' })
      assert.strictEqual(branchOf(root), (yield* spotOf(task.taskId)).branch)
    }).pipe(Effect.provide(byHand()))
  })

  it.live('takes a checkout with only untracked files without asking, and leaves them as they are (DEV-322)', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      const task = yield* drafted(projectId, 'Fast-forward dev')
      mkdirSync(join(root, 'Claude outputs'))
      writeFileSync(join(root, 'Claude outputs', 'design.png'), 'png')
      writeFileSync(join(root, 'Vrankly.code-workspace'), '{}\n')
      const untracked = () => git(root, '-c', 'core.quotePath=false', 'ls-files', '--others', '--exclude-standard')
      assert.deepStrictEqual(yield* place(task.taskId, 'checkout'), { kind: 'ready' })
      const taken = yield* spotOf(task.taskId)
      assert.strictEqual(branchOf(root), taken.branch)
      assert.strictEqual(untracked(), 'Claude outputs/design.png\nVrankly.code-workspace')

      // Settled, it goes back over them: they were never the task's, nor in its way.
      yield* settle(task.taskId)
      assert.strictEqual(yield* giveBackSpot(yield* spotOf(task.taskId)), 'back')
      assert.strictEqual(branchOf(root), 'main')
      assert.strictEqual(untracked(), 'Claude outputs/design.png\nVrankly.code-workspace')
    }).pipe(Effect.provide(byHand()))
  })

  it.live('names tracked changes and counts untracked files by the folders most are in; midway, waits for git’s step', () => {
    const root = repository()
    // A name git would quote, were it not read as it is: one with a quote in it, or, where Windows won't name a file so, one
    // not in ASCII, which git quotes too while core.quotePath is on, as it is unless set.
    const quoted = process.platform === 'win32' ? 'naïve.txt' : 'q"uote.txt'
    writeFileSync(join(root, quoted), 'one\n')
    git(root, 'add', '.')
    git(root, 'commit', '-q', '-m', 'Quote')
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      const task = yield* drafted(projectId, 'Fix the login')
      writeFileSync(join(root, 'README.md'), '# Mine\n')
      writeFileSync(join(root, quoted), 'two\n')
      for (const [folder, count] of [
        ['dist', 5],
        ['build', 3],
        ['tmp', 1],
      ] as const) {
        mkdirSync(join(root, folder))
        for (let n = 0; n < count; n++) writeFileSync(join(root, folder, `out-${n}.js`), '')
      }
      writeFileSync(join(root, 'notes.txt'), 'todo\n')
      const asked = yield* place(task.taskId, 'checkout')
      assert.deepInclude(asked.kind === 'asks' ? asked.ask : {}, {
        holdup: 'changes',
        files: ['README.md', quoted],
        untracked: { count: 10, folders: ['dist', 'build'] },
      })

      // In the middle of a merge, with nothing git tracks changed: it waits for the merge, and there is nothing to commit.
      git(root, 'checkout', '--', 'README.md', quoted)
      writeFileSync(join(root, '.git', 'MERGE_HEAD'), `${git(root, 'rev-parse', 'HEAD')}\n`)
      const merging = yield* place(task.taskId, 'checkout')
      assert.deepInclude(merging.kind === 'asks' ? merging.ask : {}, { holdup: 'changes', files: [], midway: 'merge' })
      assert.strictEqual(branchOf(root), 'main')
      // Asked to wait, it waits for the merge to finish, not for a commit.
      const name = (yield* spotOf(task.taskId)).name
      assert.deepStrictEqual(yield* place(task.taskId, 'checkout', answered(merging, 'wait')), {
        kind: 'changes',
        repository: name,
        midway: 'merge',
      })
      rmSync(join(root, '.git', 'MERGE_HEAD'))

      // A cherry-pick of several commits, the one it stopped on committed by hand: still under way, as git says it is.
      const midwayOf = (placed: Placed) => (placed.kind === 'asks' ? placed.ask.midway : placed.kind)
      mkdirSync(join(root, '.git', 'sequencer'))
      writeFileSync(join(root, '.git', 'sequencer', 'todo'), 'pick 26c8291 One\npick ae7c344 Two\n')
      assert.strictEqual(midwayOf(yield* place(task.taskId, 'checkout')), 'cherry-pick')
      writeFileSync(join(root, '.git', 'sequencer', 'todo'), 'revert 26c8291 One\n')
      assert.strictEqual(midwayOf(yield* place(task.taskId, 'checkout')), 'revert')
      rmSync(join(root, '.git', 'sequencer'), { recursive: true })
      // Patches being applied are git am's, not a rebase.
      mkdirSync(join(root, '.git', 'rebase-apply'))
      writeFileSync(join(root, '.git', 'rebase-apply', 'applying'), '')
      assert.strictEqual(midwayOf(yield* place(task.taskId, 'checkout')), 'am')
      rmSync(join(root, '.git', 'rebase-apply', 'applying'))
      assert.strictEqual(midwayOf(yield* place(task.taskId, 'checkout')), 'rebase')
      rmSync(join(root, '.git', 'rebase-apply'), { recursive: true })
      assert.deepStrictEqual(yield* place(task.taskId, 'checkout'), { kind: 'ready' })
    }).pipe(Effect.provide(byHand()))
  })

  it.live('waits where git won’t switch over files it doesn’t track as it starts, and says so giving the checkout back', () => {
    const root = repository()
    // Main has a docs folder and a file foo; the person's branch has neither, nor main's README.md.
    mkdirSync(join(root, 'docs'))
    writeFileSync(join(root, 'docs', 'a.md'), '# A\n')
    writeFileSync(join(root, 'foo'), 'foo\n')
    git(root, 'add', '.')
    git(root, 'commit', '-q', '-m', 'Docs and foo')
    git(root, 'switch', '-q', '-c', 'mine')
    git(root, 'rm', '-q', '-r', 'README.md', 'docs', 'foo')
    git(root, 'commit', '-q', '-m', 'None of them')
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      const task = yield* drafted(projectId, 'Fix the login')
      const asked = yield* place(task.taskId, 'checkout')
      assert.deepInclude(asked.kind === 'asks' ? asked.ask : {}, { holdup: 'branch', branch: 'mine' })
      const name = (yield* spotOf(task.taskId)).name
      const switching = answered(asked, 'switch')
      // Each untracked file or folder of the person's that main's would overwrite: asked of git before anything is taken, and
      // the task waits, never failing to start.
      for (const [make, over] of [
        [() => writeFileSync(join(root, 'README.md'), '# My own notes\n'), 'README.md'],
        [() => writeFileSync(join(root, 'docs'), 'a file where main has a folder\n'), 'docs'],
        [() => (mkdirSync(join(root, 'foo')), writeFileSync(join(root, 'foo', 'bar'), 'mine\n')), 'foo/'],
      ] as const) {
        make()
        assert.deepStrictEqual(yield* place(task.taskId, 'checkout', switching), { kind: 'overwrites', repository: name, files: [over] })
        assert.strictEqual(branchOf(root), 'mine')
        assert.strictEqual((yield* spotOf(task.taskId)).state, 'preparing')
        rmSync(join(root, over), { recursive: true })
      }
      assert.deepStrictEqual(yield* place(task.taskId, 'checkout', switching), { kind: 'ready' })
      yield* settle(task.taskId)
      assert.strictEqual(yield* giveBackSpot(yield* spotOf(task.taskId)), 'back')

      // Taken from main, then given back where main's file foo would lose the person's untracked foo/bar, and where main's
      // README.md would overwrite theirs: it stays, said once for each.
      git(root, 'switch', '-q', 'main')
      const told = new Set<string>()
      const once = (spot: { readonly id: string }) => (told.has(spot.id) ? true : (told.add(spot.id), false))
      for (const [title, make, over] of [
        ['Dark mode', () => (mkdirSync(join(root, 'foo')), writeFileSync(join(root, 'foo', 'bar'), 'mine\n')), 'foo/'],
        ['Light mode', () => writeFileSync(join(root, 'README.md'), '# Mine again\n'), 'README.md'],
        // One git ignores is the person's as much.
        [
          'Dim mode',
          () => {
            writeFileSync(join(root, '.git', 'info', 'exclude'), 'README.md\n')
            writeFileSync(join(root, 'README.md'), '# Mine, ignored\n')
          },
          'README.md',
        ],
      ] as const) {
        const other = yield* drafted(projectId, title)
        assert.deepStrictEqual(yield* place(other.taskId, 'checkout'), { kind: 'ready' })
        const taken = yield* spotOf(other.taskId)
        git(root, 'rm', '-q', over.replace(/\/$/, ''))
        git(root, 'commit', '-q', '-m', `No ${over}`)
        make()
        yield* settle(other.taskId)
        assert.strictEqual(yield* giveBackSpot(yield* spotOf(other.taskId), once), 'changes')
        assert.strictEqual(yield* giveBackSpot(yield* spotOf(other.taskId), once), 'changes')
        assert.strictEqual(branchOf(root), taken.branch)
        const stays = (yield* notices(other.threadId)).filter((one) => one.title === `${taken.name} stays on ${taken.branch}`)
        assert.deepStrictEqual(
          stays.map((one) => one.description),
          [`Going back to main would overwrite ${over}, which git doesn’t track. It goes back once it’s moved or removed.`],
        )
        rmSync(join(root, over), { recursive: true })
        assert.strictEqual(yield* giveBackSpot(yield* spotOf(other.taskId), once), 'back')
        assert.strictEqual(branchOf(root), 'main')
      }
    }).pipe(Effect.provide(byHand()))
  })

  it.live('names, giving the checkout back, what the task made there and didn’t commit, never the person’s untracked files', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      writeFileSync(join(root, 'notes.txt'), 'mine\n')
      const task = yield* drafted(projectId, 'Fix the login')
      assert.deepStrictEqual(yield* place(task.taskId, 'checkout'), { kind: 'ready' })
      const taken = yield* spotOf(task.taskId)
      // Made while it worked there, and never committed.
      mkdirSync(join(root, 'src'))
      writeFileSync(join(root, 'src', 'new.ts'), 'export {}\n')
      writeFileSync(join(root, 'util.ts'), 'export {}\n')
      yield* settle(task.taskId)
      assert.strictEqual(yield* giveBackSpot(yield* spotOf(task.taskId)), 'back')
      assert.strictEqual(branchOf(root), 'main')
      const back = (yield* notices(task.threadId)).find((one) => one.title === `${taken.name} is back on main`)
      assert.strictEqual(
        back?.description,
        'src/new.ts and util.ts, made while the task worked here and not committed, stay in your checkout.',
      )
      assert.strictEqual(readFileSync(join(root, 'notes.txt'), 'utf8'), 'mine\n')
    }).pipe(Effect.provide(byHand()))
  })

  it.live('asks about a branch of the person’s own, and goes back to it; or starts from it', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      git(root, 'switch', '-q', '-c', 'feature/onboarding')
      writeFileSync(join(root, 'onboarding.ts'), 'export {}\n')
      git(root, 'add', '.')
      git(root, 'commit', '-q', '-m', 'Onboarding')
      const feature = git(root, 'rev-parse', 'HEAD')
      const switched = yield* drafted(projectId, 'Fix the login')
      const asked = yield* place(switched.taskId, 'checkout')
      assert.deepInclude(asked, { kind: 'asks' })
      if (asked.kind === 'asks') assert.deepInclude(asked.ask, { holdup: 'branch', branch: 'feature/onboarding', base: 'main' })
      assert.strictEqual(branchOf(root), 'feature/onboarding')

      // Checked out from main, as answered; back on the person's branch once settled.
      assert.deepStrictEqual(yield* place(switched.taskId, 'checkout', answered(asked, 'switch')), { kind: 'ready' })
      assert.strictEqual(git(root, 'rev-parse', 'HEAD'), git(root, 'rev-parse', 'main'))
      yield* settle(switched.taskId)
      assert.strictEqual(yield* giveBackSpot(yield* spotOf(switched.taskId)), 'back')
      assert.strictEqual(branchOf(root), 'feature/onboarding')

      // Started from the person's branch: its branch begins at that branch's head.
      const built = yield* drafted(projectId, 'Onboarding copy')
      const again = yield* place(built.taskId, 'checkout')
      assert.deepStrictEqual(yield* place(built.taskId, 'checkout', answered(again, 'from_branch')), { kind: 'ready' })
      assert.strictEqual(git(root, 'rev-parse', 'HEAD'), feature)
      assert.strictEqual((yield* spotOf(built.taskId)).baseCommit, feature)
    }).pipe(Effect.provide(byHand()))
  })

  it.live('settled with changes left in it, stays on its branch and says so once; switched by the person, is left there', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      const task = yield* drafted(projectId, 'Fix the login')
      yield* place(task.taskId, 'checkout')
      const taken = yield* spotOf(task.taskId)
      writeFileSync(join(root, 'README.md'), '# Edited\n')
      yield* settle(task.taskId)
      const told = new Set<string>()
      const once = (spot: { readonly id: string }) => (told.has(spot.id) ? true : (told.add(spot.id), false))
      assert.strictEqual(yield* giveBackSpot(yield* spotOf(task.taskId), once), 'changes')
      assert.strictEqual(yield* giveBackSpot(yield* spotOf(task.taskId), once), 'changes')
      assert.strictEqual(branchOf(root), taken.branch)
      assert.strictEqual(git(root, 'diff', '--name-only'), 'README.md')
      const stays = (yield* notices(task.threadId)).filter((one) => one.title === `${taken.name} stays on ${taken.branch}`)
      assert.strictEqual(stays.length, 1)
      assert.include(stays[0]?.description ?? '', 'README.md has uncommitted changes. It goes back to main once they’re committed.')

      // The person moves it themselves: it stays where they put it, and the task holds it no longer.
      git(root, 'switch', '-q', '-c', 'mine')
      assert.strictEqual(yield* giveBackSpot(yield* spotOf(task.taskId), once), 'back')
      assert.strictEqual(branchOf(root), 'mine')
      assert.notStrictEqual((yield* spotOf(task.taskId)).returnedAt, null)
    }).pipe(Effect.provide(byHand()))
  })

  it.live('moves a draft that hasn’t started between its worktree and the checkout, as its plan says', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      // Drafted in a worktree, started Local: the worktree goes, unused, with its branch.
      const task = yield* drafted(projectId, 'Fix the login', 'worktree')
      const worktree = yield* spotOf(task.taskId)
      assert.isTrue(existsSync(worktree.path))
      assert.deepStrictEqual(yield* place(task.taskId, 'checkout'), { kind: 'ready' })
      assert.isFalse(existsSync(worktree.path))
      assert.deepInclude(yield* spotOf(task.taskId), { kind: 'checkout', state: 'ready', path: worktree.repository })

      // Drafted Local, started in a worktree: one is made now, and the checkout is left alone.
      const other = yield* drafted(projectId, 'Dark mode')
      const on = branchOf(root)
      assert.deepStrictEqual(yield* place(other.taskId, 'worktree'), { kind: 'ready' })
      const made = yield* spotOf(other.taskId)
      assert.deepInclude(made, { kind: null, state: 'ready' })
      assert.notStrictEqual(made.path, made.repository)
      assert.strictEqual(git(made.path, 'branch', '--show-current'), made.branch)
      assert.strictEqual(branchOf(root), on)
    }).pipe(Effect.provide(byHand()))
  })

  it.live('keeps a draft’s worktree where it holds files or commits of its own as the task starts Local, and says so', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      // Files git's config here leaves out of what it says hasn't been committed count too.
      git(root, 'config', 'status.showUntrackedFiles', 'no')
      const files = yield* drafted(projectId, 'Fix the login', 'worktree')
      const first = yield* spotOf(files.taskId)
      writeFileSync(join(first.path, 'notes.md'), 'theirs\n')
      assert.deepStrictEqual(yield* place(files.taskId, 'checkout'), { kind: 'ready' })
      assert.strictEqual(readFileSync(join(first.path, 'notes.md'), 'utf8'), 'theirs\n')
      assert.strictEqual(branchOf(first.path), first.branch)
      assert.deepInclude(yield* spotOf(files.taskId), { kind: 'checkout', state: 'ready', path: first.repository })
      const [stays] = (yield* notices(files.threadId)).filter((one) => String(one.title).endsWith('its worktree stays'))
      assert.strictEqual(
        stays?.description,
        `notes.md has uncommitted changes there. It is at ${first.path}, for you to look through and remove.`,
      )
      yield* settle(files.taskId)
      yield* giveBackSpot(yield* spotOf(files.taskId))

      const commits = yield* drafted(projectId, 'Dark mode', 'worktree')
      const second = yield* spotOf(commits.taskId)
      git(second.path, 'switch', '-q', '--detach')
      git(second.path, 'commit', '-q', '--allow-empty', '-m', 'On no branch')
      const commit = git(second.path, 'rev-parse', 'HEAD')
      assert.deepStrictEqual(yield* place(commits.taskId, 'checkout'), { kind: 'ready' })
      assert.strictEqual(git(second.path, 'rev-parse', 'HEAD'), commit)
      assert.include(yield* titles(commits.threadId), `${second.name}: its worktree stays`)
    }).pipe(Effect.provide(byHand()))
  })

  it.live('holds the checkout against a task of another project that added the same folder, and says who is there', () => {
    const root = repository()
    const other = repository()
    return Effect.gen(function* () {
      // One folder, whatever names it.
      const link = join(mkdtempSync(join(tmpdir(), 'althar-link-')), 'checkout')
      symlinkSync(root, link)
      assert.strictEqual(checkoutKey(link), checkoutKey(root))

      const mine = yield* opened(root)
      const theirs = yield* opened(other)
      yield* (yield* Projects).addRepositories(theirs, link)
      const first = yield* drafted(mine, 'Dark mode')
      const second = yield* drafted(theirs, 'Fix the login', 'checkout', [basename(other), basename(root)])
      assert.deepStrictEqual(yield* place(first.taskId, 'checkout'), { kind: 'ready' })
      const by = { taskId: first.taskId, title: 'Dark mode' }
      assert.deepStrictEqual(yield* place(second.taskId, 'checkout'), { kind: 'taken', by })
      assert.deepStrictEqual(yield* localTakenFor(second.taskId), by)
      // It waits for all of them: its other repository's checkout isn't taken meanwhile.
      assert.strictEqual(branchOf(other), 'main')
      assert.strictEqual(branchOf(root), (yield* spotOf(first.taskId)).branch)

      yield* settle(first.taskId)
      assert.deepStrictEqual(yield* place(second.taskId, 'checkout'), { kind: 'ready' })
      const [own, shared] = yield* spotsOf(second.taskId)
      assert.strictEqual(branchOf(other), own?.branch)
      assert.strictEqual(branchOf(root), shared?.branch)
    }).pipe(Effect.provide(byHand()))
  })

  it.live('keeps a settled task’s checkout while anything of it is still at work, and gives it back once all of it has stopped', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      const first = yield* drafted(projectId, 'Dark mode')
      const second = yield* drafted(projectId, 'Fix the login')
      yield* place(first.taskId, 'checkout')
      const held = (yield* spotOf(first.taskId)).branch
      // Not settled, or opened again: its checkout is its own.
      assert.strictEqual(yield* giveBackSpot(yield* spotOf(first.taskId)), 'held')

      yield* settle(first.taskId)
      const working = new Set([first.taskId])
      const atWork = Effect.sync(() => working)
      const by = { taskId: first.taskId, title: 'Dark mode' }
      assert.deepStrictEqual(yield* place(second.taskId, 'checkout', [], undefined, atWork), { kind: 'taken', by })
      assert.strictEqual(yield* giveBackSpot(yield* spotOf(first.taskId), undefined, atWork), 'held')
      assert.strictEqual(branchOf(root), held)
      assert.isNull((yield* spotOf(first.taskId)).returnedAt)

      working.delete(first.taskId)
      assert.deepStrictEqual(yield* place(second.taskId, 'checkout', [], undefined, atWork), { kind: 'ready' })
      assert.strictEqual(branchOf(root), (yield* spotOf(second.taskId)).branch)
    }).pipe(Effect.provide(byHand()))
  })

  it.live('holds a removed project’s checkout until its task has stopped, then gives it back, for its folder in another project', () => {
    const root = repository()
    const other = repository()
    return Effect.gen(function* () {
      const removed = yield* opened(root)
      const first = yield* drafted(removed, 'Dark mode')
      assert.deepStrictEqual(yield* place(first.taskId, 'checkout'), { kind: 'ready' })
      const held = (yield* spotOf(first.taskId)).branch
      yield* (yield* Projects).remove(removed)

      // Its folder, added to another project: what the removed project's task still runs there keeps it. (Opened as a
      // project of its own, the folder brings the removed one back, and the task is its own again.)
      const again = yield* opened(other)
      yield* (yield* Projects).addRepositories(again, root)
      const second = yield* drafted(again, 'Fix the login', 'checkout', [basename(root)])
      const working = new Set([first.taskId])
      const atWork = Effect.sync(() => working)
      const by = { taskId: first.taskId, title: 'Dark mode' }
      assert.deepStrictEqual(yield* place(second.taskId, 'checkout', [], undefined, atWork), { kind: 'taken', by })
      assert.deepStrictEqual(yield* localTakenFor(second.taskId), by)
      assert.strictEqual(yield* giveBackSpot(yield* spotOf(first.taskId), undefined, atWork), 'held')
      assert.strictEqual(branchOf(root), held)

      // Stopped: it goes back, and the next task takes it.
      working.delete(first.taskId)
      assert.deepStrictEqual(yield* place(second.taskId, 'checkout', [], undefined, atWork), { kind: 'ready' })
      assert.isNotNull((yield* spotOf(first.taskId)).returnedAt)
      assert.strictEqual(branchOf(root), (yield* spotOf(second.taskId)).branch)
      assert.strictEqual(git(root, 'rev-parse', `${(yield* spotOf(second.taskId)).branch}`), git(root, 'rev-parse', 'main'))
    }).pipe(Effect.provide(byHand()))
  })

  it.live('lets a removed project’s checkout go as it is where it has changes, and the next task asks about them', () => {
    const root = repository()
    const other = repository()
    return Effect.gen(function* () {
      const removed = yield* opened(root)
      const first = yield* drafted(removed, 'Dark mode')
      yield* place(first.taskId, 'checkout')
      const held = (yield* spotOf(first.taskId)).branch
      writeFileSync(join(root, 'README.md'), '# Its last edit\n')
      yield* (yield* Projects).remove(removed)

      // Nothing switches under the changes, and nothing is left holding it with no thread to say why.
      assert.strictEqual(yield* giveBackSpot(yield* spotOf(first.taskId)), 'left')
      assert.isNotNull((yield* spotOf(first.taskId)).returnedAt)
      assert.strictEqual(branchOf(root), held)
      assert.include(git(root, 'status', '--porcelain'), 'README.md')
      // Looked at again, it is left alone.
      assert.strictEqual(yield* giveBackSpot(yield* spotOf(first.taskId)), 'back')
      assert.strictEqual(branchOf(root), held)

      // The next task, of another project that added the folder: opened as a project of its own, it would bring the removed one back.
      const again = yield* opened(other)
      yield* (yield* Projects).addRepositories(again, root)
      const second = yield* drafted(again, 'Fix the login', 'checkout', [basename(root)])
      assert.isNull(yield* localTakenFor(second.taskId))
      const asked = yield* place(second.taskId, 'checkout')
      assert.deepInclude(asked.kind === 'asks' ? asked.ask : {}, { holdup: 'changes', branch: held, files: ['README.md'] })
      assert.strictEqual(branchOf(root), held)
    }).pipe(Effect.provide(byHand()))
  })

  it.live('places a removed project’s task again as the project comes back: in a worktree where its checkout went back', () => {
    const root = repository()
    return Effect.gen(function* () {
      const removed = yield* opened(root)
      const first = yield* drafted(removed, 'Dark mode')
      yield* place(first.taskId, 'checkout')
      const held = (yield* spotOf(first.taskId)).branch
      yield* (yield* Projects).remove(removed)
      assert.strictEqual(yield* giveBackSpot(yield* spotOf(first.taskId)), 'back')
      assert.strictEqual(branchOf(root), 'main')

      // Its folder added again, the project is back; as its lead would start, the task carries on beside the checkout.
      assert.strictEqual(yield* opened(root), removed)
      assert.isTrue(yield* placeBroughtBack(first.taskId))
      const spot = yield* spotOf(first.taskId)
      assert.deepInclude(spot, { kind: null, branch: held, returnedAt: null })
      assert.notStrictEqual(spot.path, root)
      assert.strictEqual(branchOf(spot.path), held)
      assert.strictEqual(branchOf(root), 'main')
      assert.isNull(yield* holderOf(root, 'another'))
      assert.deepInclude((yield* notices(first.threadId)).at(-1), {
        title: `${basename(root)}: carries on in a worktree`,
        description: `On ${held}, as your checkout went back when the project was removed.`,
      })
      // Placed once: its lead starting again changes nothing.
      assert.isFalse(yield* placeBroughtBack(first.taskId))
      assert.strictEqual((yield* spotOf(first.taskId)).path, spot.path)
    }).pipe(Effect.provide(byHand()))
  })

  it.live('places a removed project’s task again as the project comes back: in the checkout where it was let go on its branch', () => {
    const root = repository()
    return Effect.gen(function* () {
      const removed = yield* opened(root)
      const first = yield* drafted(removed, 'Dark mode')
      yield* place(first.taskId, 'checkout')
      const held = (yield* spotOf(first.taskId)).branch
      writeFileSync(join(root, 'README.md'), '# Its last edit\n')
      yield* (yield* Projects).remove(removed)
      assert.strictEqual(yield* giveBackSpot(yield* spotOf(first.taskId)), 'left')

      // Still on its branch, with its changes: the checkout is the task's again, as it was before the project was removed.
      assert.strictEqual(yield* opened(root), removed)
      assert.isFalse(yield* placeBroughtBack(first.taskId))
      assert.deepInclude(yield* spotOf(first.taskId), { kind: 'checkout', path: root, branch: held, returnedAt: null })
      assert.deepInclude(yield* holderOf(root, 'another'), { taskId: first.taskId })
      assert.strictEqual(branchOf(root), held)
      assert.include(git(root, 'status', '--porcelain'), 'README.md')
    }).pipe(Effect.provide(byHand()))
  })

  it.live('takes no checkout while git won’t switch another of the task’s over a file the person doesn’t track there', () => {
    const app = repository()
    const api = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(app)
      yield* (yield* Projects).addRepositories(projectId, api)
      // The api's checkout is on a branch of the person's with no README.md, and their own README.md beside it, untracked.
      git(api, 'switch', '-q', '-c', 'mine')
      git(api, 'rm', '-q', 'README.md')
      git(api, 'commit', '-q', '-m', 'No README')
      writeFileSync(join(api, 'README.md'), '# My own notes\n')
      const task = yield* drafted(projectId, 'Fix the login', 'checkout', [basename(app), basename(api)])
      const [, inApi] = yield* spotsOf(task.taskId)
      const asked = yield* place(task.taskId, 'checkout')
      assert.deepInclude(asked.kind === 'asks' ? asked.ask : {}, { repository: inApi?.name, holdup: 'branch' })
      // Switching it would overwrite their README.md: it waits, and the app's checkout, which could be taken, isn't.
      assert.deepStrictEqual(yield* place(task.taskId, 'checkout', answered(asked, 'switch')), {
        kind: 'overwrites',
        repository: inApi?.name ?? '',
        files: ['README.md'],
      })
      assert.deepStrictEqual([branchOf(app), branchOf(api)], ['main', 'mine'])
      assert.deepStrictEqual(
        (yield* spotsOf(task.taskId)).map((spot) => spot.state),
        ['preparing', 'preparing'],
      )
    }).pipe(Effect.provide(byHand()))
  })

  it.live('asks about each repository’s checkout in turn, and again about one that changed since the person answered', () => {
    const app = repository()
    const api = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(app)
      yield* (yield* Projects).addRepositories(projectId, api)
      for (const root of [app, api]) git(root, 'switch', '-q', '-c', 'feature/mine')
      const task = yield* drafted(projectId, 'Fix the login', 'checkout', [basename(app), basename(api)])
      const [inApp, inApi] = yield* spotsOf(task.taskId)
      const about = (placed: Placed) => (placed.kind === 'asks' ? `${placed.ask.repository} on ${placed.ask.branch}` : placed.kind)

      const first = yield* place(task.taskId, 'checkout')
      assert.strictEqual(about(first), `${inApp?.name} on feature/mine`)
      const one = answered(first, 'from_branch')
      // The answer was for the first only: the second is asked about, and nothing is taken until it is answered.
      const second = yield* place(task.taskId, 'checkout', one)
      assert.strictEqual(about(second), `${inApi?.name} on feature/mine`)
      assert.deepStrictEqual([branchOf(app), branchOf(api)], ['feature/mine', 'feature/mine'])
      const both = [...one, ...answered(second, 'switch')]

      // The person moves the first meanwhile: they answered for the branch they saw, so it is asked about again.
      git(app, 'switch', '-q', '-c', 'feature/other')
      assert.strictEqual(about(yield* place(task.taskId, 'checkout', both)), `${inApp?.name} on feature/other`)
      assert.strictEqual(branchOf(app), 'feature/other')
      // Back on it, with a commit since: starting from it was for the commit they saw.
      git(app, 'switch', '-q', 'feature/mine')
      git(app, 'commit', '-q', '--allow-empty', '-m', 'More')
      const now = yield* place(task.taskId, 'checkout', both)
      assert.strictEqual(about(now), `${inApp?.name} on feature/mine`)
      assert.deepStrictEqual([branchOf(app), branchOf(api)], ['feature/mine', 'feature/mine'])

      // Answered as it is now: both are taken, the first from its branch as it is, the second from main.
      const fresh = [...answered(now, 'from_branch'), ...answered(second, 'switch')]
      assert.deepStrictEqual(yield* place(task.taskId, 'checkout', fresh), { kind: 'ready' })
      assert.deepStrictEqual([branchOf(app), branchOf(api)], [inApp?.branch, inApi?.branch])
      assert.strictEqual(git(app, 'rev-parse', 'HEAD'), git(app, 'rev-parse', 'feature/mine'))
      assert.strictEqual(git(api, 'rev-parse', 'HEAD'), git(api, 'rev-parse', 'main'))
    }).pipe(Effect.provide(byHand()))
  })
})

describe('a task moved to a worktree before it starts, its checkout taken', () => {
  it.live('leaves the checkout as the person had it, and works in a worktree on its branch', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      const task = yield* drafted(projectId, 'Fix the login')
      yield* place(task.taskId, 'checkout')
      const taken = yield* spotOf(task.taskId)
      // The person's, made since: nothing of the task has run there.
      writeFileSync(join(root, 'notes.txt'), 'mine\n')

      assert.deepStrictEqual(yield* place(task.taskId, 'worktree'), { kind: 'ready' })
      const moved = yield* spotOf(task.taskId)
      assert.deepInclude(moved, { kind: null, state: 'ready', branch: taken.branch, returnsTo: null })
      assert.notStrictEqual(moved.path, root)
      assert.strictEqual(git(moved.path, 'branch', '--show-current'), taken.branch)
      assert.isFalse(existsSync(join(moved.path, 'notes.txt')))
      assert.strictEqual(branchOf(root), 'main')
      assert.strictEqual(git(root, 'status', '--porcelain'), '?? notes.txt')
    }).pipe(Effect.provide(byHand()))
  })

  it.live('waits while the person’s changes keep the checkout on its branch, and starts nowhere until they are committed', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      const task = yield* drafted(projectId, 'Fix the login')
      yield* place(task.taskId, 'checkout')
      const taken = yield* spotOf(task.taskId)
      writeFileSync(join(root, 'README.md'), '# Mine\n')

      assert.deepStrictEqual(yield* place(task.taskId, 'worktree'), { kind: 'changes', repository: taken.name })
      assert.deepInclude(yield* spotOf(task.taskId), { kind: 'checkout', state: 'ready', returnedAt: null })
      assert.strictEqual(branchOf(root), taken.branch)
      assert.strictEqual(git(root, 'diff', '--name-only'), 'README.md')

      // Committed on the task's branch, it goes with the task; the checkout goes back.
      git(root, 'commit', '-q', '-am', 'Mine')
      const mine = git(root, 'rev-parse', 'HEAD')
      assert.deepStrictEqual(yield* place(task.taskId, 'worktree'), { kind: 'ready' })
      assert.strictEqual(git((yield* spotOf(task.taskId)).path, 'rev-parse', 'HEAD'), mine)
      assert.strictEqual(branchOf(root), 'main')
    }).pipe(Effect.provide(byHand()))
  })
})

describe('a move out of a checkout cut short once it has gone back', () => {
  /** A task that took its checkout, and whose worktree can't be made: a file is where task folders go. */
  const cutShort = (work: (root: string, folders: string) => void) => {
    const root = repository()
    const folders = join(mkdtempSync(join(tmpdir(), 'althar-in-the-way-')), 'worktrees')
    const layer = Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { localEvery: Duration.hours(1), worktreeRoot: folders })))
    const cut = Effect.gen(function* () {
      const task = yield* drafted(yield* opened(root), 'Fix the login')
      yield* place(task.taskId, 'checkout')
      const taken = yield* spotOf(task.taskId)
      work(root, folders)
      rmSync(folders, { recursive: true, force: true })
      writeFileSync(folders, 'in the way\n')
      assert.strictEqual((yield* Effect.exit(place(task.taskId, 'worktree')))._tag, 'Failure')
      // The checkout is the person's again, and the record says so.
      assert.strictEqual(branchOf(root), 'main')
      assert.notStrictEqual((yield* spotOf(task.taskId)).returnedAt, null)
      return { ...task, taken }
    })
    return { root, folders, layer, cut }
  }

  it.live('takes the checkout again where its plan is Local once more, never working on the person’s own branch', () => {
    const { root, layer, cut } = cutShort(() => {})
    return Effect.gen(function* () {
      const task = yield* cut
      assert.deepStrictEqual(yield* place(task.taskId, 'checkout'), { kind: 'ready' })
      const again = yield* spotOf(task.taskId)
      assert.deepInclude(again, { kind: 'checkout', state: 'ready', returnedAt: null, returnsTo: 'main', branch: task.taken.branch })
      assert.strictEqual(branchOf(root), again.branch)
    }).pipe(Effect.provide(layer))
  })

  it.live('makes the worktree on its branch, with what was committed there, once it can', () => {
    const { root, folders, layer, cut } = cutShort((root) => {
      writeFileSync(join(root, 'README.md'), '# Mine\n')
      git(root, 'commit', '-q', '-am', 'Mine')
    })
    return Effect.gen(function* () {
      const task = yield* cut
      const tip = git(root, 'rev-parse', task.taken.branch)
      rmSync(folders)
      // Whichever way its plan says by now: with work on its branch, it never starts anew.
      assert.deepStrictEqual(yield* place(task.taskId, 'checkout'), { kind: 'ready' })
      const moved = yield* spotOf(task.taskId)
      assert.deepInclude(moved, { kind: null, state: 'ready', returnedAt: null, branch: task.taken.branch })
      assert.strictEqual(git(moved.path, 'rev-parse', 'HEAD'), tip)
      assert.strictEqual(branchOf(root), 'main')
    }).pipe(Effect.provide(layer))
  })

  it.live('carries a running task’s move on as it is tried again', () => {
    const { root, folders, layer } = cutShort(() => {})
    return Effect.gen(function* () {
      const task = yield* drafted(yield* opened(root), 'Fix the login')
      yield* place(task.taskId, 'checkout')
      rmSync(folders, { recursive: true, force: true })
      writeFileSync(folders, 'in the way\n')
      assert.strictEqual((yield* Effect.exit(moveToWorktree(task.taskId)))._tag, 'Failure')
      assert.deepInclude(yield* spotOf(task.taskId), { kind: 'checkout', movingTo: 'worktree' })
      assert.notStrictEqual((yield* spotOf(task.taskId)).returnedAt, null)
      rmSync(folders)
      assert.deepStrictEqual(yield* moveToWorktree(task.taskId), { kind: 'moved' })
      const moved = yield* spotOf(task.taskId)
      assert.deepInclude(moved, { kind: null, state: 'ready', returnedAt: null, movingTo: null })
      assert.strictEqual(branchOf(moved.path), moved.branch)
    }).pipe(Effect.provide(layer))
  })

  it.live('takes a checkout the person switched away since again, before its first step starts there', () => {
    const root = repository()
    return Effect.gen(function* () {
      const task = yield* drafted(yield* opened(root), 'Fix the login')
      yield* place(task.taskId, 'checkout')
      const taken = yield* spotOf(task.taskId)
      git(root, 'switch', '-q', 'main')
      assert.deepStrictEqual(yield* place(task.taskId, 'checkout'), { kind: 'ready' })
      assert.strictEqual(branchOf(root), taken.branch)
      // On a branch of theirs, they are asked first, as for any checkout.
      git(root, 'switch', '-q', '-c', 'mine')
      assert.strictEqual((yield* place(task.taskId, 'checkout')).kind, 'asks')
      assert.strictEqual(branchOf(root), 'mine')
    }).pipe(Effect.provide(byHand()))
  })
})

describe('a Local plan', () => {
  const person = Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ id: string }>`SELECT id FROM actors WHERE kind = 'person'`
    return (row?.id ?? '') as ActorId
  })

  const lead = [{ key: 'implement', agentId: 'codex', model: null, skipped: false }] as const

  /** A task planned Local, its lead Codex with no review, started now: whether it runs or waits. */
  const started = (projectId: ProjectId, title: string) =>
    Effect.gen(function* () {
      const plans = yield* Plans
      const task = yield* drafted(projectId, title)
      const actor = yield* person
      const planId = yield* plans.propose({
        projectId,
        taskId: task.taskId,
        steps: lead,
        reason: null,
        actorId: actor,
        end: null,
        held: true,
        worksIn: 'checkout',
      })
      return { ...task, planId, outcome: yield* plans.start(planId, actor) }
    })

  /** Settled as merging it would: done, then its agents and what they ran stopped, in the background (workflow/tasks/leftBehind.ts). */
  const merged = (taskId: string) =>
    Effect.andThen(
      settle(taskId),
      Effect.flatMap(LeftBehind, (left) => left.settled(taskId)),
    )

  /** How a task's latest step stands. */
  const attemptOf = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [now] = yield* sql<{ state: string; holdReason: string | null }>`
        SELECT a.state, a.hold_reason FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
        WHERE r.task_id = ${taskId} ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1`
      return now
    })

  const cardOf = (projectId: string, taskId: string) =>
    Effect.gen(function* () {
      const board = yield* Effect.orDie((yield* Queries).board(projectId))
      return board.tasks.find((task) => task.taskId === taskId)
    })

  /** The task as the coordinator's read_task says it: what it waits for before it starts among the rest (DEV-322). */
  const readByCoordinator = (projectId: ProjectId, taskId: string) =>
    Effect.gen(function* () {
      const threadId = yield* (yield* Coordinator).thread(projectId)
      return yield* callTool({ role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }, 'read_task', { task: taskId })
    })

  it.live('waits on its card for the task in the checkout, and starts once that one is settled', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      const firstTitle = 'Dark mode [lead:finish]'
      const first = yield* started(projectId, firstTitle)
      assert.strictEqual(first.outcome, 'running')
      const second = yield* started(projectId, 'Fix the login')
      assert.strictEqual(second.outcome, 'waiting')
      const waiting = yield* until(
        cardOf(projectId, second.taskId),
        (card) => card?.waitsForCheckout != null,
        'the second task waits for the checkout',
      )
      assert.deepStrictEqual(waiting?.waitsForCheckout, { why: 'taken', by: { taskId: first.taskId, title: firstTitle } })
      assert.deepInclude(waiting, { phase: 'running', local: true, continues: true })
      assert.include(
        yield* readByCoordinator(projectId, second.taskId),
        `It hasn't started: it works Local, and waits for ${firstTitle}, which works in the person's checkout now.`,
      )
      assert.deepInclude(waiting?.plan, { worksIn: 'checkout', localTaken: { taskId: first.taskId, title: firstTitle } })

      // Settle a finished task, as merging does: not a step still waiting for its lead's report or a queued reminder.
      yield* until(cardOf(projectId, first.taskId), (card) => card?.phase === 'ready', 'the first task is ready to settle')
      yield* merged(first.taskId)
      yield* until(spotOf(second.taskId), (spot) => spot.state === 'ready', 'the second task takes the checkout')
      assert.strictEqual(branchOf(root), (yield* spotOf(second.taskId)).branch)
      const after = yield* until(cardOf(projectId, second.taskId), (card) => card?.waitsForCheckout == null, 'it no longer waits')
      assert.isTrue(after?.local)
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('gives its checkout back as the person moves it to a worktree while it waits for a place, and its lead never works there', () => {
    const root = repository()
    return Effect.gen(function* () {
      const runs = yield* Runs
      const projectId = yield* opened(root)
      // It waits for the person's changes, as they answered; meanwhile a task of another project has the one place there is.
      writeFileSync(join(root, 'README.md'), '# Mine\n')
      const second = yield* started(projectId, 'Fix the login [lead:wait]')
      const sql = yield* SqlClient.SqlClient
      const [call] = yield* until(
        sql<{ id: string }>`SELECT id FROM attention_requests WHERE task_id = ${second.taskId} AND kind = 'checkout' AND state = 'open'`,
        (rows) => rows.length === 1,
        'Althar asks about the checkout',
      )
      yield* runs.answerCheckout({
        envelope: yield* Runtime.envelope('attention.answer_checkout', {}),
        attentionId: call?.id ?? '',
        answer: 'wait',
      })
      yield* (yield* Busy).set(1)
      const other = yield* started(yield* opened(repository()), 'Dark mode [lead:wait]')
      assert.strictEqual(other.outcome, 'running')
      git(root, 'commit', '-q', '-am', 'Mine')
      const taken = yield* until(spotOf(second.taskId), (spot) => spot.state === 'ready', 'it takes the checkout')
      const stands = attemptOf(second.taskId)
      yield* until(stands, (now) => now?.holdReason === 'machine_busy', 'it waits for a place')
      assert.strictEqual(branchOf(root), taken.branch)

      yield* (yield* Plans).change(second.planId, lead, yield* person, undefined, 'worktree')
      const moved = yield* until(spotOf(second.taskId), (spot) => spot.kind === null, 'it works in a worktree')
      assert.strictEqual(branchOf(root), 'main')
      assert.strictEqual(git(moved.path, 'branch', '--show-current'), taken.branch)
      assert.deepInclude(yield* stands, { state: 'held', holdReason: 'machine_busy' })
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('starts on the lead picked as it was resumed, once it has the checkout it still waited for', () => {
    const root = repository()
    return Effect.gen(function* () {
      const tasks = yield* Tasks
      const projectId = yield* opened(root)
      const first = yield* started(projectId, 'Dark mode [lead:finish]')
      const second = yield* started(projectId, 'Fix the login [lead:wait]')
      yield* until(cardOf(projectId, second.taskId), (card) => card?.waitsForCheckout != null, 'it waits for the checkout')
      yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: second.taskId })
      yield* tasks.resume({
        envelope: yield* Runtime.envelope('task.resume', {}),
        taskId: second.taskId,
        lead: { agentId: 'claude-code', model: 'large', effort: 'high' },
      })
      yield* until(attemptOf(second.taskId), (now) => now?.holdReason === 'checkout', 'it waits again')
      yield* merged(first.taskId)
      const sql = yield* SqlClient.SqlClient
      const [session] = yield* until(
        sql<{ agentId: string; model: string | null; effort: string | null }>`
          SELECT agent_id, model, effort FROM provider_sessions WHERE thread_id = ${second.threadId}`,
        (rows) => rows[0] !== undefined && rows[0].effort !== null,
        'its lead starts',
      )
      assert.deepStrictEqual({ ...session }, { agentId: 'claude-code', model: 'large', effort: 'high' })
      assert.strictEqual(branchOf(root), (yield* spotOf(second.taskId)).branch)
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('starts nowhere in the checkout as it is, stopped while it waits for it and resumed', () => {
    const root = repository()
    return Effect.gen(function* () {
      const tasks = yield* Tasks
      const projectId = yield* opened(root)
      const first = yield* started(projectId, 'Dark mode [lead:finish]')
      const held = branchOf(root)
      const second = yield* started(projectId, 'Fix the login [lead:finish]')
      yield* until(cardOf(projectId, second.taskId), (card) => card?.waitsForCheckout != null, 'it waits for the checkout')
      yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: second.taskId })
      yield* tasks.resume({ envelope: yield* Runtime.envelope('task.resume', {}), taskId: second.taskId })
      // It waits for the checkout again, with no agent started in it.
      const again = yield* until(attemptOf(second.taskId), (now) => now?.holdReason === 'checkout', 'it waits again')
      assert.deepInclude(again, { state: 'held', holdReason: 'checkout' })
      const sql = yield* SqlClient.SqlClient
      assert.lengthOf(yield* sql`SELECT id FROM provider_sessions WHERE thread_id = ${second.threadId}`, 0)
      assert.strictEqual(branchOf(root), held)
      yield* merged(first.taskId)
      const taken = yield* until(spotOf(second.taskId), (spot) => spot.state === 'ready', 'it takes the checkout')
      assert.strictEqual(branchOf(root), taken.branch)
      yield* until(attemptOf(second.taskId), (now) => now?.state === 'succeeded', 'its lead does it')
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('holds a task that waits for the checkout, out of the line, and starts it again once the person says', () => {
    const root = repository()
    return Effect.gen(function* () {
      const plans = yield* Plans
      const projectId = yield* opened(root)
      const first = yield* started(projectId, 'Dark mode [lead:wait]')
      assert.strictEqual(first.outcome, 'running')
      const second = yield* started(projectId, 'Fix the login')
      const waiting = yield* until(cardOf(projectId, second.taskId), (card) => card?.waitsForCheckout != null, 'it waits for the checkout')
      // Its card and its row up next can hold it: the plan still changes, and it is holdable.
      assert.deepInclude(waiting, { planWaits: true, holdable: true })
      assert.isTrue(yield* plans.hold(second.planId, yield* person))
      const held = yield* cardOf(projectId, second.taskId)
      assert.deepInclude(held, { phase: 'held' })
      assert.isUndefined(held?.waitsForCheckout)
      assert.isUndefined(held?.holdable)
      // Started again, it waits for the checkout as before.
      assert.isNotNull(yield* plans.start(second.planId, yield* person))
      const again = yield* until(cardOf(projectId, second.taskId), (card) => card?.waitsForCheckout != null, 'it waits again')
      assert.deepInclude(again, { holdable: true })
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('keeps the checkout from the next task while a settled one’s lead is still in its turn, until it has stopped', () => {
    const lead = holds()
    const root = repository()
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const projectId = yield* opened(root)
      const first = yield* started(projectId, 'Dark mode [lead:slowly]')
      yield* until(
        Effect.map(sessions.running(first.threadId), (one) => Option.exists(one, (on) => on.turnRunning)),
        (seen) => seen,
        'its lead is in its turn',
      )
      const second = yield* started(projectId, 'Fix the login')
      assert.strictEqual(second.outcome, 'waiting')
      const held = (yield* spotOf(first.taskId)).branch

      // Merged while its lead is still at it: what waits for the checkout is looked at many times, and it stays the first's.
      yield* merged(first.taskId)
      yield* Effect.sleep(Duration.millis(800))
      assert.strictEqual((yield* spotOf(second.taskId)).state, 'preparing')
      assert.strictEqual(branchOf(root), held)
      assert.isNull((yield* spotOf(first.taskId)).returnedAt)

      // Its turn over, settling stops it: then the checkout goes back, and the next task takes it.
      lead.open('[lead:slowly]')
      yield* until(spotOf(second.taskId), (spot) => spot.state === 'ready', 'the second task takes the checkout')
      assert.isTrue(Option.isNone(yield* sessions.running(first.threadId)))
      assert.strictEqual(branchOf(root), (yield* spotOf(second.taskId)).branch)
      const sql = yield* SqlClient.SqlClient
      assert.lengthOf(
        yield* sql`SELECT id FROM user_inputs WHERE thread_id = ${first.threadId}
        AND body LIKE 'Your step isn''t done until%'`,
        0,
      )
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', { holds: lead })))))
  })

  it.live('waits, as answered, for the changes in the checkout it asked about, and takes it once they are committed', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      writeFileSync(join(root, 'README.md'), '# Mine\n')
      const task = yield* started(projectId, 'Fix the login')
      const sql = yield* SqlClient.SqlClient
      const [call] = yield* until(
        sql<{ id: string; payload: string }>`
          SELECT id, payload FROM attention_requests WHERE task_id = ${task.taskId} AND kind = 'checkout' AND state = 'open'`,
        (rows) => rows.length === 1,
        'Althar asks about the checkout',
      )
      // What the person saw is kept with the ask: their answer holds for that checkout only.
      const spot = yield* spotOf(task.taskId)
      // The coordinator reads what its card asks, so it starts no other task for the same work meanwhile.
      assert.include(
        yield* readByCoordinator(projectId, task.taskId),
        `It hasn't started: ${spot.name}'s checkout has uncommitted changes on main (1 file git tracks: README.md), and its card asks the person whether to wait until they are committed, or start in a worktree. It starts once they answer: don't start another task for the same work.`,
      )
      assert.deepStrictEqual((JSON.parse(call?.payload ?? '{}') as { seen?: unknown }).seen, {
        spotId: spot.id,
        branch: 'main',
        head: git(root, 'rev-parse', 'HEAD'),
      })
      yield* (yield* Runs).answerCheckout({
        envelope: yield* Runtime.envelope('attention.answer_checkout', {}),
        attentionId: call?.id ?? '',
        answer: 'wait',
      })
      const waiting = yield* until(cardOf(projectId, task.taskId), (card) => card?.waitsForCheckout != null, 'it waits for the commit')
      assert.deepStrictEqual(waiting?.waitsForCheckout, { why: 'changes', repository: spot.name })
      assert.strictEqual(branchOf(root), 'main')
      assert.include(
        yield* readByCoordinator(projectId, task.taskId),
        `It hasn't started: it waits, as the person chose, until the changes in ${spot.name}'s checkout are committed.`,
      )

      git(root, 'commit', '-q', '-am', 'Mine')
      yield* until(spotOf(task.taskId), (one) => one.state === 'ready', 'it takes the checkout')
      assert.strictEqual(branchOf(root), (yield* spotOf(task.taskId)).branch)
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('asks about uncommitted changes as it starts, and starts in a worktree as answered', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      writeFileSync(join(root, 'README.md'), '# Mine\n')
      const task = yield* started(projectId, 'Fix the login')
      assert.strictEqual(task.outcome, 'waiting')
      const sql = yield* SqlClient.SqlClient
      const [call] = yield* until(
        sql<{ id: string; payload: string }>`
          SELECT id, payload FROM attention_requests WHERE task_id = ${task.taskId} AND kind = 'checkout' AND state = 'open'`,
        (rows) => rows.length === 1,
        'Althar asks about the checkout',
      )
      assert.deepInclude(JSON.parse(call?.payload ?? '{}'), { holdup: 'changes', files: ['README.md'] })
      const card = yield* cardOf(projectId, task.taskId)
      assert.strictEqual(card?.phase, 'waiting')

      yield* (yield* Runs).answerCheckout({
        envelope: yield* Runtime.envelope('attention.answer_checkout', {}),
        attentionId: call?.id ?? '',
        answer: 'worktree',
      })
      const spot = yield* until(spotOf(task.taskId), (one) => one.kind === null && one.state === 'ready', 'it works in a worktree')
      assert.notStrictEqual(spot.path, spot.repository)
      // The person's checkout is as they left it.
      assert.strictEqual(branchOf(root), 'main')
      assert.strictEqual(git(root, 'diff', '--name-only'), 'README.md')
      const moved = yield* until(cardOf(projectId, task.taskId), (one) => one?.plan?.worksIn === 'worktree', 'its plan says so')
      assert.isUndefined(moved?.local)
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('waits, as answered, for the merge the checkout is in the middle of to finish, said as that', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      writeFileSync(join(root, '.git', 'MERGE_HEAD'), `${git(root, 'rev-parse', 'HEAD')}\n`)
      const task = yield* started(projectId, 'Fix the login')
      const sql = yield* SqlClient.SqlClient
      const [call] = yield* until(
        sql<{ id: string }>`SELECT id FROM attention_requests WHERE task_id = ${task.taskId} AND kind = 'checkout' AND state = 'open'`,
        (rows) => rows.length === 1,
        'Althar asks about the checkout',
      )
      const spot = yield* spotOf(task.taskId)
      assert.include(
        yield* readByCoordinator(projectId, task.taskId),
        `It hasn't started: ${spot.name}'s checkout is in the middle of a merge on main, and its card asks the person whether to wait until it is finished, or start in a worktree.`,
      )
      yield* (yield* Runs).answerCheckout({
        envelope: yield* Runtime.envelope('attention.answer_checkout', {}),
        attentionId: call?.id ?? '',
        answer: 'wait',
      })
      // It waits for the merge, never for a commit of what didn't change: its card and the coordinator say so.
      const waiting = yield* until(cardOf(projectId, task.taskId), (card) => card?.waitsForCheckout != null, 'it waits for the merge')
      assert.deepStrictEqual(waiting?.waitsForCheckout, { why: 'changes', repository: spot.name, midway: 'merge' })
      assert.include(
        yield* readByCoordinator(projectId, task.taskId),
        `It hasn't started: it waits, as the person chose, until the merge in ${spot.name}'s checkout is finished.`,
      )
      rmSync(join(root, '.git', 'MERGE_HEAD'))
      yield* until(spotOf(task.taskId), (one) => one.state === 'ready', 'it takes the checkout')
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('waits, never failing to start, where git won’t switch over the person’s untracked file, and starts once it’s moved', () => {
    const root = repository()
    // The person's branch has no README.md, and they keep one of their own there, untracked: main's would overwrite it.
    git(root, 'switch', '-q', '-c', 'mine')
    git(root, 'rm', '-q', 'README.md')
    git(root, 'commit', '-q', '-m', 'No README')
    writeFileSync(join(root, 'README.md'), '# My own notes\n')
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      const task = yield* started(projectId, 'Fix the login')
      const sql = yield* SqlClient.SqlClient
      const [call] = yield* until(
        sql<{ id: string }>`SELECT id FROM attention_requests WHERE task_id = ${task.taskId} AND kind = 'checkout' AND state = 'open'`,
        (rows) => rows.length === 1,
        'Althar asks about the branch',
      )
      yield* (yield* Runs).answerCheckout({
        envelope: yield* Runtime.envelope('attention.answer_checkout', {}),
        attentionId: call?.id ?? '',
        answer: 'switch',
      })
      const spot = yield* spotOf(task.taskId)
      const waiting = yield* until(cardOf(projectId, task.taskId), (card) => card?.waitsForCheckout != null, 'it waits for the file')
      assert.deepStrictEqual(waiting?.waitsForCheckout, { why: 'changes', repository: spot.name, overwrites: ['README.md'] })
      assert.notStrictEqual(waiting?.phase, 'settled')
      assert.include(
        yield* readByCoordinator(projectId, task.taskId),
        `It hasn't started: git won't switch ${spot.name}'s checkout to the task's branch over README.md, which git doesn't track there and the branch has. It starts by itself once it is moved or removed.`,
      )
      assert.strictEqual(branchOf(root), 'mine')
      assert.strictEqual(readFileSync(join(root, 'README.md'), 'utf8'), '# My own notes\n')
      rmSync(join(root, 'README.md'))
      yield* until(spotOf(task.taskId), (one) => one.state === 'ready', 'it takes the checkout')
      assert.strictEqual(branchOf(root), (yield* spotOf(task.taskId)).branch)
    }).pipe(Effect.provide(withQueries()))
  })
})

describe('the coordinator planning where a task works', () => {
  it.live('drafts and plans Local as asked, else as the project starts tasks, and says who works there now', () => {
    const root = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(root)
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const access: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
      const sql = yield* SqlClient.SqlClient
      const kindOf = (slug: string) =>
        Effect.map(
          sql<{ kind: string | null }>`SELECT w.kind FROM folders w JOIN tasks k ON k.id = w.task_id WHERE k.slug = ${slug}`,
          ([row]) => row?.kind ?? null,
        )
      const planOf = (slug: string) =>
        Effect.map(
          sql<{ parameters: string }>`
            SELECT p.parameters FROM task_plans p JOIN tasks k ON k.id = p.task_id WHERE k.slug = ${slug} AND p.state = 'proposed'`,
          ([row]) => JSON.parse(row?.parameters ?? '{}') as { worksIn?: string; worksInWhy?: string },
        )

      // A worktree, as projects start tasks unless the person chose otherwise.
      yield* callTool(access, 'draft_task', { title: 'Tidy the README' })
      assert.strictEqual(yield* kindOf('tidy-the-readme'), null)
      // Local, as the coordinator said; its plan stays so without saying it again.
      yield* callTool(access, 'draft_task', { title: 'Fix the login', works_in: 'local' })
      assert.strictEqual(yield* kindOf('fix-the-login'), 'checkout')
      assert.match(
        yield* callTool(access, 'propose_plan', { task: 'fix-the-login', lead: { agent: 'codex' } }),
        /^Planned fix-the-login\. It works Local, in the person’s checkout\./,
      )
      assert.strictEqual((yield* planOf('fix-the-login')).worksIn, 'checkout')

      // The person starts new tasks Local: a task drafted with nothing said works there.
      const actor = (yield* Instance).personId
      yield* (yield* Policies).set(projectId, { worksIn: 'checkout' }, actor)
      yield* callTool(access, 'draft_task', { title: 'Dark mode' })
      assert.strictEqual(yield* kindOf('dark-mode'), 'checkout')

      // Another task works Local: planning Local says it waits for it; a worktree with why says why on its card.
      yield* place((yield* sql<{ id: string }>`SELECT id FROM tasks WHERE slug = 'fix-the-login'`)[0]?.id ?? '', 'checkout')
      assert.match(
        yield* callTool(access, 'propose_plan', { task: 'dark-mode', lead: { agent: 'codex' } }),
        /It works Local, so it waits for Fix the login, which works there now/,
      )
      yield* callTool(access, 'propose_plan', {
        task: 'dark-mode',
        lead: { agent: 'codex' },
        works_in: 'worktree',
        works_in_why: 'Fix the login is in your checkout',
      })
      assert.deepInclude(yield* planOf('dark-mode'), { worksIn: 'worktree', worksInWhy: 'Fix the login is in your checkout' })
    }).pipe(Effect.provide(planning()))
  })
})

describe('a task’s folders when the person chooses another place for them (DEV-145)', () => {
  /** Where task folders go changes each time it is read, as if a change of place landed between any two reads. */
  const restless = Effect.gen(function* () {
    const config = yield* RuntimeConfig
    const places = [mkdtempSync(join(tmpdir(), 'althar-here-')), mkdtempSync(join(tmpdir(), 'althar-there-'))]
    let reads = 0
    Object.defineProperty(config, 'worktreeRoot', { get: () => places[reads++ % 2], configurable: true })
    return places
  })

  const pathsOf = (taskId: string) =>
    Effect.flatMap(
      SqlClient.SqlClient,
      (sql) => sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${taskId} AND kind IS NULL ORDER BY created_at, rowid`,
    )

  it.live('keeps a new task’s repositories side by side in one folder, whatever changes while it is made', () => {
    const app = repository()
    const api = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(app)
      yield* (yield* Projects).addRepositories(projectId, api)
      yield* restless
      const task = yield* drafted(projectId, 'Fix the login', 'worktree', [basename(app), basename(api)])
      const paths = (yield* pathsOf(task.taskId)).map((row) => dirname(row.path))
      assert.strictEqual(paths.length, 2)
      assert.strictEqual(paths[0], paths[1])
    }).pipe(Effect.provide(byHand()))
  })

  it.live('makes a Local task’s later worktree beside its first, not in the place chosen since', () => {
    const app = repository()
    const api = repository()
    return Effect.gen(function* () {
      const projectId = yield* opened(app)
      yield* (yield* Projects).addRepositories(projectId, api)
      const task = yield* drafted(projectId, 'Fix the login', 'checkout', [basename(app), basename(api)])
      yield* restless
      // Both of its repositories move to worktrees, one after the other, the place changing between them.
      assert.deepStrictEqual(yield* place(task.taskId, 'worktree'), { kind: 'ready' })
      const paths = yield* pathsOf(task.taskId)
      assert.strictEqual(paths.length, 2)
      assert.strictEqual(dirname(paths[0]?.path ?? ''), dirname(paths[1]?.path ?? ''))
      for (const one of paths) assert.isTrue(existsSync(one.path))
    }).pipe(Effect.provide(byHand()))
  })
})
