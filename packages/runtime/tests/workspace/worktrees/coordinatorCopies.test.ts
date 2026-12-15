import { removeTreeSync } from '@althar/testing'
import { execFileSync } from 'node:child_process'
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, sep } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect, Logger } from 'effect'
import { TestClock } from 'effect/testing'

import { fetchBranch, fetchRemote } from '../../../src/kit/git/git'
import { freshCopy, readsOf } from '../../../src/workspace/worktrees/coordinatorFolder'

/*
 * The coordinator's copies of the project's repositories (ADR-058): each a
 * repository of its own, so what the coordinator's `git fetch` and `git tag`
 * write stays in the copy; and nothing it leaves there, in the git folder or
 * as a link, ever has Althar's own git reach the person's checkout.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd, encoding: 'utf8' }).trim()

/** A path as git prints it, with `/` on Windows too. */
const asGit = (path: string) => path.split(sep).join('/')

/** A remote with `main`, a branch and a tag, the person's clone of it, and where the coordinator's copy goes. */
const place = (format?: 'sha256') => {
  const home = realpathSync(mkdtempSync(join(tmpdir(), 'althar-copies-')))
  const remote = join(home, 'remote.git')
  const seed = join(home, 'seed')
  git(home, 'init', '-q', '--bare', '-b', 'main', ...(format === undefined ? [] : [`--object-format=${format}`]), remote)
  git(home, 'clone', '-q', remote, seed)
  writeFileSync(join(seed, 'README.md'), '# Meridian\n')
  git(seed, 'add', '.')
  git(seed, 'commit', '-qm', 'Start')
  git(seed, 'tag', 'v0.1.0')
  git(seed, 'push', '-q', 'origin', 'main', 'v0.1.0')
  const person = join(home, 'meridian')
  git(home, 'clone', '-q', remote, person)
  // The remote moves on after the person's clone: a new branch, and a tag on it.
  git(seed, 'switch', '-qc', 'feature/retry')
  writeFileSync(join(seed, 'retry.ts'), 'export const retry = 3\n')
  git(seed, 'add', '.')
  git(seed, 'commit', '-qm', 'Retry')
  git(seed, 'tag', 'v0.2.0')
  git(seed, 'push', '-q', 'origin', 'feature/retry', 'v0.2.0')
  const folder = join(home, 'worktrees', 'meridian', '.coordinator')
  mkdirSync(folder, { recursive: true })
  return { home, remote, person, copy: join(folder, 'meridian') }
}

describe("the coordinator's copies", () => {
  it.effect('make SHA-256 copies with the repository’s object format, including the next refresh', () =>
    Effect.gen(function* () {
      const { person, copy } = place('sha256')
      const before = git(person, 'rev-parse', 'HEAD')
      assert.strictEqual(before.length, 64)
      for (let refresh = 0; refresh < 2; refresh++) {
        yield* freshCopy(person, copy, 'main')
        assert.strictEqual(git(copy, 'rev-parse', '--show-object-format'), 'sha256')
        assert.strictEqual(git(copy, 'rev-parse', 'HEAD'), before)
        assert.strictEqual(git(person, 'rev-parse', 'HEAD'), before)
        assert.strictEqual(readFileSync(join(copy, 'README.md'), 'utf8'), '# Meridian\n')
      }
    }),
  )

  it.effect('leave the person’s FETCH_HEAD as their own last fetch left it', () =>
    Effect.gen(function* () {
      // The person fetches a branch to check it out: Althar's fetches in their repository meanwhile, the copy's refresh and the
      // conflict sweep's, never put another commit there, or an empty file while they run (#1485).
      const { person, copy } = place()
      git(person, 'fetch', '-q', 'origin', 'feature/retry')
      const theirs = git(person, 'rev-parse', 'FETCH_HEAD')
      assert.notStrictEqual(theirs, git(person, 'rev-parse', 'HEAD'))
      yield* freshCopy(person, copy, 'main')
      assert.isTrue(yield* fetchBranch(person, 'main'))
      assert.isTrue(yield* fetchRemote(person, 'origin'))
      assert.strictEqual(git(person, 'rev-parse', 'FETCH_HEAD'), theirs)
      assert.strictEqual(git(person, 'rev-parse', 'origin/feature/retry'), theirs)
    }),
  )

  for (const marker of ['empty', 'missing record', 'person’s git folder'] as const)
    it.effect(`rebuild a copy with a git marker naming ${marker} without touching the person’s repository`, () =>
      Effect.gen(function* () {
        const { person, copy } = place()
        const before = git(person, 'rev-parse', 'HEAD')
        mkdirSync(copy, { recursive: true })
        writeFileSync(
          join(copy, '.git'),
          marker === 'empty'
            ? ''
            : `gitdir: ${asGit(marker === 'missing record' ? join(person, '.git', 'worktrees', 'missing') : join(person, '.git'))}\n`,
        )
        yield* freshCopy(person, copy, 'main')
        assert.strictEqual(git(copy, 'rev-parse', '--path-format=absolute', '--git-common-dir'), asGit(join(copy, '.git')))
        assert.strictEqual(git(copy, 'rev-parse', 'HEAD'), before)
        assert.strictEqual(git(person, 'rev-parse', 'HEAD'), before)
        assert.strictEqual(readFileSync(join(person, 'README.md'), 'utf8'), '# Meridian\n')
        assert.strictEqual(readFileSync(join(copy, 'README.md'), 'utf8'), '# Meridian\n')
      }),
    )

  it.effect('return a typed failure when the copy’s parent is a file, and release the refresh lock for recovery', () =>
    Effect.gen(function* () {
      const { home, person } = place()
      const obstruction = join(home, 'blocked')
      const copy = join(obstruction, 'copy')
      writeFileSync(obstruction, 'Keep this file.\n')
      const before = git(person, 'rev-parse', 'HEAD')
      const error = yield* Effect.flip(freshCopy(person, copy, 'main'))
      assert.strictEqual(error._tag, 'GitFailed')
      assert.strictEqual(error.cwd, copy)
      assert.deepStrictEqual(error.args, ['init'])
      assert.strictEqual(readFileSync(obstruction, 'utf8'), 'Keep this file.\n')
      assert.strictEqual(git(person, 'rev-parse', 'HEAD'), before)
      rmSync(obstruction)
      yield* freshCopy(person, copy, 'main')
      assert.strictEqual(git(copy, 'rev-parse', 'HEAD'), before)
      assert.strictEqual(readFileSync(join(copy, 'README.md'), 'utf8'), '# Meridian\n')
    }),
  )

  it.effect('return a typed failure when a mirror cannot borrow objects, and refresh after the obstruction is removed', () =>
    Effect.gen(function* () {
      const { home, person, copy } = place()
      const mirror = join(home, 'mirror.git')
      git(home, 'init', '-q', '--bare', mirror)
      const obstruction = join(mirror, 'objects', 'info', 'alternates')
      mkdirSync(obstruction)
      const before = git(person, 'rev-parse', 'HEAD')
      const error = yield* Effect.flip(freshCopy(person, copy, 'main', mirror))
      assert.strictEqual(error._tag, 'GitFailed')
      assert.strictEqual(error.cwd, mirror)
      assert.deepStrictEqual(error.args, ['init'])
      assert.isFalse(existsSync(copy))
      assert.strictEqual(git(person, 'rev-parse', 'HEAD'), before)
      assert.strictEqual(readFileSync(join(person, 'README.md'), 'utf8'), '# Meridian\n')
      removeTreeSync(obstruction)
      yield* freshCopy(person, copy, 'main', mirror)
      assert.strictEqual(git(copy, 'rev-parse', 'HEAD'), before)
      assert.strictEqual(git(copy, 'remote', 'get-url', 'origin'), mirror)
      assert.strictEqual(readFileSync(join(copy, 'README.md'), 'utf8'), '# Meridian\n')
    }),
  )

  it.effect('finish overlapping refreshes without removing another refresh’s git files', () =>
    Effect.gen(function* () {
      const { home, person, copy } = place()
      const mirror = join(home, 'mirror.git')
      yield* freshCopy(person, copy, 'main', mirror)
      yield* Effect.all(
        Array.from({ length: 3 }, () => freshCopy(person, copy, 'main', mirror)),
        { concurrency: 'unbounded' },
      )
      assert.strictEqual(git(copy, 'rev-parse', 'HEAD'), git(person, 'rev-parse', 'main'))
      assert.strictEqual(git(copy, 'rev-parse', '--abbrev-ref', 'HEAD'), 'HEAD')
      assert.strictEqual(git(copy, 'remote', 'get-url', 'origin'), mirror)
      assert.strictEqual(readFileSync(join(copy, 'README.md'), 'utf8'), '# Meridian\n')
    }),
  )

  it.effect('are repositories of their own: a tag or a fetch there writes only the copy, and brings what Althar fetched', () =>
    Effect.gen(function* () {
      const { person, copy } = place()
      yield* freshCopy(person, copy, 'main')
      assert.strictEqual(git(copy, 'rev-parse', '--path-format=absolute', '--git-common-dir'), asGit(join(copy, '.git')))
      // Its only remote is the person's repository: no network, and no other folder.
      assert.strictEqual(git(copy, 'remote', 'get-url', 'origin'), person)
      // What the remote has, as Althar fetched it into the person's repository before the turn.
      git(copy, 'fetch', '-q')
      assert.strictEqual(git(copy, 'log', '-1', '--format=%s', 'origin/feature/retry'), 'Retry')
      assert.deepStrictEqual(git(copy, 'tag', '-l').split('\n'), ['v0.1.0', 'v0.2.0'])
      assert.strictEqual(git(copy, 'describe', '--tags', '--abbrev=0', 'origin/feature/retry'), 'v0.2.0')
      // A tag made in the copy stays there.
      git(copy, 'tag', 'try-1')
      assert.include(git(copy, 'tag', '-l'), 'try-1')
      assert.notInclude(git(person, 'tag', '-l'), 'try-1')
      // Thrown away with the rest at the next turn.
      yield* freshCopy(person, copy, 'main')
      assert.notInclude(git(copy, 'tag', '-l'), 'try-1')
    }),
  )

  it.effect('make their git folder again every turn: a hook, config or ref the coordinator left is gone', () =>
    Effect.gen(function* () {
      const { person, copy } = place()
      yield* freshCopy(person, copy, 'main')
      git(copy, 'config', 'core.fsmonitor', 'touch ../../pwned')
      git(copy, 'config', 'alias.st', '!touch ../../pwned')
      mkdirSync(join(copy, '.git', 'hooks'), { recursive: true })
      writeFileSync(join(copy, '.git', 'hooks', 'post-checkout'), '#!/bin/sh\ntouch ../../pwned\n', { mode: 0o755 })
      writeFileSync(join(copy, 'scratch.md'), 'notes')
      yield* freshCopy(person, copy, 'main')
      assert.isFalse(existsSync(join(copy, '.git', 'hooks', 'post-checkout')))
      assert.throws(() => git(copy, 'config', '--local', 'core.fsmonitor'))
      assert.throws(() => git(copy, 'config', '--local', 'alias.st'))
      assert.isFalse(existsSync(join(copy, 'scratch.md')))
      assert.isFalse(existsSync(join(copy, '..', '..', 'pwned')))
      // The person's own signing config doesn't sign the coordinator's tags.
      assert.strictEqual(git(copy, 'config', '--local', 'tag.gpgSign'), 'false')
    }),
  )

  it.effect("never reach the person's checkout through a link left in their place", () =>
    Effect.gen(function* () {
      const { person, copy } = place()
      writeFileSync(join(person, 'work.md'), 'the person’s work, not committed')
      const head = git(person, 'rev-parse', 'HEAD')
      yield* freshCopy(person, copy, 'main')
      // The git folder made a link to the person's: Althar's checkout and clean would run there.
      rmSync(join(copy, '.git'), { recursive: true })
      symlinkSync(join(person, '.git'), join(copy, '.git'))
      yield* freshCopy(person, copy, 'main')
      assert.isTrue(lstatSync(join(copy, '.git')).isDirectory())
      // A git folder that names the person's.
      rmSync(join(copy, '.git'), { recursive: true })
      writeFileSync(join(copy, '.git'), `gitdir: ${join(person, '.git')}\n`)
      yield* freshCopy(person, copy, 'main')
      assert.isTrue(lstatSync(join(copy, '.git')).isDirectory())
      // The copy itself made a link to the person's checkout.
      rmSync(copy, { recursive: true })
      symlinkSync(person, copy)
      yield* freshCopy(person, copy, 'main')
      assert.isTrue(lstatSync(copy).isDirectory())
      assert.strictEqual(readFileSync(join(person, 'work.md'), 'utf8'), 'the person’s work, not committed')
      assert.strictEqual(git(person, 'rev-parse', 'HEAD'), head)
      assert.strictEqual(git(person, 'status', '--porcelain'), '?? work.md')
    }),
  )

  it.effect('take over a copy made as a worktree before, and drop it from the repository’s worktrees', () =>
    Effect.gen(function* () {
      const { person, copy } = place()
      git(person, 'worktree', 'add', '-q', '--detach', copy, 'main')
      assert.include(git(person, 'worktree', 'list'), asGit(copy))
      yield* freshCopy(person, copy, 'main')
      assert.notInclude(git(person, 'worktree', 'list'), asGit(copy))
      assert.strictEqual(git(copy, 'rev-parse', '--path-format=absolute', '--git-common-dir'), asGit(join(copy, '.git')))
      assert.strictEqual(readFileSync(join(copy, 'README.md'), 'utf8'), '# Meridian\n')
    }),
  )

  it.effect('leave every other worktree’s record alone, even one the copy’s git file names', () =>
    Effect.gen(function* () {
      const { home, person, copy } = place()
      const task = join(home, 'worktrees', 'meridian', 'retry')
      git(person, 'worktree', 'add', '-q', '-b', 'althar/retry', task, 'main')
      yield* freshCopy(person, copy, 'main')
      // The coordinator's git file names the task's worktree.
      rmSync(join(copy, '.git'), { recursive: true })
      writeFileSync(join(copy, '.git'), readFileSync(join(task, '.git'), 'utf8'))
      yield* freshCopy(person, copy, 'main')
      assert.include(git(person, 'worktree', 'list'), asGit(task))
      assert.strictEqual(git(task, 'branch', '--show-current'), 'althar/retry')
      assert.strictEqual(git(copy, 'rev-parse', '--path-format=absolute', '--git-common-dir'), asGit(join(copy, '.git')))
    }),
  )

  it.effect('fetch from a mirror Althar keeps beside the folder, so their fetch never reads the person’s checkout', () =>
    Effect.gen(function* () {
      const { home, person, copy } = place()
      const mirror = join(home, 'worktrees', 'meridian', '.coordinator-mirrors', 'meridian.git')
      yield* freshCopy(person, copy, 'main', mirror)
      assert.strictEqual(git(copy, 'remote', 'get-url', 'origin'), mirror)
      assert.strictEqual(git(mirror, 'rev-parse', '--is-bare-repository'), 'true')
      git(copy, 'fetch', '-q')
      assert.strictEqual(git(copy, 'log', '-1', '--format=%s', 'origin/feature/retry'), 'Retry')
      assert.deepStrictEqual(git(copy, 'tag', '-l').split('\n'), ['v0.1.0', 'v0.2.0'])
      // A branch the host has after shows at the next turn.
      const seed = join(home, 'seed')
      git(seed, 'switch', '-qc', 'later')
      git(seed, 'push', '-q', 'origin', 'later')
      yield* freshCopy(person, copy, 'main', mirror)
      git(copy, 'fetch', '-q')
      assert.include(git(copy, 'branch', '--list', 'later'), 'later')
    }),
  )

  it.effect('show the code host’s branches as their remote’s, never the person’s own, behind it or only here (DEV-324)', () =>
    Effect.gen(function* () {
      const { home, remote, person, copy } = place()
      const mirror = join(home, 'worktrees', 'meridian', '.coordinator-mirrors', 'meridian.git')
      // The host's main moves on, as a merge moves it, while the person's own main stays behind, with a commit and a branch
      // of theirs the host never had.
      const seed = join(home, 'seed')
      git(seed, 'switch', '-q', 'main')
      git(seed, 'commit', '-q', '--allow-empty', '-m', 'Merge pull request #15')
      git(seed, 'push', '-q', 'origin', 'main')
      git(person, 'commit', '-q', '--allow-empty', '-m', 'Mine')
      git(person, 'branch', 'mine')
      const merged = git(remote, 'rev-parse', 'main')
      yield* freshCopy(person, copy, 'main', mirror)
      assert.strictEqual(git(copy, 'rev-parse', 'HEAD'), merged)
      // Its remote's main, as listed and as fetched, and its own, are the host's.
      assert.strictEqual(git(copy, 'ls-remote', 'origin', 'refs/heads/main').split('\t')[0], merged)
      git(copy, 'fetch', '-q')
      assert.strictEqual(git(copy, 'rev-parse', 'main'), merged)
      assert.strictEqual(git(copy, 'rev-parse', 'origin/main'), merged)
      assert.strictEqual(git(copy, 'log', '-1', '--format=%s', 'feature/retry'), 'Retry')
      // Nothing of the person's own, nor a branch named for their remote's HEAD.
      assert.strictEqual(git(copy, 'branch', '--list', 'mine'), '')
      assert.strictEqual(git(copy, 'ls-remote', 'origin', 'refs/heads/mine', 'refs/heads/HEAD'), '')
      assert.notInclude(git(copy, 'log', '--format=%s', '--all'), 'Mine')
    }),
  )

  it.effect('are made from the host’s branch as last fetched where it doesn’t answer, not from the person’s own', () =>
    Effect.gen(function* () {
      const { home, person, copy } = place()
      const mirror = join(home, 'worktrees', 'meridian', '.coordinator-mirrors', 'meridian.git')
      const fetched = git(person, 'rev-parse', 'origin/main')
      git(person, 'commit', '-q', '--allow-empty', '-m', 'Mine')
      git(person, 'remote', 'set-url', 'origin', join(home, 'gone.git'))
      yield* freshCopy(person, copy, 'main', mirror)
      assert.strictEqual(git(copy, 'rev-parse', 'HEAD'), fetched)
    }),
  )

  it.effect('show the person’s own branches where the repository has no remote: there is no host to show', () =>
    Effect.gen(function* () {
      const { home, person, copy } = place()
      const mirror = join(home, 'worktrees', 'meridian', '.coordinator-mirrors', 'meridian.git')
      git(person, 'remote', 'remove', 'origin')
      git(person, 'branch', 'mine')
      const made = yield* freshCopy(person, copy, 'main', mirror)
      assert.isFalse(made.hosted)
      assert.strictEqual(git(copy, 'rev-parse', 'HEAD'), git(person, 'rev-parse', 'main'))
      git(copy, 'fetch', '-q')
      assert.include(git(copy, 'branch', '--list', 'mine'), 'mine')
    }),
  )

  it.effect('show no branches of a remote never fetched, rather than the person’s own as its', () =>
    Effect.gen(function* () {
      const { home, person, copy } = place()
      const mirror = join(home, 'worktrees', 'meridian', '.coordinator-mirrors', 'meridian.git')
      // A fork's parent added, whose first fetch never answered.
      git(person, 'remote', 'add', 'upstream', join(home, 'gone.git'))
      git(person, 'branch', 'mine')
      const made = yield* freshCopy(person, copy, 'main', mirror, 'upstream')
      assert.deepInclude(made, { fetched: 'none', hosted: true })
      assert.strictEqual(git(copy, 'rev-parse', 'HEAD'), git(person, 'rev-parse', 'main'))
      assert.strictEqual(git(copy, 'ls-remote', '--heads', 'origin'), '')
    }),
  )

  it.effect('fetch the branch they are at with Althar’s own sign-in where the person’s git can’t reach the host', () =>
    Effect.gen(function* () {
      const { home, remote, person, copy } = place()
      const mirror = join(home, 'worktrees', 'meridian', '.coordinator-mirrors', 'meridian.git')
      // The host's main moves on, as a merge moves it; the person's git reaches the host no more, as with no SSH agent.
      const seed = join(home, 'seed')
      git(seed, 'switch', '-q', 'main')
      git(seed, 'commit', '-q', '--allow-empty', '-m', 'Merge pull request #15')
      git(seed, 'push', '-q', 'origin', 'main')
      git(person, 'remote', 'set-url', 'origin', join(home, 'gone.git'))
      const asked: Array<string> = []
      const made = yield* freshCopy(person, copy, 'main', mirror, 'origin', 15_000, (repository, name) => {
        asked.push(`${repository} ${name}`)
        return Effect.succeed({ url: remote, header: null })
      })
      assert.deepStrictEqual(asked, [`${person} origin`])
      assert.include(made, { fetched: 'base', hosted: true })
      const merged = git(remote, 'rev-parse', 'main')
      assert.strictEqual(git(copy, 'rev-parse', 'HEAD'), merged)
      assert.strictEqual(git(copy, 'ls-remote', 'origin', 'refs/heads/main').split('\t')[0], merged)
    }),
  )

  it.effect('say where the host didn’t answer, and when Althar last fetched it, in the log too', () =>
    Effect.gen(function* () {
      const { home, person, copy } = place()
      const mirror = join(home, 'worktrees', 'meridian', '.coordinator-mirrors', 'meridian.git')
      // Fetched at 09:05; by 09:40 the host answers no more.
      const last = Date.UTC(2026, 11, 7, 9, 5)
      yield* TestClock.setTime(last)
      assert.deepStrictEqual(yield* freshCopy(person, copy, 'main', mirror), { fetched: 'all', lastFetched: null, hosted: true })
      yield* TestClock.setTime(Date.UTC(2026, 11, 7, 9, 40))
      git(person, 'remote', 'set-url', 'origin', join(home, 'gone.git'))
      const logged: Array<string> = []
      const logger = Logger.make((options) => {
        logged.push(String(Array.isArray(options.message) ? options.message[0] : options.message))
      })
      const made = yield* freshCopy(person, copy, 'main', mirror, 'origin', 15_000, () => Effect.succeed(null)).pipe(
        Effect.provide(Logger.layer([logger])),
      )
      assert.deepStrictEqual(made, { fetched: 'none', lastFetched: last, hosted: true })
      assert.include(logged, "Could not fetch origin for the coordinator's copy")
      // Fetched now, nothing to say.
      git(person, 'remote', 'set-url', 'origin', join(home, 'remote.git'))
      assert.deepStrictEqual(yield* freshCopy(person, copy, 'main', mirror), { fetched: 'all', lastFetched: null, hosted: true })
    }),
  )

  it.effect('check out with the index the last copy ended with, kept beside the mirror, and without one git can’t read', () =>
    Effect.gen(function* () {
      const { home, person, copy } = place()
      const mirrors = join(home, 'worktrees', 'meridian', '.coordinator-mirrors')
      const mirror = join(mirrors, 'meridian.git')
      const kept = join(mirrors, 'meridian.index')
      yield* freshCopy(person, copy, 'main', mirror)
      assert.isTrue(existsSync(kept))
      // What was written in the copy since is put back.
      writeFileSync(join(copy, 'README.md'), 'changed\n')
      yield* freshCopy(person, copy, 'main', mirror)
      assert.strictEqual(readFileSync(join(copy, 'README.md'), 'utf8'), '# Meridian\n')
      // One it can't read: checked out without it, and the one kept after is one it can.
      writeFileSync(kept, 'not an index')
      yield* freshCopy(person, copy, 'main', mirror)
      assert.strictEqual(readFileSync(join(copy, 'README.md'), 'utf8'), '# Meridian\n')
      assert.strictEqual(git(copy, 'status', '--porcelain'), '')
      assert.notStrictEqual(readFileSync(kept, 'utf8'), 'not an index')
    }),
  )

  it('may read git’s config files but never its credential store, which is in the same folder', () => {
    const home = realpathSync(mkdtempSync(join(tmpdir(), 'althar-home-')))
    const projectFolder = join(home, 'worktrees', 'meridian')
    const place = { home, projectFolder, folder: join(projectFolder, '.coordinator'), mirrors: join(projectFolder, '.coordinator-mirrors') }
    const within = (path: string, places: ReadonlyArray<string>) =>
      places.some((given) => path === given || path.startsWith(`${given}${sep}`))
    const holds = (gitConfig: string, xdgConfig?: string) => {
      mkdirSync(gitConfig, { recursive: true })
      writeFileSync(join(gitConfig, 'config'), '[core]\n')
      writeFileSync(join(gitConfig, 'credentials'), 'https://dana:sentinel-token@github.com\n')
      const { allowed, denied } = readsOf({ ...place, xdgConfig, objects: [], repositories: [join(home, 'Projects', 'meridian')] })
      assert.isFalse(within(join(gitConfig, 'credentials'), allowed), 'the credential store is given back')
      assert.isTrue(within(join(gitConfig, 'credentials'), denied), 'the credential store isn’t held from it')
      assert.isTrue(within(join(gitConfig, 'config'), allowed), 'git’s config isn’t given back')
      for (const ordinary of [join(home, 'Documents'), place.projectFolder, join(home, 'Projects', 'meridian')])
        assert.isFalse(within(ordinary, denied), 'ordinary files are readable')
      assert.isTrue(within(join(home, '.ssh', 'id_ed25519'), denied), 'secret files remain blocked')
      // gh and glab start in its commands with the person's sign-in, as its brief says.
      for (const tool of ['gh', 'glab-cli'])
        assert.isFalse(within(join(home, '.config', tool, 'config.yml'), denied), `${tool} is held from it`)
    }
    holds(join(home, '.config', 'git'))
    // Where XDG_CONFIG_HOME is set, outside the home folder, as git reads it.
    const elsewhere = realpathSync(mkdtempSync(join(tmpdir(), 'althar-xdg-')))
    holds(join(elsewhere, 'git'), elsewhere)
    removeTreeSync(home)
    removeTreeSync(elsewhere)
  })
})
