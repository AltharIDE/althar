import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { folder } from './folders'
import type { Busy } from './seeds'

/*
 * What a thread's code screen reads: tasks' worktrees changed in every way a file changes, one of two repositories, one
 * whose folder went as it finished, reviews' findings placed in them, files sent with a message, and a file Git LFS keeps.
 * The rows are written straight into a store that is closed; the folders are the ones the TypeScript made.
 */

const id = (prefix: string, number: number) => `${prefix}_${number.toString(16).padStart(32, 'c')}`
const at = (minute: number) => new Date(Date.UTC(2026, 9, 2, 8, minute)).toISOString()

type Value = string | number | null

const git = (cwd: string, ...args: ReadonlyArray<string>) => execFileSync('git', args, { cwd }).toString().trim()

const write = (root: string, files: Readonly<Record<string, string | Uint8Array>>) => {
  for (const [path, body] of Object.entries(files)) {
    mkdirSync(dirname(join(root, path)), { recursive: true })
    writeFileSync(join(root, path), body)
  }
}

const PICTURE = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64')
/** Lines enough for hunks to part, and for a finding's line to move. */
const long = (from: number, to: number) =>
  Array.from({ length: to - from + 1 }, (_, index) => `const line${from + index} = ${from + index}\n`).join('')

/** The files asked about in a task's worktree: changed, new, renamed, gone, bare of text, and none. */
export const NAMED = [
  'README.md',
  'src/long.ts',
  'src/new file.ts',
  'src/moved.ts',
  'src/gone.ts',
  'docs/naïve “name”.md',
  'picture.png',
  'kept.bin',
  'empty.txt',
  'out',
  'no such file',
  '../README.md',
  '.git/config',
  '',
]

export const workOn = ({ database, projects, tasks, coordinator }: Busy) => {
  const store = new DatabaseSync(database)
  store.exec('BEGIN')
  const put = (table: string, row: Readonly<Record<string, Value>>) => {
    const keys = Object.keys(row)
    store.prepare(`INSERT INTO ${table} (${keys.join(', ')}) VALUES (${keys.map(() => '?').join(', ')})`).run(...Object.values(row))
  }
  const row = <A>(sql: string, ...values: ReadonlyArray<Value>) => {
    const found = store.prepare(sql).get(...values)
    if (found === undefined) throw new Error(`Nothing found by ${sql}`)
    return found as A
  }
  const [project = ''] = projects
  const [first, second, third] = tasks
  if (first === undefined || second === undefined || third === undefined) throw new Error('A store at work has three tasks')
  const folderOf = (taskId: string) =>
    row<{ id: string; path: string; branch: string; root: string; device: string }>(
      `SELECT w.id, w.path, w.branch, l.path AS root, w.device_id AS device FROM folders w
       JOIN repository_locations l ON l.binding_id = w.binding_id AND l.device_id = w.device_id WHERE w.task_id = ?`,
      taskId,
    )

  // The first: its files committed as they were commented on, then as its review read them, then changed on.
  const one = folderOf(first.taskId)
  write(one.path, { 'src/long.ts': `${long(1, 4)}const line5 = 'first'\n${long(6, 29)}${long(32, 60)}`, 'src/gone.ts': 'export {}\n' })
  git(one.path, 'add', '-A')
  git(one.path, 'commit', '-qm', 'As it was commented on')
  const commented = git(one.path, 'rev-parse', 'HEAD')
  write(one.path, {
    'src/long.ts': long(1, 60),
    'src/old.ts': long(100, 130),
    'src/gone.ts': 'export const gone = true\n',
    'docs/naïve “name”.md': '# Named\n\nRead `src/long.ts`.\n',
    'picture.png': PICTURE,
    'empty.txt': '',
  })
  const held = createHash('sha256').update('kept by LFS').digest('hex')
  write(one.path, { 'kept.bin': `version https://git-lfs.github.com/spec/v1\noid sha256:${held}\nsize 11\n` })
  git(one.path, 'add', '-A')
  git(one.path, 'commit', '-qm', 'As the review read it')
  const snapshot = git(one.path, 'rev-parse', 'HEAD')
  const objects = join(git(one.path, 'rev-parse', '--path-format=absolute', '--git-common-dir'), 'lfs/objects')
  write(join(objects, held.slice(0, 2), held.slice(2, 4)), { [held]: 'kept by LFS' })
  write(one.path, {
    'src/long.ts': `// Above it all.\n${long(1, 20)}const line21 = 'changed'\n${long(22, 40)}${long(43, 60)}`,
    'src/new file.ts': 'export const fresh = (value: string) => value\r\nno line after',
    'picture.png': Buffer.concat([PICTURE, Buffer.from([0])]),
  })
  git(one.path, 'mv', 'src/old.ts', 'src/moved.ts')
  rmSync(join(one.path, 'src/gone.ts'))
  // A link out of the worktree, which nothing is read through.
  const outside = folder('outside')
  write(outside, { 'README.md': 'Not the task’s.\n' })
  symlinkSync(outside, join(one.path, 'out'))

  const review = row<{ id: string; run: string }>(
    `SELECT a.id, e.run_id AS run FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
     JOIN runs r ON r.id = e.run_id WHERE r.task_id = ? ORDER BY n.iteration DESC, a.rowid DESC LIMIT 1`,
    first.taskId,
  )
  store.prepare('DELETE FROM folder_snapshots WHERE node_attempt_id = ?').run(review.id)
  put('folder_snapshots', {
    id: id('snap', 1),
    project_id: project,
    folder_id: one.id,
    node_attempt_id: review.id,
    commit_sha: snapshot,
    reason: row<{ word: string }>('SELECT word FROM vocab_snapshot_reason LIMIT 1').word,
    taken_at: at(1),
  })
  const person = row<{ id: string }>(`SELECT id FROM actors WHERE kind = 'person'`).id
  const copy = join(dirname(dirname(one.path)), '.review', ...one.path.split('/').slice(-2))
  const places: ReadonlyArray<unknown> = [
    { file: 'src/long.ts', line: 10 },
    { file: 'src/long.ts', line: 21 },
    { file: 'src/long.ts', line: 41 },
    { file: ' ./src/long.ts:50 ' },
    { file: 'src/long.ts:50', line: 12 },
    { file: 'src/long.ts', line: 0.5 },
    { file: 'src/long.ts', line: 9999 },
    { file: join(copy, 'src/long.ts'), line: 60 },
    { file: join(one.path, 'src/new file.ts'), line: 1 },
    { file: 'README.md', line: 1 },
    { file: 'empty.txt' },
    { file: 'src/gone.ts', line: 1 },
    { file: '../README.md', line: 1 },
    { file: '/etc/hostname', line: 1 },
    { file: '', line: 3 },
    { line: 3 },
    [],
    7,
  ]
  const severities = store.prepare('SELECT word FROM vocab_finding_severity').all() as Array<{ word: string }>
  for (const [index, place] of places.entries()) {
    const state = (['open', 'fixed', 'set_aside', 'fixed', 'dismissed'] as const)[index % 5] ?? 'open'
    put('findings', {
      id: id('find', index),
      project_id: project,
      review_attempt_id: review.id,
      severity: severities[index % severities.length]?.word ?? '',
      location: JSON.stringify(place),
      claim: `Claim ${index}`,
      title: index % 3 === 0 ? null : `Title ${index}`,
      state,
      response: index % 4 === 0 ? null : `Said ${index}`,
      created_at: at(10 + Math.floor(index / 2)),
      settled_at: state === 'open' ? null : at(40),
    })
    if (state === 'fixed')
      put('record_events', {
        id: id('evt', index),
        project_id: project,
        aggregate_type: 'finding',
        aggregate_id: id('find', index),
        aggregate_revision: 2,
        type: 'finding.fixed',
        payload: JSON.stringify(index % 2 === 1 && index < 10 ? { commit: snapshot } : { commit: 'the one before' }),
        actor_id: person,
        occurred_at: at(41),
      })
  }
  const top = row<{ top: number }>('SELECT max(sequence) AS top FROM thread_items WHERE thread_id = ?', first.threadId).top
  const reports = [{ attemptId: review.id }, {}].map((content, index) => {
    const report = id('item', 500 + index)
    put('thread_items', {
      id: report,
      project_id: project,
      thread_id: first.threadId,
      sequence: top + index + 1,
      kind: 'step_result',
      content: JSON.stringify({ step: 'review', title: 'Reviewed it', ...content }),
      created_at: at(50),
    })
    return report
  })

  // A file sent with a message of the thread, kept beneath the folder its agent works in; and one kept elsewhere.
  const input = id('input', 1)
  const words = row<{ disposition: string; state: string }>(
    `SELECT disposition, state FROM user_inputs WHERE state <> 'superseded' LIMIT 1`,
  )
  put('user_inputs', {
    id: input,
    project_id: project,
    thread_id: first.threadId,
    sequence: 900,
    command_id: id('cmd', 1),
    ...words,
    body: 'Read these.',
    author_actor_id: person,
    accepted_at: at(45),
  })
  write(one.path, { '.althar/attachments/a1/notes.txt': 'Sent with it.\n' })
  write(outside, { 'notes.txt': 'Kept elsewhere.\n' })
  const sent = [join(one.path, '.althar/attachments/a1/notes.txt'), join(outside, 'notes.txt'), join(outside, 'gone.txt')]
  for (const [index, path] of sent.entries())
    put('user_input_files', {
      project_id: project,
      user_input_id: input,
      position: index + 1,
      name: 'notes.txt',
      kind: 'file',
      bytes: 14,
      path,
    })

  // Messages with comments on the diff: made on the first commit, on the review's, on files as git no longer has them; one
  // taken back; and one of what can't be read.
  const on = (path: string, start: number, more: Readonly<Record<string, unknown>> = {}) => ({
    path,
    side: 'new',
    start,
    end: start + 1,
    code: [{ kind: 'added', text: `const line${start} = ${start}` }, { kind: 'odd' }, null],
    note: `About ${path}:${start}`,
    tree: git(one.path, 'rev-parse', `${commented}^{tree}`),
    head: commented,
    ...more,
  })
  const reviewed = { tree: git(one.path, 'rev-parse', `${snapshot}^{tree}`), head: snapshot }
  const lines = [1, 4, 5, 19, 21, 29, 30, 38, 58]
  const messages: ReadonlyArray<readonly [string, ReadonlyArray<unknown>]> = [
    ['delivered', lines.map((line) => on('src/long.ts', line))],
    ['queued', lines.map((line) => on('src/long.ts', line, reviewed))],
    [
      'delivered',
      [
        ...lines.map((line) => on('src/long.ts', line, { side: 'old', end: line, under: line - 1 })),
        on('src/long.ts', 5, { side: 'old' }),
        on('src/long.ts', 5, { tree: null, head: null }),
        on('src/long.ts', 5, { head: null }),
        on('src/long.ts', 5, { tree: '0'.repeat(40) }),
        on('src/gone.ts', 1),
        on('no such file', 1),
        on('more/src/long.ts', 5),
        { path: 'src/long.ts' },
        7,
        null,
      ],
    ],
    ['withdrawn', [on('src/long.ts', 5)]],
    ['delivered', []],
  ]
  for (const [index, [state, comments]] of messages.entries()) {
    const own = id('input', 10 + index)
    put('user_inputs', {
      id: own,
      project_id: project,
      thread_id: first.threadId,
      sequence: 910 + index,
      command_id: id('cmd', 10 + index),
      disposition: words.disposition,
      state,
      // Held, or the TypeScript would start an agent on it as it opens.
      held_for_person: state === 'queued' ? 1 : 0,
      body: 'See the lines.',
      author_actor_id: person,
      accepted_at: at(52),
    })
    put('thread_items', {
      id: id('item', 600 + index),
      project_id: project,
      thread_id: first.threadId,
      sequence: top + 10 + index,
      kind: 'user_message',
      content: JSON.stringify({ text: 'See the lines.', comments }),
      user_input_id: own,
      created_at: at(52),
    })
  }

  // The second changes a repository more.
  const two = folderOf(second.taskId)
  const more = folder('more')
  git(more, 'init', '-q', '-b', 'main')
  git(more, 'config', 'user.name', 'Fake')
  git(more, 'config', 'user.email', 'fake@althar.test')
  write(more, { 'README.md': '# More\n', 'src/long.ts': long(1, 12) })
  git(more, 'add', '-A')
  git(more, 'commit', '-qm', 'First')
  const started = git(more, 'rev-parse', 'HEAD')
  const tree = join(dirname(two.path), 'more')
  git(more, 'worktree', 'add', '-q', '-b', two.branch, tree, 'main')
  write(tree, { 'README.md': '# More, changed\n', 'new.ts': 'export const more = 1\n' })
  const binding = id('repo', 1)
  put('repository_bindings', {
    id: binding,
    project_id: project,
    slug: 'more',
    role: row<{ role: string }>('SELECT role FROM repository_bindings LIMIT 1').role,
    display_name: 'More of it',
    default_base_ref: 'main',
    created_at: at(1),
  })
  const like = row<{ kind: string; state: string }>('SELECT kind, state FROM repository_locations LIMIT 1')
  put('repository_locations', {
    id: id('loc', 1),
    project_id: project,
    binding_id: binding,
    device_id: two.device,
    ...like,
    path: more,
    created_at: at(1),
  })
  put('folders', {
    id: id('ws', 1),
    project_id: project,
    task_id: second.taskId,
    binding_id: binding,
    device_id: two.device,
    access: 'write',
    path: tree,
    base_ref: 'main',
    base_commit: started,
    branch: two.branch,
    state: 'ready',
    created_at: at(1),
  })

  // The third's folder went as it finished, what it committed in the commit kept as it did.
  const three = folderOf(third.taskId)
  write(three.path, { 'src/long.ts': long(1, 5), 'README.md': '# Finished\n', 'picture.png': PICTURE })
  git(three.path, 'add', '-A')
  git(three.path, 'commit', '-qm', 'Finished it')
  git(three.root, 'update-ref', `refs/althar/kept/${three.id}`, git(three.path, 'rev-parse', 'HEAD'))
  git(three.root, 'worktree', 'remove', '--force', three.path)
  store.prepare(`UPDATE folders SET state = 'cleaned', cleaned_at = ? WHERE id = ?`).run(at(3), three.id)

  const said = store.prepare('SELECT id FROM thread_items WHERE thread_id = ? ORDER BY sequence LIMIT 3').all(coordinator) as Array<{
    id: string
  }>
  store.exec('COMMIT')
  store.close()
  return { path: one.path, snapshot, reports, input, said: said.map((item) => item.id) }
}
