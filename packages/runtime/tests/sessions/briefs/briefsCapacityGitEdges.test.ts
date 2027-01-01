import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import {
  blobBase64,
  branchOn,
  commitsOf,
  countBetween,
  currentBranch,
  defaultBranch,
  fetchBranch,
  fetchRemote,
  fetchSpecs,
  git,
  gitExactly,
  gitIn,
  gitOutcome,
  gitWithin,
  gitWithInput,
  hostNameOf,
  ignoredAmong,
  isUnder,
  logBetween,
  namedRemotes,
  onHead,
  patchIdsOf,
  pushTo,
  redactUrl,
  remoteBranches,
  remoteHeads,
  remoteOf,
  remoteUrls,
  untouched,
} from '../../../src/kit/git/git'
import { Instance } from '../../../src/store/instance/instance'
import { checkoutKey, localTakenFor } from '../../../src/workspace/worktrees/local'
import { Policies } from '../../../src/policy/policies'
import { type RunCapacityDependencies, makeRunCapacity } from '../../../src/workflow/runs/capacity'
import type { PlanStep } from '../../../src/store/plans/parameters'
import type { RunRow } from '../../../src/workflow/runs/runRecords'
import { makeSessionBriefs } from '../../../src/sessions/briefs/briefs'
import { canvasesFolderOf } from '../../../src/sessions/state'
import type { ReviewThread, TaskRepository, TaskThread } from '../../../src/sessions/state'
import { addItem } from '../../../src/store/threads/threads'
import { repository, runtime, task } from '../../support/support'

/*
 * The edges of Althar's own git: what it says where a folder is missing, where a
 * remote has nothing, where a name is no commit id, and how remotes are told apart.
 */

const sh = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd, encoding: 'utf8' }).trim()

const commitFile = (cwd: string, file: string) => {
  writeFileSync(join(cwd, file), `${file}\n`)
  sh(cwd, 'add', '.')
  sh(cwd, 'commit', '-q', '-m', `Write ${file}`)
  return sh(cwd, 'rev-parse', 'HEAD')
}

/** A bare repository with the repository's main pushed to it, as a remote to talk to. */
const remoteOfRepository = (cwd: string) => {
  const bare = mkdtempSync(join(tmpdir(), 'althar-bare-'))
  sh(bare, 'init', '-q', '--bare', '-b', 'main')
  sh(cwd, 'push', '-q', bare, 'main')
  return bare
}

const missing = () => join(tmpdir(), 'althar-not-there', `${Math.random()}`)

describe('git run where a folder is gone', () => {
  it.live('fails with what stopped it', () =>
    Effect.gen(function* () {
      const exit = yield* Effect.exit(git(missing(), 'status'))
      assert.isTrue(Exit.isFailure(exit))
    }),
  )

  it.live('tells its code as 128 where it never started', () =>
    Effect.gen(function* () {
      const outcome = yield* gitOutcome(missing(), 'status')
      assert.strictEqual(outcome.code, 128)
    }),
  )

  it.live('tells the code git ended with', () =>
    Effect.gen(function* () {
      const cwd = repository()
      const outcome = yield* gitOutcome(cwd, 'merge-base', '--is-ancestor', 'HEAD', 'HEAD')
      assert.strictEqual(outcome.code, 0)
      const refused = yield* gitOutcome(cwd, 'rev-parse', '--verify', '--quiet', 'nothing')
      assert.strictEqual(refused.code, 1)
    }),
  )
})

describe('git output read exactly', () => {
  it.live('keeps a diff whole, and takes text on its input', () =>
    Effect.gen(function* () {
      const cwd = repository()
      const hashed = yield* gitWithInput(cwd, 'hello\n', 'hash-object', '--stdin')
      const text = yield* gitExactly(cwd, 'cat-file', 'blob', 'HEAD:README.md')
      assert.strictEqual(text, '# Meridian\n')
      assert.match(hashed, /^[0-9a-f]{40,64}\n?$/)
    }),
  )

  it.live('gives a blob as base64, and fails for an object that is none', () =>
    Effect.gen(function* () {
      const cwd = repository()
      const blob = sh(cwd, 'rev-parse', 'HEAD:README.md')
      assert.strictEqual(Buffer.from(yield* blobBase64(cwd, blob), 'base64').toString(), '# Meridian\n')
      const exit = yield* Effect.exit(blobBase64(cwd, '0'.repeat(40)))
      assert.isTrue(Exit.isFailure(exit))
    }),
  )

  it.live('gives no patch ids for no commits', () =>
    Effect.gen(function* () {
      const ids = yield* patchIdsOf(repository(), [])
      assert.strictEqual(ids.size, 0)
    }),
  )
})

describe('which paths git ignores', () => {
  it.live('is none for none asked, or for none ignored', () =>
    Effect.gen(function* () {
      const cwd = repository()
      assert.deepStrictEqual(yield* ignoredAmong(cwd, []), [])
      assert.deepStrictEqual(yield* ignoredAmong(cwd, ['kept.txt']), [])
    }),
  )

  it.live('names those the ignore rules leave out', () =>
    Effect.gen(function* () {
      const cwd = repository()
      writeFileSync(join(cwd, '.gitignore'), 'out/\n')
      assert.deepStrictEqual(yield* ignoredAmong(cwd, ['out/a.txt', 'src/b.txt']), ['out/a.txt'])
    }),
  )

  it.live('fails where it is no repository', () =>
    Effect.gen(function* () {
      const folder = mkdtempSync(join(tmpdir(), 'althar-plain-'))
      const exit = yield* Effect.exit(ignoredAmong(folder, ['a']))
      assert.isTrue(Exit.isFailure(exit))
    }),
  )
})

describe('commits named, asked of git', () => {
  it.live('are none where no name is one name', () =>
    Effect.gen(function* () {
      const cwd = repository()
      assert.deepStrictEqual(yield* commitsOf(cwd, ['two words', 'a:b', '']), [null, null, null])
      assert.deepStrictEqual(yield* commitsOf(cwd, []), [])
    }),
  )

  it.live('are each its commit, or null where git has none, and the same again as asked again', () =>
    Effect.gen(function* () {
      const cwd = repository()
      const head = sh(cwd, 'rev-parse', 'HEAD')
      const asked = ['HEAD', 'no-such-branch', 'two words']
      assert.deepStrictEqual(yield* commitsOf(cwd, asked), [head, null, null])
      assert.deepStrictEqual(yield* commitsOf(cwd, asked), [head, null, null])
      const second = commitFile(cwd, 'more.txt')
      assert.deepStrictEqual(yield* commitsOf(cwd, asked), [second, null, null])
    }),
  )

  it.live('are none where the folder is gone', () =>
    Effect.gen(function* () {
      assert.deepStrictEqual(yield* commitsOf(missing(), ['HEAD']), [null])
    }),
  )
})

describe('commits by something other than their ids', () => {
  it.live('are counted, listed and ordered by git each time', () =>
    Effect.gen(function* () {
      const cwd = repository()
      const base = sh(cwd, 'rev-parse', 'HEAD')
      commitFile(cwd, 'a.txt')
      assert.strictEqual(yield* countBetween(cwd, 'HEAD~1', 'HEAD'), 1)
      assert.strictEqual(yield* countBetween(cwd, base, 'HEAD'), 1)
      assert.strictEqual(yield* logBetween(cwd, 'HEAD~1', 'HEAD', '%s'), 'Write a.txt')
      assert.strictEqual(yield* logBetween(cwd, base, 'HEAD', '%s'), 'Write a.txt')
      assert.isTrue(yield* isUnder(cwd, 'HEAD~1', 'HEAD'))
      assert.isFalse(yield* isUnder(cwd, 'HEAD', 'HEAD~1'))
      assert.isFalse(yield* isUnder(cwd, 'no-such', 'HEAD'))
    }),
  )

  it.live('are not answered for from a failure, which is asked again', () =>
    Effect.gen(function* () {
      const cwd = repository()
      const head = sh(cwd, 'rev-parse', 'HEAD')
      const unknown = 'a'.repeat(40)
      assert.isFalse(yield* isUnder(cwd, unknown, head))
      assert.isFalse(yield* isUnder(cwd, unknown, head))
      const exit = yield* Effect.exit(countBetween(cwd, unknown, head))
      assert.isTrue(Exit.isFailure(exit))
      assert.isTrue(yield* onHead(cwd, head))
      assert.isFalse(yield* onHead(cwd, unknown))
    }),
  )
})

describe('a remote asked about', () => {
  it.live('lists its branches, and where one is', () =>
    Effect.gen(function* () {
      const cwd = repository()
      const head = sh(cwd, 'rev-parse', 'HEAD')
      const bare = remoteOfRepository(cwd)
      const source = { url: bare, header: null }
      assert.deepStrictEqual(yield* remoteHeads(cwd, source), [{ name: 'main', commit: head }])
      assert.strictEqual(yield* branchOn(cwd, source, 'main'), head)
      assert.strictEqual(yield* branchOn(cwd, source, 'absent'), null)
    }),
  )

  it.live('says nothing where it cannot be reached', () =>
    Effect.gen(function* () {
      const cwd = repository()
      const source = { url: missing(), header: null }
      assert.isNull(yield* remoteHeads(cwd, source))
      assert.isUndefined(yield* branchOn(cwd, source, 'main'))
      assert.isFalse(yield* fetchSpecs(cwd, source, ['+refs/heads/main:refs/remotes/x/main']))
    }),
  )

  it.live('is fetched by refspec where it can be', () =>
    Effect.gen(function* () {
      const cwd = repository()
      const bare = remoteOfRepository(cwd)
      assert.isTrue(yield* fetchSpecs(cwd, { url: bare, header: null }, ['+refs/heads/main:refs/remotes/there/main']))
      assert.strictEqual(sh(cwd, 'rev-parse', 'refs/remotes/there/main'), sh(cwd, 'rev-parse', 'HEAD'))
    }),
  )

  it.live('takes a push, replacing a branch only where it is where it was', () =>
    Effect.gen(function* () {
      const cwd = repository()
      const bare = remoteOfRepository(cwd)
      const target = { url: bare, header: null }
      const first = sh(cwd, 'rev-parse', 'HEAD')
      const second = commitFile(cwd, 'next.txt')
      yield* pushTo(cwd, target, 'main')
      assert.strictEqual(sh(bare, 'rev-parse', 'main'), second)
      assert.strictEqual(sh(cwd, 'rev-parse', 'refs/althar/pushed/main'), second)
      const stale = yield* Effect.exit(pushTo(cwd, target, 'main', first, first))
      assert.isTrue(Exit.isFailure(stale))
      yield* pushTo(cwd, target, 'feature', 'HEAD', undefined, 'renamed')
      assert.strictEqual(sh(bare, 'rev-parse', 'renamed'), second)
      yield* pushTo(cwd, target, 'main', second, second)
    }),
  )
})

describe('remotes of a repository', () => {
  it.live('are none to go to where it has none', () =>
    Effect.gen(function* () {
      const cwd = repository()
      assert.isNull(yield* remoteOf(cwd, 'main'))
      assert.deepStrictEqual(yield* remoteUrls(cwd), [])
      assert.deepStrictEqual(yield* namedRemotes(cwd), [])
    }),
  )

  it.live('are the only one, whatever its name', () =>
    Effect.gen(function* () {
      const cwd = repository()
      sh(cwd, 'remote', 'add', 'elsewhere', 'https://user:token@example.com/a/b.git')
      assert.strictEqual(yield* remoteOf(cwd, 'main'), 'elsewhere')
      assert.deepStrictEqual(yield* remoteUrls(cwd), ['https://example.com/a/b.git'])
      assert.deepStrictEqual(yield* namedRemotes(cwd), [{ name: 'elsewhere', url: 'https://example.com/a/b.git' }])
    }),
  )

  it.live('are none to choose among where there are several and none is origin or followed', () =>
    Effect.gen(function* () {
      const cwd = repository()
      sh(cwd, 'remote', 'add', 'one', 'https://example.com/one.git')
      sh(cwd, 'remote', 'add', 'two', 'https://example.com/two.git')
      assert.isNull(yield* remoteOf(cwd, 'main'))
      sh(cwd, 'config', 'branch.main.remote', 'two')
      sh(cwd, 'config', 'branch.main.merge', 'refs/heads/main')
      assert.strictEqual(yield* remoteOf(cwd, 'main'), 'two')
    }),
  )

  it.live('prefer origin among several', () =>
    Effect.gen(function* () {
      const cwd = repository()
      sh(cwd, 'remote', 'add', 'one', 'https://example.com/one.git')
      sh(cwd, 'remote', 'add', 'origin', 'https://example.com/origin.git')
      assert.strictEqual(yield* remoteOf(cwd, 'main'), 'origin')
    }),
  )

  it.live('list their branches, the first one first and the rest by name', () =>
    Effect.gen(function* () {
      const cwd = repository()
      const bare = remoteOfRepository(cwd)
      sh(cwd, 'push', '-q', bare, 'main:zeta', 'main:alpha')
      sh(cwd, 'remote', 'add', 'origin', bare)
      sh(cwd, 'fetch', '-q', 'origin')
      assert.deepStrictEqual(yield* remoteBranches(cwd, 'origin', 'main'), ['main', 'alpha', 'zeta'])
      assert.deepStrictEqual(yield* remoteBranches(cwd, 'gone', 'main'), ['main'])
    }),
  )

  it.live('fetch, or say they could not', () =>
    Effect.gen(function* () {
      const cwd = repository()
      const bare = remoteOfRepository(cwd)
      sh(cwd, 'remote', 'add', 'origin', bare)
      assert.isTrue(yield* fetchRemote(cwd, 'origin'))
      assert.isTrue(yield* fetchBranch(cwd, 'main'))
      assert.isFalse(yield* fetchBranch(cwd, 'absent'))
      assert.isFalse(yield* fetchRemote(cwd, 'nowhere'))
    }),
  )
})

describe('the default branch', () => {
  it.live('is what the remote says, asked outright where git has not seen it', () =>
    Effect.gen(function* () {
      const cwd = repository()
      const bare = remoteOfRepository(cwd)
      sh(cwd, 'remote', 'add', 'origin', bare)
      assert.strictEqual(yield* defaultBranch(cwd), 'main')
    }),
  )

  it.live('is the first usual name that exists where there is no remote', () =>
    Effect.gen(function* () {
      const cwd = repository()
      sh(cwd, 'branch', '-m', 'main', 'trunk')
      assert.strictEqual(yield* defaultBranch(cwd), 'trunk')
      sh(cwd, 'branch', '-m', 'trunk', 'feature')
      assert.strictEqual(yield* defaultBranch(cwd), 'main')
      assert.strictEqual(yield* currentBranch(cwd), 'feature')
      sh(cwd, 'checkout', '-q', '--detach')
      assert.isUndefined(yield* currentBranch(cwd))
    }),
  )
})

describe('how git is started in a folder', () => {
  it('names the git directory outright for a folder in the document portal', () => {
    const at = gitIn('/run/flatpak/doc/abc/code', ['status'])
    assert.deepStrictEqual(at.args.slice(0, 4), ['--git-dir', '/run/flatpak/doc/abc/code/.git', '--work-tree', '/run/flatpak/doc/abc/code'])
    assert.isDefined(at.cwd)
    assert.strictEqual(gitIn('/run/flatpak/doc', ['x']).args[0], '--git-dir')
    assert.deepStrictEqual(gitIn('/run/flatpak/docs', ['status']), { args: ['status'], cwd: '/run/flatpak/docs' })
  })
})

describe('urls of remotes', () => {
  it('lose the credentials they carry', () => {
    assert.strictEqual(redactUrl('https://user:tok@host.test/a.git'), 'https://host.test/a.git')
    assert.strictEqual(redactUrl('git@host.test:a.git'), 'git@host.test:a.git')
  })

  it('name a host where they have one, and none for a path or a drive', () => {
    assert.strictEqual(hostNameOf('https://Git.Example.com/a/b'), 'git.example.com')
    assert.strictEqual(hostNameOf('ssh://git@host.test:22/a'), 'host.test')
    assert.strictEqual(hostNameOf('git@host.test:a/b.git'), 'host.test')
    assert.strictEqual(hostNameOf('https://[::1]/a'), '[::1]')
    assert.isNull(hostNameOf('/srv/git/repo'))
    assert.isNull(hostNameOf('C:\\code\\repo'))
    assert.isNull(hostNameOf(''))
  })
})

void mkdirSync

describe('git that goes wrong while it runs', () => {
  it.live('stops waiting for a command that takes too long, and says so', () =>
    Effect.gen(function* () {
      const cwd = repository()
      const exit = yield* Effect.exit(gitWithin(150, cwd, '-c', 'alias.slow=!sleep 20', 'slow'))
      assert.isTrue(Exit.isFailure(exit))
      assert.match(String(Exit.isFailure(exit) ? exit.cause : ''), /no answer in/)
    }),
  )

  it.live('says how a command ended where a signal ended it', () =>
    Effect.gen(function* () {
      const cwd = repository()
      const exit = yield* Effect.exit(git(cwd, '-c', 'alias.die=!kill -9 $PPID', 'die'))
      assert.isTrue(Exit.isFailure(exit))
    }),
  )

  it.live('stops a command that says more than Althar reads', () =>
    Effect.gen(function* () {
      const cwd = repository()
      writeFileSync(join(cwd, 'big.bin'), Buffer.alloc(17 * 1024 * 1024, 97))
      const blob = sh(cwd, 'hash-object', '-w', 'big.bin')
      const exit = yield* Effect.exit(gitExactly(cwd, 'cat-file', 'blob', blob))
      assert.isTrue(Exit.isFailure(exit))
      assert.match(String(Exit.isFailure(exit) ? exit.cause : ''), /more than Althar reads/)
    }),
  )

  it.live('reads another folder without touching it, and fails where its index cannot be copied', () =>
    Effect.gen(function* () {
      const cwd = repository()
      assert.strictEqual(yield* untouched(cwd, git(cwd, 'rev-parse', '--abbrev-ref', 'HEAD')), 'main')
      rmSync(join(cwd, '.git', 'index'))
      mkdirSync(join(cwd, '.git', 'index'))
      const exit = yield* Effect.exit(untouched(cwd, Effect.void))
      assert.isTrue(Exit.isFailure(exit))
    }),
  )

  it.live('lists no branches for a remote with none', () =>
    Effect.gen(function* () {
      const bare = mkdtempSync(join(tmpdir(), 'althar-bare-'))
      sh(bare, 'init', '-q', '--bare')
      assert.deepStrictEqual(yield* remoteHeads(repository(), { url: bare, header: null }), [])
    }),
  )

  it.live('answers the same ask made at once, once', () =>
    Effect.gen(function* () {
      const cwd = repository()
      const head = sh(cwd, 'rev-parse', 'HEAD')
      const both = yield* Effect.all([commitsOf(cwd, ['HEAD', 'zzz']), commitsOf(cwd, ['HEAD', 'zzz'])], { concurrency: 2 })
      assert.deepStrictEqual(both, [
        [head, null],
        [head, null],
      ])
    }),
  )
})

/** What a session's brief says, for threads made up of a task's own ids, in worktrees that are not there. */
const briefs = Effect.gen(function* () {
  return makeSessionBriefs({ instance: yield* Instance, policies: yield* Policies, threads: new Map() })
})

const copyOf = (over: Partial<TaskRepository> = {}): TaskRepository => ({
  name: 'meridian',
  role: 'app',
  worktree: '/nowhere/meridian',
  branch: 'althar/retry',
  branched: 1,
  baseRef: 'main',
  baseCommit: 'abcdef0123456789abcdef0123456789abcdef01',
  defaultBranch: 'main',
  toward: null,
  within: null,
  local: 0,
  ...over,
})

const threadOf = (
  created: { readonly taskId: string; readonly threadId: string },
  projectId: string,
  over: Partial<TaskThread> = {},
): TaskThread => ({
  role: 'task',
  threadId: created.threadId,
  projectId: projectId as ProjectId,
  taskId: created.taskId,
  title: 'Retry checkout',
  description: '',
  request: null,
  worktree: '/nowhere/meridian',
  branch: 'althar/retry',
  baseRef: 'main',
  baseCommit: null,
  defaultBranch: 'main',
  repositories: [copyOf()],
  cwd: '/nowhere/meridian',
  review: null,
  trust: null,
  ...over,
})

describe('the brief of a helper', () => {
  it.live('says where it works, and what it may change, by whether it has a copy of its own and the change it was handed', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const { project, task: created } = yield* task('Helped')
      const helperOf = (helper: NonNullable<TaskThread['helper']>) =>
        briefFor(threadOf(created, project.projectId, { helper }), { kind: 'start' })
      const named = yield* helperOf({ name: 'Scout', brief: 'Look at the retry.', change: 'Part two', copy: true, writes: true })
      assert.include(named, 'a copy of your own of its change “Part two”')
      assert.include(named, 'kept as a commit for the lead to bring in')
      assert.include(named, 'Look at the retry.')
      const thrown = yield* helperOf({ name: 'Scout', brief: 'Try it.', change: null, copy: true })
      assert.include(thrown, 'a copy of your own of the task’s change')
      assert.include(thrown, 'thrown away, never brought into the lead’s work')
      const shared = yield* helperOf({ name: 'Scout', brief: 'Fix it.', change: 'Part two' })
      assert.include(shared, 'the worktree of its change “Part two”, on althar/retry')
      const whole = yield* helperOf({ name: 'Scout', brief: 'Fix it.', change: null })
      assert.include(whole, 'the worktree of the task’s change, on althar/retry')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('is not repeated after a compaction, as no lead gets it', () =>
    Effect.gen(function* () {
      const { afterCompaction } = yield* briefs
      const { project, task: created } = yield* task('Helped')
      const helper = { name: 'Scout', brief: 'x', change: null }
      assert.isNull(yield* afterCompaction(threadOf(created, project.projectId, { helper })))
    }).pipe(Effect.provide(runtime())),
  )
})

describe('the brief of a lead with helpers', () => {
  it.live('names those at work, and those kept to be asked more with where each one’s last answer is, but none let go', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const sql = yield* SqlClient.SqlClient
      const { project, task: created } = yield* task('Helped')
      const [folder] = yield* sql<{ path: string }>`
        SELECT path FROM folders WHERE task_id = ${created.taskId} AND access = 'write' AND state = 'ready' ORDER BY created_at LIMIT 1`
      const at = new Date().toISOString()
      const helper = (id: string, name: string, state: string, more: Record<string, unknown> = {}) =>
        sql`INSERT INTO helpers ${sql.insert({
          id,
          taskId: created.taskId,
          projectId: project.projectId,
          threadId: `thr_${id}`,
          name,
          brief: 'Read it.',
          agentId: 'claude-code',
          state,
          startedAt: at,
          ...more,
        })}`
      const lead = () => briefFor(threadOf(created, project.projectId), { kind: 'start' })
      assert.notInclude(yield* lead(), 'Your helpers')
      yield* helper('hlp_working', 'Splitter', 'working')
      yield* helper('hlp_once', 'Reader', 'done', { endedAt: at })
      yield* helper('hlp_asked', 'Tester', 'done', { endedAt: at, asks: 2, copyPath: '/nowhere/copy' })
      yield* helper('hlp_gone', 'Gone', 'done', { endedAt: at, letGoAt: at })
      yield* helper('hlp_stopped', 'Stopped', 'stopped', { endedAt: at, letGoAt: at })
      const text = yield* lead()
      assert.include(text, 'Your helpers at work, each on a change it was handed')
      assert.include(text, '"Splitter" on the task’s change. stop_helper stops one.')
      const kept =
        /Your helpers that have ended, kept until this task settles, which ask_helper asks more: (.*)\. stop_helper lets one go\./.exec(
          text,
        )?.[1]
      const scratch = folder === undefined ? null : join(folder.path, '.althar', 'scratch', 'helpers')
      assert.strictEqual(
        kept,
        scratch === null
          ? '"Reader" on the task’s change; "Tester" in a copy of the task’s change'
          : `"Reader" on the task’s change, its last answer whole in ${join(scratch, 'hlp_once.md')}; "Tester" in a copy of the task’s change, its last answer whole in ${join(scratch, 'hlp_asked-3.md')}`,
      )
      assert.notInclude(text, '"Gone"')
      assert.notInclude(text, '"Stopped"')
    }).pipe(Effect.provide(runtime())),
  )
})

describe('the brief of a reviewer', () => {
  const reviewerOf = (
    created: { readonly taskId: string; readonly threadId: string },
    projectId: string,
    over: Partial<ReviewThread> = {},
  ): ReviewThread => ({
    role: 'reviewer',
    threadId: created.threadId,
    projectId: projectId as ProjectId,
    taskId: created.taskId,
    title: 'Retry checkout',
    description: '',
    request: null,
    repositories: [copyOf({ baseCommit: null })],
    cwd: '/nowhere',
    ...over,
  })

  it.live(
    'reads the one copy where it starts, by no path of the workspace’s, and says how to see the change, even where the base is not known',
    () =>
      Effect.gen(function* () {
        const { briefFor } = yield* briefs
        const { project, task: created } = yield* task('Reviewed')
        const text = yield* briefFor(reviewerOf(created, project.projectId), { kind: 'start' })
        // Where it starts: the workspace's review copy, or, reviewing on the task's worker, a copy of its own there at another path.
        assert.include(text, 'The change is in the repository you start in')
        assert.notInclude(text, '/nowhere/meridian')
        assert.include(text, '`git diff HEAD~1` there')
        assert.notInclude(text, 'The lead says')
        const described = yield* briefFor(reviewerOf(created, project.projectId, { description: 'Retry on timeout.' }), { kind: 'start' })
        assert.include(described, 'The task: Retry checkout\n\nRetry on timeout.')
      }).pipe(Effect.provide(runtime())),
  )

  it.live('lists each copy of a change in several repositories, with what the lead says of it', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const { project, task: created } = yield* task('Reviewed')
      yield* addItem({ projectId: project.projectId as ProjectId, threadId: created.threadId }, 'step_result', {
        summary: 'Retries now back off.',
      })
      const text = yield* briefFor(
        reviewerOf(created, project.projectId, {
          repositories: [copyOf({ baseCommit: null }), copyOf({ name: 'api', worktree: '/nowhere/api', baseCommit: 'f'.repeat(40) })],
        }),
        { kind: 'start' },
      )
      assert.include(text, 'The change spans several repositories')
      assert.include(text, '- meridian: /nowhere/meridian, `git diff HEAD~1`')
      assert.include(text, `- api: /nowhere/api, \`git diff ${'f'.repeat(40)}\``)
      assert.include(text, 'The lead says:\nRetries now back off.')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('has no summary of the lead where its report left none', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const { project, task: created } = yield* task('Reviewed')
      yield* addItem({ projectId: project.projectId as ProjectId, threadId: created.threadId }, 'step_result', {})
      const text = yield* briefFor(reviewerOf(created, project.projectId), { kind: 'start' })
      assert.notInclude(text, 'The lead says')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('after a merge, reads what merged, and brings back only what matters or every finding as asked', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const { project, task: created } = yield* task('Merged')
      yield* addItem({ projectId: project.projectId as ProjectId, threadId: created.threadId }, 'step_result', { summary: 'It merged.' })
      const major = yield* briefFor(
        reviewerOf(created, project.projectId, {
          merged: { url: 'https://github.com/meridian/api/pull/7', words: 'pull request #7', bringsBack: 'major' },
          description: 'Why.',
          repositories: [],
        }),
        { kind: 'start' },
      )
      assert.include(major, 'a change that merged already, as pull request #7')
      assert.include(major, 'What merged is in /nowhere: a copy at the merged head')
      assert.include(major, '`git diff HEAD~1` there')
      assert.include(major, 'Only blocking and major findings come back')
      assert.include(major, 'The lead says:\nIt merged.')
      assert.include(major, 'The task: Retry checkout\n\nWhy.')
      const all = yield* briefFor(
        reviewerOf(created, project.projectId, {
          merged: { url: 'https://github.com/meridian/api/pull/7', words: 'pull request #7', bringsBack: 'all' },
        }),
        {
          kind: 'start',
        },
      )
      assert.notInclude(all, 'Only blocking and major findings come back')
      assert.include(all, 'What merged is in /nowhere/meridian')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('reads without a lead report in a review after a merge', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const { project, task: created } = yield* task('Merged')
      const text = yield* briefFor(
        reviewerOf(created, project.projectId, {
          merged: { url: 'https://github.com/meridian/api/pull/7', words: 'pull request #7', bringsBack: 'all' },
        }),
        {
          kind: 'start',
        },
      )
      assert.notInclude(text, 'The lead says')
    }).pipe(Effect.provide(runtime())),
  )
})

describe('the brief of an artifact chat', () => {
  const asArtifact = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE tasks SET artifact_chat = 1 WHERE id = ${taskId}`
    })

  it.live('says what to draw where the artifact is new, and where its folder is', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const { project, task: created } = yield* task('Drawing')
      yield* asArtifact(created.taskId)
      const none = yield* briefFor(threadOf(created, project.projectId, { repositories: [], cwd: '/nowhere/folder' }), { kind: 'start' })
      assert.include(none, 'The person asked for a new artifact')
      assert.include(none, 'Your folder is /nowhere/folder.')
      const one = yield* briefFor(threadOf(created, project.projectId), { kind: 'start' })
      assert.include(one, 'Your folder is /nowhere/meridian: a copy of')
      const several = yield* briefFor(
        threadOf(created, project.projectId, { repositories: [copyOf(), copyOf({ name: 'api', worktree: '/nowhere/api' })] }),
        { kind: 'start' },
      )
      assert.include(several, 'Your folder is /nowhere, which holds copies')
      assert.include(several, '- api: /nowhere/api, at main')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('says why it started afresh, and carries the thread on, unless nothing was said in it yet', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const { project, task: created } = yield* task('Drawing')
      yield* asArtifact(created.taskId)
      const thread = threadOf(created, project.projectId)
      const first = yield* briefFor(thread, { kind: 'start' })
      assert.include(first, "You are an artifact's own chat")
      assert.notInclude(first, 'The thread so far')
      yield* addItem({ projectId: project.projectId as ProjectId, threadId: created.threadId }, 'agent_message', {
        text: 'Here is the draft.',
      })
      const lost = yield* briefFor(thread, { kind: 'handover', lost: true })
      assert.include(lost, 'because the session before was lost')
      assert.include(lost, 'Here is the draft.')
      const moved = yield* briefFor(thread, { kind: 'handover', lost: false })
      assert.include(moved, 'because its folder moved')
      const compacted = yield* briefFor(thread, { kind: 'compaction' })
      assert.include(compacted, 'to keep your context small')
      const again = yield* briefFor(thread, { kind: 'start' })
      assert.include(again, 'because the session before ended')
      assert.include(again, 'Here is the draft.')
    }).pipe(Effect.provide(runtime())),
  )

  it('keeps canvases in the folder that holds the copies where there are several, and in the copy where there is one', () => {
    assert.strictEqual(canvasesFolderOf({ cwd: '/a', repositories: [] }), join('/a', '.althar', 'canvases'))
    assert.strictEqual(canvasesFolderOf({ cwd: '/a', repositories: [copyOf()] }), join('/nowhere/meridian', '.althar', 'canvases'))
    assert.strictEqual(
      canvasesFolderOf({ cwd: '/a', repositories: [copyOf(), copyOf({ worktree: '/nowhere/api' })] }),
      join('/nowhere', '.althar', 'canvases'),
    )
  })
})

describe('the brief of an aside', () => {
  const asAside = (taskId: string, projectId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE tasks SET shelf = 'scratch' WHERE id = ${taskId}`
      yield* sql`INSERT INTO brought_in ${sql.insert({ projectId, key: `k-${taskId}`, kind: 'conversation', tool: 'codex', taskId, createdAt: new Date().toISOString() })}`
    })

  it.live('reads the repositories it has, however many, and where it started', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const { project, task: created } = yield* task('Chat')
      yield* asAside(created.taskId, project.projectId)
      const none = yield* briefFor(threadOf(created, project.projectId, { repositories: [], cwd: '/nowhere/folder' }), { kind: 'start' })
      assert.include(none, 'Read and search /nowhere/folder to answer.')
      assert.include(none, 'brought in from another tool')
      const unknown = yield* briefFor(threadOf(created, project.projectId, { repositories: [copyOf({ baseCommit: null })] }), {
        kind: 'start',
      })
      assert.include(unknown, 'a copy of main, with no branch')
      const known = yield* briefFor(threadOf(created, project.projectId), { kind: 'start' })
      assert.include(known, 'a copy of main at abcdef012345, with no branch')
      const placed = yield* briefFor(threadOf(created, project.projectId, { repositories: [copyOf({ baseCommit: 'abcdef0123456789' })] }), {
        kind: 'start',
      })
      assert.include(placed, 'a copy of main at abcdef012345, with no branch')
      const several = yield* briefFor(
        threadOf(created, project.projectId, { repositories: [copyOf(), copyOf({ name: 'api', worktree: '/nowhere/api' })] }),
        { kind: 'start' },
      )
      assert.include(several, "The project's repositories are side by side")
    }).pipe(Effect.provide(runtime())),
  )

  it.live('says why a fresh session carries it on, with its thread, and a compaction with none', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const { project, task: created } = yield* task('Chat')
      yield* asAside(created.taskId, project.projectId)
      yield* addItem({ projectId: project.projectId as ProjectId, threadId: created.threadId }, 'agent_message', {
        text: 'Earlier answer.',
      })
      const thread = threadOf(created, project.projectId)
      const lost = yield* briefFor(thread, { kind: 'handover', lost: true })
      assert.include(lost, 'because the session before was lost')
      assert.include(lost, 'Earlier answer.')
      assert.include(yield* briefFor(thread, { kind: 'handover', lost: false }), 'because its folder moved')
      assert.include(yield* briefFor(thread, { kind: 'takeover', from: 'codex' }), 'to carry on the conversation')
      const compacted = yield* briefFor(thread, { kind: 'compaction' })
      assert.notInclude(compacted, 'Earlier answer.')
      assert.include(compacted, 'quick chat the person opened')
    }).pipe(Effect.provide(runtime())),
  )
})

describe('the brief of a task', () => {
  it.live('names its changes where it has several, with the repository where they are in several', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const { project, task: created } = yield* task('Parts')
      const one = yield* briefFor(
        threadOf(created, project.projectId, {
          repositories: [copyOf({ change: 'First' }), copyOf({ worktree: '/nowhere/second', change: null })],
        }),
        { kind: 'start' },
      )
      assert.include(one, 'It holds several changes')
      assert.include(one, '- First: /nowhere/meridian')
      assert.include(one, '- Retry checkout: /nowhere/second')
      assert.notInclude(one, '(app)')
      const spread = yield* briefFor(
        threadOf(created, project.projectId, {
          repositories: [copyOf({ change: 'First' }), copyOf({ name: 'api', role: 'service', worktree: '/nowhere/api', change: 'Second' })],
        }),
        { kind: 'start' },
      )
      assert.include(spread, '- First (')
      assert.include(spread, '- Second (')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('says which branch its work goes into, by what the repositories work toward', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const { project, task: created } = yield* task('Toward')
      const one = yield* briefFor(threadOf(created, project.projectId, { repositories: [copyOf({ toward: 'release/1.0' })] }), {
        kind: 'start',
      })
      assert.include(one, 'Bring release/1.0 in by merging it')
      const two = yield* briefFor(
        threadOf(created, project.projectId, {
          repositories: [copyOf({ toward: 'release/1.0' }), copyOf({ name: 'api', worktree: '/nowhere/api', toward: 'release/2.0' })],
        }),
        { kind: 'start' },
      )
      assert.include(two, 'Bring the branch it goes into in by merging it')
      const none = yield* briefFor(threadOf(created, project.projectId), { kind: 'start' })
      assert.include(none, 'Bring the default branch in by merging it')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('names a folder for each kind of checkout, and where a task is carried on or taken over', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const { project, task: created } = yield* task('Local')
      const local = threadOf(created, project.projectId, { repositories: [copyOf({ local: 1 })] })
      assert.include(yield* briefFor(local, { kind: 'start' }), "in the person's own checkout of its repository")
      const localMany = threadOf(created, project.projectId, {
        repositories: [copyOf({ local: 1 }), copyOf({ name: 'api', worktree: '/nowhere/api', local: 1 })],
      })
      assert.include(yield* briefFor(localMany, { kind: 'start' }), "each in the person's own checkout of it")
      assert.include(yield* briefFor(localMany, { kind: 'handover', lost: true }), 'in the same checkouts')
      assert.include(yield* briefFor(localMany, { kind: 'handover', lost: false }), 'in the new checkouts')
      assert.include(yield* briefFor(local, { kind: 'takeover', from: undefined }), 'You are taking over a task, in the same checkout.')
      assert.include(
        yield* briefFor(local, { kind: 'takeover', from: 'codex' }),
        'You are taking over a task from codex, in the same checkout.',
      )
      const plain = threadOf(created, project.projectId, { repositories: [copyOf({ baseCommit: null, branched: 0 })] })
      const worktree = yield* briefFor(plain, { kind: 'handover' })
      assert.include(worktree, 'in the new worktree')
      assert.include(worktree, 'with no branch yet, at main')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('names its worktree where it has no repository of its own', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const { project, task: created } = yield* task('Bare')
      const text = yield* briefFor(threadOf(created, project.projectId, { repositories: [], worktree: '/nowhere/bare' }), { kind: 'start' })
      assert.include(text, 'The worktree is /nowhere/bare.')
    }).pipe(Effect.provide(runtime())),
  )
})

describe('the brief of a coordinator', () => {
  it.live('says the project has no repositories where its folder holds none', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const { project } = yield* task('Plain')
      const text = yield* briefFor(
        {
          role: 'coordinator',
          threadId: 'none',
          projectId: project.projectId as ProjectId,
          projectName: 'Meridian',
          folder: { folder: '/nowhere/coordinator', repositories: [], reads: { allowed: [], denied: [] } },
        },
        { kind: 'start' },
      )
      assert.include(text, 'The project has no repositories yet.')
    }).pipe(Effect.provide(runtime())),
  )
})

const planned = (over: Partial<PlanStep> = {}): PlanStep => ({ key: 'implement', agentId: 'codex', model: 'big', skipped: false, ...over })

/** Run capacity over stand-ins for what it asks of the limits and the agents: only what a test names answers. */
const capacity = (over: { limits?: object; usage?: string; autoModels?: object; agentsHere?: object; steps?: object } = {}) => {
  const room = (leftPercent: number) => ({
    agentId: 'codex',
    accountId: 'a1',
    leftPercent,
    resetsAt: null,
    kind: 'session',
    label: null,
  })
  const limits = {
    route: () => Effect.succeed({ kind: 'direct' }),
    out: () => Effect.succeed(Option.none()),
    nearlyOut: () => Effect.succeed(Option.none()),
    free: () => Effect.succeed(undefined),
    named: (agentId: string, model: string | null) => Effect.succeed({ agent: agentId === 'codex' ? 'Codex' : 'Claude', model }),
    rotates: () => Effect.succeed(false),
    room: () => Effect.succeed(Option.some(room(2))),
    outAccount: () => Effect.succeed(Option.none()),
    pick: () => Effect.succeed({ id: 'a2' }),
    ...over.limits,
  }
  return makeRunCapacity({
    limits,
    usageLimitOfRun: () => Effect.succeed(over.usage ?? 'move'),
    stepsOf: () =>
      Effect.succeed({ implement: planned(), review: planned({ key: 'review', agentId: 'claude-code', model: null }), ...over.steps }),
    autoModels: over.autoModels ?? {},
    agentsHere: over.agentsHere ?? {},
  } as unknown as RunCapacityDependencies)
}

describe('where usage runs low or out', () => {
  const runOf = (created: { readonly taskId: string; readonly threadId: string }, projectId: string) =>
    ({ taskId: created.taskId, threadId: created.threadId, projectId }) as unknown as RunRow

  it.live('keeps the planned agent where the project does not move on, or its model is offered elsewhere, or it has room', () =>
    Effect.gen(function* () {
      const { project, task: created } = yield* task('Capacity')
      const run = runOf(created, project.projectId)
      assert.isUndefined(yield* capacity({ usage: 'wait' }).insteadOf(run, planned()))
      assert.isUndefined(yield* capacity({ limits: { route: () => Effect.succeed({ kind: 'elsewhere' }) } }).insteadOf(run, planned()))
      assert.isUndefined(yield* capacity().insteadOf(run, planned()))
      const nobody = capacity({ limits: { out: () => Effect.succeed(Option.some({ resetsAt: null })) } })
      assert.isUndefined(yield* nobody.insteadOf(run, planned({ model: null })))
    }).pipe(Effect.provide(runtime())),
  )

  it.live('moves the step to the next agent free, and says so in the thread unless asked to be quiet', () =>
    Effect.gen(function* () {
      const { project, task: created } = yield* task('Capacity')
      const run = runOf(created, project.projectId)
      const out = {
        limits: {
          out: () => Effect.succeed(Option.some({ resetsAt: null })),
          free: () => Effect.succeed({ agentId: 'claude-code', model: 'mid', accountId: 'b1', ownWork: true, otherModel: true }),
        },
      }
      const moved = yield* capacity(out).insteadOf(run, planned())
      assert.strictEqual(moved?.agentId, 'claude-code')
      assert.strictEqual(moved?.accountId, 'b1')
      assert.include(moved?.said ?? '', 'No other agent has room on that model')
      const quiet = yield* capacity(out).insteadOf(run, planned({ key: 'review', model: null }), 'review', true)
      assert.strictEqual(quiet?.agentId, 'claude-code')
      const sql = yield* SqlClient.SqlClient
      const [said] = yield* sql<{
        n: number
      }>`SELECT count(*) AS n FROM thread_items WHERE thread_id = ${created.threadId} AND kind = 'notice'`
      assert.strictEqual(said?.n, 1)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('steers a nearly out agent to one with room, and says where it stays when none has', () =>
    Effect.gen(function* () {
      const { project, task: created } = yield* task('Capacity')
      const run = runOf(created, project.projectId)
      const low = {
        nearlyOut: () =>
          Effect.succeed(Option.some({ agentId: 'codex', accountId: 'a1', leftPercent: 2, resetsAt: null, kind: 'session', label: null })),
      }
      const steered = yield* capacity({
        limits: { ...low, free: () => Effect.succeed({ agentId: 'claude-code', model: null, accountId: null, ownWork: false }) },
      }).insteadOf(run, planned({ model: null }))
      assert.include(steered?.said ?? '', 'takes')
      assert.isUndefined(yield* capacity({ limits: low }).insteadOf(run, planned()))
    }).pipe(Effect.provide(runtime())),
  )

  it.live('has no lighter model to go to for an agent on no model, or where choosing one fails', () =>
    Effect.gen(function* () {
      const { project, task: created } = yield* task('Capacity')
      const run = runOf(created, project.projectId)
      assert.isUndefined(yield* capacity().lighterModel(run, 'codex', null))
      const broken = capacity({ autoModels: { lighter: () => Effect.die('no') } })
      assert.isUndefined(yield* broken.lighterModel(run, 'codex', 'big'))
      const found = capacity({ autoModels: { lighter: () => Effect.succeed({ agentId: 'codex', model: 'small' }) } })
      assert.deepStrictEqual(yield* found.lighterModel(run, 'codex', 'big'), { agentId: 'codex', model: 'small' })
    }).pipe(Effect.provide(runtime())),
  )

  it.live('names the service an agent runs on where the registry has it, and none where it has not', () =>
    Effect.gen(function* () {
      const known = capacity({
        agentsHere: { get: () => Effect.succeed({ definition: { service: { name: 'OpenAI', url: 'https://openai.test' } } }) },
      })
      assert.deepStrictEqual(yield* known.serviceOf('codex'), { name: 'OpenAI', url: 'https://openai.test' })
      const unknown = capacity({ agentsHere: { get: () => Effect.fail('nobody') } })
      assert.isUndefined(yield* unknown.serviceOf('codex'))
    }),
  )

  it.live('says in the thread that the work went to another model, as a handover', () =>
    Effect.gen(function* () {
      const { project, task: created } = yield* task('Capacity')
      const sql = yield* SqlClient.SqlClient
      yield* capacity().sayOut(created.threadId, project.projectId as ProjectId, 'Moved.', 'stall', true)
      const [item] = yield* sql<{
        content: string
      }>`SELECT content FROM thread_items WHERE thread_id = ${created.threadId} AND kind = 'notice'`
      assert.include(item?.content ?? '', '"handover":true')
      assert.include(item?.content ?? '', '"about":"stall"')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('moves a session to another account with room, where the project rotates and the account is not out', () =>
    Effect.gen(function* () {
      const { project, task: created } = yield* task('Capacity')
      const run = runOf(created, project.projectId)
      const session = { agentId: 'codex', accountId: 'a1' }
      const roomOf = (id: string, left: number) =>
        Effect.succeed(Option.some({ agentId: 'codex', accountId: id, leftPercent: left, resetsAt: null, kind: 'session', label: null }))
      const rotating = (extra: object = {}) =>
        capacity({ limits: { rotates: () => Effect.succeed(true), room: (id: string) => roomOf(id, id === 'a1' ? 2 : 80), ...extra } })
      const moved = yield* rotating().roomierAccount(run, 'review', session, 'big', created.threadId)
      assert.strictEqual(Option.getOrThrow(moved).accountId, 'a2')
      const noModel = yield* rotating().roomierAccount(run, 'review', session, null, created.threadId)
      assert.isTrue(Option.isSome(noModel))
      const roomy = yield* capacity({ limits: { room: () => roomOf('a1', 90) } }).roomierAccount(
        run,
        'review',
        session,
        'big',
        created.threadId,
      )
      assert.isTrue(Option.isNone(roomy))
      const unknown = yield* capacity({ limits: { room: () => Effect.succeed(Option.none()) } }).roomierAccount(
        run,
        'review',
        session,
        'big',
        created.threadId,
      )
      assert.isTrue(Option.isNone(unknown))
      const out = yield* rotating({ outAccount: () => Effect.succeed(Option.some({})) }).roomierAccount(
        run,
        'settle',
        session,
        'big',
        created.threadId,
      )
      assert.isTrue(Option.isNone(out))
      const fixed = yield* capacity({ limits: { room: () => roomOf('a1', 2) } }).roomierAccount(
        run,
        'settle',
        session,
        'big',
        created.threadId,
      )
      assert.isTrue(Option.isNone(fixed))
      const same = yield* rotating({ pick: () => Effect.succeed({ id: 'a1' }) }).roomierAccount(
        run,
        'review',
        session,
        'big',
        created.threadId,
      )
      assert.isTrue(Option.isNone(same))
      const tight = yield* rotating({ room: () => roomOf('x', 2) }).roomierAccount(run, 'review', session, 'big', created.threadId)
      assert.isTrue(Option.isNone(tight))
    }).pipe(Effect.provide(runtime())),
  )
})

describe('what a task plan item leaves out', () => {
  it.live('is no plan lines in the brief, as for a plan with no entries', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const { project, task: created } = yield* task('Planless')
      yield* addItem({ projectId: project.projectId as ProjectId, threadId: created.threadId }, 'plan', {})
      const text = yield* briefFor(threadOf(created, project.projectId), { kind: 'start' })
      assert.notInclude(text, 'The plan:')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('is listed, entry by entry with its state, where it has some', () =>
    Effect.gen(function* () {
      const { briefFor } = yield* briefs
      const { project, task: created } = yield* task('Planned')
      yield* addItem({ projectId: project.projectId as ProjectId, threadId: created.threadId }, 'plan', {
        entries: [{ content: 'Write the retry', status: 'done' }],
      })
      const text = yield* briefFor(threadOf(created, project.projectId), { kind: 'start' })
      assert.include(text, 'The plan:\n- [done] Write the retry')
      // One of a turn the person undid is no plan any more: the one before it is.
      const sql = yield* SqlClient.SqlClient
      const undone = yield* addItem({ projectId: project.projectId as ProjectId, threadId: created.threadId }, 'plan', {
        entries: [{ content: 'Rewrite it all', status: 'pending' }],
      })
      yield* sql`UPDATE thread_items SET undone_at = ${new Date().toISOString()} WHERE id = ${undone}`
      const again = yield* briefFor(threadOf(created, project.projectId), { kind: 'start' })
      assert.include(again, 'The plan:\n- [done] Write the retry')
      assert.notInclude(again, 'Rewrite it all')
    }).pipe(Effect.provide(runtime())),
  )
})

describe('the checkouts a task would wait for', () => {
  it.live('are none for a task with no folder of its own here', () =>
    Effect.gen(function* () {
      const { task: created } = yield* task('Nowhere')
      assert.isNull(yield* localTakenFor(created.taskId))
    }).pipe(Effect.provide(runtime())),
  )

  it('name a folder by what it is, so the same folder by another path is the same checkout', () => {
    const cwd = repository()
    assert.strictEqual(checkoutKey(cwd), checkoutKey(`${cwd}/.`))
    assert.notStrictEqual(checkoutKey(cwd), checkoutKey(repository()))
    assert.match(checkoutKey(cwd), /^\d+:\d+$/)
    const gone = missing()
    assert.strictEqual(checkoutKey(gone), gone)
  })
})
