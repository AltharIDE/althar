import { execFileSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, it } from '@effect/vitest'
import { MOST_HELD, sendSizeWords } from '@althar/worker-protocol/agent-runs'
import { Effect, Exit } from 'effect'
import { git, treeOf } from '../../../src/kit/git/git'
import {
  acceptWorkerPatch,
  heldCommits,
  keepWorkerPatchAside,
  prepareWorkerRefs,
  prepareWorkerFolder,
  publishedOf,
  verifyWorkerIndex,
} from '../../../src/api/workerWorkspace/workerFolder'
import { sentWords } from '../../../src/store/words/words'
import { repository } from '../../support/support'

it.live('transfers a task checkout, imports the worker’s original commit and keeps later uncommitted files', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const workspace = repository()
      const worker = repository()
      const source = yield* prepareWorkerFolder(workspace, { maxBytes: 128 * 1024 * 1024 })
      const exported = join(worker, '.git', 'input.bundle')
      const archive = yield* Effect.promise(async (signal) => {
        const chunks = []
        for await (const chunk of source.contents(signal)) chunks.push(chunk)
        return Buffer.concat(chunks)
      })
      assert.strictEqual(archive.length, source.size)
      writeFileSync(exported, archive)
      assert.match(yield* git(worker, 'bundle', 'list-heads', exported), /^[a-f0-9]+ refs\/althar\/worker-snapshot$/)
      yield* git(worker, '-c', 'protocol.file.allow=always', 'fetch', '--no-tags', exported, 'refs/althar/worker-snapshot')
      assert.strictEqual(yield* git(worker, 'rev-parse', 'FETCH_HEAD^'), source.head)
      const snapshotTree = yield* git(worker, 'rev-parse', 'FETCH_HEAD^{tree}')
      assert.strictEqual(snapshotTree, source.tree)
      writeFileSync(join(worker, 'README.md'), 'Remote committed edit\n')
      execFileSync('git', ['-c', 'user.name=Worker', '-c', 'user.email=worker@althar.test', 'commit', '-qam', 'Edit on the worker'], {
        cwd: worker,
      })
      writeFileSync(join(worker, 'draft.txt'), 'Uncommitted work\n')
      const head = yield* git(worker, 'rev-parse', 'HEAD')
      yield* git(worker, 'update-ref', 'refs/althar/worker-head', head)
      const received = join(workspace, '.git', 'received.bundle')
      yield* git(worker, 'bundle', 'create', received, 'refs/althar/worker-head', '^' + source.head)
      const tree = yield* treeOf(worker)
      const patch = execFileSync('git', ['diff', '--binary', source.tree, tree], { cwd: worker })
      const changes = { head, tree, patch, commits: readFileSync(received) }
      const absentPatch = yield* Effect.flip(acceptWorkerPatch(workspace, source, { ...changes, patch: Buffer.alloc(0) }))
      assert.include(absentPatch.reason, 'reported a new tree without a patch')
      const absentCommits = yield* Effect.flip(acceptWorkerPatch(workspace, source, { ...changes, commits: Buffer.alloc(0) }))
      assert.include(absentCommits.reason, 'commit transfer does not match')
      const wrongCommit = yield* Effect.flip(acceptWorkerPatch(workspace, source, { ...changes, head: 'a'.repeat(40) }))
      assert.include(wrongCommit.reason, 'sent a different commit')
      const notOwned = yield* Effect.flip(acceptWorkerPatch(workspace, source, changes, () => false))
      assert.include(notOwned.reason, 'no longer owns')
      const tooSmall = yield* Effect.flip(prepareWorkerFolder(workspace, { maxBytes: 7 }))
      assert.include(tooSmall.reason, 'the worker takes at most 7 bytes in one send')
      // Told it begins writing only where it does: a refused landing wrote nothing.
      const began: Array<string> = []
      const mismatch = yield* Effect.flip(
        acceptWorkerPatch(workspace, source, { ...changes, tree: source.tree }, undefined, () => began.push('mismatch')),
      )
      assert.include(mismatch.reason, 'does not match its reported checkout')
      assert.strictEqual(yield* git(workspace, 'rev-parse', 'HEAD'), source.head)
      assert.strictEqual(yield* treeOf(workspace), source.tree)
      let checks = 0
      const revoked = yield* Effect.flip(
        acceptWorkerPatch(
          workspace,
          source,
          changes,
          () => ++checks === 1,
          () => began.push('revoked'),
        ),
      )
      assert.include(revoked.reason, 'no longer owns this run')
      assert.strictEqual(yield* git(workspace, 'rev-parse', 'HEAD'), source.head)
      assert.strictEqual(yield* treeOf(workspace), source.tree)
      // Its commits as the worker pool hands them over: in the file they were received into.
      yield* acceptWorkerPatch(
        workspace,
        source,
        { ...changes, commits: { file: received, size: changes.commits.byteLength } },
        undefined,
        () => began.push('landed'),
      )
      assert.strictEqual(yield* git(workspace, 'rev-parse', 'HEAD'), head)
      assert.strictEqual(readFileSync(join(workspace, 'draft.txt'), 'utf8'), 'Uncommitted work\n')
      assert.strictEqual(yield* git(workspace, 'status', '--porcelain'), '?? draft.txt')
      writeFileSync(join(workspace, 'README.md'), 'A change made on the workspace\n')
      const conflict = yield* Effect.flip(
        acceptWorkerPatch(workspace, { head, tree }, { head, tree, patch: Buffer.alloc(0), commits: Buffer.alloc(0) }, undefined, () =>
          began.push('conflict'),
        ),
      )
      assert.include(conflict.reason, 'checkout changed on the workspace')
      assert.deepStrictEqual(began, ['landed'])
      assert.strictEqual(readFileSync(join(workspace, 'README.md'), 'utf8'), 'A change made on the workspace\n')
    }),
  ),
)

it.live('reconstructs a worker index in private Git objects and leaves the workspace’s staging area alone', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const workspace = repository()
      const worker = repository()
      const base = yield* git(workspace, 'write-tree')
      const head = yield* git(workspace, 'rev-parse', 'HEAD')
      assert.strictEqual(yield* verifyWorkerIndex(workspace, base, { tree: base, patch: Buffer.alloc(0) }), base)
      writeFileSync(join(worker, 'README.md'), 'from the staging area\n')
      yield* git(worker, 'add', 'README.md')
      const staged = yield* git(worker, 'write-tree')
      writeFileSync(join(worker, 'README.md'), 'different unstaged changes\n')
      const patch = execFileSync('git', ['diff', '--binary', base, staged], { cwd: worker })
      const index = yield* verifyWorkerIndex(workspace, base, { tree: staged, patch })
      assert.strictEqual(index, staged)
      assert.strictEqual(yield* git(workspace, 'write-tree'), base)
      assert.strictEqual(readFileSync(join(workspace, 'README.md'), 'utf8'), '# Meridian\n')
      const archive = yield* prepareWorkerFolder(workspace, { maxBytes: 128 * 1024 * 1024 }, true, index)
      assert.strictEqual(archive.index, index)
      assert.strictEqual(archive.head, head)
      assert.include(
        (yield* Effect.flip(verifyWorkerIndex(workspace, base, { tree: staged, patch: Buffer.alloc(0) }))).reason,
        'do not match',
      )
      assert.include((yield* Effect.flip(verifyWorkerIndex(workspace, base, { tree: base, patch }))).reason, 'do not match')
    }),
  ),
)

/** A send's bytes, as the worker receives them. */
const bytesOf = (source: { readonly contents: (signal: AbortSignal) => AsyncIterable<Uint8Array> }) =>
  Effect.promise(async (signal) => {
    const chunks = []
    for await (const chunk of source.contents(signal)) chunks.push(chunk)
    return Buffer.concat(chunks)
  })

const commitAll = (cwd: string, message: string) => {
  execFileSync('git', ['add', '-A'], { cwd })
  execFileSync('git', ['-c', 'user.name=Workspace', '-c', 'user.email=workspace@althar.test', 'commit', '-qm', message], { cwd })
}

it.live('sends a worker that keeps the history only what its copy lacks, and it builds the checkout from both', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const workspace = repository()
      // History the worker will hold: a large file that later sends must not carry again.
      writeFileSync(join(workspace, 'assets.bin'), randomBytes(2 * 1024 * 1024))
      commitAll(workspace, 'Large history')
      const first = yield* prepareWorkerFolder(workspace, { maxBytes: 2 ** 32 - 1, keeps: true, known: [] })
      assert.isFalse(first.thin)
      assert.isAbove(first.size, 2 * 1024 * 1024)
      // The worker's copy of the history, as it keeps it after its first send.
      const copy = mkdtempSync(join(tmpdir(), 'althar-worker-history-'))
      execFileSync('git', ['init', '-q', '--bare', copy])
      const firstBundle = join(copy, 'first.bundle')
      writeFileSync(firstBundle, yield* bytesOf(first))
      yield* git(copy, 'fetch', '--no-tags', firstBundle, `refs/althar/worker-snapshot:refs/althar/known/${first.head}`)
      yield* git(copy, 'update-ref', `refs/althar/known/${first.head}`, first.head)

      writeFileSync(join(workspace, 'README.md'), '# Meridian, again\n')
      commitAll(workspace, 'A new commit on the task')
      writeFileSync(join(workspace, 'draft.txt'), 'Not committed yet\n')
      // A commit the workspace doesn't have is left alone; one it does is left out.
      const second = yield* prepareWorkerFolder(workspace, { maxBytes: 2 ** 32 - 1, keeps: true, known: ['b'.repeat(40), first.head] })
      assert.isTrue(second.thin)
      assert.isBelow(second.size, 64 * 1024)
      assert.isBelow(second.size * 20, first.size)
      const secondBundle = join(copy, 'second.bundle')
      writeFileSync(secondBundle, yield* bytesOf(second))
      assert.include(yield* git(copy, 'bundle', 'verify', secondBundle), first.head)
      yield* git(copy, 'fetch', '--no-tags', secondBundle, 'refs/althar/worker-snapshot:refs/althar/incoming')
      assert.strictEqual(yield* git(copy, 'rev-parse', 'refs/althar/incoming^'), second.head)
      assert.strictEqual(yield* git(copy, 'rev-parse', 'refs/althar/incoming^{tree}'), second.tree)
      assert.strictEqual(yield* git(copy, 'show', 'refs/althar/incoming:draft.txt'), 'Not committed yet')

      // A worker that hasn't the history can't take the thin send.
      const fresh = mkdtempSync(join(tmpdir(), 'althar-worker-fresh-'))
      execFileSync('git', ['init', '-q', '--bare', fresh])
      assert.isTrue(Exit.isFailure(yield* Effect.exit(git(fresh, 'fetch', '--no-tags', secondBundle, 'refs/althar/worker-snapshot'))))
    }),
  ),
)

// On a disk that doesn't tell cases apart, as a Mac's by default, a patch put on the files refused this ("Services.tsx:
// already exists in working directory"), and the worker's work never came back.
it.live('lands a rename that changes only a name’s case, as a merge on the worker brings it, with what else it changed', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const workspace = repository()
      writeFileSync(join(workspace, 'services.tsx'), 'export const services = 1\n')
      commitAll(workspace, 'Services, in lower case')
      const source = yield* prepareWorkerFolder(workspace, { maxBytes: 128 * 1024 * 1024 })
      // The worker's checkout: what the workspace sent, then main merged in, which renamed the file by its case alone.
      const worker = mkdtempSync(join(tmpdir(), 'althar-worker-case-'))
      execFileSync('git', ['clone', '-q', '--', workspace, worker])
      execFileSync('git', ['mv', 'services.tsx', 'Services.tsx'], { cwd: worker })
      writeFileSync(join(worker, 'Services.tsx'), 'export const services = 2\n')
      commitAll(worker, 'Merge main: Services, in upper case')
      writeFileSync(join(worker, 'draft.txt'), 'Uncommitted work\n')
      const head = yield* git(worker, 'rev-parse', 'HEAD')
      yield* git(worker, 'update-ref', 'refs/althar/worker-head', head)
      const received = join(workspace, '.git', 'received.bundle')
      yield* git(worker, 'bundle', 'create', received, 'refs/althar/worker-head', '^' + source.head)
      const tree = yield* treeOf(worker)
      const patch = execFileSync('git', ['diff', '--binary', source.tree, tree], { cwd: worker })
      const staged = yield* git(workspace, 'ls-files', '--stage')

      const landed = yield* acceptWorkerPatch(workspace, source, { head, tree, patch, commits: readFileSync(received) })
      assert.strictEqual(landed, tree)
      assert.strictEqual(yield* git(workspace, 'rev-parse', 'HEAD'), head)
      const names = readdirSync(workspace)
      assert.include(names, 'Services.tsx')
      assert.notInclude(names, 'services.tsx')
      assert.strictEqual(readFileSync(join(workspace, 'Services.tsx'), 'utf8'), 'export const services = 2\n')
      assert.strictEqual(readFileSync(join(workspace, 'draft.txt'), 'utf8'), 'Uncommitted work\n')
      // The workspace's staging follows its new commit, as the worker's does, with nothing else in it.
      assert.notStrictEqual(yield* git(workspace, 'ls-files', '--stage'), staged)
      assert.strictEqual(yield* git(workspace, 'status', '--porcelain'), '?? draft.txt')
    }),
  ),
)

/**
 * A task far behind main, as DEV-329 found one: main goes on at the workspace with large files, the worker brings it into the
 * task's checkout there, and the lead merges it in. What comes back is what the workspace lacks: the merge, and the file not
 * committed yet, against the merge's tree. `holds` are what the workspace says it holds, as the worker leaves them out.
 */
const mergeOfLargeMain = (workspace: string) =>
  Effect.gen(function* () {
    const source = yield* prepareWorkerFolder(workspace, { maxBytes: 128 * 1024 * 1024 })
    // Main, from where the task started.
    const upstream = mkdtempSync(join(tmpdir(), 'althar-upstream-'))
    execFileSync('git', ['clone', '-q', '--', workspace, upstream])
    const worker = mkdtempSync(join(tmpdir(), 'althar-worker-merge-'))
    execFileSync('git', ['clone', '-q', '--', workspace, worker])
    writeFileSync(join(worker, 'task.txt'), 'On the task\n')
    commitAll(worker, 'Task')
    const base = { head: yield* git(worker, 'rev-parse', 'HEAD'), tree: yield* treeOf(worker) }
    const commits = (bundle: string) => readFileSync(bundle)
    const first = join(workspace, '.git', 'first.bundle')
    yield* git(worker, 'update-ref', 'refs/althar/worker-head', base.head)
    yield* git(worker, 'bundle', 'create', first, 'refs/althar/worker-head', '^' + source.head)
    // The task's commit home, with nothing beside it: its files are its head's.
    yield* acceptWorkerPatch(workspace, source, { ...base, patch: Buffer.alloc(0), commits: commits(first), fromHead: true })
    // Main goes far on meanwhile: 6 MB of files Git can't pack smaller, as a build's output is.
    for (const each of [0, 1, 2]) {
      writeFileSync(join(upstream, `large-${each}.bin`), randomBytes(2 * 1024 * 1024))
      commitAll(upstream, `Main, ${each}`)
    }
    yield* git(workspace, 'fetch', '-q', upstream, 'HEAD:refs/remotes/origin/main')
    const main = yield* git(workspace, 'rev-parse', 'refs/remotes/origin/main')
    // Brought into the task's checkout on the worker, as the workspace brings its fetched refs there, and merged.
    yield* git(worker, 'fetch', '-q', workspace, 'refs/remotes/origin/main:refs/remotes/origin/main')
    execFileSync('git', ['-c', 'user.name=Lead', '-c', 'user.email=lead@althar.test', 'merge', '-q', '--no-edit', 'origin/main'], {
      cwd: worker,
    })
    writeFileSync(join(worker, 'draft.txt'), 'Not committed yet\n')
    const head = yield* git(worker, 'rev-parse', 'HEAD')
    const tree = yield* treeOf(worker)
    yield* git(worker, 'update-ref', 'refs/althar/worker-head', head)
    const holds = yield* heldCommits(workspace)
    // As the worker sends it to a workspace that names what it holds, and to an older one that doesn't.
    const lean = join(workspace, '.git', 'lean.bundle')
    yield* git(worker, 'bundle', 'create', lean, 'refs/althar/worker-head', '^' + base.head, ...holds.map((one) => '^' + one))
    const whole = join(workspace, '.git', 'whole.bundle')
    yield* git(worker, 'bundle', 'create', whole, 'refs/althar/worker-head', '^' + base.head)
    const patch = execFileSync('git', ['diff', '--binary', head + '^{tree}', tree], { cwd: worker })
    const wholePatch = execFileSync('git', ['diff', '--binary', base.tree, tree], { cwd: worker, maxBuffer: 64 * 1024 * 1024 })
    return { worker, base, main, head, tree, holds, patch, wholePatch, lean: commits(lean), whole: commits(whole) }
  })

it.live('brings home a merge of a large main as what the workspace lacks alone, and lands it whole', () =>
  Effect.gen(function* () {
    const workspace = repository()
    const merged = yield* mergeOfLargeMain(workspace)
    assert.include(merged.holds, merged.main)
    // Main's history in neither part: a few KB, where all since the task's base would be megabytes twice over.
    assert.isAbove(merged.whole.byteLength, 6 * 1024 * 1024)
    assert.isAbove(merged.wholePatch.byteLength, 6 * 1024 * 1024)
    assert.isBelow(merged.lean.byteLength, 64 * 1024)
    assert.isBelow(merged.patch.byteLength, 64 * 1024)
    const { base, head, tree, patch, lean } = merged
    const landed = yield* acceptWorkerPatch(workspace, base, { head, tree, patch, commits: lean, fromHead: true })
    assert.strictEqual(landed, tree)
    assert.strictEqual(yield* git(workspace, 'rev-parse', 'HEAD'), head)
    assert.strictEqual(yield* git(workspace, 'rev-parse', 'HEAD^2'), merged.main)
    assert.strictEqual(readFileSync(join(workspace, 'large-2.bin')).byteLength, 2 * 1024 * 1024)
    assert.strictEqual(readFileSync(join(workspace, 'draft.txt'), 'utf8'), 'Not committed yet\n')
    assert.strictEqual(yield* git(workspace, 'status', '--porcelain'), '?? draft.txt')
  }),
)

it.live('keeps a merge of a large main aside from what the workspace lacks alone, where the checkout moved', () =>
  Effect.gen(function* () {
    const workspace = repository()
    const { base, head, tree, patch, lean, main } = yield* mergeOfLargeMain(workspace)
    const ref = 'refs/althar/kept/war_merge'
    yield* keepWorkerPatchAside(workspace, base, { head, tree, patch, commits: lean, fromHead: true }, ref)
    assert.strictEqual(yield* git(workspace, 'rev-parse', `${ref}^{tree}`), tree)
    assert.strictEqual(yield* git(workspace, 'rev-parse', `${ref}^`), head)
    assert.strictEqual(yield* git(workspace, 'rev-parse', `${ref}^^2`), main)
  }),
)

it.live('takes a head the workspace holds already with no commits sent, and refuses one it doesn’t', () =>
  Effect.gen(function* () {
    const workspace = repository()
    const { worker, base, main, head, tree, patch } = yield* mergeOfLargeMain(workspace)
    const mainTree = yield* git(workspace, 'rev-parse', `${main}^{tree}`)
    const none = Buffer.alloc(0)
    // Main doesn't follow from the task's base: the worker rewrote what the workspace had.
    const unrelated = yield* Effect.flip(
      acceptWorkerPatch(workspace, base, { head: main, tree: mainTree, patch: none, commits: none, fromHead: true }),
    )
    assert.include(unrelated.reason, 'commit transfer does not match')
    // Nor is a merge the workspace has no branch of, though it named what it holds.
    const unheld = yield* Effect.flip(acceptWorkerPatch(workspace, base, { head, tree, patch, commits: none, fromHead: true }))
    assert.include(unheld.reason, 'commit transfer does not match')
    const missing = yield* Effect.flip(
      acceptWorkerPatch(workspace, base, { head: 'a'.repeat(40), tree: mainTree, patch: none, commits: none, fromHead: true }),
    )
    assert.include(missing.reason, 'commit transfer does not match')
    // Once the workspace has the merge itself, as from the task's branch pushed from the worker: no commits come, only
    // the patch against its tree, and it lands.
    yield* git(workspace, 'fetch', '-q', worker, 'HEAD:refs/remotes/origin/task')
    const landed = yield* acceptWorkerPatch(workspace, base, { head, tree, patch, commits: none, fromHead: true })
    assert.strictEqual(landed, tree)
    assert.strictEqual(yield* git(workspace, 'rev-parse', 'HEAD'), head)
    assert.strictEqual(readFileSync(join(workspace, 'draft.txt'), 'utf8'), 'Not committed yet\n')
  }),
)

it.live('names the project’s main first among what the workspace holds, however many branches are newer', () =>
  Effect.gen(function* () {
    const workspace = repository()
    // Main, committed long ago, and more branches than a workspace names, each newer.
    const tree = yield* git(workspace, 'rev-parse', 'HEAD^{tree}')
    const main = execFileSync('git', ['commit-tree', tree, '-m', 'Main'], {
      cwd: workspace,
      env: {
        ...process.env,
        GIT_AUTHOR_NAME: 'Lead',
        GIT_AUTHOR_EMAIL: 'lead@althar.test',
        GIT_COMMITTER_NAME: 'Lead',
        GIT_COMMITTER_EMAIL: 'lead@althar.test',
        GIT_COMMITTER_DATE: '2001-01-01T00:00:00Z',
        GIT_AUTHOR_DATE: '2001-01-01T00:00:00Z',
      },
    })
      .toString()
      .trim()
    yield* git(workspace, 'update-ref', 'refs/remotes/origin/main', main)
    const newer = yield* git(workspace, 'rev-parse', 'HEAD')
    for (let at = 0; at < MOST_HELD + 8; at += 1) yield* git(workspace, 'update-ref', `refs/heads/branch-${at}`, newer)
    assert.notInclude(yield* heldCommits(workspace), main)
    // Once its remote names it as its main, it comes first.
    yield* git(workspace, 'symbolic-ref', 'refs/remotes/origin/HEAD', 'refs/remotes/origin/main')
    assert.deepStrictEqual(yield* heldCommits(workspace), [main, newer])
    // A shallow repository's history isn't all here: it names none.
    writeFileSync(join(workspace, '.git', 'shallow'), main + '\n')
    assert.deepStrictEqual(yield* heldCommits(workspace), [])
  }),
)

// A Linux worker can hold two files whose names differ only by case; a Mac's disk can't keep them apart.
it.live('refuses, before writing anything, two files whose names differ only by case where the workspace’s disk folds case', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const workspace = repository()
      const source = yield* prepareWorkerFolder(workspace, { maxBytes: 128 * 1024 * 1024 })
      const worker = mkdtempSync(join(tmpdir(), 'althar-worker-fold-'))
      execFileSync('git', ['clone', '-q', '--', workspace, worker])
      // Made as a worker on a disk that tells cases apart has it: by Git alone, so it reads the same on any disk.
      const blob = execFileSync('git', ['hash-object', '-w', '--stdin'], { cwd: worker, input: 'one\n' }).toString().trim()
      for (const name of ['notes.md', 'NOTES.md'])
        execFileSync('git', ['update-index', '--add', '--cacheinfo', `100644,${blob},${name}`], { cwd: worker })
      const tree = execFileSync('git', ['write-tree'], { cwd: worker }).toString().trim()
      const patch = execFileSync('git', ['diff', '--binary', source.tree, tree], { cwd: worker })
      const folds = (() => {
        try {
          return execFileSync('git', ['config', '--bool', 'core.ignorecase'], { cwd: workspace }).toString().trim() === 'true'
        } catch {
          return false
        }
      })()
      const landing = yield* Effect.exit(acceptWorkerPatch(workspace, source, { head: source.head, tree, patch, commits: Buffer.alloc(0) }))
      if (folds) {
        assert.isTrue(Exit.isFailure(landing))
        const refused = yield* Effect.flip(
          acceptWorkerPatch(workspace, source, { head: source.head, tree, patch, commits: Buffer.alloc(0) }),
        )
        assert.include(refused.reason, 'differ only by case, NOTES.md and notes.md')
        assert.strictEqual(yield* treeOf(workspace), source.tree)
      } else assert.isTrue(Exit.isSuccess(landing))
    }),
  ),
)

it.live('lands nothing where the workspace changed a file it lands on in the moment between, and says what changed', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const workspace = repository()
      writeFileSync(join(workspace, 'a.txt'), 'one\n')
      commitAll(workspace, 'A file')
      const source = yield* prepareWorkerFolder(workspace, { maxBytes: 128 * 1024 * 1024 })
      const worker = mkdtempSync(join(tmpdir(), 'althar-worker-race-'))
      execFileSync('git', ['clone', '-q', '--', workspace, worker])
      writeFileSync(join(worker, 'a.txt'), 'two\n')
      writeFileSync(join(worker, 'b.txt'), 'new\n')
      const tree = yield* treeOf(worker)
      const patch = execFileSync('git', ['diff', '--binary', source.tree, tree], { cwd: worker })
      // Changed on the workspace once the landing has read it: the files it would write are checked, and none is written.
      let reads = 0
      const owns = () => {
        if (++reads === 2) writeFileSync(join(workspace, 'a.txt'), 'the workspace’s\n')
        return true
      }
      const refused = yield* Effect.flip(
        acceptWorkerPatch(workspace, source, { head: source.head, tree, patch, commits: Buffer.alloc(0) }, owns),
      )
      assert.include(refused.reason, 'checkout changed on the workspace (a.txt)')
      assert.strictEqual(readFileSync(join(workspace, 'a.txt'), 'utf8'), 'the workspace’s\n')
      assert.isFalse(existsSync(join(workspace, 'b.txt')))
    }),
  ),
)

it.live('says what makes a send too large for the worker, and what to do', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const workspace = repository()
      writeFileSync(join(workspace, 'history.bin'), randomBytes(256 * 1024))
      commitAll(workspace, 'History')
      // Too large for a worker that doesn't keep history: updating it is the way.
      const older = yield* Effect.flip(prepareWorkerFolder(workspace, { maxBytes: 64 * 1024 }))
      assert.match(
        older.reason ?? '',
        /^The task’s Git history and changes come to \d+ KB; the worker takes at most 64 KB in one send\. Update the worker/,
      )
      // Too large for one that does: its history is, so it runs on the workspace.
      const keeping = yield* Effect.flip(prepareWorkerFolder(workspace, { maxBytes: 64 * 1024, keeps: true }))
      assert.include(keeping.reason, 'Run this task on the workspace instead.')
      // A large file nobody committed or ignored is most of it: named, with what to do.
      writeFileSync(join(workspace, 'dump.sql'), randomBytes(1024 * 1024))
      const stray = yield* Effect.flip(prepareWorkerFolder(workspace, { maxBytes: 512 * 1024, keeps: true }))
      assert.include(stray.reason, 'Most of it is dump.sql (1 MB), which isn’t committed or ignored: add it to .gitignore')
    }),
  ),
)

it('says how much a send was and what it carried', () => {
  assert.strictEqual(sendSizeWords(512), '512 bytes')
  assert.strictEqual(sendSizeWords(12 * 1024 + 300), '12 KB')
  assert.strictEqual(sendSizeWords(3.42 * 1024 ** 2), '3.4 MB')
  assert.strictEqual(sendSizeWords(81 * 1024 ** 2), '81 MB')
  assert.strictEqual(sendSizeWords(1.25 * 1024 ** 3), '1.3 GB')
  assert.strictEqual(
    sentWords({ bytes: 12 * 1024, thin: true, keeps: true }, 'Niko’s box'),
    'Sent 12 KB to Niko’s box: only what’s new to the history it keeps.',
  )
  assert.include(
    sentWords({ bytes: 81 * 1024 ** 2, thin: false, keeps: true }, 'Niko’s box'),
    'Sent 81 MB to Niko’s box: the project’s history',
  )
  assert.include(sentWords({ bytes: 81 * 1024 ** 2, thin: false, keeps: false }, 'Niko’s box'), 'Update the worker')
})

it.live('leaves out a large uncommitted file the worker was sent before, as its last send’s commit holds it', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const workspace = repository()
      const head = yield* git(workspace, 'rev-parse', 'HEAD')
      // A large file the task made and hasn't committed, and a large change to one Git tracks.
      writeFileSync(join(workspace, 'model.bin'), randomBytes(2 * 1024 * 1024))
      writeFileSync(join(workspace, 'README.md'), randomBytes(1024 * 1024).toString('base64'))
      const limits = { maxBytes: 2 ** 32 - 1, keeps: true }
      const first = yield* prepareWorkerFolder(workspace, { ...limits, known: [head] })
      assert.isAbove(first.size, 2 * 1024 * 1024)
      // It leaves out the history the worker holds, and its commit's first parent is still HEAD.
      assert.isTrue(first.thin)
      const whole = yield* prepareWorkerFolder(workspace, limits)
      assert.isAbove(whole.size, first.size)
      // Unchanged since, and a small edit beside it: the worker holds the first send's commit, so only the edit goes.
      writeFileSync(join(workspace, 'notes.txt'), 'A small edit\n')
      const second = yield* prepareWorkerFolder(workspace, { ...limits, known: [first.basis, head] })
      assert.isTrue(second.thin)
      assert.isBelow(second.size, 16 * 1024)
      // The worker's copy, holding the first send, takes the second.
      const copy = mkdtempSync(join(tmpdir(), 'althar-worker-history-'))
      execFileSync('git', ['init', '-q', '--bare', copy])
      // It holds the history already, from an earlier send.
      const wholeBundle = join(copy, 'whole.bundle')
      writeFileSync(wholeBundle, yield* bytesOf(whole))
      yield* git(copy, 'fetch', '--no-tags', wholeBundle, `refs/althar/worker-snapshot:refs/althar/known/${head}`)
      yield* git(copy, 'update-ref', `refs/althar/known/${head}`, head)
      const firstBundle = join(copy, 'first.bundle')
      writeFileSync(firstBundle, yield* bytesOf(first))
      yield* git(copy, 'fetch', '--no-tags', firstBundle, 'refs/althar/worker-snapshot:refs/althar/incoming')
      // The worker keeps the first send's files as the same commit the workspace made of them.
      const kept = execFileSync(
        'git',
        ['commit-tree', yield* git(copy, 'rev-parse', 'refs/althar/incoming^{tree}'), '-m', 'Althar worker basis'],
        {
          cwd: copy,
          env: {
            ...process.env,
            GIT_AUTHOR_NAME: 'Althar',
            GIT_AUTHOR_EMAIL: 'althar@localhost',
            GIT_COMMITTER_NAME: 'Althar',
            GIT_COMMITTER_EMAIL: 'althar@localhost',
            GIT_AUTHOR_DATE: '1700000000 +0000',
            GIT_COMMITTER_DATE: '1700000000 +0000',
          },
        },
      )
        .toString()
        .trim()
      assert.strictEqual(kept, first.basis)
      yield* git(copy, 'update-ref', `refs/althar/known/${kept}`, kept)
      yield* git(copy, 'update-ref', '-d', 'refs/althar/incoming')
      const secondBundle = join(copy, 'second.bundle')
      writeFileSync(secondBundle, yield* bytesOf(second))
      yield* git(copy, 'fetch', '--no-tags', secondBundle, 'refs/althar/worker-snapshot:refs/althar/incoming')
      assert.strictEqual(yield* git(copy, 'rev-parse', 'refs/althar/incoming:model.bin'), yield* git(workspace, 'hash-object', 'model.bin'))
    }),
  ),
)

it.live('tells a large change to a file Git tracks from a new one: ignoring it would change nothing', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const workspace = repository()
      writeFileSync(join(workspace, 'README.md'), randomBytes(1024 * 1024).toString('base64'))
      const tracked = yield* Effect.flip(prepareWorkerFolder(workspace, { maxBytes: 256 * 1024, keeps: true }))
      assert.include(tracked.reason, 'Most of it is an uncommitted change to README.md')
      assert.include(tracked.reason, 'undo it with git restore README.md')
      assert.notInclude(tracked.reason ?? '', '.gitignore')
    }),
  ),
)

it.live('takes what the workspace ignores as the worker has it, with a commit in the same checkpoint, and goes on from there', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const workspace = repository()
      const worker = repository()
      // The workspace keeps its canvases out of git, as Althar does (coordinator/canvases/canvasFiles.ts); the worker has no such ignore.
      mkdirSync(join(workspace, '.althar', 'canvases', 'flow'), { recursive: true })
      writeFileSync(join(workspace, '.althar', 'canvases', '.gitignore'), '*\n')
      writeFileSync(join(workspace, '.althar', 'canvases', 'flow', 'canvas.json'), '{"v":1}\n')
      const source = yield* prepareWorkerFolder(workspace, { maxBytes: 128 * 1024 * 1024 })
      const exported = join(worker, '.git', 'input.bundle')
      writeFileSync(
        exported,
        yield* Effect.promise(async (signal) => {
          const chunks = []
          for await (const chunk of source.contents(signal)) chunks.push(chunk)
          return Buffer.concat(chunks)
        }),
      )
      yield* git(worker, '-c', 'protocol.file.allow=always', 'fetch', '--no-tags', exported, 'refs/althar/worker-snapshot')
      // On the worker: a new version of the canvas, the one the workspace holds by the same name, and a new commit.
      mkdirSync(join(worker, '.althar', 'canvases', 'flow'), { recursive: true })
      writeFileSync(join(worker, '.althar', 'canvases', 'flow', 'canvas.json'), '{"v":3}\n')
      writeFileSync(join(worker, 'README.md'), 'Committed on the worker\n')
      execFileSync('git', ['-c', 'user.name=Worker', '-c', 'user.email=worker@althar.test', 'commit', '-qam', 'On the worker'], {
        cwd: worker,
      })
      const head = yield* git(worker, 'rev-parse', 'HEAD')
      yield* git(worker, 'update-ref', 'refs/althar/worker-head', head)
      const received = join(workspace, '.git', 'received.bundle')
      yield* git(worker, 'bundle', 'create', received, 'refs/althar/worker-head', '^' + source.head)
      const tree = yield* treeOf(worker)
      const patch = execFileSync('git', ['diff', '--binary', source.tree, tree], { cwd: worker })
      const landed = yield* acceptWorkerPatch(workspace, source, { head, tree, patch, commits: readFileSync(received) })
      // All of it landed: the commit, and the canvas as the worker has it; the workspace's tree leaves out what it ignores.
      assert.strictEqual(yield* git(workspace, 'rev-parse', 'HEAD'), head)
      assert.strictEqual(readFileSync(join(workspace, '.althar', 'canvases', 'flow', 'canvas.json'), 'utf8'), '{"v":3}\n')
      assert.strictEqual(landed, yield* treeOf(workspace))
      assert.notStrictEqual(landed, tree)
      // The next checkpoint goes on from there, the canvas changed again on the worker.
      writeFileSync(join(worker, '.althar', 'canvases', 'flow', 'canvas.json'), '{"v":4}\n')
      const next = yield* treeOf(worker)
      const again = execFileSync('git', ['diff', '--binary', tree, next], { cwd: worker })
      const base = { head, tree, workspace: landed }
      assert.strictEqual(yield* acceptWorkerPatch(workspace, base, { head, tree: next, patch: again, commits: Buffer.alloc(0) }), landed)
      assert.strictEqual(readFileSync(join(workspace, '.althar', 'canvases', 'flow', 'canvas.json'), 'utf8'), '{"v":4}\n')
      // A change made on the workspace says which file it is.
      writeFileSync(join(workspace, 'README.md'), 'Changed on the workspace\n')
      const changed = yield* Effect.flip(
        acceptWorkerPatch(workspace, { ...base, tree: next }, { head, tree: next, patch: Buffer.alloc(0), commits: Buffer.alloc(0) }),
      )
      assert.include(changed.reason, 'changed on the workspace (README.md)')
    }),
  ),
)

it.live(
  'bundles refs for a worker with only what its checkout lacks, at the commits they were asked at, a held one left for the worker to set',
  () =>
    Effect.scoped(
      Effect.gen(function* () {
        const root = repository()
        const run = (...args: Array<string>) =>
          execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd: root })
            .toString()
            .trim()
        const start = run('rev-parse', 'HEAD')
        // A ref fetched long ago, at the commit the worker's checkout started from; main, new since; and one gone.
        run('update-ref', 'refs/remotes/origin/feature', start)
        run('commit', '-q', '--allow-empty', '-m', 'On main')
        const main = run('rev-parse', 'HEAD')
        run('update-ref', 'refs/remotes/origin/main', main)
        // Fetched again on the workspace since it was asked for: it still goes at the commit it was asked at.
        run('commit', '-q', '--allow-empty', '-m', 'Main again')
        run('update-ref', 'refs/remotes/origin/main', run('rev-parse', 'HEAD'))
        const bundle = yield* prepareWorkerRefs(
          root,
          [
            { name: 'refs/remotes/origin/main', commit: main },
            { name: 'refs/remotes/origin/feature', commit: start },
            { name: 'refs/remotes/origin/gone', commit: 'f'.repeat(40) },
          ],
          [start],
        )
        assert.deepStrictEqual(
          bundle.refs.map((ref) => ref.name),
          ['refs/remotes/origin/main', 'refs/remotes/origin/feature'],
        )
        const file = join(mkdtempSync(join(tmpdir(), 'althar-refs-')), 'refs.bundle')
        const chunks: Array<Uint8Array> = []
        yield* Effect.promise(async () => {
          for await (const chunk of bundle.contents(new AbortController().signal)) chunks.push(chunk as Uint8Array)
        })
        writeFileSync(file, Buffer.concat(chunks))
        // Main as it was asked; the held one left out, for the worker to set at its commit, which its checkout holds.
        assert.strictEqual(
          execFileSync('git', ['bundle', 'list-heads', file], { cwd: root }).toString().trim(),
          `${main} refs/remotes/origin/main`,
        )
      }),
    ),
)

it.live('sends a worker that fetches from the code host only what the host hasn’t, and nothing where it has it all', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const workspace = repository()
      const remote = { url: 'https://github.com/AltharIDE/meridian.git', name: 'origin' }
      const head = yield* git(workspace, 'rev-parse', 'HEAD')
      const commit = (message: string) =>
        execFileSync('git', ['-c', 'user.name=Workspace', '-c', 'user.email=workspace@althar.test', 'commit', '-qam', message], {
          cwd: workspace,
        })
      const bytesOf = (source: { readonly contents: (signal: AbortSignal) => AsyncIterable<Uint8Array> }) =>
        Effect.promise(async (signal) => {
          const chunks = []
          for await (const chunk of source.contents(signal)) chunks.push(chunk)
          return Buffer.concat(chunks)
        })

      // The host has none of it as this repository last fetched it: all of it goes, and the worker fetches nothing it needs.
      assert.deepStrictEqual(yield* publishedOf(workspace, head, 'origin'), [])
      const unpublished = yield* prepareWorkerFolder(workspace, { maxBytes: 128 * 1024 * 1024, remote })
      assert.deepStrictEqual(unpublished.remote, { url: remote.url, have: [] })
      assert.isAbove(unpublished.size, 0)

      // The host has the task's commit, and nothing changed since: nothing goes at all.
      yield* git(workspace, 'update-ref', 'refs/remotes/origin/main', head)
      assert.deepStrictEqual(yield* publishedOf(workspace, head, 'origin'), [head])
      const nothing = yield* prepareWorkerFolder(workspace, { maxBytes: 128 * 1024 * 1024, remote }, true)
      assert.strictEqual(nothing.size, 0)
      assert.strictEqual(nothing.head, head)
      assert.deepStrictEqual(nothing.remote, { url: remote.url, have: [head] })
      assert.strictEqual((yield* bytesOf(nothing)).length, 0)
      // The basis of its files, as the worker makes it as it takes the commit in.
      assert.strictEqual(yield* git(workspace, 'rev-parse', `${nothing.basis}^{tree}`), nothing.tree)

      // A file not committed: only it goes, as a snapshot on the published commit, which the worker fetched itself.
      writeFileSync(join(workspace, 'draft.txt'), 'Not committed\n')
      const draft = yield* prepareWorkerFolder(workspace, { maxBytes: 128 * 1024 * 1024, remote })
      assert.isAbove(draft.size, 0)
      const draftBundle = join(workspace, '.git', 'draft.bundle')
      writeFileSync(draftBundle, yield* bytesOf(draft))
      assert.include(yield* git(workspace, 'bundle', 'verify', draftBundle), head)

      // A commit of the task's own: it goes, built on the published one.
      execFileSync('git', ['add', 'draft.txt'], { cwd: workspace })
      commit('The task’s own')
      const own = yield* git(workspace, 'rev-parse', 'HEAD')
      assert.deepStrictEqual(yield* publishedOf(workspace, own, 'origin'), [head])
      const ownSend = yield* prepareWorkerFolder(workspace, { maxBytes: 128 * 1024 * 1024, remote })
      assert.deepStrictEqual(ownSend.remote?.have, [head])
      const ownBundle = join(workspace, '.git', 'own.bundle')
      writeFileSync(ownBundle, yield* bytesOf(ownSend))
      // It needs the published commit, and carries the task's own.
      const verified = execFileSync('git', ['bundle', 'verify', ownBundle], {
        cwd: workspace,
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'pipe'],
      })
      assert.include(verified, head)
      const listed = execFileSync('git', ['bundle', 'list-heads', ownBundle], { cwd: workspace, encoding: 'utf8' })
      assert.match(listed, /refs\/althar\/worker-snapshot/)
      // Without a remote, as to an older worker, the whole history goes.
      const whole = yield* prepareWorkerFolder(workspace, { maxBytes: 128 * 1024 * 1024 })
      assert.isUndefined(whole.remote)
      assert.isAbove(whole.size, ownSend.size)
    }),
  ),
)
