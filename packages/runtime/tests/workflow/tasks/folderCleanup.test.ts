import { removeTreeSync } from '@althar/testing'
import { execFileSync } from 'node:child_process'
import {
  chmodSync,
  closeSync,
  existsSync,
  linkSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readFileSync,
  realpathSync,
  renameSync,
  rmSync,
  symlinkSync,
  writeFileSync,
  writeSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { Ids, newId, type ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Fiber, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { attachmentsIn } from '../../../src/kit/files/attachments'
import { asideOf } from '../../../src/workspace/worktrees/removal'
import { bringBack, folderOf, KEPT } from '../../../src/workspace/worktrees/bringBack'
import { deviceOf, FolderCleanup, goneWords, ownedBytes, sizeWords, waitDays } from '../../../src/workflow/tasks/folderCleanup'
import { diskOf } from '../../../src/workspace/worktrees/room'
import { RuntimeConfig } from '../../../src/store/instance/config'
import { Instance } from '../../../src/store/instance/instance'
import { Launches } from '../../../src/workspace/launches/launches'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { reviewCopyOf } from '../../../src/workspace/worktrees/reviewCopy'
import { Sessions } from '../../../src/sessions/sessions'
import * as Runtime from '../../../src/runtime'
import { Setups } from '../../../src/workspace/launches/setups'
import { snapshotColumns } from '../../../src/store/records/linkSnapshots'
import { addItem } from '../../../src/store/threads/threads'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, repository, ROOMY_DISK, runtime, until } from '../../support/support'

/*
 * Finished tasks' folders (ADR-056): one goes as its task finishes, or once
 * the wait the person chose is up, keeping its branch and the commit it was
 * at, and its task still reads what it changed; one with work only in it is
 * held back, and goes by hand; Clean up takes what nothing holds, whatever
 * its wait; the person's choice of wait is kept; and a folder that went
 * comes back as its task reopens.
 */

const withCleanup = () => Queries.layer.pipe(Layer.provideMerge(runtime()))

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd })
    .toString()
    .trim()

const commit = (cwd: string, file: string, text: string) => {
  writeFileSync(join(cwd, file), text)
  git(cwd, 'add', '.')
  git(cwd, 'commit', '-q', '-m', `Write ${file}`)
  return git(cwd, 'rev-parse', 'HEAD')
}

const DAY = 86_400_000

const windows = process.platform === 'win32'

/** A run that keeps running until it is stopped. */
const LONG = `node -e "setTimeout(() => {}, 60000)"`

const person = Effect.map(Instance, (instance) => instance.personId)

/** The person's choice of wait, kept as Settings keeps it, without the sweep a change of it starts. */
const keepFor = (wait: 'day' | 'week' | 'month') =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`INSERT INTO settings (key, value, updated_at) VALUES ('folder_wait', ${wait}, ${new Date().toISOString()})`
  })

/** A task in a new repository, with a file committed on its branch, settled `days` ago as `state`; `before` changes the repository first. */
const finished = (state: 'done' | 'abandoned', days: number, title = 'Add a retry', before?: (root: string) => void) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const sql = yield* SqlClient.SqlClient
    const root = repository()
    before?.(root)
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
    const task = yield* projects.createTask({ envelope: yield* Runtime.envelope('task.create', {}), projectId: project.projectId, title })
    const [folder] = yield* sql<{ id: string; path: string; branch: string }>`
      SELECT id, path, branch FROM folders WHERE task_id = ${task.taskId}`
    const worktree = folder?.path ?? ''
    const head = commit(worktree, 'retry.ts', 'retry\n')
    const at = new Date(Date.now() - days * DAY).toISOString()
    yield* sql`UPDATE folders SET branched_at = ${at} WHERE task_id = ${task.taskId}`
    yield* sql`UPDATE tasks SET state = ${state}, settled_at = ${at} WHERE id = ${task.taskId}`
    return {
      root,
      projectId: project.projectId,
      taskId: task.taskId,
      threadId: task.threadId,
      worktree,
      folderId: folder?.id ?? '',
      branch: folder?.branch ?? '',
      head,
    }
  })

/** Its pull request, merged on its host with what its branch has now. */
const mergedOnItsHost = (task: {
  readonly projectId: string
  readonly taskId: string
  readonly folderId: string
  readonly branch: string
  readonly head: string
}) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const url = 'https://github.com/meridian/api/pull/1'
    const at = new Date().toISOString()
    const [folder] = yield* sql<{ bindingId: string }>`SELECT binding_id FROM folders WHERE id = ${task.folderId}`
    const changeSetId = yield* newId(Ids.changeSet)
    yield* sql`INSERT INTO change_sets ${sql.insert({ id: changeSetId, projectId: task.projectId, taskId: task.taskId, runId: null, state: 'published', createdAt: at })}`
    yield* sql`INSERT INTO repository_changes ${sql.insert({
      id: yield* newId(Ids.repositoryChange),
      projectId: task.projectId,
      changeSetId,
      bindingId: folder?.bindingId ?? '',
      folderId: task.folderId,
      branch: task.branch,
      headCommit: task.head,
      pullRequestUrl: url,
      pullRequestState: 'ready',
      createdAt: at,
      updatedAt: at,
    })}`
    yield* sql`INSERT INTO external_links ${sql.insert({
      id: yield* newId(Ids.externalLink),
      projectId: task.projectId,
      taskId: task.taskId,
      connectionId: null,
      product: 'github',
      kind: 'change',
      externalId: '1',
      ref: '1',
      key: '1',
      url,
      ...snapshotColumns({
        number: 1,
        title: 'Add a retry',
        url,
        state: 'merged',
        draft: false,
        headSha: task.head,
        additions: null,
        deletions: null,
        changedFiles: null,
        repository: ['meridian', 'api'],
        words: { noun: 'pull request', short: 'PR', prefix: '#' },
        checks: null,
        target: 'main',
      }),
      listening: 0,
      createdAt: at,
      updatedAt: at,
    })}`
  })

const stateOf = (folderId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{
      state: string
      cleanedAt: string | null
    }>`SELECT state, cleaned_at FROM folders WHERE id = ${folderId}`
    return row
  })

const folderLines = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{
      content: string
    }>`SELECT content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'notice' ORDER BY sequence`
    return rows.map((row) => JSON.parse(row.content) as { title: string; role?: string }).filter((notice) => notice.role === 'folder')
  })

/** The folders, once every size and hold is measured. */
const measured = Effect.gen(function* () {
  const cleanup = yield* FolderCleanup
  yield* cleanup.list
  const [listed] = yield* until(
    Effect.map(cleanup.list, (one) => [one]),
    ([one]) => one !== undefined && !one.measuring,
  )
  return listed!
})

describe('finished tasks’ folders', () => {
  it.live('removes a merged task’s folder as it finishes, keeping its branch and its last commit, and says so', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 4)
      // Files the person sent its lead go with it: in its worktree, and in the folder that holds a task's several.
      attachmentsIn(task.worktree)
      writeFileSync(join(attachmentsIn(dirname(task.worktree)), 'spec.pdf'), '%PDF')
      yield* (yield* FolderCleanup).sweep
      assert.isFalse(existsSync(task.worktree))
      assert.isFalse(existsSync(dirname(task.worktree)))
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'cleaned')
      assert.strictEqual(git(task.root, 'rev-parse', `refs/heads/${task.branch}`), task.head)
      assert.strictEqual(git(task.root, 'rev-parse', `${KEPT}${task.folderId}`), task.head)
      const [line] = yield* folderLines(task.threadId)
      assert.match(line?.title ?? '', /^Folder removed as the task finished/)
      // What it changed still reads, from its repository.
      const queries = yield* Queries
      const snapshot = yield* queries.thread(task.threadId, {})
      assert.strictEqual(snapshot.task.folder, 'removed')
      assert.deepStrictEqual(
        snapshot.task.files.map((file) => [file.path, file.status]),
        [['retry.ts', 'added']],
      )
      assert.strictEqual(snapshot.task.commits, 1)
      const diff = yield* queries.fileDiff(task.taskId, 'retry.ts')
      assert.deepStrictEqual(
        diff.lines.filter((line) => line.kind === 'added').map((line) => line.text),
        ['retry'],
      )
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('leaves a folder whose wait the person chose isn’t up, and Clean up takes it', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 1)
      yield* keepFor('week')
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      assert.isTrue(existsSync(task.worktree))
      const listed = yield* measured
      assert.deepStrictEqual(
        listed.folders.map((folder) => [folder.taskId, folder.kind, folder.held]),
        [[task.taskId, 'merged', null]],
      )
      assert.isTrue((listed.folders[0]?.bytes ?? 0) > 0)
      const freed = yield* cleanup.cleanUp(yield* Effect.map(Instance, (instance) => instance.personId))
      assert.strictEqual(freed.failed, 0)
      assert.isFalse(existsSync(task.worktree))
      assert.match((yield* folderLines(task.threadId))[0]?.title ?? '', /^Folder removed when you cleaned up/)
      assert.deepStrictEqual((yield* cleanup.list).folders, [])
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('measures what removing a folder frees, not installs it shares with a store outside it, and says it freed what went', () =>
    Effect.gen(function* () {
      const MB = 1024 ** 2
      const store = realpathSync(mkdtempSync(join(tmpdir(), 'althar-store-')))
      writeFileSync(join(store, 'cloned.node'), Buffer.alloc(8 * MB, 1))
      writeFileSync(join(store, 'linked.node'), Buffer.alloc(8 * MB, 2))
      writeFileSync(join(store, 'edited.node'), Buffer.alloc(8 * MB, 5))
      const task = yield* finished('done', 1, 'Add a retry', (root) => {
        writeFileSync(join(root, '.gitignore'), 'node_modules\n')
        git(root, 'add', '.')
        git(root, 'commit', '-q', '-m', 'Install')
      })
      // Installs from the store: a clone where the disk has them, a hardlink; and what a package built, which is the folder's own.
      const modules = join(task.worktree, 'node_modules', 'pkg')
      mkdirSync(modules, { recursive: true })
      if (process.platform === 'darwin') execFileSync('cp', ['-c', join(store, 'cloned.node'), join(modules, 'cloned.node')])
      linkSync(join(store, 'linked.node'), join(modules, 'linked.node'))
      writeFileSync(join(modules, 'built.node'), Buffer.alloc(8 * MB, 3))
      // A clone from the store edited after: it holds its new block, not the ones it still shares with the store.
      if (process.platform === 'darwin') {
        execFileSync('cp', ['-c', join(store, 'edited.node'), join(modules, 'edited.node')])
        // Overwrite an existing block so this tests copy-on-write, without allocation past the end of the file.
        const file = openSync(join(modules, 'edited.node'), 'r+')
        try {
          writeSync(file, 'patched', 0)
        } finally {
          closeSync(file)
        }
      }
      const listed = yield* measured
      const bytes = listed.folders[0]?.bytes ?? null
      assert.isNotNull(bytes)
      assert.isAbove(bytes!, 8 * MB)
      assert.isBelow(bytes!, 9 * MB)
      // Built after it was listed: what it freed is what went, measured as it went.
      writeFileSync(join(modules, 'later.node'), Buffer.alloc(4 * MB, 4))
      const freed = yield* (yield* FolderCleanup).cleanUp(yield* person)
      assert.strictEqual(freed.failed, 0)
      assert.isAbove(freed.freed, bytes! + 4 * MB - 1)
      assert.isBelow(freed.freed, bytes! + 5 * MB)
      assert.isFalse(existsSync(task.worktree))
      removeTreeSync(store)
    }).pipe(Effect.provide(withCleanup())),
  )

  // Windows reads a folder whatever its mode, and root reads any: neither can lock one.
  it.live.skipIf(windows || process.getuid?.() === 0)(
    "lists a folder part of which can't be read as of a size not known, not as what the rest takes",
    () =>
      Effect.gen(function* () {
        const task = yield* finished('done', 1, 'Add a retry', (root) => {
          writeFileSync(join(root, '.gitignore'), 'cache\n')
          git(root, 'add', '.')
          git(root, 'commit', '-q', '-m', 'Ignore')
        })
        const locked = join(task.worktree, 'cache')
        mkdirSync(locked)
        writeFileSync(join(locked, 'big'), Buffer.alloc(1024 ** 2, 1))
        chmodSync(locked, 0o000)
        const listed = yield* measured.pipe(Effect.ensuring(Effect.sync(() => chmodSync(locked, 0o755))))
        assert.strictEqual(listed.folders.length, 1)
        assert.isNull(listed.folders[0]?.bytes)
      }).pipe(Effect.provide(withCleanup())),
  )

  it.live('holds back a folder with changes not committed, which goes by hand', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 10)
      writeFileSync(join(task.worktree, 'draft.ts'), 'draft\n')
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      assert.isTrue(existsSync(task.worktree))
      const listed = yield* measured
      assert.deepStrictEqual(listed.folders[0]?.held, { why: 'uncommitted', count: 1 })
      yield* cleanup.cleanUp(yield* Effect.map(Instance, (instance) => instance.personId))
      assert.isTrue(existsSync(task.worktree))
      yield* cleanup.remove(task.taskId, { why: 'uncommitted', count: 1 }, yield* person)
      assert.isFalse(existsSync(task.worktree))
      assert.strictEqual((yield* folderLines(task.threadId))[0]?.title.startsWith('You removed its folder'), true)
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('holds back a folder for what a submodule in it holds, new files git says nothing of and commits pushed nowhere', () =>
    Effect.gen(function* () {
      const cloning = ['-c', 'protocol.file.allow=always', 'submodule']
      const task = yield* finished('done', 10, 'Add a retry', (root) => {
        git(root, ...cloning, 'add', '-q', repository(), 'library')
        git(root, 'config', '-f', '.gitmodules', 'submodule.library.ignore', 'all')
        git(root, 'commit', '-q', '-a', '-m', 'Use the library')
      })
      git(task.worktree, ...cloning, 'update', '-q', '--init')
      const library = join(task.worktree, 'library')
      const cleanup = yield* FolderCleanup
      const stays = Effect.gen(function* () {
        yield* cleanup.sweep
        yield* cleanup.cleanUp(yield* person)
        const refused = yield* Effect.flip(cleanup.remove(task.taskId, null, yield* person))
        assert.deepInclude(refused, { _tag: 'ChangedSinceSeen', what: 'folder' })
        assert.isTrue(existsSync(library))
      })
      writeFileSync(join(library, 'draft.ts'), 'draft\n')
      yield* stays
      assert.deepStrictEqual((yield* measured).folders[0]?.held, { why: 'uncommitted', count: 1 })
      // Committed there and in the project, it is still nowhere else: the submodule's repository goes with the folder.
      commit(library, 'draft.ts', 'draft\n')
      git(task.worktree, 'add', '--force', 'library')
      git(task.worktree, 'commit', '-q', '-m', 'Move the library on')
      yield* stays
      yield* cleanup.remove(task.taskId, { why: 'unpushed', count: 1 }, yield* person)
      assert.isFalse(existsSync(task.worktree))
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('holds back a merged task’s folder while git can’t say whether it has commits in no pull request, which goes by hand', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 10)
      yield* mergedOnItsHost(task)
      // Two commits after it, the first of which git has lost: what is on the branch can't be read whole.
      const lost = commit(task.worktree, 'backoff.ts', 'backoff\n')
      commit(task.worktree, 'jitter.ts', 'jitter\n')
      const object = join(task.root, '.git', 'objects', lost.slice(0, 2), lost.slice(2))
      const bytes = readFileSync(object)
      rmSync(object, { force: true })
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      assert.isTrue(existsSync(task.worktree))
      yield* cleanup.cleanUp(yield* person)
      assert.isTrue(existsSync(task.worktree))
      assert.deepStrictEqual((yield* measured).folders[0]?.held, { why: 'unreadable', count: null })
      // Read again, it isn't finished after all.
      writeFileSync(object, bytes)
      yield* cleanup.sweep
      assert.isTrue(existsSync(task.worktree))
      rmSync(object, { force: true })
      yield* cleanup.remove(task.taskId, { why: 'unreadable', count: null }, yield* person)
      assert.isFalse(existsSync(task.worktree))
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('removes an abandoned change’s folder though its commits were pushed nowhere: they stay on its branch', () =>
    Effect.gen(function* () {
      const task = yield* finished('abandoned', 0)
      assert.deepStrictEqual(
        (yield* measured).folders.map((folder) => [folder.kind, folder.held]),
        [['abandoned', null]],
      )
      yield* (yield* FolderCleanup).sweep
      assert.isFalse(existsSync(task.worktree))
      assert.strictEqual(git(task.root, 'rev-parse', `refs/heads/${task.branch}`), task.head)
      assert.strictEqual(git(task.root, 'rev-parse', `${KEPT}${task.folderId}`), task.head)
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('removes a folder whose only files not committed are pictures Althar keeps a copy of, not one it couldn’t keep', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 0)
      mkdirSync(join(task.worktree, '.althar', 'evidence'), { recursive: true })
      writeFileSync(join(task.worktree, '.althar', 'evidence', 'after.png'), 'png')
      writeFileSync(join(task.worktree, 'before.png'), 'png')
      writeFileSync(join(task.worktree, 'walkthrough.gif'), 'gif')
      const stored = (name: string) => ({ artifactId: `art_${name}`, sha256: null, mediaType: 'image/png', bytes: 3, name })
      // Handed with its step's result, and shown in the thread: Althar keeps its own copies of both. A recording too large
      // to keep was handed too, and is still only in its folder.
      const thread = { projectId: task.projectId as ProjectId, threadId: task.threadId }
      yield* addItem(thread, 'step_result', {
        step: 'implement',
        summary: 'Built it.',
        evidence: [
          {
            kind: 'screenshot',
            caption: 'After',
            picture: stored('after.png'),
            path: '.althar/evidence/after.png',
            worktree: task.worktree,
          },
          {
            kind: 'recording',
            caption: 'Walkthrough',
            picture: { artifactId: null, sha256: null, mediaType: '', bytes: 30 * 1024 ** 2, name: 'walkthrough.gif', why: 'too_large' },
            path: 'walkthrough.gif',
            worktree: task.worktree,
          },
        ],
      })
      yield* addItem(thread, 'pictures', {
        pictures: [{ caption: 'Before', picture: stored('before.png'), path: 'before.png', worktree: task.worktree }],
      })
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      assert.isTrue(existsSync(join(task.worktree, 'walkthrough.gif')))
      assert.deepStrictEqual((yield* measured).folders[0]?.held, { why: 'uncommitted', count: 1 })
      rmSync(join(task.worktree, 'walkthrough.gif'))
      yield* cleanup.sweep
      assert.isFalse(existsSync(task.worktree))
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'cleaned')
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('keeps the folder of a task still at work, and of one kept for later', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 30)
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE tasks SET state = 'open', settled_at = NULL, kept_at = ${new Date().toISOString()} WHERE id = ${task.taskId}`
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      assert.isTrue(existsSync(task.worktree))
      assert.deepStrictEqual((yield* cleanup.list).folders, [])
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('keeps the folder of an artifact’s own chat while the artifact is there, and lets it go once it is archived', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 0)
      const sql = yield* SqlClient.SqlClient
      const canvasId = `cnv_${'a'.repeat(32)}`
      yield* sql`INSERT INTO canvases (id, project_id, name, title, kind, created_by_actor_id, created_at)
        VALUES (${canvasId}, ${task.projectId}, 'login-flow', 'Login flow', 'html', ${yield* person}, ${new Date().toISOString()})`
      yield* sql`UPDATE tasks SET artifact_chat = 1, artifact_canvas_id = ${canvasId} WHERE id = ${task.taskId}`
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      assert.isTrue(existsSync(task.worktree))
      assert.deepStrictEqual((yield* cleanup.list).folders, [])
      yield* sql`UPDATE canvases SET archived_at = ${new Date().toISOString()} WHERE id = ${canvasId}`
      yield* cleanup.sweep
      assert.isFalse(existsSync(task.worktree))
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('marks a folder deleted by hand gone, saying nothing of Althar removing it', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 0)
      git(task.root, 'worktree', 'remove', '--force', task.worktree)
      yield* (yield* FolderCleanup).sweep
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'cleaned')
      assert.deepStrictEqual(yield* folderLines(task.threadId), [])
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('keeps the commit of a folder on no branch that was deleted by hand, which only git’s record of it had', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 0)
      git(task.worktree, 'checkout', '-q', '--detach')
      git(task.worktree, '-c', 'user.name=T', '-c', 'user.email=t@t.test', 'commit', '-q', '--allow-empty', '-m', 'On no branch')
      const head = git(task.worktree, 'rev-parse', 'HEAD')
      removeTreeSync(task.worktree)
      yield* (yield* FolderCleanup).sweep
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'cleaned')
      assert.strictEqual(git(task.root, 'rev-parse', `${KEPT}${task.folderId}`), head)
      assert.notInclude(git(task.root, 'worktree', 'list', '--porcelain'), task.worktree)
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('removes a finished task’s own folder left with only what agents’ tools keep there, as one from before', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const shell = yield* finished('done', 0, 'Left a shell')
      const kept = yield* finished('done', 0, 'Left a note')
      // One an Althar from before left: its worktree went, marked so, and its folder stayed with its tools' state in it.
      const old = yield* finished('done', 0, 'Gone long since')
      git(old.root, 'worktree', 'remove', '--force', old.worktree)
      yield* sql`UPDATE folders SET state = 'cleaned', cleaned_at = ${new Date().toISOString()} WHERE id = ${old.folderId}`
      // Agents started in the task's folder, around its worktree: their tools left their state there.
      const tools = (folder: string) => {
        mkdirSync(join(folder, '.claude'), { recursive: true })
        writeFileSync(join(folder, '.claude', 'settings.local.json'), '{}')
        mkdirSync(join(folder, '.playwright-mcp'), { recursive: true })
        writeFileSync(join(folder, '.playwright-mcp', 'console.log'), 'log')
      }
      for (const task of [shell, kept, old]) tools(dirname(task.worktree))
      writeFileSync(join(dirname(kept.worktree), 'notes.md'), 'mine\n')
      yield* (yield* FolderCleanup).sweep
      assert.isFalse(existsSync(dirname(shell.worktree)))
      assert.isFalse(existsSync(dirname(old.worktree)))
      // Something else in it is someone's, never committed: it holds the task's folder, its worktree with it, as listed.
      assert.isTrue(existsSync(kept.worktree))
      assert.isTrue(existsSync(join(dirname(kept.worktree), 'notes.md')))
      assert.isTrue(existsSync(join(dirname(kept.worktree), '.claude', 'settings.local.json')))
      assert.deepStrictEqual(
        (yield* measured).folders.map((folder) => [folder.taskId, folder.held]),
        [[kept.taskId, { why: 'uncommitted', count: 1 }]],
      )
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('removes a finished task’s own folder left with only the empty placeholders an agent’s sandbox puts at the names it guards', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sandboxed = yield* finished('done', 0, 'Ran sandboxed')
      const real = yield* finished('done', 0, 'Made a repository there')
      // As Codex's and Claude Code's sandboxes leave them in the folder their agent started in: empty folders, empty files.
      const placeholders = (folder: string) => {
        for (const name of ['.agents', '.aws', '.codex', join('.git', 'info', '.claude-sandbox-noreplace')])
          mkdirSync(join(folder, name), { recursive: true })
        writeFileSync(join(folder, '.git', 'config.worktree'), '')
      }
      placeholders(dirname(sandboxed.worktree))
      placeholders(dirname(real.worktree))
      // A repository an agent made there holds something.
      writeFileSync(join(dirname(real.worktree), '.git', 'HEAD'), 'ref: refs/heads/main\n')
      // An empty file or folder at a name no sandbox guards is someone's: kept, and counted, its worktree gone already or not.
      const marked = yield* finished('done', 0, 'Left a marker')
      placeholders(dirname(marked.worktree))
      writeFileSync(join(dirname(marked.worktree), 'KEEP'), '')
      const old = yield* finished('done', 0, 'Left a folder from before')
      git(old.root, 'worktree', 'remove', '--force', old.worktree)
      yield* sql`UPDATE folders SET state = 'cleaned', cleaned_at = ${new Date().toISOString()} WHERE id = ${old.folderId}`
      placeholders(dirname(old.worktree))
      mkdirSync(join(dirname(old.worktree), 'out'))
      yield* (yield* FolderCleanup).sweep
      assert.isFalse(existsSync(dirname(sandboxed.worktree)))
      assert.isTrue(existsSync(join(dirname(real.worktree), '.git', 'HEAD')))
      assert.isTrue(existsSync(join(dirname(marked.worktree), 'KEEP')))
      assert.isTrue(existsSync(join(dirname(old.worktree), 'out')))
      assert.deepStrictEqual(
        (yield* measured).folders.map((folder) => [folder.taskId, folder.held]),
        [
          [old.taskId, { why: 'uncommitted', count: 1 }],
          [marked.taskId, { why: 'uncommitted', count: 1 }],
          // Its repository's files, empty ones too, and the folder it holds empty.
          [real.taskId, { why: 'uncommitted', count: 3 }],
        ],
      )
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('takes placeholders only as their folder goes, under its lock: with Only when I clean up, not until Clean up', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* finished('done', 30)
      const folder = dirname(task.worktree)
      git(task.root, 'worktree', 'remove', '--force', task.worktree)
      yield* sql`UPDATE folders SET state = 'cleaned', cleaned_at = ${new Date().toISOString()} WHERE id = ${task.folderId}`
      mkdirSync(join(folder, '.git'), { recursive: true })
      writeFileSync(join(folder, '.git', 'config.worktree'), '')
      yield* sql`INSERT INTO settings (key, value, updated_at) VALUES ('folder_wait', 'never', ${new Date().toISOString()})`
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      assert.isTrue(existsSync(join(folder, '.git', 'config.worktree')))
      assert.deepStrictEqual(
        (yield* measured).folders.map((one) => [one.taskId, one.held]),
        [[task.taskId, null]],
      )
      yield* cleanup.cleanUp(yield* person)
      assert.isFalse(existsSync(folder))
      // Gone already as a worktree, it says nothing more of it.
      assert.deepStrictEqual(yield* folderLines(task.threadId), [])
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('holds a task’s folder for what its agents wrote beside its worktree, counted and measured, and by hand removes it all', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 3)
      const folder = dirname(task.worktree)
      writeFileSync(join(folder, 'review-2026-11-07.md'), '# Review\n')
      mkdirSync(join(folder, 'ci', 'main'), { recursive: true })
      writeFileSync(join(folder, 'ci', 'fs.json'), Buffer.alloc(2 * 1024 ** 2, 1))
      writeFileSync(join(folder, 'ci', 'main', 'layer.tar'), 'tar')
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      // Nothing goes by itself, and nothing says it went.
      assert.isTrue(existsSync(task.worktree))
      assert.deepStrictEqual(yield* folderLines(task.threadId), [])
      const [listed] = (yield* measured).folders
      assert.deepStrictEqual(listed?.held, { why: 'uncommitted', count: 3 })
      // What it frees counts what was written beside the worktree.
      assert.isAbove(listed?.bytes ?? 0, 2 * 1024 ** 2)
      yield* cleanup.cleanUp(yield* person)
      assert.isTrue(existsSync(task.worktree))
      yield* cleanup.remove(task.taskId, { why: 'uncommitted', count: 3 }, yield* person)
      assert.isFalse(existsSync(folder))
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'cleaned')
      assert.strictEqual(git(task.root, 'rev-parse', `${KEPT}${task.folderId}`), task.head)
      assert.match((yield* folderLines(task.threadId))[0]?.title ?? '', /^You removed its folder · 2 MB$/)
      assert.deepStrictEqual((yield* cleanup.list).folders, [])
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('lists a folder left from before with what its agents wrote in it, its worktree gone, and removes it by hand', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* finished('done', 30)
      const folder = dirname(task.worktree)
      // As an Althar from before left it: its worktree removed and marked so, and an export its agent wrote stayed.
      git(task.root, 'worktree', 'remove', '--force', task.worktree)
      yield* sql`UPDATE folders SET state = 'cleaned', cleaned_at = ${new Date().toISOString()} WHERE id = ${task.folderId}`
      mkdirSync(join(folder, 'export'))
      writeFileSync(join(folder, 'export', 'miku.md'), 'Miku\n')
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      assert.isTrue(existsSync(join(folder, 'export', 'miku.md')))
      const [listed] = (yield* measured).folders
      assert.deepStrictEqual([listed?.taskId, listed?.held], [task.taskId, { why: 'uncommitted', count: 1 }])
      // Changed since the person was told: refused, and nothing goes.
      writeFileSync(join(folder, 'export', 'rin.md'), 'Rin\n')
      assert.deepInclude(yield* Effect.flip(cleanup.remove(task.taskId, { why: 'uncommitted', count: 1 }, yield* person)), {
        _tag: 'ChangedSinceSeen',
      })
      assert.isTrue(existsSync(folder))
      yield* cleanup.remove(task.taskId, { why: 'uncommitted', count: 2 }, yield* person)
      assert.isFalse(existsSync(folder))
      assert.match((yield* folderLines(task.threadId))[0]?.title ?? '', /^You removed its folder/)
      assert.deepStrictEqual((yield* cleanup.list).folders, [])
    }).pipe(Effect.provide(withCleanup())),
  )

  for (const [what, place, removed] of [
    ['another tool’s', 'tool', false],
    ['one of its own not ready', 'preparing', false],
    ['one of its own not ready, its project removed with it at work', 'preparing', true],
    ['another task’s, deeper in', 'nested', false],
    ['one of its own whose repository isn’t on this computer', 'unplaced', false],
    ['another task’s, in what agents’ tools keep there', 'toolState', false],
  ] as const)
    it.live(`never counts or erases a task’s folder that holds ${what}, though its own worktree goes, by itself or by hand`, () =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const task = yield* finished('done', 3)
        const other = place === 'nested' || place === 'toolState' ? yield* finished('abandoned', 0, 'Someone else') : task
        const folder = dirname(task.worktree)
        const theirs =
          place === 'nested'
            ? join(folder, 'deep', 'theirs')
            : place === 'toolState'
              ? join(folder, '.claude', 'theirs')
              : join(folder, 'theirs')
        mkdirSync(theirs, { recursive: true })
        writeFileSync(join(theirs, 'work.ts'), 'theirs\n')
        // Beside it, only what tools keep, where it is in their state: else a note of the task's own.
        const mine = place === 'toolState' ? join(folder, '.claude', 'settings.local.json') : join(folder, 'notes.md')
        writeFileSync(mine, 'mine\n')
        // A repository of its project with no place on this computer: its worktree here is no one cleanup asks.
        const unplaced = `repo_${'c'.repeat(32)}`
        if (place === 'unplaced')
          yield* sql`INSERT INTO repository_bindings (id, project_id, slug, role, display_name, created_at)
            SELECT ${unplaced}, project_id, 'unplaced', role, 'unplaced', created_at FROM repository_bindings
            WHERE id = (SELECT binding_id FROM folders WHERE id = ${task.folderId})`
        yield* sql`INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, branch, state, created_at, made_by)
          SELECT ${`ws_${'b'.repeat(32)}`}, project_id, task_id, ${place === 'unplaced' ? unplaced : sql`binding_id`}, device_id, access,
            ${theirs}, base_ref, 'theirs',
            ${place === 'preparing' ? 'preparing' : 'ready'}, created_at,
            ${place === 'tool' ? sql`(SELECT word FROM vocab_other_tool ORDER BY word LIMIT 1)` : null}
          FROM folders WHERE id = ${other.folderId}`
        if (removed) {
          yield* sql`UPDATE tasks SET state = 'open', settled_at = NULL WHERE id = ${task.taskId}`
          yield* (yield* Projects).remove(task.projectId)
        }
        const cleanup = yield* FolderCleanup
        // Nothing in the folder is counted as the task's own: its worktree alone is asked, and goes by hand as the person was told.
        const listed = (yield* measured).folders.find((one) => one.taskId === task.taskId)
        assert.isNull(listed?.held)
        yield* cleanup.remove(task.taskId, null, yield* person)
        assert.isFalse(existsSync(task.worktree))
        yield* cleanup.sweep
        yield* cleanup.cleanUp(yield* person)
        assert.isTrue(existsSync(join(theirs, 'work.ts')))
        assert.isTrue(existsSync(mine))
        assert.isUndefined((yield* cleanup.list).folders.find((one) => one.taskId === task.taskId))
      }).pipe(Effect.provide(withCleanup())),
    )

  it.live('holds a review copy git can’t read, its agents’ access to it read-only, and takes it only by hand', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* finished('abandoned', 3)
      yield* sql`UPDATE folders SET access = 'read' WHERE id = ${task.folderId}`
      // As one whose objects were on a disk no longer mounted: its copy borrowed them from a store that is gone, and git
      // can't say what is in it.
      const store = realpathSync(mkdtempSync(join(tmpdir(), 'althar-store-')))
      git(store, 'init', '-q')
      commit(store, 'read.md', 'read\n')
      git(task.root, 'worktree', 'remove', '--force', task.worktree)
      git(task.root, 'clone', '-q', '--shared', store, task.worktree)
      writeFileSync(join(task.worktree, '.git', 'althar-read-copy'), '')
      removeTreeSync(store)
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      yield* cleanup.cleanUp(yield* person)
      assert.isTrue(existsSync(task.worktree))
      assert.deepStrictEqual((yield* measured).folders[0]?.held, { why: 'unreadable', count: null })
      yield* cleanup.remove(task.taskId, { why: 'unreadable', count: null }, yield* person)
      assert.isFalse(existsSync(task.worktree))
    }).pipe(Effect.provide(withCleanup())),
  )

  for (const [what, replace] of [
    [
      'another clone put in its place',
      (task: { readonly root: string; readonly worktree: string }) => {
        removeTreeSync(task.worktree)
        execFileSync('git', ['clone', '-q', task.root, task.worktree])
        // Nothing of it is uncommitted, and its commit is nowhere else.
        commit(task.worktree, 'only-here.ts', 'here\n')
      },
    ],
    [
      'its .git gone, in a repository git answers for from above',
      (task: { readonly root: string; readonly worktree: string }) => {
        rmSync(join(task.worktree, '.git'))
        // The place its task's folder and every other is in, which leaves them all out.
        const above = dirname(dirname(dirname(task.worktree)))
        git(above, 'init', '-q')
        git(above, 'commit', '-q', '--allow-empty', '-m', 'Start')
        writeFileSync(join(above, '.git', 'info', 'exclude'), '*\n')
      },
    ],
  ] as const)
    it.live(`holds a folder with ${what} as one it can’t read, and takes it only by hand`, () =>
      Effect.gen(function* () {
        const task = yield* finished('done', 60)
        replace(task)
        const cleanup = yield* FolderCleanup
        yield* cleanup.sweep
        const freed = yield* cleanup.cleanUp(yield* person)
        assert.strictEqual(freed.failed, 0)
        assert.isTrue(existsSync(join(task.worktree, 'README.md')) || existsSync(join(task.worktree, 'retry.ts')))
        assert.strictEqual((yield* stateOf(task.folderId))?.state, 'ready')
        const held = (yield* measured).folders[0]?.held
        assert.strictEqual(held?.why, 'unreadable')
        yield* cleanup.remove(task.taskId, held ?? null, yield* person)
        assert.isFalse(existsSync(task.worktree))
        assert.strictEqual((yield* stateOf(task.folderId))?.state, 'cleaned')
      }).pipe(Effect.provide(withCleanup())),
    )

  it.live.skipIf(windows)('never marks a folder gone where it can’t be looked at', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 60)
      const [around, away] = [dirname(task.worktree), `${dirname(task.worktree)}-away`]
      renameSync(around, away)
      // A link to itself: nobody can look past it, whoever they are.
      symlinkSync(around, around)
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      yield* cleanup.cleanUp(yield* person)
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'ready')
      assert.strictEqual((yield* measured).folders[0]?.held?.why, 'unreadable')
      rmSync(around)
      renameSync(away, around)
      yield* cleanup.sweep
      assert.isFalse(existsSync(task.worktree))
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'cleaned')
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('leaves the folder of a task on a disk that isn’t plugged in as it was, until the disk is back', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 60)
      // Every task's folder is in one place, which is off with its disk.
      const place = dirname(dirname(dirname(task.worktree)))
      renameSync(place, `${place}-away`)
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      yield* cleanup.cleanUp(yield* person)
      assert.deepStrictEqual((yield* cleanup.list).folders, [])
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'ready')
      assert.include(git(task.root, 'worktree', 'list', '--porcelain'), task.branch)
      renameSync(`${place}-away`, place)
      yield* cleanup.sweep
      assert.isFalse(existsSync(task.worktree))
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'cleaned')
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('forgets the worktree it cleaned up and no other: one of the person’s is on a disk that isn’t plugged in', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 60)
      const theirs = join(realpathSync(mkdtempSync(join(tmpdir(), 'althar-disk-'))), 'app')
      git(task.root, 'worktree', 'add', '-q', '--detach', theirs)
      commit(theirs, 'only-here.ts', 'here\n')
      renameSync(dirname(theirs), `${dirname(theirs)}-off`)
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'cleaned')
      assert.notInclude(git(task.root, 'worktree', 'list', '--porcelain'), task.worktree)
      renameSync(`${dirname(theirs)}-off`, dirname(theirs))
      assert.strictEqual(git(theirs, 'log', '-1', '--format=%s'), 'Write only-here.ts')
    }).pipe(Effect.provide(withCleanup())),
  )

  /** A folder a removal left half way, as one stopped there does: its commit kept, it aside with part of it deleted, and git done with it. */
  const halfWay = (task: { readonly root: string; readonly worktree: string; readonly folderId: string }) => {
    const [head, aside] = [git(task.worktree, 'rev-parse', 'HEAD'), asideOf(task.worktree)]
    git(task.worktree, 'update-ref', `${KEPT}${task.folderId}`, head)
    renameSync(task.worktree, aside)
    git(task.root, 'worktree', 'remove', task.worktree)
    rmSync(join(aside, '.git'))
    return { head, aside }
  }

  it.live('finishes a removal that stopped half way, holding nothing of what it left', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 60)
      const { head, aside } = halfWay(task)
      assert.isTrue(existsSync(join(aside, 'retry.ts')))
      assert.deepStrictEqual(
        (yield* measured).folders.map((folder) => folder.held),
        [null],
      )
      yield* (yield* FolderCleanup).sweep
      assert.isFalse(existsSync(dirname(task.worktree)))
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'cleaned')
      assert.strictEqual(git(task.root, 'rev-parse', `${KEPT}${task.folderId}`), head)
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('never takes what somebody put where a folder it half removed was', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 60)
      halfWay(task)
      mkdirSync(task.worktree)
      writeFileSync(join(task.worktree, 'theirs.md'), 'theirs\n')
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      yield* cleanup.cleanUp(yield* person)
      assert.isTrue(existsSync(join(task.worktree, 'theirs.md')))
      assert.deepStrictEqual((yield* measured).folders[0]?.held, { why: 'unreadable', count: null })
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'ready')
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live.skipIf(windows || process.getuid?.() === 0)('leaves a folder it can’t move aside whole, and takes it the next time', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 60)
      const around = dirname(task.worktree)
      chmodSync(around, 0o555)
      const cleanup = yield* FolderCleanup
      const freed = yield* cleanup.cleanUp(yield* person).pipe(Effect.ensuring(Effect.sync(() => chmodSync(around, 0o755))))
      assert.strictEqual(freed.failed, 1)
      assert.strictEqual(git(task.worktree, 'status', '--porcelain'), '')
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'ready')
      yield* cleanup.sweep
      assert.isFalse(existsSync(task.worktree))
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'cleaned')
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live.skipIf(windows)('holds a link to its worktree somewhere else', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 60)
      const elsewhere = `${task.worktree}-elsewhere`
      git(task.root, 'worktree', 'move', task.worktree, elsewhere)
      symlinkSync(elsewhere, task.worktree)
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      assert.isTrue(existsSync(join(elsewhere, 'retry.ts')))
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'ready')
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('holds back a removed project’s finished folders from the sweep, but lists them, and Clean up takes them', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 30)
      yield* (yield* Projects).remove(task.projectId)
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      assert.isTrue(existsSync(task.worktree))
      assert.deepStrictEqual(
        (yield* measured).folders.map((folder) => [folder.taskId, folder.held]),
        [[task.taskId, null]],
      )
      const freed = yield* cleanup.cleanUp(yield* person)
      assert.strictEqual(freed.failed, 0)
      assert.isFalse(existsSync(task.worktree))
      assert.strictEqual(git(task.root, 'rev-parse', `${KEPT}${task.folderId}`), task.head)
      assert.match((yield* folderLines(task.threadId))[0]?.title ?? '', /^Folder removed when you cleaned up/)
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live(
    'lists the folders of a removed project’s tasks it left at work as abandoned, held for their changes, and Clean up takes the rest',
    () =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const projects = yield* Projects
        const idle = yield* finished('done', 30, 'Left at work')
        const changed = yield* finished('done', 30, 'Left with a draft')
        for (const task of [idle, changed]) {
          yield* sql`UPDATE tasks SET state = 'open', settled_at = NULL WHERE id = ${task.taskId}`
          yield* projects.remove(task.projectId)
        }
        writeFileSync(join(changed.worktree, 'draft.ts'), 'draft\n')
        const cleanup = yield* FolderCleanup
        yield* cleanup.sweep
        assert.isTrue(existsSync(idle.worktree))
        const listed = (yield* measured).folders
        const row = (taskId: string) => listed.find((folder) => folder.taskId === taskId)
        assert.strictEqual(listed.length, 2)
        assert.deepStrictEqual([row(idle.taskId)?.kind, row(idle.taskId)?.held], ['abandoned', null])
        assert.deepStrictEqual([row(changed.taskId)?.kind, row(changed.taskId)?.held], ['abandoned', { why: 'uncommitted', count: 1 }])
        yield* cleanup.cleanUp(yield* person)
        // Its branch and last commit stay: it comes back from there, as any task's folder that went.
        assert.isFalse(existsSync(idle.worktree))
        assert.strictEqual(git(idle.root, 'rev-parse', `${KEPT}${idle.folderId}`), idle.head)
        assert.isTrue(existsSync(join(changed.worktree, 'draft.ts')))
        yield* cleanup.remove(changed.taskId, { why: 'uncommitted', count: 1 }, yield* person)
        assert.isFalse(existsSync(changed.worktree))
        // Its repository no longer lists the worktrees.
        assert.notInclude(git(changed.root, 'worktree', 'list'), changed.worktree)
      }).pipe(Effect.provide(withCleanup())),
  )

  it.live('leaves a folder whose project is removed between choosing it and removing it, and Clean up takes it', () => {
    // What happens between choosing the folders and removing them, as the disk is read before they go.
    let between: Effect.Effect<void> = Effect.void
    const disk = () =>
      Effect.suspend(() => {
        const now = between
        between = Effect.void
        return Effect.as(now, ROOMY_DISK)
      })
    return Effect.gen(function* () {
      const task = yield* finished('done', 30)
      const projects = yield* Projects
      between = projects.remove(task.projectId).pipe(Effect.asVoid, Effect.orDie)
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      assert.isTrue(existsSync(task.worktree))
      assert.deepStrictEqual(yield* folderLines(task.threadId), [])
      yield* cleanup.cleanUp(yield* person)
      assert.isFalse(existsSync(task.worktree))
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { disk })))))
  })

  it.live('never erases a worktree that holds another task’s folder, by itself, on Clean up or by hand', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* finished('done', 30)
      // Another task still at work, whose folder is inside this one's worktree.
      const other = yield* finished('abandoned', 0, 'Someone else')
      yield* sql`UPDATE tasks SET state = 'open', settled_at = NULL WHERE id = ${other.taskId}`
      const theirs = join(task.worktree, 'deep', 'theirs')
      mkdirSync(theirs, { recursive: true })
      writeFileSync(join(theirs, 'work.ts'), 'theirs\n')
      // Ignored where it is, so git says nothing of it: only the record says it is another's.
      writeFileSync(join(task.root, '.git', 'info', 'exclude'), 'deep/\n')
      yield* sql`INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, branch, state, created_at)
        SELECT ${`ws_${'b'.repeat(32)}`}, project_id, task_id, binding_id, device_id, access, ${theirs}, base_ref, 'theirs', 'ready',
          created_at FROM folders WHERE id = ${other.folderId}`
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      yield* cleanup.cleanUp(yield* person)
      yield* cleanup.remove(task.taskId, null, yield* person)
      assert.isTrue(existsSync(join(theirs, 'work.ts')))
      assert.isTrue(existsSync(join(task.worktree, 'retry.ts')))
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live.skipIf(windows || process.getuid?.() === 0)(
    'holds a task’s folder it can’t read, though git reads its worktree in it, and Clean up leaves it',
    () =>
      Effect.gen(function* () {
        const task = yield* finished('done', 30)
        const folder = dirname(task.worktree)
        writeFileSync(join(folder, 'notes.md'), 'mine\n')
        // Searchable, not readable: its worktree is reached by name, what is beside it can't be listed.
        chmodSync(folder, 0o311)
        yield* Effect.gen(function* () {
          const cleanup = yield* FolderCleanup
          yield* cleanup.sweep
          yield* cleanup.cleanUp(yield* person)
          assert.isTrue(existsSync(join(task.worktree, 'retry.ts')))
          assert.deepStrictEqual((yield* measured).folders[0]?.held, { why: 'unreadable', count: null })
        }).pipe(Effect.ensuring(Effect.sync(() => chmodSync(folder, 0o755))))
        assert.isTrue(existsSync(join(folder, 'notes.md')))
      }).pipe(Effect.provide(withCleanup())),
  )

  it.live('makes room from a folder left with only what tools keep, its worktree gone, when the disk runs low', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* finished('done', 2)
      const folder = dirname(task.worktree)
      git(task.root, 'worktree', 'remove', '--force', task.worktree)
      yield* sql`UPDATE folders SET state = 'cleaned', cleaned_at = ${new Date().toISOString()} WHERE id = ${task.folderId}`
      mkdirSync(join(folder, '.claude'))
      writeFileSync(join(folder, '.claude', 'settings.local.json'), '{}\n')
      yield* keepFor('week')
      yield* (yield* FolderCleanup).sweep
      assert.isFalse(existsSync(folder))
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(
          Layer.provideMerge(runtime(':memory:', {}, { disk: () => Effect.succeed({ total: 1000, free: 50, used: 950 }) })),
        ),
      ),
    ),
  )

  it.live('makes room when the disk runs low, the oldest finished folder first, whatever its wait, until there is enough', () => {
    // 5% free until the older folder goes, then half.
    let watched: string | null = null
    const disk = () =>
      Effect.sync(() => {
        const free = watched !== null && !existsSync(watched) ? 0.5 : 0.05
        return { total: 1000, free: 1000 * free, used: 1000 * (1 - free) }
      })
    return Effect.gen(function* () {
      const older = yield* finished('done', 2, 'Older')
      const newer = yield* finished('done', 1, 'Newer')
      yield* keepFor('week')
      watched = older.worktree
      yield* (yield* FolderCleanup).sweep
      assert.isFalse(existsSync(older.worktree))
      assert.isTrue(existsSync(newer.worktree))
      assert.match((yield* folderLines(older.threadId))[0]?.title ?? '', /^Folder removed when this computer ran low on space/)
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { disk })))))
  })

  describe('on the disk that runs low alone (DEV-145)', () => {
    /** Another disk, where the person chose to put new tasks' folders: device 2, with plenty of room; the first is device 1. */
    const other = mkdtempSync(join(tmpdir(), 'althar-other-disk-'))
    const device = (path: string) => Effect.succeed(path.startsWith(other) ? 2 : 1)

    it.live('takes nothing from another disk, as a folder made before the person chose a place on this one', () => {
      // The new place's disk is low; the folder is on the first disk, where removing it frees nothing here.
      const disk = (path: string) =>
        Effect.succeed(path.startsWith(other) ? { total: 1000, free: 50, used: 950 } : { total: 1000, free: 900, used: 100 })
      return Effect.gen(function* () {
        const before = yield* finished('done', 2, 'Made before the move')
        yield* keepFor('week')
        const config = (yield* RuntimeConfig) as { worktreeRoot: string }
        config.worktreeRoot = other
        yield* (yield* FolderCleanup).sweep
        assert.isTrue(existsSync(before.worktree))
      }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { disk, device })))))
    })

    it.live('keeps to the disk it began on, measured and stopped there, when the place changes during it', () => {
      let watched: string | null = null
      let config: { worktreeRoot: string } | null = null
      // The first disk is low until the folder goes; the other is roomy.
      const disk = (path: string) =>
        Effect.sync(() => {
          if (path.startsWith(other)) return { total: 1000, free: 900, used: 100 }
          const gone = watched !== null && !existsSync(watched)
          return { total: 1000, free: gone ? 500 : 50, used: gone ? 500 : 950 }
        })
      // The person chooses the roomy other disk once the pass has begun, as it looks at which disk it is on.
      const changing = (path: string) =>
        Effect.sync(() => {
          if (config !== null) config.worktreeRoot = other
          return path.startsWith(other) ? 2 : 1
        })
      return Effect.gen(function* () {
        const older = yield* finished('done', 2, 'Older')
        const newer = yield* finished('done', 1, 'Newer')
        yield* keepFor('week')
        watched = older.worktree
        config = (yield* RuntimeConfig) as { worktreeRoot: string }
        yield* (yield* FolderCleanup).sweep
        assert.strictEqual(config.worktreeRoot, other)
        // On the disk it began on: the oldest went there, and it stopped once there was room there.
        assert.isFalse(existsSync(older.worktree))
        assert.isTrue(existsSync(newer.worktree))
      }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { disk, device: changing })))))
    })
  })

  it.live('leaves recent folders alone when it cannot identify the low disk', () =>
    Effect.gen(function* () {
      const older = yield* finished('done', 60, 'Old enough to remove')
      const newer = yield* finished('done', 1, 'Still recent')
      yield* keepFor('week')
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      assert.isFalse(existsSync(older.worktree))
      assert.isTrue(existsSync(newer.worktree))
      assert.deepStrictEqual(
        (yield* cleanup.list).folders.map((folder) => folder.taskId),
        [newer.taskId],
      )
      assert.deepStrictEqual(yield* cleanup.remove(older.taskId, null, yield* person), { freed: 0, failed: 0 })
    }).pipe(
      Effect.provide(
        runtime(':memory:', {}, { disk: () => Effect.succeed({ total: 1000, free: 10, used: 990 }), device: () => Effect.succeed(null) }),
      ),
    ),
  )

  it.live('cleans a finished task’s review worktree and retains both commits', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 5)
      const copy = reviewCopyOf(task.worktree)
      mkdirSync(dirname(copy), { recursive: true })
      git(task.root, 'worktree', 'add', '--detach', copy, task.head)
      const reviewHead = commit(copy, 'review.md', 'Reviewer notes')
      const result = yield* (yield* FolderCleanup).cleanUp(yield* person)
      assert.strictEqual(result.failed, 0)
      assert.isFalse(existsSync(copy))
      assert.isFalse(existsSync(task.worktree))
      assert.strictEqual(git(task.root, 'rev-parse', `${KEPT}${task.folderId}`), task.head)
      assert.strictEqual(git(task.root, 'rev-parse', `${KEPT}${task.folderId}-review`), reviewHead)
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('lists a manually deleted checkout at zero bytes and cleans its remaining record', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 1)
      git(task.root, 'worktree', 'remove', task.worktree)
      assert.isNull(yield* diskOf(task.worktree))
      assert.isNull(yield* deviceOf(task.worktree))
      const cleanup = yield* FolderCleanup
      const [folder] = (yield* measured).folders
      assert.deepInclude(folder, { taskId: task.taskId, bytes: 0, held: null })
      assert.deepStrictEqual(yield* cleanup.remove(task.taskId, null, yield* person), { freed: 0, failed: 0 })
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'cleaned')
      assert.deepStrictEqual(
        (yield* folderLines(task.threadId)).map((line) => line.title),
        ['You removed its folder'],
      )
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live.skipIf(windows || process.getuid?.() === 0)(
    'uses the disk’s change in free space when it removes a folder whose size it cannot read',
    () => {
      let worktree: string | undefined
      const disk = () =>
        Effect.sync(() => {
          const free = worktree !== undefined && !existsSync(worktree) ? 500 : 100
          return { total: 1000, free, used: 1000 - free }
        })
      return Effect.gen(function* () {
        const task = yield* finished('done', 1, 'A private cache', (root) => {
          writeFileSync(join(root, '.gitignore'), 'cache\n')
          git(root, 'add', '.')
          git(root, 'commit', '-q', '-m', 'Ignore cache')
        })
        worktree = task.worktree
        const locked = join(task.worktree, 'cache')
        mkdirSync(locked, { mode: 0o700 })
        chmodSync(locked, 0o300)
        const cleanup = yield* FolderCleanup
        const result = yield* cleanup.remove(task.taskId, null, yield* person).pipe(
          Effect.ensuring(
            Effect.sync(() => {
              if (existsSync(locked)) chmodSync(locked, 0o700)
            }),
          ),
        )
        assert.deepStrictEqual(result, { freed: 400, failed: 0 })
        assert.isFalse(existsSync(task.worktree))
        assert.deepStrictEqual(
          (yield* folderLines(task.threadId)).map((line) => line.title),
          ['You removed its folder'],
        )
      }).pipe(Effect.provide(runtime(':memory:', {}, { disk })))
    },
  )

  it.live('keeps the person’s choice of wait, and with Only when I clean up removes nothing by itself', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 40)
      const cleanup = yield* FolderCleanup
      assert.strictEqual(yield* cleanup.wait, 'smart')
      yield* cleanup.setWait('never')
      assert.strictEqual(yield* cleanup.wait, 'never')
      yield* cleanup.sweep
      assert.isTrue(existsSync(task.worktree))
      yield* cleanup.setWait('smart')
      const sql = yield* SqlClient.SqlClient
      assert.deepStrictEqual(yield* sql`SELECT key FROM settings WHERE key = 'folder_wait'`, [])
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('brings a removed folder back on its branch as its task reopens, and says so', () =>
    Effect.gen(function* () {
      const task = yield* finished('abandoned', 3)
      const cleanup = yield* FolderCleanup
      const person = yield* Effect.map(Instance, (instance) => instance.personId)
      yield* cleanup.remove(task.taskId, null, person)
      assert.isFalse(existsSync(task.worktree))
      yield* (yield* Tasks).reopen({ envelope: yield* Runtime.envelope('task.reopen', {}), taskId: task.taskId })
      assert.isTrue(existsSync(join(task.worktree, 'retry.ts')))
      assert.strictEqual(git(task.worktree, 'rev-parse', 'HEAD'), task.head)
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'ready')
      assert.deepStrictEqual(
        (yield* folderLines(task.threadId)).map((line) => line.title.split(' · ')[0]),
        ['You removed its folder', 'Folder back from its branch'],
      )
    }).pipe(Effect.provide(withCleanup())),
  )
})

describe('a folder going, asked again as it goes', () => {
  it.live('keeps one changed, opened or run from after it was chosen to go', () => {
    // What happens between choosing the folders and removing them, as the disk is read before they go.
    let between: Effect.Effect<void> = Effect.void
    const disk = () =>
      Effect.suspend(() => {
        const now = between
        between = Effect.void
        return Effect.as(now, ROOMY_DISK)
      })
    return Effect.gen(function* () {
      const changed = yield* finished('done', 10, 'Changed')
      const opened = yield* finished('done', 10, 'Opened')
      const run = yield* finished('done', 10, 'Run')
      const sql = yield* SqlClient.SqlClient
      const launches = yield* Launches
      yield* launches.keep({ projectId: run.projectId, run: { command: LONG, setup: null }, actorId: yield* person })
      const at = new Date().toISOString()
      let started = ''
      between = Effect.gen(function* () {
        writeFileSync(join(changed.worktree, 'draft.ts'), 'draft\n')
        yield* sql`UPDATE tasks SET opened_at = ${at} WHERE id = ${opened.taskId}`
        started = (yield* launches.start({ projectId: run.projectId, taskId: run.taskId, threadId: null })).id
      }).pipe(Effect.orDie)
      yield* (yield* FolderCleanup).sweep
      for (const task of [changed, opened, run]) assert.isTrue(existsSync(join(task.worktree, 'retry.ts')))
      for (const task of [changed, opened, run]) assert.deepStrictEqual(yield* folderLines(task.threadId), [])
      const listed = yield* measured
      assert.deepStrictEqual(
        listed.folders.toSorted((a, b) => a.title.localeCompare(b.title)).map((folder) => [folder.title, folder.held?.why]),
        [
          ['Changed', 'uncommitted'],
          ['Opened', 'opened'],
          ['Run', 'running'],
        ],
      )
      yield* launches.stop(started)
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { disk })))))
  })

  it.live('holds a folder opened today and changed for its changes, and by hand removes it only as far as the person was told', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 10)
      const sql = yield* SqlClient.SqlClient
      const cleanup = yield* FolderCleanup
      yield* sql`UPDATE tasks SET opened_at = ${new Date().toISOString()} WHERE id = ${task.taskId}`
      writeFileSync(join(task.worktree, 'draft.ts'), 'draft\n')
      // What would be lost with it comes before its being opened.
      assert.deepStrictEqual((yield* measured).folders[0]?.held, { why: 'uncommitted', count: 1 })
      // Told only that it was opened, the person didn't choose to lose its changes.
      assert.deepInclude(yield* Effect.flip(cleanup.remove(task.taskId, { why: 'opened', count: null }, yield* person)), {
        _tag: 'ChangedSinceSeen',
        what: 'folder',
      })
      // Nor, told of one file not committed, two.
      writeFileSync(join(task.worktree, 'more.ts'), 'more\n')
      assert.deepInclude(yield* Effect.flip(cleanup.remove(task.taskId, { why: 'uncommitted', count: 1 }, yield* person)), {
        _tag: 'ChangedSinceSeen',
      })
      // While something runs from it, it stays, whatever they were told.
      const launches = yield* Launches
      yield* launches.keep({ projectId: task.projectId, run: { command: LONG, setup: null }, actorId: yield* person })
      const started = yield* launches.start({ projectId: task.projectId, taskId: task.taskId, threadId: null })
      assert.deepInclude(yield* Effect.flip(cleanup.remove(task.taskId, { why: 'uncommitted', count: 2 }, yield* person)), {
        _tag: 'TaskRefused',
        why: 'folder_in_use',
      })
      yield* launches.stop(started.id)
      assert.isTrue(existsSync(join(task.worktree, 'more.ts')))
      yield* cleanup.remove(task.taskId, { why: 'uncommitted', count: 2 }, yield* person)
      assert.isFalse(existsSync(task.worktree))
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('keeps a folder whose last commit can’t be kept, counted as one that couldn’t go', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 4)
      const cleanup = yield* FolderCleanup
      // Another git holds the ref it would be kept under.
      const refs = join(task.root, '.git', 'refs', 'althar', 'kept')
      mkdirSync(refs, { recursive: true })
      const lock = join(refs, `${task.folderId}.lock`)
      writeFileSync(lock, '')
      assert.strictEqual((yield* cleanup.cleanUp(yield* person)).failed, 1)
      assert.isTrue(existsSync(join(task.worktree, 'retry.ts')))
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'ready')
      assert.deepStrictEqual(yield* folderLines(task.threadId), [])
      rmSync(lock)
      yield* cleanup.sweep
      assert.isFalse(existsSync(task.worktree))
      assert.strictEqual(git(task.root, 'rev-parse', `${KEPT}${task.folderId}`), task.head)
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live.skipIf(windows || process.getuid?.() === 0)(
    'keeps a folder it can’t delete marked as here, and never takes something else in its place for it',
    () =>
      Effect.gen(function* () {
        const task = yield* finished('done', 4)
        const cleanup = yield* FolderCleanup
        const locked = join(task.worktree, 'locked')
        mkdirSync(locked)
        commit(task.worktree, 'locked/kept.txt', 'kept\n')
        chmodSync(locked, 0o555)
        const freed = yield* cleanup.cleanUp(yield* person)
        assert.strictEqual(freed.failed, 1)
        // What it couldn't delete is aside, under a name only a removal gives: its place is free.
        const aside = asideOf(task.worktree)
        chmodSync(join(aside, 'locked'), 0o755)
        assert.isTrue(existsSync(join(aside, 'locked', 'kept.txt')))
        assert.isFalse(existsSync(task.worktree))
        assert.strictEqual((yield* stateOf(task.folderId))?.state, 'ready')
        assert.deepStrictEqual(yield* folderLines(task.threadId), [])
        // Still listed, held by nothing, and gone the next time.
        assert.deepStrictEqual(
          (yield* measured).folders.map((folder) => folder.held),
          [null],
        )
        yield* cleanup.sweep
        assert.isFalse(existsSync(aside))
        assert.strictEqual((yield* stateOf(task.folderId))?.state, 'cleaned')
        // Something else where its folder goes isn't taken for it, nor removed.
        mkdirSync(task.worktree, { recursive: true })
        writeFileSync(join(task.worktree, 'mine.txt'), 'mine\n')
        assert.deepInclude(yield* Effect.flip(bringBack(task.taskId, yield* person)), { _tag: 'TaskRefused', why: 'folder_in_way' })
        assert.isTrue(existsSync(join(task.worktree, 'mine.txt')))
        assert.strictEqual((yield* stateOf(task.folderId))?.state, 'cleaned')
      }).pipe(Effect.provide(withCleanup())),
  )
})

describe('a task whose folder was removed', () => {
  it.live('still reads a document its agent committed, from the commit kept as its folder went', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 4)
      commit(task.worktree, 'NOTES.md', '# Notes\n\nRetry three times.\n')
      yield* (yield* FolderCleanup).sweep
      assert.isFalse(existsSync(task.worktree))
      const queries = yield* Queries
      const document = yield* queries.document(task.threadId, 'NOTES.md')
      assert.deepStrictEqual([document.body, document.lines], ['# Notes\n\nRetry three times.\n', 3])
      assert.strictEqual((yield* queries.document(task.threadId, join(task.worktree, 'NOTES.md'))).bytes, document.bytes)
      assert.strictEqual((yield* Effect.flip(queries.document(task.threadId, 'GONE.md')))._tag, 'NotFound')
      assert.strictEqual((yield* Effect.flip(queries.document(task.threadId, '../outside.md')))._tag, 'DocumentRefused')
      assert.strictEqual((yield* Effect.flip(queries.document(task.threadId, 'retry.ts')))._tag, 'DocumentRefused')
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('still reads a table its agent committed, a page at a time, from the commit kept as its folder went', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 4)
      commit(task.worktree, 'refunds.csv', 'day,count\n2026-11-02,14\n2026-11-03,"9"\n')
      yield* (yield* FolderCleanup).sweep
      assert.isFalse(existsSync(task.worktree))
      const queries = yield* Queries
      const page = yield* queries.table(task.threadId, 'refunds.csv')
      assert.deepStrictEqual(
        [page.head, page.rows, page.next],
        [
          ['day', 'count'],
          [
            ['2026-11-02', '14'],
            ['2026-11-03', '9'],
          ],
          null,
        ],
      )
      assert.deepStrictEqual(yield* queries.tableRows(task.threadId, join(task.worktree, 'refunds.csv')), { rows: 2 })
      const after = yield* queries.table(task.threadId, 'refunds.csv', { byte: 24, line: 3 })
      assert.deepStrictEqual([after.head, after.rows], [['day', 'count'], [['2026-11-03', '9']]])
      assert.strictEqual((yield* Effect.flip(queries.table(task.threadId, 'gone.csv')))._tag, 'NotFound')
      assert.strictEqual((yield* Effect.flip(queries.table(task.threadId, '../outside.csv')))._tag, 'TableRefused')
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('drops what its lead kept to run as its folder goes, saying so, but not what runs on the default branch or another’s', () =>
    Effect.gen(function* () {
      // A lab whose config merged is on main; the task's own lab is only on its branch.
      const task = yield* finished('done', 4, 'Draft a lab', (root) => {
        mkdirSync(join(root, 'lab'))
        commit(root, 'lab/merged.js', 'merged\n')
        commit(root, 'lab/my lab.js', 'spaced\n')
      })
      commit(task.worktree, 'lab/drafting.js', 'drafting\n')
      const launches = yield* Launches
      const projects = yield* Projects
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const other = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: task.projectId,
        title: 'Still at work',
      })
      const leadOf = (taskId: string, threadId: string): ToolAccess => ({
        role: 'lead',
        projectId: task.projectId,
        threadId,
        sessionId: 'none',
        taskId,
      })
      const lead = leadOf(task.taskId, task.threadId)
      yield* callTool(lead, 'keep_run', { name: 'Drafting lab', command: 'node lab/drafting.js' })
      yield* callTool(lead, 'keep_run', { name: 'Merged lab', command: 'cd lab && node merged.js' })
      yield* callTool(lead, 'keep_run', { name: 'Spaced lab', command: 'node "lab/my lab.js"' })
      // A variable's name looks like no file, yet the shell may make it one on the default branch: it stays.
      yield* callTool(lead, 'keep_run', { name: 'Config lab', command: 'vp dev --config "$CONFIG"' })
      yield* callTool(lead, 'keep_run', { name: 'Storybook 6136', command: 'npm run storybook -- --port 6136' })
      yield* callTool(lead, 'keep_run', { name: 'Notes', command: 'node lab/notes.js' })
      yield* callTool(leadOf(other.taskId, other.threadId), 'keep_run', { name: 'Other lab', command: 'node lab/other.js' })
      yield* launches.keepRunnable({ projectId: task.projectId, name: 'Mine', command: 'node mine.js', actorId: instance.personId })
      // The person's Storybook, which the lead keeps again by its name, and then changes: it stays the person's.
      yield* launches.keepRunnable({
        projectId: task.projectId,
        name: 'Storybook',
        command: 'npm run storybook',
        actorId: instance.personId,
      })
      yield* callTool(lead, 'keep_run', { name: 'Storybook', command: 'npm run storybook' })
      yield* callTool(lead, 'keep_run', { name: 'Storybook', command: 'npm run storybook -- --quiet' })
      // The person changes one the lead kept: it is theirs now.
      const notes = (yield* launches.runnables(task.projectId, null)).find((one) => one.name === 'Notes')
      yield* launches.keepRunnable({
        projectId: task.projectId,
        id: notes?.id ?? '',
        name: 'Notes',
        command: 'node notes.js',
        actorId: instance.personId,
      })
      yield* (yield* FolderCleanup).sweep
      assert.isFalse(existsSync(task.worktree))
      assert.deepStrictEqual(
        (yield* launches.runnables(task.projectId, null)).flatMap((one) => (one.own ? [] : [[one.name, one.from]])),
        [
          ['Merged lab', 'agent'],
          ['Spaced lab', 'agent'],
          ['Config lab', 'agent'],
          ['Notes', 'person'],
          ['Other lab', 'agent'],
          ['Mine', 'person'],
          ['Storybook', 'person'],
        ],
      )
      // Each dropped says so in the project's record, by the task that kept it.
      const said = yield* sql<{ payload: string }>`
        SELECT payload FROM record_events WHERE type = 'project.runnable_dropped' ORDER BY sequence`
      assert.deepStrictEqual(
        said
          .map((row) => JSON.parse(row.payload) as { name: string; task: string; why: string })
          .map((one) => [one.name, one.task, one.why]),
        [
          ['Drafting lab', task.taskId, 'worktree_cleaned'],
          ['Storybook 6136', task.taskId, 'worktree_cleaned'],
        ],
      )
      // The merged one is the project's now: the task coming back and going again leaves it.
      const [merged] = yield* sql<{ taskId: string | null }>`SELECT task_id FROM runnables WHERE name = 'Merged lab'`
      assert.isNull(merged?.taskId)
    }).pipe(Effect.provide(withCleanup())),
  )
})

describe('a removed folder put back', () => {
  it.live('takes a checkout put back by hand as its own, without copying over it or refusing it', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 4)
      yield* (yield* FolderCleanup).sweep
      assert.isFalse(existsSync(task.worktree))
      // The person puts a checkout of their own where the folder was: it is a worktree at its top, so it stays as it is.
      mkdirSync(task.worktree, { recursive: true })
      git(task.worktree, 'init', '-q')
      assert.isTrue(yield* bringBack(task.taskId, yield* person))
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'ready')
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('brings a folder back detached at its kept commit where its branch is gone', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 4)
      yield* (yield* FolderCleanup).sweep
      git(task.root, 'branch', '-D', task.branch)
      assert.isTrue(yield* bringBack(task.taskId, yield* person))
      assert.strictEqual(git(task.worktree, 'rev-parse', '--abbrev-ref', 'HEAD'), 'HEAD')
      assert.strictEqual(git(task.worktree, 'rev-parse', 'HEAD'), task.head)
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('brings nothing back for a folder still here, and one with its branch and kept commit gone from where it started', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* finished('done', 4)
      assert.isFalse(yield* bringBack(task.taskId, yield* person))
      yield* (yield* FolderCleanup).sweep
      git(task.root, 'branch', '-D', task.branch)
      git(task.root, 'update-ref', '-d', `${KEPT}${task.folderId}`)
      const [{ base } = { base: '' }] = yield* sql<{
        base: string
      }>`SELECT base_commit AS base FROM folders WHERE id = ${task.folderId}`
      assert.isTrue(yield* bringBack(task.taskId, yield* person))
      assert.strictEqual(git(task.worktree, 'rev-parse', 'HEAD'), base)
      // Removed again with nothing at all left to start it from: refused, and still removed.
      yield* (yield* FolderCleanup).sweep
      yield* sql`UPDATE folders SET state = 'cleaned', base_commit = NULL WHERE id = ${task.folderId}`
      removeTreeSync(task.worktree)
      git(task.root, 'worktree', 'prune')
      git(task.root, 'update-ref', '-d', `${KEPT}${task.folderId}`)
      assert.deepInclude(yield* Effect.flip(bringBack(task.taskId, yield* person)), { _tag: 'TaskRefused', why: 'branch_gone' })
      assert.strictEqual((yield* stateOf(task.folderId))?.state, 'cleaned')
    }).pipe(Effect.provide(withCleanup())),
  )
})

describe('a task of several repositories whose folders were removed', () => {
  it.live('reads a document from the repository it is in, removed or not', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const sql = yield* SqlClient.SqlClient
      const queries = yield* Queries
      // Two repositories, api and web, in one folder.
      const folder = realpathSync(mkdtempSync(join(tmpdir(), 'althar-two-')))
      for (const name of ['api', 'web']) {
        mkdirSync(join(folder, name))
        git(join(folder, name), 'init', '-q', '-b', 'main')
        commit(join(folder, name), 'README.md', `# ${name}\n`)
      }
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: folder })
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Notes',
        repositories: ['api', 'web'],
      })
      const [api, web] = yield* sql<{ id: string; path: string }>`
        SELECT w.id, w.path FROM folders w JOIN repository_bindings b ON b.id = w.binding_id WHERE w.task_id = ${task.taskId} ORDER BY b.created_at, b.rowid`
      commit(web?.path ?? '', 'NOTES.md', '# Web notes\n')
      const at = new Date(Date.now() - 4 * DAY).toISOString()
      yield* sql`UPDATE tasks SET state = 'done', settled_at = ${at} WHERE id = ${task.taskId}`
      yield* (yield* FolderCleanup).sweep
      assert.isFalse(existsSync(web?.path ?? ''))
      // Web's, by where it was, from web's kept commit; a relative path is the first repository's, which has none.
      assert.strictEqual((yield* queries.document(task.threadId, join(web?.path ?? '', 'NOTES.md'))).body, '# Web notes\n')
      assert.strictEqual((yield* Effect.flip(queries.document(task.threadId, 'NOTES.md')))._tag, 'NotFound')
      // Api's folder back by itself: its documents read from it, web's still from its kept commit.
      git(join(folder, 'api'), 'worktree', 'add', '-q', '--detach', api?.path ?? '', `${KEPT}${api?.id ?? ''}`)
      yield* sql`UPDATE folders SET state = 'ready' WHERE id = ${api?.id ?? ''}`
      writeFileSync(join(api?.path ?? '', 'PLAN.md'), '# Api plan\n')
      assert.strictEqual((yield* queries.document(task.threadId, 'PLAN.md')).body, '# Api plan\n')
      assert.strictEqual((yield* queries.document(task.threadId, join(api?.path ?? '', 'README.md'))).body, '# api\n')
      assert.strictEqual((yield* queries.document(task.threadId, join(web?.path ?? '', 'NOTES.md'))).body, '# Web notes\n')
      assert.strictEqual((yield* queries.document(task.threadId, join(web?.path ?? '', 'README.md'))).body, '# web\n')
    }).pipe(Effect.provide(withCleanup())),
  )
})

describe('a removed folder coming back', () => {
  it.live('comes back on its branch before an agent starts on its task, and is set up again', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 4)
      yield* (yield* FolderCleanup).sweep
      assert.isFalse(existsSync(task.worktree))
      const sessions = yield* Sessions
      yield* sessions.start({ threadId: task.threadId, agentId: 'codex' })
      assert.isTrue(existsSync(join(task.worktree, 'retry.ts')))
      assert.strictEqual(git(task.worktree, 'rev-parse', 'HEAD'), task.head)
      assert.deepStrictEqual(
        (yield* folderLines(task.threadId)).map((line) => line.title.split(' · ')[0]),
        ['Folder removed as the task finished', 'Folder back from its branch'],
      )
      yield* sessions.stop(task.threadId)
    }).pipe(Effect.provide(withCleanup())),
  )
})

describe('a removed folder set up again', () => {
  it.live('runs only once it is set up, whichever brought it back, and nothing removes it meanwhile', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 4)
      const cleanup = yield* FolderCleanup
      const launches = yield* Launches
      const setups = yield* Setups
      const sql = yield* SqlClient.SqlClient
      // Its first setup, begun as it was made, done before the one kept below: one reading it late would wait in the
      // folder, which Windows won't remove while a process works in it.
      yield* setups.ready(task.taskId)
      // Its setup waits until the test says.
      const go = join(realpathSync(mkdtempSync(join(tmpdir(), 'althar-go-'))), 'go')
      yield* launches.keep({
        projectId: task.projectId,
        // In Node, which both a POSIX shell and cmd.exe run, and by a path with /, which Node takes on Windows too.
        run: {
          command: LONG,
          setup: `node -e "const fs = require('fs'); const wait = () => fs.existsSync('${go.replaceAll('\\', '/')}') || setTimeout(wait, 50); wait()"`,
        },
        actorId: yield* person,
      })
      yield* cleanup.sweep
      assert.isFalse(existsSync(task.worktree))
      // Open in brings it back and begins its setup, without waiting; Run, pressed meanwhile, waits for it.
      assert.isTrue(yield* bringBack(task.taskId, yield* person))
      yield* setups.begin(task.taskId)
      const ran = yield* Deferred.make<void>()
      const running = yield* Effect.forkChild(
        launches
          .start({ projectId: task.projectId, taskId: task.taskId, threadId: null })
          .pipe(Effect.ensuring(Deferred.succeed(ran, undefined))),
      )
      yield* Effect.sleep('1 second')
      assert.isFalse(yield* Deferred.isDone(ran))
      assert.isTrue(yield* launches.using(task.taskId))
      assert.strictEqual(yield* folderOf(task.taskId), 'returning')
      assert.strictEqual((yield* cleanup.cleanUp(yield* person)).failed, 0)
      assert.isTrue(existsSync(join(task.worktree, 'retry.ts')))
      writeFileSync(go, '')
      const started = yield* Fiber.join(running)
      const [setUp] = yield* sql<{ setup: string }>`SELECT setup FROM folders WHERE id = ${task.folderId}`
      const [launched] = yield* sql<{ launchedAt: string }>`SELECT launched_at FROM processes WHERE id = ${started.id}`
      assert.isTrue((JSON.parse(setUp?.setup ?? '{}') as { at: string }).at <= (launched?.launchedAt ?? ''))
      assert.isUndefined(yield* folderOf(task.taskId))
      yield* launches.stop(started.id)
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('says how a task whose folder went runs, from its repository, and runs it in its folder brought back', () =>
    Effect.gen(function* () {
      const task = yield* finished('done', 4, 'Serve', (root) =>
        commit(root, 'package.json', JSON.stringify({ name: 'serve', private: true, scripts: { dev: LONG } })),
      )
      const launches = yield* Launches
      yield* (yield* FolderCleanup).sweep
      assert.isFalse(existsSync(task.worktree))
      assert.deepStrictEqual(
        (yield* launches.runnables(task.projectId, task.taskId)).map((one) => one.command),
        ['npm run dev'],
      )
      const started = yield* launches.start({ projectId: task.projectId, taskId: task.taskId, threadId: null })
      assert.isTrue(existsSync(join(task.worktree, 'package.json')))
      assert.strictEqual(started.command, 'npm run dev')
      yield* launches.stop(started.id)
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('sets up an abandoned task’s folder that came back, so it isn’t said to be coming back for ever', () =>
    Effect.gen(function* () {
      const task = yield* finished('abandoned', 3)
      const cleanup = yield* FolderCleanup
      yield* cleanup.remove(task.taskId, null, yield* person)
      assert.isTrue(yield* bringBack(task.taskId, yield* person))
      assert.strictEqual(yield* folderOf(task.taskId), 'returning')
      assert.deepStrictEqual((yield* measured).folders[0]?.held, { why: 'running', count: null })
      yield* (yield* Setups).ready(task.taskId)
      assert.isUndefined(yield* folderOf(task.taskId))
      assert.deepStrictEqual((yield* measured).folders[0]?.held, null)
    }).pipe(Effect.provide(withCleanup())),
  )
})

describe('the words for a folder going', () => {
  it('says how long it waited, by how the task ended and the choice', () => {
    assert.deepStrictEqual(
      (['review', 'merged', 'done', 'abandoned'] as const).map((kind) => waitDays('smart', kind)),
      [0, 0, 0, 0],
    )
    assert.strictEqual(waitDays('month', 'review'), 30)
    assert.strictEqual(waitDays('never', 'merged'), Infinity)
    assert.strictEqual(goneWords('wait', 0, null), 'Folder removed as the task finished')
    assert.strictEqual(goneWords('wait', 14, 2.3 * 1024 ** 3), 'Folder removed 2 weeks after the task finished · 2.3 GB')
    assert.strictEqual(goneWords('wait', 1, 0), 'Folder removed a day after the task finished')
    assert.strictEqual(goneWords('wait', 30, 14 * 1024 ** 3), 'Folder removed a month after the task finished · 14 GB')
    assert.strictEqual(goneWords('wait', 3, 640 * 1024 ** 2), 'Folder removed 3 days after the task finished · 640 MB')
    assert.strictEqual(goneWords('low', 7, null), 'Folder removed when this computer ran low on space')
    assert.strictEqual(sizeWords(10 * 1024 ** 3), '10 GB')
    assert.strictEqual(sizeWords(300 * 1024), 'under 1 MB')
    assert.strictEqual(sizeWords(0), '0 MB')
    assert.strictEqual(goneWords('hand', 7, 300 * 1024), 'You removed its folder · under 1 MB')
  })

  it('counts a file hardlinked from outside folders as nothing, and one linked only inside them once, across them', async () => {
    const MB = 1024 ** 2
    const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-owned-')))
    const folder = join(root, 'folder')
    mkdirSync(folder)
    writeFileSync(join(root, 'outside'), Buffer.alloc(2 * MB, 1))
    linkSync(join(root, 'outside'), join(folder, 'shared'))
    writeFileSync(join(folder, 'own'), Buffer.alloc(MB, 2))
    linkSync(join(folder, 'own'), join(folder, 'own-again'))
    const next = join(root, 'next')
    mkdirSync(next)
    linkSync(join(folder, 'own'), join(next, 'own-there'))
    const bytes = await ownedBytes([folder, next])
    removeTreeSync(root)
    assert.isAtLeast(bytes, MB)
    assert.isBelow(bytes, MB + 64 * 1024)
  })

  it.skipIf(windows || process.getuid?.() === 0)("can't say what a folder holds where part of it can't be read", async () => {
    const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-owned-')))
    const locked = join(root, 'locked')
    mkdirSync(locked)
    writeFileSync(join(locked, 'big'), Buffer.alloc(1024 ** 2, 1))
    chmodSync(locked, 0o000)
    const failed = await ownedBytes([root]).then(
      () => false,
      () => true,
    )
    chmodSync(locked, 0o755)
    removeTreeSync(root)
    assert.isTrue(failed)
  })
})
