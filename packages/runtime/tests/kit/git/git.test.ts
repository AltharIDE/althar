import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readdirSync, utimesSync, writeFileSync } from 'node:fs'
import { homedir, tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, it as effect } from '@effect/vitest'
import { Effect, Fiber } from 'effect'
import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  addReadCopy,
  askedRemoteTip,
  commitRecord,
  commitsOf,
  defaultBranch,
  fetchInto,
  git,
  gitIn,
  gitOutcome,
  gitWith,
  hostNameOf,
  indexStamp,
  isReadCopy,
  namedRemotes,
  noGit,
  redactUrl,
  remoteOf,
  remoteUrls,
  sameWork,
  treeOf,
  workTreeOf,
} from '../../../src/kit/git/git'
import { AfterOpen } from '../../../src/kit/background/startup'
import { words } from '../../../src/store/words/words'

/*
 * How a git command runs in a folder: where it is the document portal's FUSE
 * mount (inside a Flatpak), name the repository explicitly and use the stable
 * app workspace as cwd; everywhere else the process starts in the folder itself.
 */

describe('git in a folder', () => {
  it('starts in the folder itself, as it always has', () => {
    expect(gitIn('/home/me/project', ['status'])).toEqual({ args: ['status'], cwd: '/home/me/project' })
    expect(gitIn('/home/me/.var/app/dev.althar.app/data/althar/worktrees/p/t', ['status'])).toEqual({
      args: ['status'],
      cwd: '/home/me/.var/app/dev.althar.app/data/althar/worktrees/p/t',
    })
  })

  it('names the git directory and the work tree where it is the document portal’s FUSE mount, so nothing chdirs into it', () => {
    expect(gitIn('/run/flatpak/doc/abc/project', ['-c', 'x=y', 'status'])).toEqual({
      args: ['--git-dir', '/run/flatpak/doc/abc/project/.git', '--work-tree', '/run/flatpak/doc/abc/project', '-c', 'x=y', 'status'],
      cwd: homedir(),
    })
    expect(gitIn('/run/flatpak/doc', ['status'])).toEqual({
      args: ['--git-dir', '/run/flatpak/doc/.git', '--work-tree', '/run/flatpak/doc', 'status'],
      cwd: homedir(),
    })
    // A path that only begins like the portal is an ordinary folder.
    expect(gitIn('/run/flatpak/docx/project', ['status'])).toEqual({ args: ['status'], cwd: '/run/flatpak/docx/project' })
  })
})

/** A repository with one commit, in the object format given. */
const repository = (format: 'sha1' | 'sha256' = 'sha1') => {
  const path = mkdtempSync(join(tmpdir(), 'althar-read-copy-'))
  const run = (...args: Array<string>) =>
    execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@althar.test', ...args], { cwd: path })
      .toString()
      .trim()
  run('init', '-q', `--object-format=${format}`, '-b', 'main')
  writeFileSync(join(path, 'README.md'), '# Copied\n')
  run('add', '.')
  run('commit', '-q', '-m', 'Start')
  return { path, head: run('rev-parse', 'HEAD') }
}

describe('a copy to read someone else’s code', () => {
  effect.live('is a repository of its own, marked, at the commit, whatever object format the person’s repository uses', () =>
    Effect.gen(function* () {
      for (const format of ['sha1', 'sha256'] as const) {
        const { path, head } = repository(format)
        const copy = join(mkdtempSync(join(tmpdir(), 'althar-copies-')), 'copy')
        yield* addReadCopy(path, copy, head, { 'refs/althar/review/head': head })
        assert.isTrue(isReadCopy(copy), format)
        assert.strictEqual(yield* git(copy, 'rev-parse', 'HEAD', 'refs/althar/review/head'), `${head}\n${head}`)
        // Its git folder is its own, not the person's repository's.
        assert.strictEqual(yield* git(copy, 'rev-parse', '--git-common-dir'), '.git')
        assert.isFalse(isReadCopy(path))
      }
    }),
  )

  effect.live('goes only in a folder of its own, and leaves none behind where git couldn’t finish it', () =>
    Effect.gen(function* () {
      const { path, head } = repository()
      const taken = mkdtempSync(join(tmpdir(), 'althar-taken-'))
      mkdirSync(join(taken, 'keep'))
      const refused = yield* Effect.flip(addReadCopy(path, taken, head))
      assert.strictEqual(refused.stderr, 'The copy’s folder is taken.')
      assert.isTrue(existsSync(join(taken, 'keep')))
      const copy = join(mkdtempSync(join(tmpdir(), 'althar-copies-')), 'copy')
      yield* Effect.flip(addReadCopy(path, copy, '0'.repeat(40)))
      assert.isFalse(existsSync(copy))
    }),
  )

  effect.live('leaves none behind where making it was interrupted', () =>
    Effect.gen(function* () {
      const { path, head } = repository()
      const copies = mkdtempSync(join(tmpdir(), 'althar-copies-'))
      const copy = join(copies, 'copy')
      // Refs enough that it is still at them as it is stopped.
      const refs = Object.fromEntries(Array.from({ length: 500 }, (_, at) => [`refs/althar/review/${at}`, head]))
      const making = yield* Effect.forkChild(addReadCopy(path, copy, head, refs))
      while (!existsSync(join(copy, '.git', 'refs', 'althar', 'review', '0'))) yield* Effect.sleep('2 millis')
      yield* Fiber.interrupt(making)
      assert.deepStrictEqual(readdirSync(copies), [])
    }),
  )

  describe('with the person’s config saying something', () => {
    afterEach(() => vi.unstubAllEnvs())

    effect.live('is read as one from any folder in it, whatever is there', () =>
      Effect.gen(function* () {
        const { path, head } = repository()
        const copy = join(mkdtempSync(join(tmpdir(), 'althar-copies-')), 'copy')
        yield* addReadCopy(path, copy, head)
        vi.stubEnv('GIT_CONFIG_COUNT', '1')
        vi.stubEnv('GIT_CONFIG_KEY_0', 'althar.theirs')
        vi.stubEnv('GIT_CONFIG_VALUE_0', 'yes')
        const theirs = (cwd: string) => Effect.map(gitOutcome(cwd, 'config', 'althar.theirs'), ({ stdout }) => stdout)
        // An empty `.git` is no repository to git, which goes on up to the copy's.
        for (const at of [copy, join(copy, 'src'), join(copy, 'src', 'deep')]) {
          mkdirSync(join(at, '.git'), { recursive: true })
          assert.isTrue(isReadCopy(at), at)
          assert.strictEqual(yield* theirs(at), '', at)
        }
        const beside = join(path, 'src')
        mkdirSync(beside)
        assert.isFalse(isReadCopy(beside))
        assert.strictEqual(yield* theirs(beside), 'yes')
      }),
    )
  })
})

/** Runs git in a folder as the test, with an author: its output. */
const run = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@althar.test', ...args], { cwd })
    .toString()
    .trim()

describe('the host a remote names', () => {
  it('reads it from the forms git takes, and from none that names none', () => {
    for (const [url, host] of [
      ['https://gitlab.fnt.example/fnt/engine.git', 'gitlab.fnt.example'],
      ['https://user:token@GitLab.FNT.example:8443/fnt/engine.git', 'gitlab.fnt.example'],
      ['ssh://git@gitlab.fnt.example:2222/fnt/engine.git', 'gitlab.fnt.example'],
      ['git@gitlab.fnt.example:fnt/engine.git', 'gitlab.fnt.example'],
      ['gitlab.fnt.example:fnt/engine.git', 'gitlab.fnt.example'],
    ] as const)
      expect(hostNameOf(url), url).toBe(host)
    for (const url of ['/Users/me/code/engine', '../engine', 'file:///Users/me/engine.git', '', 'engine', 'C:\\code\\engine'])
      expect(hostNameOf(url), url).toBeNull()
  })

  it('is what follows the last @ before its path, so no part of a password is taken for it, nor kept', () => {
    expect(hostNameOf('https://me:p@ss@host.test/a@b')).toBe('host.test')
    expect(redactUrl('https://me:p@ss@host.test/a@b')).toBe('https://host.test/a@b')
    expect(redactUrl('https://host.test/a@b')).toBe('https://host.test/a@b')
  })
})

describe('the remotes of a clone', () => {
  effect.live('are each there where it is a partial one, whose filter git writes after them', () =>
    Effect.gen(function* () {
      const { path } = repository()
      const url = 'https://github.test/meridian/api.git'
      run(path, 'remote', 'add', 'origin', url)
      run(path, 'config', 'remote.origin.promisor', 'true')
      run(path, 'config', 'remote.origin.partialCloneFilter', 'blob:none')
      assert.include(run(path, 'remote', '-v'), '(fetch) [blob:none]')
      assert.deepStrictEqual(yield* remoteUrls(path), [url])
      for (const which of ['fetch', 'push'] as const) assert.deepStrictEqual(yield* namedRemotes(path, which), [{ name: 'origin', url }])
    }),
  )

  effect.live('say where the branch asked for is, never one whose name only ends in it', () =>
    Effect.gen(function* () {
      const remote = repository()
      run(remote.path, 'commit', '-q', '--allow-empty', '-m', 'Next')
      const next = run(remote.path, 'rev-parse', 'HEAD')
      // As `git push origin HEAD:refs/heads/refs/heads/x` makes by mistake, and listed first.
      run(remote.path, 'update-ref', 'refs/heads/refs/heads/x', remote.head)
      const target = { url: remote.path, header: null }
      assert.isNull(yield* askedRemoteTip(remote.path, target, 'x'))
      run(remote.path, 'update-ref', 'refs/heads/x', next)
      assert.strictEqual(yield* askedRemoteTip(remote.path, target, 'x'), next)
    }),
  )
})

describe('a repository’s default branch', () => {
  effect.live('is what origin says, as git last saw it or by asking it', () =>
    Effect.gen(function* () {
      const remote = repository()
      run(remote.path, 'branch', '-m', 'main', 'trunk')
      const { path } = repository()
      run(path, 'remote', 'add', 'origin', remote.path)
      // Never fetched: origin is asked.
      assert.strictEqual(yield* defaultBranch(path), 'trunk')
      // Fetched, git knows it.
      run(path, 'fetch', '-q', 'origin')
      run(path, 'remote', 'set-head', 'origin', 'trunk')
      assert.strictEqual(yield* defaultBranch(path), 'trunk')
      // A branch here of the same name as origin's has git write it longer.
      run(path, 'branch', 'origin/trunk')
      assert.strictEqual(yield* defaultBranch(path), 'trunk')
    }),
  )

  effect.live('is the first of the usual names this repository has without a remote that says, else main', () =>
    Effect.gen(function* () {
      const { path } = repository()
      run(path, 'branch', '-m', 'main', 'feature')
      assert.strictEqual(yield* defaultBranch(path), 'main')
      run(path, 'branch', 'develop')
      assert.strictEqual(yield* defaultBranch(path), 'develop')
      run(path, 'branch', 'master')
      assert.strictEqual(yield* defaultBranch(path), 'master')
    }),
  )

  // A remote is asked only once the window has opened, which a project made as the runtime starts would wait for forever.
  effect.live('is read without asking a remote where there is none, before the window opens', () =>
    Effect.gen(function* () {
      const { path } = repository()
      const named = yield* defaultBranch(path).pipe(Effect.provideService(AfterOpen, Effect.never), Effect.timeout('5 seconds'))
      assert.strictEqual(named, 'main')
    }),
  )
})

describe('the remote a repository’s work goes to', () => {
  effect.live('is the one its default branch follows, else origin, else its only one; none of several, or none at all', () =>
    Effect.gen(function* () {
      const { path } = repository()
      assert.isNull(yield* remoteOf(path, 'main'))
      run(path, 'remote', 'add', 'upstream', 'https://github.test/meridian/api.git')
      assert.strictEqual(yield* remoteOf(path, 'main'), 'upstream')
      run(path, 'remote', 'add', 'fork', 'https://github.test/you/api.git')
      assert.isNull(yield* remoteOf(path, 'main'))
      run(path, 'remote', 'add', 'origin', 'https://github.test/team/api.git')
      assert.strictEqual(yield* remoteOf(path, 'main'), 'origin')
      run(path, 'config', 'branch.main.remote', 'fork')
      run(path, 'config', 'branch.main.merge', 'refs/heads/main')
      assert.strictEqual(yield* remoteOf(path, 'main'), 'fork')
      // A default branch that follows a branch here follows no remote.
      run(path, 'config', 'branch.main.remote', '.')
      assert.strictEqual(yield* remoteOf(path, 'main'), 'origin')
    }),
  )
})

describe('a commit’s record', () => {
  /** Writes a commit object as given, as git takes it without checking it. */
  const written = (cwd: string, text: string) =>
    execFileSync('git', ['hash-object', '-w', '-t', 'commit', '--literally', '--stdin'], { cwd, input: text }).toString().trim()

  effect.live('keeps a message in another encoding, and a signature, as what making it again would lose or change', () =>
    Effect.gen(function* () {
      const { path, head } = repository()
      const tree = run(path, 'rev-parse', 'HEAD^{tree}')
      const plain = yield* commitRecord(path, head)
      assert.deepInclude(plain, { tree, parents: [], message: 'Start\n', keeps: false, signed: false })
      assert.deepInclude(plain.author, { name: 'T', email: 't@althar.test' })
      const who = 'T <t@althar.test> 1760000000 +0200'
      const latin = written(path, `tree ${tree}\nparent ${head}\nauthor ${who}\ncommitter ${who}\nencoding ISO-8859-1\n\nCaf\u00e9\n`)
      assert.deepInclude(yield* commitRecord(path, latin), { parents: [head], keeps: true, signed: false })
      const utf8 = written(path, `tree ${tree}\nauthor ${who}\ncommitter ${who}\nencoding UTF-8\n\nCaf\u00e9\n`)
      assert.deepInclude(yield* commitRecord(path, utf8), { keeps: false })
      const signed = written(
        path,
        `tree ${tree}\nauthor ${who}\ncommitter ${who}\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n -----END PGP SIGNATURE-----\n\nSigned\n`,
      )
      const record = yield* commitRecord(path, signed)
      assert.deepInclude(record, { signed: true, keeps: false, message: 'Signed\n' })
      assert.deepStrictEqual(record.committer, { name: 'T', email: 't@althar.test', date: '1760000000 +0200' })
      // One with no message at all has an empty one.
      const bare = written(path, `tree ${tree}\nauthor ${who}\ncommitter ${who}\n`)
      assert.strictEqual((yield* commitRecord(path, bare)).message, '')
    }),
  )

  effect.live('fails, saying so, for a commit whose author git can’t read', () =>
    Effect.gen(function* () {
      const { path } = repository()
      const tree = run(path, 'rev-parse', 'HEAD^{tree}')
      const broken = written(path, `tree ${tree}\nauthor someone\ncommitter T <t@althar.test> 1760000000 +0200\n\nBroken\n`)
      const failed = yield* Effect.flip(commitRecord(path, broken))
      assert.strictEqual(failed.stderr, 'A commit git could not be read.')
    }),
  )
})

describe('names of commits', () => {
  effect.live('are each read as one commit, never as an option, and null where git doesn’t know one here', () =>
    Effect.gen(function* () {
      const { path, head } = repository()
      assert.deepStrictEqual(yield* commitsOf(path, ['HEAD', 'main', 'nope', '--all', 'two words', 'HEAD^{tree}']), [
        head,
        head,
        null,
        null,
        null,
        null,
      ])
      // None that is one name asks git nothing.
      assert.deepStrictEqual(yield* commitsOf(path, ['two words', 'a:b']), [null, null])
      // Outside a repository, none is known.
      assert.deepStrictEqual(yield* commitsOf(mkdtempSync(join(tmpdir(), 'althar-not-a-repo-')), ['HEAD']), [null])
    }),
  )
})

describe('what a worktree holds', () => {
  effect.live('is a tree of its files, staged or not, even before anything was ever staged', () =>
    Effect.gen(function* () {
      const path = mkdtempSync(join(tmpdir(), 'althar-fresh-'))
      run(path, 'init', '-q', '-b', 'main')
      writeFileSync(join(path, 'new.txt'), 'new\n')
      const tree = yield* treeOf(path)
      assert.strictEqual(run(path, 'ls-tree', '--name-only', tree), 'new.txt')
      // The worktree's own staging is as it was: nothing.
      assert.strictEqual(run(path, 'ls-files'), '')
    }),
  )

  // A checkout and an edit just after it, in the same tick of the disk's clock, to a file of the same size: git reads the
  // file again as its index was written in that moment too. A copy of the index made later said it was unchanged.
  effect.live('has an edit made in the moment its index was written, to a file of the same size', () =>
    Effect.gen(function* () {
      const { path } = repository()
      // Its times alone tell: what a change of a file's ctime would give away is left out, as git can be told to.
      run(path, 'config', 'core.trustctime', 'false')
      const moment = new Date(1_700_000_000_000)
      writeFileSync(join(path, 'a.txt'), 'one\n')
      utimesSync(join(path, 'a.txt'), moment, moment)
      run(path, 'add', 'a.txt')
      utimesSync(join(path, '.git', 'index'), moment, moment)
      writeFileSync(join(path, 'a.txt'), 'two\n')
      utimesSync(join(path, 'a.txt'), moment, moment)
      const tree = yield* treeOf(path)
      assert.strictEqual(run(path, 'cat-file', '-p', `${tree}:a.txt`), 'two')
      assert.strictEqual(run(path, 'cat-file', '-p', `${yield* workTreeOf(path)}:a.txt`), 'two')
    }),
  )

  // Node writes a time through a float of seconds, a little later than asked (…20.002 as …20.002000093): the moment is set
  // to the nanosecond by the system's own touch instead, which Windows lacks.
  effect.live.skipIf(process.platform === 'win32')(
    'has an edit made in the moment its index was written, to the nanosecond, to a file of the same size',
    () =>
      Effect.gen(function* () {
        const { path } = repository()
        run(path, 'config', 'core.trustctime', 'false')
        const at = (file: string) => execFileSync('touch', ['-d', '2023-11-14T22:13:20.002000000Z', join(path, file)])
        writeFileSync(join(path, 'a.txt'), 'one\n')
        at('a.txt')
        run(path, 'add', 'a.txt')
        at('.git/index')
        writeFileSync(join(path, 'a.txt'), 'two\n')
        at('a.txt')
        assert.strictEqual(run(path, 'cat-file', '-p', `${yield* treeOf(path)}:a.txt`), 'two')
        assert.strictEqual(run(path, 'cat-file', '-p', `${yield* workTreeOf(path)}:a.txt`), 'two')
      }),
  )

  effect.live('as its work, is its files with Althar’s own folder as its head has it, whether or not the repository ignores it', () =>
    Effect.gen(function* () {
      const { path } = repository()
      // What the repository tracks there stays as its head has it; what the lead added or changed there doesn't count.
      mkdirSync(join(path, '.althar', 'shots'), { recursive: true })
      writeFileSync(join(path, '.althar', 'setup.md'), 'Kept\n')
      run(path, 'add', '.althar/setup.md')
      run(path, '-c', 'user.name=T', '-c', 'user.email=t@t.test', 'commit', '-q', '-m', 'Keep setup')
      const committed = run(path, 'rev-parse', 'HEAD^{tree}')
      assert.strictEqual(yield* workTreeOf(path), committed)
      writeFileSync(join(path, '.althar', 'shots', 'welcome.png'), 'a picture\n')
      writeFileSync(join(path, '.althar', 'setup.md'), 'Changed\n')
      run(path, 'add', '.althar/setup.md')
      assert.strictEqual(yield* workTreeOf(path), committed)
      assert.notStrictEqual(yield* treeOf(path), committed)
      assert.isTrue(yield* sameWork(path, yield* treeOf(path), committed))
      // The rest of the work counts as ever, staged or not.
      writeFileSync(join(path, 'new.txt'), 'new\n')
      const work = yield* workTreeOf(path)
      assert.include(run(path, 'ls-tree', '--name-only', work), 'new.txt')
      assert.isFalse(yield* sameWork(path, work, committed))
      // The person's own staging is as it was.
      assert.include(run(path, 'diff', '--cached', '--name-only'), '.althar/setup.md')
    }),
  )

  effect.live('as its work, never reads a repository the lead left in Althar’s own folder, with no commit yet', () =>
    Effect.gen(function* () {
      const { path } = repository()
      const committed = run(path, 'rev-parse', 'HEAD^{tree}')
      const clone = join(path, '.althar', 'scratch', 'clone')
      mkdirSync(clone, { recursive: true })
      run(clone, 'init', '-q')
      writeFileSync(join(clone, 'notes.md'), 'A clone to read\n')
      assert.strictEqual(yield* workTreeOf(path), committed)
    }),
  )

  effect.live('as work, differs where a submodule’s commit does, whatever the repository has a diff skip', () =>
    Effect.gen(function* () {
      const { path } = repository()
      run(path, 'config', 'diff.ignoreSubmodules', 'all')
      const at = (commit: string) => {
        run(path, 'update-index', '--add', '--cacheinfo', `160000,${commit},vendor`)
        return run(path, 'write-tree')
      }
      const one = at('1111111111111111111111111111111111111111')
      const other = at('2222222222222222222222222222222222222222')
      assert.isFalse(yield* sameWork(path, one, other))
      // Althar's own folder aside, the same submodule commit is the same work.
      mkdirSync(join(path, '.althar', 'shots'), { recursive: true })
      writeFileSync(join(path, '.althar', 'shots', 'welcome.png'), 'a picture\n')
      run(path, 'add', '.althar')
      const shot = run(path, 'write-tree')
      assert.notStrictEqual(shot, other)
      assert.isTrue(yield* sameWork(path, shot, other))
      assert.isFalse(yield* sameWork(path, shot, one))
    }),
  )

  effect.live('has an index stamp that changes as it stages, in a linked worktree too, and none where there is no index', () =>
    Effect.gen(function* () {
      const { path } = repository()
      const linked = join(mkdtempSync(join(tmpdir(), 'althar-linked-')), 'linked')
      run(path, 'worktree', 'add', '-q', '-b', 'other', linked)
      const before = yield* indexStamp(linked)
      assert.notStrictEqual(before, '')
      writeFileSync(join(linked, 'more.txt'), 'more\n')
      run(linked, 'add', 'more.txt')
      assert.notStrictEqual(yield* indexStamp(linked), before)
      assert.notStrictEqual(yield* indexStamp(path), '')
      assert.strictEqual(yield* indexStamp(mkdtempSync(join(tmpdir(), 'althar-not-a-repo-'))), '')
    }),
  )
})

describe('a git command whose failure says something', () => {
  effect.live('gives its exit code and output, and 128 where git couldn’t even start there', () =>
    Effect.gen(function* () {
      const { path, head } = repository()
      assert.deepStrictEqual(yield* gitOutcome(path, 'rev-parse', 'HEAD'), { code: 0, stdout: head })
      assert.strictEqual((yield* gitOutcome(path, 'merge-base', '--is-ancestor', head, '0'.repeat(40))).code, 128)
      assert.strictEqual((yield* gitOutcome(path, 'config', '--get', 'no.such')).code, 1)
      assert.strictEqual((yield* gitOutcome(join(path, 'gone'), 'status')).code, 128)
    }),
  )
})

describe('a branch fetched from a remote by its URL', () => {
  effect.live('is fetched into a ref here, signed in or not, and is nothing where the remote hasn’t it', () =>
    Effect.gen(function* () {
      const remote = repository()
      const { path } = repository()
      const signed = { url: remote.path, header: 'Authorization: Basic eDp5' }
      assert.strictEqual(yield* fetchInto(path, signed, 'main', 'refs/althar/base/main'), remote.head)
      assert.strictEqual(run(path, 'rev-parse', 'refs/althar/base/main'), remote.head)
      assert.strictEqual(yield* fetchInto(path, { url: remote.path, header: null }, 'main', 'refs/althar/other'), remote.head)
      assert.isNull(yield* fetchInto(path, signed, 'nope', 'refs/althar/nope'))
    }),
  )
})

describe('a computer with no git', () => {
  effect.live('says so, and how to get it; a folder that is gone isn’t that', () =>
    Effect.gen(function* () {
      const folder = mkdtempSync(join(tmpdir(), 'althar-no-git-'))
      const nowhere = { PATH: join(folder, 'nothing'), Path: join(folder, 'nothing') }
      const missing = yield* Effect.flip(gitWith(nowhere, folder, 'init'))
      assert.isDefined(missing.missing)
      assert.match(words(missing, (id) => id).message, /^Althar needs git, which isn’t installed\. /)
      const gone = yield* Effect.flip(git(join(folder, 'gone'), 'status'))
      assert.isUndefined(gone.missing)
      assert.strictEqual(words(gone, (id) => id).message, `${join(folder, 'gone')} isn’t there any more. Put it back, then try again.`)
    }),
  )

  it('is one where none is found to start, or a Mac’s own stands for tools it hasn’t', () => {
    const none = { code: 'ENOENT', stderr: '' }
    expect([noGit(none, true, 'darwin'), noGit(none, true, 'win32'), noGit(none, true, 'linux')]).toEqual(['macos', 'windows', 'linux'])
    expect(noGit(none, false, 'linux')).toBeUndefined()
    const stub = { code: 1, stderr: 'xcode-select: note: No developer tools were found, requesting install.' }
    const updated = { code: 1, stderr: 'xcrun: error: invalid active developer path (/Library/Developer/CommandLineTools)' }
    expect([noGit(stub, true, 'darwin'), noGit(updated, true, 'darwin'), noGit(stub, true, 'linux')]).toEqual(['macos', 'macos', undefined])
    expect(noGit({ code: 128, stderr: 'fatal: not a git repository' }, true, 'darwin')).toBeUndefined()
  })
})
