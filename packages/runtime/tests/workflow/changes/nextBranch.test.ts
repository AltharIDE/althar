import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { NoChangeToOpen } from '../../../src/kit/errors/errors'
import { Runs } from '../../../src/workflow/runs/runs'
import { endTurn, until } from '../../support/support'
import { commitIn, git, lands, mainMoves, merged, onGitHub, runtimeWith, worked } from '../../support/workedTask'

/*
 * A worktree's move onto its next pull request's branch (ADR-034): made off to the side, so its folder and its branch stay as
 * they were whatever stops it, and recorded where a stop came between git's switch and the record.
 */

/** Nothing of what follows a lead's turn runs by itself. */
const QUIET = Duration.hours(1)

const on = (path: string) => git(path, 'rev-parse', '--abbrev-ref', 'HEAD')

const asideOf = (path: string) => join(git(path, 'rev-parse', '--path-format=absolute', '--git-common-dir'), 'althar-moving')

/** How a folder stands, with each branch it was ever on: a move that doesn't go through leaves all of it. */
const standing = (path: string) => ({
  on: on(path),
  been: git(path, 'reflog', 'show', '--format=%H %gs', 'HEAD'),
  changed: git(path, 'status', '--porcelain'),
  branches: git(path, 'for-each-ref', '--format=%(refname) %(objectname)', 'refs/heads', 'refs/althar/switching'),
  aside: existsSync(asideOf(path)) ? readdirSync(asideOf(path)) : [],
})

const opens = (taskId: string) => Effect.flatMap(Runs, (runs) => runs.publish(taskId, 'person'))
const refused = (taskId: string) => Effect.map(Effect.flip(opens(taskId)), (error) => error as NoChangeToOpen)

interface Task {
  readonly taskId: string
  readonly path: string
  readonly branch: string
}

const recorded = (task: Task) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ id: string; branch: string; state: string }>`
          SELECT id, branch, state FROM folders WHERE task_id = ${task.taskId} ORDER BY created_at, rowid`
  })

/** The branch of a task's next pull request, made with its commits as a move makes it, and marked: a stop came before its record. */
const cutShort = (bare: string, task: Task, folderId: string) => {
  const { path, branch } = task
  const fresh = `${branch}-2`
  git(path, 'fetch', '-q', bare, 'main')
  const base = git(path, 'rev-parse', 'FETCH_HEAD')
  const source = git(path, 'rev-parse', branch)
  const after = git(bare, 'rev-parse', branch)
  git(path, 'checkout', '-q', '-b', fresh, base)
  git(path, 'cherry-pick', `${after}..${source}`)
  const made = git(path, 'rev-parse', 'HEAD')
  const move = { source, made, base, follows: null, commits: 2 }
  const mark = git(path, 'commit-tree', '-p', made, '-p', source, '-m', JSON.stringify(move), `${made}^{tree}`)
  git(path, 'update-ref', `refs/althar/switching/${folderId}/${fresh}`, mark)
  return { fresh, made }
}

const marks = (path: string) => git(path, 'for-each-ref', 'refs/althar/switching')
const noneMarked = (path: string) =>
  until(
    Effect.sync(() => marks(path)),
    (left) => left === '',
  )

/** A program of git's to sign with that does something in a folder first, once, as another at work there would meanwhile. */
const signsAfter = (path: string, does: string) => {
  const at = mkdtempSync(join(tmpdir(), 'althar-signs-'))
  const script = `#!/bin/sh\ncat > /dev/null\nif [ ! -e '${at}/did' ]; then touch '${at}/did'; cd '${path}' && unset GIT_DIR GIT_INDEX_FILE GIT_WORK_TREE; ${does}; fi\necho '[GNUPG:] SIG_CREATED ' >&2\necho made-up-for-a-test\n`
  writeFileSync(join(at, 'signs'), script)
  chmodSync(join(at, 'signs'), 0o755)
  git(path, 'config', 'gpg.format', 'openpgp')
  git(path, 'config', 'gpg.program', join(at, 'signs'))
  git(path, 'config', 'commit.gpgsign', 'true')
}

describe('a move onto the next pull request’s branch that doesn’t go through', () => {
  it.live(
    'leaves the folder where it was where a commit conflicts, and opens once its lead merged main in by hand, though main went on',
    () => {
      const { working, bare, github } = onGitHub()
      return Effect.gen(function* () {
        const task = yield* merged(working, bare, github)
        const landed = git(task.path, 'diff', '--name-only', `main...${task.branch}`)
        commitIn(task.path, 'warmer.txt', 'Warmer')
        commitIn(task.path, 'slider.txt', 'Slider')
        // Someone writes over what its first one brought, too.
        mainMoves(bare, landed, 'Otherwise since')
        mainMoves(bare, 'slider.txt', 'Theirs')
        const was = standing(task.path)
        assert.deepInclude(yield* refused(task.taskId), { why: 'conflicts', detail: 'slider.txt' })
        assert.deepStrictEqual(standing(task.path), was)
        // As it says: the default branch merged in, then opened again.
        git(task.path, 'fetch', '-q', bare, 'main')
        assert.throws(() => git(task.path, 'merge', '-q', 'FETCH_HEAD'))
        git(task.path, 'checkout', '-q', '--theirs', landed)
        writeFileSync(join(task.path, 'slider.txt'), 'Settled by hand\n')
        git(task.path, 'commit', '-q', '-a', '-m', 'Merge main')
        const head = git(task.path, 'rev-parse', 'HEAD')
        mainMoves(bare, 'slider.txt', 'Theirs again')
        yield* opens(task.taskId)
        assert.strictEqual(github.changes[1]?.source, `${task.branch}-2`)
        assert.strictEqual(git(bare, 'rev-parse', `${task.branch}-2`), head)
      }).pipe(Effect.provide(runtimeWith(github, QUIET)))
    },
  )

  it.live('leaves the folder where it was where git can’t sign, and where a file of the person’s is in the way, in git’s words', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* merged(working, bare, github)
      commitIn(task.path, 'slider.txt', 'Slider')
      // As where the person's signing agent is locked.
      git(task.path, 'config', 'gpg.format', 'openpgp')
      git(task.path, 'config', 'gpg.program', join(task.path, 'no-such-program'))
      git(task.path, 'config', 'commit.gpgsign', 'true')
      const was = standing(task.path)
      assert.deepInclude(yield* Effect.flip(opens(task.taskId)), { _tag: 'GitFailed' })
      assert.deepStrictEqual(standing(task.path), was)
      git(task.path, 'config', 'commit.gpgsign', 'false')
      mainMoves(bare, 'notes.txt', 'Main’s notes')
      writeFileSync(join(task.path, 'notes.txt'), 'The person’s own\n')
      const withIt = standing(task.path)
      const inTheWay = yield* Effect.flip(opens(task.taskId))
      assert.deepInclude(inTheWay, { _tag: 'GitFailed' })
      assert.include(String((inTheWay as { stderr?: string }).stderr), 'notes.txt')
      assert.deepStrictEqual(standing(task.path), withIt)
      assert.strictEqual(readFileSync(join(task.path, 'notes.txt'), 'utf8'), 'The person’s own\n')
      assert.lengthOf(github.changes, 1)
    }).pipe(Effect.provide(runtimeWith(github, QUIET)))
  })

  // Not on Windows: what happens meanwhile is a shell script git signs with.
  it.live.skipIf(process.platform === 'win32')('moves nothing where the folder went to another branch, or on, as it was made', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* merged(working, bare, github)
      commitIn(task.path, 'slider.txt', 'Slider')
      signsAfter(task.path, 'git checkout -q -b mine')
      assert.deepInclude(yield* refused(task.taskId), { why: 'elsewhere', branch: task.branch, on: 'mine' })
      assert.deepInclude(standing(task.path), { on: 'mine', changed: '', aside: [] })
      git(task.path, 'checkout', '-q', task.branch)
      signsAfter(task.path, 'git -c commit.gpgsign=false commit -q --allow-empty -m Meanwhile')
      assert.deepInclude(yield* refused(task.taskId), { why: 'working' })
      assert.strictEqual(git(task.path, 'log', '-1', '--format=%s', task.branch), 'Meanwhile')
      assert.strictEqual(on(task.path), task.branch)
      assert.strictEqual(git(task.path, 'branch', '--list', `${task.branch}-*`), '')
      assert.strictEqual(marks(task.path), '')
    }).pipe(Effect.provide(runtimeWith(github, QUIET)))
  })

  it.live('goes back at once where the record fails, and is made again at the next press', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* merged(working, bare, github)
      const head = commitIn(task.path, 'slider.txt', 'Slider')
      const sql = yield* SqlClient.SqlClient
      yield* sql`CREATE TRIGGER stop BEFORE UPDATE OF branch ON folders BEGIN SELECT RAISE(ABORT, 'stopped here'); END`
      yield* Effect.flip(opens(task.taskId))
      assert.deepStrictEqual([on(task.path), git(task.path, 'rev-parse', 'HEAD'), marks(task.path)], [task.branch, head, ''])
      assert.strictEqual(git(task.path, 'branch', '--list', `${task.branch}-2`), '')
      yield* sql`DROP TRIGGER stop`
      yield* opens(task.taskId)
      assert.strictEqual(github.changes[1]?.source, `${task.branch}-2`)
      assert.strictEqual(git(task.path, 'log', '-1', '--format=%s', `${task.branch}-2`), 'Slider')
      assert.strictEqual(marks(task.path), '')
    }).pipe(Effect.provide(runtimeWith(github, QUIET)))
  })

  // Not on Windows: what keeps the folder from going back is a shell script of a filter's.
  it.live.skipIf(process.platform === 'win32')(
    'stays marked where the record fails and it can’t go back, and the next press records it',
    () => {
      const { working, bare, github } = onGitHub()
      return Effect.gen(function* () {
        const task = yield* merged(working, bare, github)
        commitIn(task.path, 'slider.txt', 'Slider')
        const [readme] = git(task.path, 'ls-tree', '--name-only', 'main').split('\n')
        const file = readme ?? assert.fail('nothing on main')
        mainMoves(bare, file, 'Main’s own words')
        // It writes main's of a file as the folder goes there, and never the old one again.
        git(task.path, 'config', 'filter.once.smudge', `sh -c 'read -r all; echo "$all"; case "$all" in Main*) ;; *) exit 1 ;; esac'`)
        git(task.path, 'config', 'filter.once.clean', 'cat')
        git(task.path, 'config', 'filter.once.required', 'true')
        const common = git(task.path, 'rev-parse', '--path-format=absolute', '--git-common-dir')
        mkdirSync(join(common, 'info'), { recursive: true })
        writeFileSync(join(common, 'info', 'attributes'), `${file} filter=once\n`)
        const sql = yield* SqlClient.SqlClient
        yield* sql`CREATE TRIGGER stop BEFORE UPDATE OF branch ON folders BEGIN SELECT RAISE(ABORT, 'stopped here'); END`
        yield* Effect.flip(opens(task.taskId))
        assert.strictEqual(on(task.path), `${task.branch}-2`)
        assert.notStrictEqual(marks(task.path), '')
        yield* sql`DROP TRIGGER stop`
        yield* opens(task.taskId)
        assert.strictEqual(github.changes[1]?.source, `${task.branch}-2`)
        assert.strictEqual(marks(task.path), '')
        assert.strictEqual(git(bare, 'log', '--format=%s', `main..${task.branch}-2`), 'Slider')
      }).pipe(Effect.provide(runtimeWith(github, QUIET)))
    },
  )

  it.live('says which files a merge settled by hand, which it would leave behind, and takes them once main is merged in', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* worked(working, 'draft')
      // Its lead merges main before its pull request does, with something of its own in the merge, and pushes none of it.
      mainMoves(bare, 'theirs.txt', 'Theirs')
      git(task.path, 'fetch', '-q', bare, 'main')
      git(task.path, 'merge', '-q', '--no-commit', '--no-ff', 'FETCH_HEAD')
      writeFileSync(join(task.path, 'fits.txt'), 'Only in the merge\n')
      git(task.path, 'add', '-A')
      git(task.path, 'commit', '-q', '-m', 'Merge main')
      commitIn(task.path, 'slider.txt', 'Slider')
      yield* lands(bare, github, task)
      const was = standing(task.path)
      assert.deepInclude(yield* refused(task.taskId), { why: 'conflicts', detail: 'fits.txt' })
      assert.deepStrictEqual(standing(task.path), was)
      git(task.path, 'fetch', '-q', bare, 'main')
      git(task.path, 'merge', '-q', '--no-edit', 'FETCH_HEAD')
      yield* opens(task.taskId)
      assert.strictEqual(git(bare, 'show', `${task.branch}-2:fits.txt`), 'Only in the merge')
      assert.strictEqual(git(bare, 'diff', '--name-only', `main...${task.branch}-2`), 'fits.txt\nslider.txt')
    }).pipe(Effect.provide(runtimeWith(github, QUIET)))
  })

  it.live('leaves out a merge that is git’s own, and what it brought of main, however main went on', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* worked(working, 'draft')
      mainMoves(bare, 'theirs.txt', 'Theirs')
      git(task.path, 'fetch', '-q', bare, 'main')
      git(task.path, 'merge', '-q', '--no-edit', 'FETCH_HEAD')
      commitIn(task.path, 'slider.txt', 'Slider')
      mainMoves(bare, 'theirs.txt', 'Theirs, otherwise')
      yield* lands(bare, github, task)
      yield* opens(task.taskId)
      assert.strictEqual(git(bare, 'log', '--format=%s', `main..${task.branch}-2`), 'Slider')
    }).pipe(Effect.provide(runtimeWith(github, QUIET)))
  })
})

describe('a move onto the next pull request’s branch a stop kept from its record', () => {
  /** A task two commits after its merged pull request, in a runtime that then stops. */
  const stopped = (working: string, bare: string, github: ReturnType<typeof onGitHub>['github'], database: string) =>
    Effect.scoped(
      Effect.gen(function* () {
        const task = yield* merged(working, bare, github)
        commitIn(task.path, 'slider.txt', 'Slider')
        commitIn(task.path, 'warmer.txt', 'Warmer')
        const [folder] = yield* recorded(task)
        return { ...task, folderId: folder?.id ?? '' }
      }).pipe(Effect.provide(runtimeWith(github, QUIET, database))),
    )

  const kept = () => join(mkdtempSync(join(tmpdir(), 'althar-moving-')), 'althar.sqlite')

  it.live('is recorded as Althar next starts, with what its lead went on to there, half a pick of its own included', () => {
    const { working, bare, github } = onGitHub()
    const database = kept()
    return Effect.gen(function* () {
      const task = yield* stopped(working, bare, github, database)
      const { fresh } = cutShort(bare, task, task.folderId)
      // Its lead commits there, then picks one of the old branch's again and is halfway through settling it.
      commitIn(task.path, 'after.txt', 'After')
      writeFileSync(join(task.path, 'slider.txt'), 'Otherwise\n')
      git(task.path, 'commit', '-q', '-a', '-m', 'Otherwise')
      assert.throws(() => git(task.path, 'cherry-pick', `${task.branch}~1`))
      writeFileSync(join(task.path, 'slider.txt'), 'Half settled\n')
      git(task.path, 'add', 'slider.txt')
      const half = standing(task.path)
      yield* Effect.scoped(
        Effect.gen(function* () {
          yield* noneMarked(task.path)
          assert.deepInclude(yield* recorded(task), { id: task.folderId, branch: fresh, state: 'ready' })
          const now = standing(task.path)
          assert.deepStrictEqual([now.on, now.been, now.changed], [half.on, half.been, half.changed])
          assert.strictEqual(git(task.path, 'show', ':slider.txt'), 'Half settled')
          assert.strictEqual(git(task.path, 'rev-parse', 'CHERRY_PICK_HEAD'), git(task.path, 'rev-parse', `${task.branch}~1`))
          git(task.path, 'cherry-pick', '--abort')
          yield* opens(task.taskId)
          assert.strictEqual(github.changes[1]?.source, fresh)
          assert.strictEqual(git(bare, 'log', '--format=%s', `main..${fresh}`), 'Otherwise\nAfter\nWarmer\nSlider')
        }).pipe(Effect.provide(runtimeWith(github, QUIET, database))),
      )
    })
  })

  it.live('goes where the folder never moved, with what was being made off to the side and the mark of a folder that is gone', () => {
    const { working, bare, github } = onGitHub()
    const database = kept()
    return Effect.gen(function* () {
      const task = yield* stopped(working, bare, github, database)
      const { fresh, made } = cutShort(bare, task, task.folderId)
      git(task.path, 'checkout', '-q', task.branch)
      git(task.path, 'update-ref', 'refs/althar/switching/ws_gone/another-2', made)
      git(task.path, 'worktree', 'add', '-q', '--detach', '--no-checkout', join(asideOf(task.path), task.folderId), made)
      mkdirSync(join(asideOf(task.path), 'half'))
      // One of the person's own whose folder isn't there now, as on a disk that isn't plugged in, stays git's to know.
      const theirs = join(mkdtempSync(join(tmpdir(), 'althar-theirs-')), 'theirs')
      git(task.path, 'worktree', 'add', '-q', '--detach', theirs)
      renameSync(theirs, `${theirs}-away`)
      assert.include(git(task.path, 'worktree', 'list', '--porcelain'), 'althar-moving')
      yield* Effect.scoped(
        Effect.gen(function* () {
          yield* noneMarked(task.path)
          yield* until(
            Effect.sync(() => standing(task.path).aside),
            (left) => left.length === 0,
          )
          assert.strictEqual(on(task.path), task.branch)
          assert.strictEqual(git(task.path, 'branch', '--list', fresh), '')
          assert.notInclude(git(task.path, 'worktree', 'list', '--porcelain'), 'althar-moving')
          assert.include(git(task.path, 'worktree', 'list', '--porcelain'), basename(dirname(theirs)))
          yield* opens(task.taskId)
          assert.strictEqual(git(bare, 'log', '--format=%s', `main..${fresh}`), 'Warmer\nSlider')
        }).pipe(Effect.provide(runtimeWith(github, QUIET, database))),
      )
    })
  })

  it.live('is taken up by the press after its pull request was squashed, which opens the next with all of it', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* merged(working, bare, github)
      commitIn(task.path, 'slider.txt', 'Slider')
      const [folder] = yield* recorded(task)
      const { fresh, made } = cutShort(bare, task, folder?.id ?? '')
      yield* opens(task.taskId)
      assert.strictEqual(github.changes[1]?.source, fresh)
      assert.strictEqual(git(bare, 'rev-parse', `${fresh}^{tree}`), git(task.path, 'rev-parse', `${made}^{tree}`))
      assert.deepStrictEqual(yield* recorded(task), [{ id: folder?.id ?? '', branch: fresh, state: 'ready' }])
    }).pipe(Effect.provide(runtimeWith(github, QUIET)))
  })

  it.live('is no change of its lead’s own, as its next turn ends', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* merged(working, bare, github)
      commitIn(task.path, 'slider.txt', 'Slider')
      const [folder] = yield* recorded(task)
      const { fresh } = cutShort(bare, task, folder?.id ?? '')
      yield* endTurn({ threadId: task.threadId, turnId: 'turn_1', state: 'completed', stopReason: 'end_turn' })
      yield* noneMarked(task.path)
      assert.deepStrictEqual(yield* recorded(task), [{ id: folder?.id ?? '', branch: fresh, state: 'ready' }])
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('waits while the folder is on a branch of the person’s, or on none, which the press says', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* merged(working, bare, github)
      commitIn(task.path, 'slider.txt', 'Slider')
      const [folder] = yield* recorded(task)
      const { fresh } = cutShort(bare, task, folder?.id ?? '')
      git(task.path, 'checkout', '-q', '-b', 'mine', 'main')
      assert.deepInclude(yield* refused(task.taskId), { why: 'elsewhere', branch: task.branch, on: 'mine' })
      git(task.path, 'checkout', '-q', '--detach')
      const nowhere = yield* refused(task.taskId)
      assert.deepStrictEqual([nowhere.why, nowhere.on], ['elsewhere', undefined])
      assert.notStrictEqual(marks(task.path), '')
      git(task.path, 'checkout', '-q', fresh)
      yield* opens(task.taskId)
      assert.strictEqual(github.changes[1]?.source, fresh)
    }).pipe(Effect.provide(runtimeWith(github, QUIET)))
  })
})
