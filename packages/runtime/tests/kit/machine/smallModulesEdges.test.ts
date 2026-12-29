import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { randomBytes } from 'node:crypto'

import { assert, describe, it } from '@effect/vitest'
import type { ProjectId } from '@althar/domain'
import { AgentRequestFailed } from '@althar/provider-adapters'
import { Cause, Duration, Effect, Exit, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import {
  coresOf,
  listedOfStat,
  listingOf,
  listingOfReader,
  listProcesses,
  marksOf,
  memoryOfMeminfo,
  ownersOf,
  pressureOf,
  readMachine,
  readPressure,
  sameProcess,
  usedOf,
  usedOfVmStat,
  valueInEnviron,
  valuesOfPs,
  valuesOfReader,
  workIn,
  workOf,
} from '../../../src/kit/machine/machine'
import { orderIn } from '../../../src/workflow/busy/busy'
import { FolderCleanup, goneWords, sizeWords, waitDays } from '../../../src/workflow/tasks/folderCleanup'
import { Helpers } from '../../../src/coordinator/helpers'
import { Instance } from '../../../src/store/instance/instance'
import {
  actionDigest,
  moveSession,
  refusedWords,
  releaseSession,
  rememberedOf,
  setAsideWords,
} from '../../../src/policy/permissions/permissions'
import { Plans } from '../../../src/workflow/plans/plans'
import { Runs } from '../../../src/workflow/runs/runs'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { makeTaskPlaces, placesWaiting, placingOf } from '../../../src/workspace/workers/taskPlaces'
import { WorkerPushFailed } from '../../../src/store/plans/workerExecution'
import { repository, runtime, task, until } from '../../support/support'
import {
  changeOf,
  diffWords,
  PAGE_LINES,
  sharedPaths,
  touchedWords,
  type RepositoryChange,
  type TaskChange,
} from '../../../src/workspace/worktrees/otherTasks'

const sh = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd })
    .toString()
    .trim()

describe('machine readings', () => {
  it('reads the work a key names and nothing else', () => {
    assert.strictEqual(workOf({ kind: 'task', projectId: 'p', taskId: 't1' }), 'task:t1')
    assert.strictEqual(workOf({ kind: 'coordinator', projectId: 'p', taskId: null }), 'coordinator:p')
    assert.deepStrictEqual(workIn('task:t1'), { kind: 'task', taskId: 't1' })
    assert.deepStrictEqual(workIn('run:p9'), { kind: 'run', projectId: 'p9' })
    assert.strictEqual(workIn('nonsense'), null)
    assert.strictEqual(workIn('task:two words'), null)
  })

  it('adds every core up', () => {
    const times = { user: 1, nice: 2, sys: 3, irq: 4, idle: 10 }
    assert.deepStrictEqual(coresOf([{ times }, { times }]), { busy: 20, total: 40, count: 2 })
    assert.deepStrictEqual(coresOf([]), { busy: 0, total: 0, count: 0 })
  })

  it('leaves out ps lines that are not processes', () => {
    const listed = listingOf('  1 0 0:01.50 100\nbad line\n2 1 x 5\n3 a 0:01 5\n4 1 0:01 zz\n5\n\n')
    assert.deepStrictEqual([...listed.keys()], [1])
    assert.strictEqual(listed.get(1)?.memory, 102400)
  })

  it('reads reader lines of five numbers only', () => {
    const listed = listingOfReader('1 0 5 100 2048\n1 2 3\n4 0 5 100 abc\n\n')
    assert.deepStrictEqual([...listed.keys()], [1])
    assert.strictEqual(listed.get(1)?.started, 5)
  })

  it('reads a stat line past a name holding brackets and refuses a short or odd one', () => {
    const fields = ['S', '7', ...Array.from({ length: 50 }, () => '0')]
    const stat = (name: string, patch: Record<number, string> = {}) => {
      const list = [...fields]
      for (const [at, value] of Object.entries(patch)) list[Number(at) - 3] = value
      return `42 (${name}) ${list.join(' ')}`
    }
    const one = listedOfStat(stat('a) b', { 14: '100', 15: '50', 22: '9', 24: '3' }), 4096)
    assert.deepStrictEqual(one, { parent: 7, cpu: 1500, memory: 12288, started: 9 })
    assert.strictEqual(listedOfStat('no brackets', 4096), null)
    assert.strictEqual(listedOfStat(stat('x', { 14: 'abc' }), 4096), null)
    assert.strictEqual(listedOfStat('1 (x) S 2', 4096), null)
  })

  it('finds a variable in an environ and refuses empty or spaced values', () => {
    assert.strictEqual(valueInEnviron('A=1\0ALTHAR_WORK=task:x\0', 'ALTHAR_WORK'), 'task:x')
    assert.strictEqual(valueInEnviron('ALTHAR_WORK=\0', 'ALTHAR_WORK'), null)
    assert.strictEqual(valueInEnviron('ALTHAR_WORK=a b\0', 'ALTHAR_WORK'), null)
    assert.strictEqual(valueInEnviron('OTHER=1', 'ALTHAR_WORK'), null)
  })

  it('takes the last mention of a variable in ps lines and skips lines without a pid', () => {
    const values = valuesOfPs('  12 cmd ALTHAR_WORK=a ALTHAR_WORK=b\nno pid ALTHAR_WORK=c\n13 cmd nothing\n', 'ALTHAR_WORK')
    assert.deepStrictEqual([...values], [[12, 'b']])
    assert.deepStrictEqual([...valuesOfReader('5 task:x\nbogus\n6 two words\n')], [[5, 'task:x']])
  })

  it('reads vm_stat only when it says every figure', () => {
    const text = [
      'Mach Virtual Memory Statistics: (page size of 16384 bytes)',
      'Anonymous pages:    100.',
      'Pages purgeable:    30.',
      'Pages wired down:   10.',
      'Pages occupied by compressor:   5.',
    ].join('\n')
    assert.strictEqual(usedOfVmStat(text), (70 + 10 + 5) * 16384)
    assert.strictEqual(usedOfVmStat(text.replace('Pages purgeable:    30.', 'Pages purgeable:    300.')), (10 + 5) * 16384)
    assert.strictEqual(usedOfVmStat(text.replace('Pages wired down:   10.\n', '')), null)
    assert.strictEqual(usedOfVmStat(text.replace(/\(page size of 16384 bytes\)/, '')), null)
  })

  it('reads meminfo only when it has both figures', () => {
    assert.deepStrictEqual(memoryOfMeminfo('MemTotal: 1000 kB\nMemAvailable: 400 kB'), { used: 600 * 1024, total: 1000 * 1024 })
    assert.deepStrictEqual(memoryOfMeminfo('MemTotal: 100 kB\nMemAvailable: 400 kB'), { used: 0, total: 100 * 1024 })
    assert.strictEqual(memoryOfMeminfo('MemTotal: 1000 kB'), null)
    assert.strictEqual(memoryOfMeminfo('MemAvailable: 1000 kB'), null)
  })

  it('names the pressure levels', () => {
    assert.deepStrictEqual(['1', ' 2\n', '4', '3', ''].map(pressureOf), ['normal', 'warning', 'critical', null, null])
  })

  it('tells the same process by start or by time', () => {
    const a = { parent: 1, cpu: 5, memory: 1, started: 3 }
    assert.isTrue(sameProcess(a, { ...a, started: 3, cpu: 1 }))
    assert.isFalse(sameProcess(a, { ...a, started: 4 }))
    assert.isTrue(sameProcess({ parent: 1, cpu: 5, memory: 1 }, { parent: 1, cpu: 6, memory: 1 }))
    assert.isFalse(sameProcess({ parent: 1, cpu: 5, memory: 1 }, { parent: 1, cpu: 4, memory: 1 }))
    assert.isFalse(sameProcess(undefined, a))
    assert.isFalse(sameProcess(a, undefined))
  })

  it('gives every process to the first work that reaches it, then the app, then marks', () => {
    const p = (parent: number, started?: number) => ({ parent, cpu: 0, memory: 1, ...(started === undefined ? {} : { started }) })
    const listing = new Map([
      [1, p(0)],
      [2, p(1)],
      [3, p(2)],
      [10, p(1)],
      [20, p(20)],
      [30, p(99, 5)],
      [31, p(30, 6)],
      [32, p(1, 2)],
    ])
    const owners = ownersOf(
      listing,
      [
        { pid: 2, key: 'task:a' },
        { pid: 77, key: 'task:gone' },
      ],
      1,
      new Map([
        [31, 'task:m'],
        [30, 'task:n'],
        [20, 'task:self'],
      ]),
    )
    assert.strictEqual(owners.get(3), 'task:a')
    assert.strictEqual(owners.get(10), 'althar')
    assert.strictEqual(owners.get(30), 'task:n')
    assert.strictEqual(owners.get(31), 'task:n')
    assert.strictEqual(owners.get(20), 'task:self')
    assert.strictEqual(owners.get(77), undefined)
    assert.isFalse(ownersOf(listing, [], null).has(1))
  })

  it('measures what each work used between listings and takes ended children off their forebear', () => {
    const l = (parent: number, cpu: number, started: number) => ({ parent, cpu, memory: 10, started })
    const before = new Map([
      [1, l(0, 100, 1)],
      [2, l(1, 50, 2)],
      [3, l(2, 20, 3)],
      [8, l(8, 5, 8)],
      [9, l(77, 5, 9)],
    ])
    const after = new Map([
      [1, l(0, 300, 1)],
      [2, l(1, 90, 2)],
      [4, l(1, 7, 4)],
      [8, l(8, 5, 8)],
    ])
    const owners = new Map([
      [1, 'w'],
      [2, 'w'],
      [4, 'w'],
      [8, 'x'],
      [50, 'w'],
    ])
    const plain = usedOf(owners, before, after, false)
    assert.deepStrictEqual(plain.get('w'), { cpu: 200 + 40 + 7, memory: 30, processes: 3 })
    // Process 3 ended, reaped by 2 (still running): 20 is taken off 2.
    const reaped = usedOf(owners, before, after, true)
    assert.strictEqual(reaped.get('w')?.cpu, 200 + 40 - 20 + 7)
    assert.strictEqual(reaped.get('x')?.cpu, 0)
  })

  it('reads pressure and the machine on platforms without a process list', () =>
    Effect.gen(function* () {
      const win = yield* readPressure('win32')
      assert.strictEqual(win.contention, null)
      assert.isNull(win.pressure)
      const other = yield* readPressure('freebsd')
      assert.isNumber(other.contention)
      assert.isAbove(other.memory?.total ?? 0, 0)
      assert.isNull(yield* listProcesses('win32'))
      const lean = yield* readMachine('win32', true)
      assert.deepStrictEqual(lean.memory, { used: 0, total: 0 })
      assert.isNull(lean.processes)
      const full = yield* readMachine('freebsd')
      assert.isNull(full.pressure)
      assert.isNull(full.processes)
      assert.isAbove(full.memory.total, 0)
    }).pipe(Effect.runPromise))

  it.live('reads this computer on each platform it knows, whatever it can read there', () =>
    Effect.gen(function* () {
      for (const platform of ['darwin', 'linux'] as const) {
        const pressure = yield* readPressure(platform)
        assert.isAbove(pressure.cores.count, 0)
        // A Mac's memory is read from vm_stat alone: where it doesn't answer, as off a Mac, it is unread, never free pages.
        if (platform === 'darwin' && process.platform !== 'darwin') assert.isNull(pressure.memory)
        else {
          assert.isAbove(pressure.memory?.total ?? 0, 0)
          assert.isAtMost(pressure.memory?.used ?? 0, pressure.memory?.total ?? 0)
        }
        const lean = yield* readMachine(platform, true)
        assert.deepStrictEqual(lean.memory, { used: 0, total: 0 })
        assert.isNull(lean.pressure)
        const full = yield* readMachine(platform)
        assert.isAbove(full.memory.total, 0)
        for (const reading of [lean, full]) assert.isTrue(reading.processes === null || reading.processes instanceof Map)
        const listed = yield* listProcesses(platform)
        assert.isTrue(listed === null || listed instanceof Map)
        const marks = yield* marksOf(platform)([process.pid])
        assert.isTrue(marks instanceof Map)
      }
    }),
  )

  it('leaves out a ps line that stops before its memory', () => {
    assert.deepStrictEqual(
      [...listingOf('5 1 0:01\n6 1 0:02 10')].map(([pid]) => pid),
      [6],
    )
  })

  it.live('reads the marks of no pids and of other platforms as nothing', () =>
    Effect.gen(function* () {
      assert.strictEqual((yield* marksOf('win32')([1, 2])).size, 0)
      assert.strictEqual((yield* marksOf('linux')([])).size, 0)
      assert.strictEqual((yield* marksOf('linux')([2147483000])).size, 0)
    }),
  )
})

const file = (path: string, over: Partial<RepositoryChange['files'][number]> = {}) =>
  ({
    path,
    from: null,
    status: 'modified',
    add: 1,
    del: 0,
    binary: false,
    uncommitted: false,
    ...over,
  }) as unknown as RepositoryChange['files'][number]

const repo = (over: Partial<RepositoryChange>): RepositoryChange => ({
  slug: 'a',
  name: 'Alpha',
  path: '/nowhere',
  branch: 'althar/x',
  startedFrom: null,
  toward: null,
  from: { kind: 'folder', local: false },
  readIn: null,
  base: null,
  head: null,
  files: [],
  ...over,
})

describe('other tasks words', () => {
  it('says what a change touches, and what is not committed', () => {
    const none: TaskChange = { repositories: [repo({})], several: false }
    assert.strictEqual(touchedWords(none), 'no files changed yet')
    const files = ['a', 'b', 'c'].map((p, i) => file(p, { uncommitted: i === 0 }))
    const change: TaskChange = { repositories: [repo({ files })], several: true }
    assert.strictEqual(touchedWords(change, 2), 'changes a/a, a/b and 1 more (1 with work not committed yet)')
    assert.strictEqual(touchedWords({ ...change, several: false }, 6), 'changes a, b, c (1 with work not committed yet)')
    const committed: TaskChange = { repositories: [repo({ files: [file('a')] })], several: false }
    assert.strictEqual(touchedWords(committed), 'changes a')
  })

  it('shares paths only inside the same repository and branch, renames included', () => {
    const mine: TaskChange = {
      several: true,
      repositories: [repo({ files: [file('x'), file('new', { from: 'old' }), file('y')] })],
    }
    const theirs = (toward: string | null, files: Array<ReturnType<typeof file>>): TaskChange => ({
      several: false,
      repositories: [repo({ toward, files })],
    })
    assert.deepStrictEqual(sharedPaths(mine, theirs(null, [file('x'), file('old')])), ['a/new', 'a/x'])
    assert.deepStrictEqual(sharedPaths(mine, theirs(null, [file('q', { from: 'y' })])), ['a/y'])
    assert.deepStrictEqual(sharedPaths(mine, theirs('release/1', [file('x')])), [])
  })

  it.effect('says a task without folders has nothing to read', () =>
    Effect.gen(function* () {
      const text = yield* diffWords({ slug: 'T-1', title: 'Title' }, { repositories: [], several: false }, {})
      assert.include(text, 'no folder on this computer yet')
    }),
  )

  it.effect('describes where each kind of read came from when nothing changed', () =>
    Effect.gen(function* () {
      const task = { slug: 'T-1', title: 'Title' }
      const word = (r: Partial<RepositoryChange>, several = false) => diffWords(task, { repositories: [repo(r)], several }, {})
      assert.include(yield* word({ from: { kind: 'nothing', why: 'unbranched' } }), 'no branch yet')
      assert.include(yield* word({ from: { kind: 'nothing', why: 'unstarted' } }, true), 'Alpha: it hasn’t started there yet')
      assert.include(yield* word({ from: { kind: 'branch', why: 'gone' }, base: 'a'.repeat(40), toward: 'dev' }), 'its folder was removed')
      assert.include(
        yield* word({ from: { kind: 'branch', why: 'away' }, base: 'b'.repeat(40), startedFrom: 'origin/x' }),
        "the person's checkout isn't on its branch",
      )
      assert.include(yield* word({ from: { kind: 'folder', local: true }, base: 'c'.repeat(40) }), "the person's own checkout it works in")
      assert.include(yield* word({ from: { kind: 'folder', local: false }, base: 'c'.repeat(40) }), 'its worktree')
    }),
  )
})

describe('other tasks diffs', () => {
  it.live('reads a folder diff with a new file, a missing request and pages', () =>
    Effect.gen(function* () {
      const root = mkdtempSync(join(tmpdir(), 'othertasks-'))
      sh(root, 'init', '-q', '-b', 'main')
      writeFileSync(join(root, 'a.txt'), 'one\n')
      writeFileSync(join(root, 'old.txt'), 'rename me\nplease\nnow\nok\nfine\n')
      sh(root, 'add', '.')
      sh(root, 'commit', '-q', '-m', 'init')
      const base = sh(root, 'rev-parse', 'HEAD')
      writeFileSync(join(root, 'a.txt'), 'two\n')
      sh(root, 'mv', 'old.txt', 'new.txt')
      writeFileSync(join(root, 'fresh.txt'), 'x\ny\n')
      writeFileSync(join(root, 'empty.txt'), '')
      mkdirSync(join(root, 'sub'))
      const big = Array.from({ length: PAGE_LINES + 50 }, (_, i) => `line ${i}`).join('\n')
      writeFileSync(join(root, 'sub', 'big.txt'), big)
      const files = [
        file('a.txt'),
        file('new.txt', { from: 'old.txt', status: 'renamed', binary: false, uncommitted: true }),
        file('fresh.txt', { uncommitted: true }),
        file('empty.txt', { uncommitted: true }),
        file('sub/big.txt', { uncommitted: true, binary: true }),
      ]
      const change: TaskChange = {
        several: true,
        repositories: [repo({ slug: 'r', path: root, readIn: root, base, files, from: { kind: 'folder', local: false } })],
      }
      const task = { slug: 'T-2', title: 'Two' }
      const picked = yield* diffWords(task, change, { paths: ['./r/a.txt', 'r/fresh.txt', 'r/empty.txt', 'r/nope'] })
      assert.include(picked, 'Not in its change, so not read: r/nope.')
      assert.include(picked, '+two')
      assert.include(picked, 'diff --git a/r/fresh.txt b/r/fresh.txt')
      assert.include(picked, '@@ -0,0 +1,2 @@')
      assert.include(picked, '@@ -0,0 +1,0 @@')
      assert.include(picked, 'from r/old.txt')
      assert.include(picked, ', binary')
      assert.include(picked, 'not committed yet')

      const none = yield* diffWords(task, change, { paths: ['r/nope'] })
      assert.notInclude(none, 'diff --git')

      const all = yield* diffWords(task, change, {})
      assert.include(all, 'rename from old.txt')
      const pageTwo = yield* diffWords(task, { ...change, several: false }, { page: 99, paths: ['sub/big.txt', 'a.txt'] })
      assert.include(pageTwo, 'Page ')
    }),
  )

  it.live('lists the files of a change that has no base to read against, with nothing to show of them', () =>
    Effect.gen(function* () {
      const change: TaskChange = {
        several: false,
        repositories: [repo({ path: '/nowhere', readIn: null, base: null, files: [file('a.txt')] })],
      }
      const text = yield* diffWords({ slug: 'T-4', title: 'Four' }, change, {})
      assert.include(text, '- a.txt: modified, +1 −0')
      assert.notInclude(text, 'diff --git')
    }),
  )

  it.live('says what a new file is that git does not add, and a link or a binary one', () =>
    Effect.gen(function* () {
      const root = mkdtempSync(join(tmpdir(), 'othertasks-n-'))
      sh(root, 'init', '-q', '-b', 'main')
      writeFileSync(join(root, 'a.txt'), 'one\n')
      sh(root, 'add', '.')
      sh(root, 'commit', '-q', '-m', 'init')
      const base = sh(root, 'rev-parse', 'HEAD')
      symlinkSync('a.txt', join(root, 'link'))
      writeFileSync(join(root, 'blob.bin'), Buffer.from([0, 1, 2, 0, 255]))
      writeFileSync(join(root, 'tail.txt'), 'no newline')
      const change: TaskChange = {
        several: false,
        repositories: [
          repo({
            path: root,
            readIn: root,
            base,
            files: ['link', 'blob.bin', 'tail.txt'].map((path) => file(path, { uncommitted: true })),
          }),
        ],
      }
      const text = yield* diffWords({ slug: 'T-5', title: 'Five' }, change, {})
      assert.include(text, '(a link, to)')
      assert.include(text, '+a.txt')
      assert.include(text, 'Binary file, not shown.')
      assert.include(text, '+no newline')
    }),
  )

  it.live('reads a branch diff without a folder and names a long list', () =>
    Effect.gen(function* () {
      const root = mkdtempSync(join(tmpdir(), 'othertasks-b-'))
      sh(root, 'init', '-q', '-b', 'main')
      writeFileSync(join(root, 'a.txt'), 'one\n')
      sh(root, 'add', '.')
      sh(root, 'commit', '-q', '-m', 'init')
      const base = sh(root, 'rev-parse', 'HEAD')
      sh(root, 'checkout', '-q', '-b', 'althar/x')
      writeFileSync(join(root, 'a.txt'), 'two\n')
      sh(root, 'commit', '-q', '-am', 'change')
      const head = sh(root, 'rev-parse', 'HEAD')
      const many = Array.from({ length: 205 }, (_, i) => file(`f${i}.txt`))
      const change: TaskChange = {
        several: false,
        repositories: [
          repo({ path: root, readIn: root, base, head, from: { kind: 'branch', why: 'gone' }, files: [file('a.txt'), ...many] }),
        ],
      }
      const text = yield* diffWords({ slug: 'T-3', title: 'Three' }, change, { paths: ['a.txt'] })
      assert.include(text, '… and 6 more.')
      assert.include(text, '+two')
      assert.include(text, '-one')
    }),
  )
})

/** Gives a task an accepted plan with these parameters, as a lead under way has. */
const accepted = (taskId: string, parameters: Record<string, unknown>, state = 'accepted') =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const at = new Date().toISOString()
    const hex = () => randomBytes(16).toString('hex')
    const [definition, version] = [`wdef_${hex()}`, `wver_${hex()}`]
    yield* sql`INSERT INTO workflow_definitions (id, name, created_at) VALUES (${definition}, ${`placed-${hex()}`}, ${at})`
    yield* sql`INSERT INTO workflow_versions (id, definition_id, version, content_hash, definition, created_at)
      VALUES (${version}, ${definition}, 1, ${'0'.repeat(64)}, '{}', ${at})`
    yield* sql`INSERT INTO task_plans (id, project_id, task_id, workflow_version_id, parameters, proposed_by_actor_id, state, proposed_at, decided_at)
      SELECT ${`plan_${hex()}`}, project_id, id, ${version}, ${JSON.stringify(parameters)},
        (SELECT id FROM actors LIMIT 1), ${state}, ${at}, ${at}
      FROM tasks WHERE id = ${taskId}`
  })

const STEPS = [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }]

describe('moving a task between places', () => {
  it.live('refuses a task that is not there and one without an accepted plan', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const instance = yield* Instance
      const places = makeTaskPlaces({ sessions })
      const gone = yield* Effect.flip(
        places.place({ taskId: 'task_00000000000000000000000000000000', to: 'workspace', actorId: instance.personId }),
      )
      assert.strictEqual((gone as { _tag: string })._tag, 'NotFound')
      const { task: made } = yield* task('Move me')
      const refused = yield* Effect.flip(places.place({ taskId: made.taskId, to: 'workspace', actorId: instance.personId }))
      assert.include((refused as { message: string }).message, 'Only a task under way moves')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('calls off a waiting move when asked to stay where it is, and says same', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const instance = yield* Instance
      const places = makeTaskPlaces({ sessions })
      const { task: made } = yield* task('Stay put')
      yield* accepted(made.taskId, { steps: STEPS, movingTo: { to: `wrk_${'3'.repeat(32)}` } })
      assert.deepStrictEqual(yield* placingOf(made.taskId), {
        to: `wrk_${'3'.repeat(32)}`,
        why: 'Moves once its lead’s turn ends.',
      })
      assert.strictEqual((yield* placesWaiting).length, 1)
      const same = yield* places.place({ taskId: made.taskId, to: 'workspace', actorId: instance.personId })
      assert.deepStrictEqual(same, { kind: 'same' })
      assert.isUndefined(yield* placingOf(made.taskId))
      assert.strictEqual((yield* placesWaiting).length, 0)
      // Already where it is with nothing waiting: nothing to rewrite.
      assert.deepStrictEqual(yield* places.place({ taskId: made.taskId, to: 'workspace', actorId: instance.personId }), { kind: 'same' })
    }).pipe(Effect.provide(runtime())),
  )

  it.live('keeps a move that has no wording, and leaves out one that cannot be read', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { task: made } = yield* task('Words')
      yield* accepted(made.taskId, { steps: STEPS, movingTo: { to: 'workspace' } })
      assert.deepStrictEqual(yield* placingOf(made.taskId), { to: 'workspace', why: 'Moves once its lead’s turn ends.' })
      yield* sql`UPDATE task_plans SET parameters = '{"movingTo":"{oops"}' WHERE task_id = ${made.taskId}`
      assert.isUndefined(yield* placingOf(made.taskId))
      assert.deepStrictEqual(yield* placesWaiting, [])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('refuses a worker that is not listed, and says why in the thread where it was asked again', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const places = makeTaskPlaces({ sessions })
      const { task: made } = yield* task('Refused')
      yield* accepted(made.taskId, { steps: STEPS, movingTo: { to: `wrk_${'4'.repeat(32)}` } })
      const to = `wrk_${'4'.repeat(32)}`
      const asked = yield* Effect.flip(places.place({ taskId: made.taskId, to, actorId: instance.personId }))
      assert.strictEqual((asked as { reason: string }).reason, 'Invalid')
      assert.strictEqual((yield* placesWaiting).length, 1)
      const again = yield* Effect.flip(places.place({ taskId: made.taskId, to, retry: true, actorId: instance.personId }))
      assert.strictEqual((again as { reason: string }).reason, 'Invalid')
      assert.isUndefined(yield* placingOf(made.taskId))
      const notices = yield* sql<{ content: string }>`SELECT content FROM thread_items WHERE kind = 'notice'`
      assert.isTrue(notices.some((row) => row.content.includes('Didn’t move to')))
    }).pipe(Effect.provide(runtime())),
  )
})

const READY = (models: ReadonlyArray<string>) => ({
  sandbox: { starts: true as const },
  tools: [{ name: 'git', version: '2.43.0' }],
  models: [{ providerId: 'claude-code', models: models.map((id) => ({ id, name: id })) }],
  agents: [{ providerId: 'claude-code', starts: true }],
})
const RUNNER_1 = `wrk_${'5'.repeat(32)}`
const RUNNER_2 = `wrk_${'6'.repeat(32)}`
const workerOf = (workerId: string, name: string, models: ReadonlyArray<string>) => ({
  workerId,
  name,
  providers: ['claude-code'],
  signedIn: ['claude-code'],
  busy: false,
  capacity: { platform: 'linux', architecture: 'x64', cpuCores: 8, freeMemoryMib: 16_000, freeDiskMib: 80_000 } as const,
  readiness: READY(models),
})

/**
 * What the fake workers do as a task is moved: their pushes of its branch and closings fail as a test says, and what they
 * were told is kept.
 */
const wandering = {
  placedOn: [] as Array<string | null>,
  unbarred: [] as Array<string>,
  pushFails: true,
  closing: 'stops' as 'stops' | 'fails' | 'dies',
  /** Not connected to the home now, as where its connection dropped. */
  away: false,
}
const workers = {
  open: () => Effect.die('No worker opens here.'),
  list: () => [...(wandering.away ? [] : [workerOf(RUNNER_1, 'runner-1', ['small', 'large'])]), workerOf(RUNNER_2, 'runner-2', ['small'])],
  pushFrom: () =>
    wandering.pushFails
      ? Effect.fail(new WorkerPushFailed({ why: 'refused', said: 'The worker is gone.' }))
      : Effect.succeed('here' as const),
  closeFolder: () =>
    wandering.closing === 'stops'
      ? Effect.succeed({ stopped: 2 })
      : wandering.closing === 'dies'
        ? Effect.die('boom')
        : Effect.fail(new AgentRequestFailed({ method: 'workspace/close', failure: 'transient', message: 'It was busy writing.' })),
  placed: (input: { readonly workerId: string | null }) => void wandering.placedOn.push(input.workerId),
  unbar: (input: { readonly workerId: string }) => void wandering.unbarred.push(input.workerId),
}
/** Gives a project's repository a remote of its own, on disk: where its task's worker pushes the task's branch. */
const withRemote = (projectId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [root] = yield* sql<{ path: string }>`
      SELECT l.path FROM repository_locations l JOIN repository_bindings b ON b.id = l.binding_id WHERE b.project_id = ${projectId}`
    const origin = mkdtempSync(join(tmpdir(), 'althar-origin-'))
    execFileSync('git', ['clone', '-q', '--bare', '--', root?.path ?? '', origin])
    execFileSync('git', ['remote', 'add', 'origin', origin], { cwd: root?.path })
  })

/** The same, with what the workspace knows of each worker it enrolled, connected now or not. */
const enrolledToo = {
  ...workers,
  enrolled: () => [
    { workerId: RUNNER_1, name: 'runner-1', connected: !wandering.away, busy: false, providers: ['claude-code'], projectIds: [] },
  ],
}

describe('moving a task to and from workers', () => {
  it.live('moves it out, refuses a model the worker lacks and a worker not listed, and brings its work back as asked', () =>
    Effect.gen(function* () {
      // Each run starts from a fresh worker, as a repeated run does too.
      Object.assign(wandering, { placedOn: [], unbarred: [], pushFails: true, closing: 'stops', away: false })
      const sessions = yield* Sessions
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const places = makeTaskPlaces({ sessions })
      const { project, task: made } = yield* task('Wander')
      yield* withRemote(project.projectId)
      yield* accepted(made.taskId, { steps: STEPS })
      const move = (more: Partial<Parameters<typeof places.place>[0]> & { to: string }) =>
        places.place({ taskId: made.taskId, actorId: instance.personId, ...more })
      const refusal = (more: Partial<Parameters<typeof places.place>[0]> & { to: string }) =>
        Effect.map(Effect.flip(move(more)), (error) => (error as { message: string }).message)

      assert.include(yield* refusal({ to: RUNNER_2, lead: { model: 'large' } }), 'runner-2 doesn’t offer large')
      assert.isString(yield* refusal({ to: `wrk_${'9'.repeat(32)}` }))

      const out = yield* move({ to: RUNNER_1, lead: { model: 'large', effort: 'high' } })
      assert.strictEqual(out.kind, 'placed')
      assert.include((out as { said: string }).said, 'Moved to runner-1')
      assert.deepStrictEqual(wandering.placedOn, [RUNNER_1])
      const [plan] = yield* sql<{
        parameters: string
      }>`SELECT parameters FROM task_plans WHERE task_id = ${made.taskId} AND state = 'accepted'`
      const kept = JSON.parse(plan?.parameters ?? '{}') as { workerId?: string; steps: Array<{ model: string | null; effort?: string }> }
      assert.strictEqual(kept.workerId, RUNNER_1)
      assert.strictEqual(kept.steps[0]?.model, 'large')
      assert.strictEqual(kept.steps[0]?.effort, 'high')

      // Back on the workspace, its push failing while it is connected: its work there is the task's newest, so it stays, whatever is
      // said of its last turn.
      assert.include(yield* refusal({ to: 'workspace' }), 'runner-1 has work that hasn’t come back yet')
      assert.include(yield* refusal({ to: 'workspace', fromLastTurn: true }), 'runner-1 has work that hasn’t come back yet')
      // Gone from the workspace, it stays unless asked to move from its last turn.
      wandering.away = true
      assert.include(yield* refusal({ to: 'workspace' }), 'runner-1 couldn’t bring its work back just now')
      // A folder that can't be closed keeps it there, in the words it gave, or in ours where it gave none.
      wandering.closing = 'fails'
      assert.include(yield* refusal({ to: 'workspace', fromLastTurn: true }), 'It was busy writing.')
      wandering.closing = 'dies'
      assert.include(yield* refusal({ to: 'workspace', fromLastTurn: true }), 'runner-1 couldn’t push its work.')
      assert.isAbove(wandering.unbarred.length, 0)
      wandering.closing = 'stops'
      const home = yield* move({ to: 'workspace', fromLastTurn: true })
      assert.strictEqual(home.kind, 'placed')
      assert.include((home as { said: string }).said, 'Its work came along as its last turn on runner-1 brought it back, as asked.')
      assert.include((home as { said: string }).said, 'What it ran on runner-1 stopped with the move')
      assert.deepStrictEqual(wandering.placedOn.at(-1), null)
    }).pipe(
      Effect.ensuring(Effect.sync(() => (wandering.away = false))),
      Effect.provide(runtime(':memory:', {}, { workers: enrolledToo })),
    ),
  )

  it.live('ends the session of a helper kept to be asked more, which starts again where it runs now', () =>
    Effect.gen(function* () {
      Object.assign(wandering, { placedOn: [], unbarred: [], pushFails: false, closing: 'stops' })
      const sessions = yield* Sessions
      const instance = yield* Instance
      const projects = yield* Projects
      const sql = yield* SqlClient.SqlClient
      const places = makeTaskPlaces({ sessions })
      const { project, task: made } = yield* task('Helped')
      yield* accepted(made.taskId, { steps: STEPS })
      // A helper's agent kept to be asked more, between its turns, on a thread of its own.
      const other = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Kept' }),
        projectId: project.projectId,
        title: 'Kept',
      })
      yield* sessions.start({ threadId: other.threadId, agentId: 'claude-code' })
      yield* until(sessions.running(other.threadId), (running) => Option.isSome(running) && !running.value.turnRunning)
      const at = new Date().toISOString()
      yield* sql`INSERT INTO helpers ${sql.insert({
        id: 'hlp_kept',
        taskId: made.taskId,
        projectId: project.projectId,
        threadId: other.threadId,
        name: 'Kept',
        brief: 'Look.',
        agentId: 'claude-code',
        state: 'done',
        startedAt: at,
        endedAt: at,
      })}`
      const out = yield* places.place({ taskId: made.taskId, to: RUNNER_1, actorId: instance.personId })
      assert.strictEqual(out.kind, 'placed')
      // Its agent here goes with the move: asked next, it starts again where the task runs now.
      yield* until(sessions.running(other.threadId), Option.isNone)
      const [still] = yield* sql<{ state: string; letGoAt: string | null }>`SELECT state, let_go_at FROM helpers WHERE id = 'hlp_kept'`
      assert.deepStrictEqual([still?.state, still?.letGoAt], ['done', null])
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers }))),
  )
})

describe('what a task changed, read from where it works', () => {
  it.live('reads its folder, its branch where the folder is gone or away, and nothing before it starts', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { task: made } = yield* task('Read me')
      const [place] = yield* sql<{ path: string; branch: string }>`SELECT path, branch FROM folders WHERE task_id = ${made.taskId}`
      const folder = place?.path ?? assert.fail('no folder')
      const read = changeOf(made.taskId).pipe(Effect.map((change) => change.repositories[0] as RepositoryChange))

      writeFileSync(join(folder, 'fresh.txt'), 'hello\n')
      const inFolder = yield* read
      assert.deepStrictEqual(inFolder.from, { kind: 'folder', local: false })
      assert.deepStrictEqual(
        inFolder.files.map((file) => file.path),
        ['fresh.txt'],
      )
      assert.strictEqual(inFolder.readIn, folder)

      // Committed work is read from its branch where its folder is gone.
      sh(folder, 'add', '.')
      sh(folder, 'commit', '-q', '-m', 'Add fresh')
      yield* sql`UPDATE folders SET state = 'cleaned' WHERE task_id = ${made.taskId}`
      const gone = yield* read
      assert.deepStrictEqual(gone.from, { kind: 'branch', why: 'gone' })
      assert.deepStrictEqual(
        gone.files.map((file) => file.path),
        ['fresh.txt'],
      )
      assert.isNotNull(gone.head)

      // The person's own checkout, switched off its branch since: its branch is read, with its folder still there.
      yield* sql`UPDATE folders SET state = 'ready', kind = 'checkout', returned_at = ${new Date().toISOString()} WHERE task_id = ${made.taskId}`
      const away = yield* read
      assert.deepStrictEqual(away.from, { kind: 'branch', why: 'away' })

      // Held and on its branch: its folder, as the person's own checkout.
      yield* sql`UPDATE folders SET returned_at = NULL WHERE task_id = ${made.taskId}`
      assert.deepStrictEqual((yield* read).from, { kind: 'folder', local: true })

      // On another branch since: its branch's commits are read.
      sh(folder, 'checkout', '-q', '-b', 'elsewhere')
      assert.deepStrictEqual((yield* read).from, { kind: 'branch', why: 'away' })
      sh(folder, 'checkout', '-q', place?.branch ?? '')

      // Its commits are read against where the branch started, or the commit it started at where that ref can't be found.
      yield* sql`UPDATE folders SET state = 'cleaned', kind = NULL, base_ref = 'refs/heads/not-a-ref' WHERE task_id = ${made.taskId}`
      const lost = yield* read
      assert.deepStrictEqual(lost.from, { kind: 'branch', why: 'gone' })
      assert.strictEqual(lost.base, sh(folder, 'rev-parse', `${lost.head ?? 'HEAD'}~1`))

      // Neither its folder nor its repository is there to read from.
      yield* sql`UPDATE repository_locations SET path = '/nowhere/at/all'`
      yield* sql`UPDATE folders SET path = '/nowhere/at/all/folder' WHERE task_id = ${made.taskId}`
      assert.deepStrictEqual((yield* read).from, { kind: 'nothing', why: 'unbranched' })
      yield* sql`UPDATE folders SET kind = 'checkout' WHERE task_id = ${made.taskId}`
      assert.deepStrictEqual((yield* read).from, { kind: 'nothing', why: 'unstarted' })
      yield* sql`UPDATE folders SET kind = NULL, path = ${folder} WHERE task_id = ${made.taskId}`
      yield* sql`UPDATE repository_locations SET path = ${folder}`

      // A branch that is not there reads nothing; one never made, nothing either.
      yield* sql`UPDATE folders SET state = 'cleaned', kind = NULL, branch = 'althar/never-made' WHERE task_id = ${made.taskId}`
      assert.deepStrictEqual((yield* read).from, { kind: 'nothing', why: 'unbranched' })
      yield* sql`UPDATE folders SET branched_at = NULL WHERE task_id = ${made.taskId}`
      assert.deepStrictEqual((yield* read).from, { kind: 'nothing', why: 'unbranched' })
      yield* sql`UPDATE folders SET base_commit = NULL WHERE task_id = ${made.taskId}`
      assert.deepStrictEqual((yield* read).from, { kind: 'nothing', why: 'unstarted' })
    }).pipe(Effect.provide(runtime())),
  )
})

const planned = (title: string, more: Record<string, unknown> = {}, model: string | null = null) =>
  Effect.gen(function* () {
    const { project } = yield* task(`${title} first`)
    const instance = yield* Instance
    const created = yield* (yield* Projects).createTask({
      envelope: yield* Runtime.envelope('task.create', { title }),
      projectId: project.projectId,
      title,
      description: 'Plan it.',
      draft: true,
    })
    const plans = yield* Plans
    const planId = yield* plans.propose({
      projectId: project.projectId as ProjectId,
      taskId: created.taskId,
      steps: [{ key: 'implement', agentId: 'claude-code', model, skipped: false }],
      reason: null,
      actorId: instance.personId,
      end: null,
      held: true,
      ...more,
    })
    return { plans, planId, person: instance.personId, taskId: created.taskId }
  })

describe('where a plan runs before it starts', () => {
  it.live('says what keeps it from a worker, in the words its card shows', () =>
    Effect.gen(function* () {
      const fits = yield* planned('Fits', { runsOn: RUNNER_1 })
      assert.isUndefined(yield* fits.plans.problem(fits.planId))
      const auto = yield* planned('Anywhere', { runsOn: 'auto' })
      assert.isUndefined(yield* auto.plans.problem(auto.planId))
      const lacks = yield* planned('Lacks', { runsOn: RUNNER_2 }, 'large')
      assert.include((yield* lacks.plans.problem(lacks.planId)) ?? '', 'runner-2 doesn’t offer large')
      const gone = yield* planned('Gone', { runsOn: `wrk_${'9'.repeat(32)}` })
      assert.isString(yield* gone.plans.problem(gone.planId))
      const home = yield* planned('Home')
      assert.isUndefined(yield* home.plans.problem(home.planId))
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers }))),
  )

  it.live('refuses a worker that does not offer its model when started there', () =>
    Effect.gen(function* () {
      const lacks = yield* planned('Lacks again', {}, 'large')
      const refused = yield* Effect.flip(lacks.plans.start(lacks.planId, lacks.person, RUNNER_2))
      assert.include((refused as { message: string }).message, 'doesn’t offer large')
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers }))),
  )

  it.live('keeps the latest choice of where it runs and holds a counting plan the choice cannot take', () =>
    Effect.gen(function* () {
      const held = yield* planned('Choosing')
      assert.isFalse(yield* held.plans.place(held.planId, RUNNER_1, held.person, 200))
      // An older choice arriving later changes nothing.
      assert.isFalse(yield* held.plans.place(held.planId, RUNNER_2, held.person, 100))
      assert.isFalse(yield* held.plans.place(held.planId, null, held.person))
      assert.isUndefined(yield* held.plans.problem(held.planId))

      const counting = yield* planned('Counting', { held: false, startsIn: Duration.minutes(30) }, 'large')
      assert.isFalse(yield* counting.plans.place(counting.planId, RUNNER_1, counting.person))
      // Where it can't take it, a plan counting down is held for the person instead.
      assert.isTrue(yield* counting.plans.place(counting.planId, RUNNER_2, counting.person))
      assert.isFalse(yield* counting.plans.hold(counting.planId, counting.person))
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers }))),
  )
})

describe('a plan once it has started', () => {
  it.live('cannot be moved or held once running, and says no problem of one that began', () =>
    Effect.gen(function* () {
      const one = yield* planned('Running')
      assert.strictEqual(yield* one.plans.start(one.planId, one.person), 'running')
      const placing = yield* Effect.flip(one.plans.place(one.planId, RUNNER_1, one.person))
      assert.include((placing as { message: string }).message, 'started already')
      const starting = yield* Effect.flip(one.plans.start(one.planId, one.person, RUNNER_1))
      assert.include((starting as { message: string }).message, 'started already')
      assert.isUndefined(yield* one.plans.problem(one.planId))
      assert.isFalse(yield* one.plans.hold(one.planId, one.person))
      // Started once, a plan is not started again by a countdown that ran late.
      assert.isNull(yield* one.plans.start(one.planId, one.person))
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers }))),
  )

  it.live('starts on the workspace where the start names no worker, though the person chose one while it counted down', () =>
    Effect.gen(function* () {
      const one = yield* planned('Home start', { runsOn: RUNNER_1 })
      assert.strictEqual(yield* one.plans.start(one.planId, one.person, null), 'running')
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers }))),
  )

  it.live('refuses any free worker where none offers its model', () =>
    Effect.gen(function* () {
      const one = yield* planned('Anyone', {}, 'large')
      const refused = yield* Effect.flip(one.plans.start(one.planId, one.person, 'auto'))
      assert.strictEqual((refused as { reason: string }).reason, 'Invalid')
      const auto = yield* planned('Anyone later', { runsOn: 'auto' }, 'large')
      assert.isString(yield* auto.plans.problem(auto.planId))
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers: { ...workers, list: () => [workerOf(RUNNER_2, 'runner-2', ['small'])] } }))),
  )
})

describe('a helper copied from a task on a worker', () => {
  /** A helper asked for a copy of a task's change on its worker, its project's repository with a remote (`remote`) or not. */
  const onWorker = (remote = false) =>
    Effect.gen(function* () {
      const one = yield* planned('Helped')
      const sql = yield* SqlClient.SqlClient
      if (remote) {
        const [task] = yield* sql<{ projectId: string }>`SELECT project_id FROM tasks WHERE id = ${one.taskId}`
        yield* withRemote(task?.projectId ?? '')
      }
      assert.strictEqual(yield* one.plans.start(one.planId, one.person), 'running')
      yield* until(
        sql<{ state: string }>`SELECT state FROM folders WHERE task_id = ${one.taskId}`,
        (rows) => rows.length > 0 && rows.every((row) => row.state === 'ready'),
      )
      yield* sql`UPDATE task_plans SET parameters = json_set(parameters, '$.workerId', ${RUNNER_1}) WHERE task_id = ${one.taskId}`
      const helpers = yield* Helpers
      const asked = helpers.start({
        taskId: one.taskId,
        name: 'Copier',
        brief: 'Look at it.',
        agentId: 'claude-code',
        model: null,
        modelName: 'Fake model',
        inCopy: true,
      })
      return yield* asked
    })

  it.live('says where its worker’s release can’t push the change for a copy', () =>
    Effect.gen(function* () {
      assert.strictEqual(
        yield* onWorker(),
        "Althar couldn't copy the task’s change for the helper: runner-1 runs an older release, so the lead’s work there can’t be reached. Update it in Settings › Computers.",
      )
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers: { open: workers.open, list: workers.list } }))),
  )

  it.live('says where its worker couldn’t push the change first, in what it said', () =>
    Effect.gen(function* () {
      wandering.pushFails = true
      assert.include(
        yield* onWorker(true),
        "Althar couldn't copy the task’s change for the helper: Couldn’t get the lead’s work from runner-1. The worker is gone.",
      )
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers }))),
  )
})

describe('the answers to what a checkout waits for', () => {
  const asked = (taskId: string, payload: Record<string, unknown>, state = 'open') =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const id = `attn_${randomBytes(16).toString('hex')}`
      const at = new Date().toISOString()
      yield* sql`INSERT INTO attention_requests (id, project_id, task_id, kind, addressee_actor_id, payload, state, created_at)
        SELECT ${id}, project_id, id, 'checkout', (SELECT id FROM actors LIMIT 1), ${JSON.stringify(payload)}, ${state}, ${at}
        FROM tasks WHERE id = ${taskId}`
      return id
    })
  const answer = (attentionId: string, how: 'wait' | 'worktree' | 'branch') =>
    Effect.gen(function* () {
      const runs = yield* Runs
      return yield* runs.answerCheckout({
        envelope: yield* Runtime.envelope('attention.answer_checkout', {}),
        attentionId,
        answer: how as never,
      })
    })

  it.live('refuses one that is not there, one already answered, and an answer that does not fit what was asked', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const one = yield* planned('Checkout')
      const gone = yield* Effect.flip(answer('attn_00000000000000000000000000000000', 'wait'))
      assert.strictEqual((gone as { _tag: string })._tag, 'NotFound')
      const closed = yield* asked(one.taskId, { holdup: 'changes' }, 'answered')
      assert.strictEqual(((yield* Effect.flip(answer(closed, 'wait'))) as { _tag: string })._tag, 'AttentionClosed')
      const changes = yield* asked(one.taskId, { holdup: 'changes' })
      assert.strictEqual(((yield* Effect.flip(answer(changes, 'branch'))) as { _tag: string })._tag, 'NothingToWaitFor')
      const branch = yield* asked(one.taskId, { holdup: 'branch' })
      assert.strictEqual(((yield* Effect.flip(answer(branch, 'wait'))) as { _tag: string })._tag, 'NothingToWaitFor')

      // Waiting for changes, with nothing seen to hold it by, is simply answered.
      yield* answer(changes, 'wait')
      const [row] = yield* sql<{ state: string; payload: string }>`SELECT state, payload FROM attention_requests WHERE id = ${changes}`
      assert.strictEqual(row?.state, 'answered')
      assert.strictEqual((JSON.parse(row?.payload ?? '{}') as { answer?: string }).answer, 'wait')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('moves its plan to a worktree where the person asks for one', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const one = yield* planned('Checkout worktree', {}, null)
      assert.strictEqual(yield* one.plans.start(one.planId, one.person), 'running')
      const call = yield* asked(one.taskId, { holdup: 'changes', files: ['README.md'] })
      yield* answer(call, 'worktree')
      const [plan] = yield* sql<{ worksIn: string | null }>`
        SELECT json_extract(parameters, '$.worksIn') AS works_in FROM task_plans WHERE task_id = ${one.taskId} AND state = 'accepted'`
      assert.strictEqual(plan?.worksIn, 'worktree')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('refuses to move a task that is not there, and moves one that is to a worktree', () =>
    Effect.gen(function* () {
      const runs = yield* Runs
      const envelope = yield* Runtime.envelope('task.move', {})
      const gone = yield* Effect.flip(runs.move({ envelope, taskId: 'task_00000000000000000000000000000000', to: 'worktree' }))
      assert.strictEqual((gone as { _tag: string })._tag, 'NotFound')
      const one = yield* planned('Moves')
      assert.strictEqual(yield* one.plans.start(one.planId, one.person), 'running')
      const moved = yield* runs.move({ envelope, taskId: one.taskId, to: 'worktree' })
      assert.isString(moved.kind)
      yield* runs.dropMove({ envelope, taskId: one.taskId })
      yield* runs.checkoutsMoved
    }).pipe(Effect.provide(runtime())),
  )
})

describe('a session waiting on the person', () => {
  it.live('is a bug to move where there is none, and releasing one that is not waiting changes nothing', () =>
    Effect.gen(function* () {
      const exit = yield* Effect.exit(moveSession('sess_00000000000000000000000000000000', 'active'))
      assert.isTrue(Exit.isFailure(exit))
      assert.isTrue(Exit.isFailure(exit) && Cause.hasDies(exit.cause))
      yield* releaseSession('sess_00000000000000000000000000000000')
      yield* releaseSession('sess_00000000000000000000000000000000', { questions: false })
    }).pipe(Effect.provide(runtime())),
  )
})

/** A task with a file committed on its branch, settled `days` ago as `state`: its worktree, repository and folder. */
const settled = (state: 'done' | 'abandoned', days: number, title: string) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const sql = yield* SqlClient.SqlClient
    const root = repository()
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
    const made = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: project.projectId,
      title,
    })
    const [folder] = yield* sql<{ id: string; path: string }>`SELECT id, path FROM folders WHERE task_id = ${made.taskId}`
    const worktree = folder?.path ?? assert.fail('no worktree')
    writeFileSync(join(worktree, 'retry.ts'), 'retry\n')
    sh(worktree, 'add', '.')
    sh(worktree, 'commit', '-q', '-m', 'Write retry')
    const at = new Date(Date.now() - days * 86_400_000).toISOString()
    yield* sql`UPDATE folders SET branched_at = ${at} WHERE task_id = ${made.taskId}`
    yield* sql`UPDATE tasks SET state = ${state}, settled_at = ${at} WHERE id = ${made.taskId}`
    return { taskId: made.taskId, worktree, folderId: folder?.id ?? '', person: (yield* Instance).personId }
  })

const cleanedOf = (folderId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ state: string }>`SELECT state FROM folders WHERE id = ${folderId}`
    return row?.state
  })

const LOW_DISK = { total: 1_000_000, free: 50_000, used: 950_000 }

describe('finished tasks’ folders when the disk runs low', () => {
  /** A wait of a week, as the person may choose: what the disk running low cuts short. Smart's folders went as they finished. */
  const aWeek = Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`INSERT INTO settings (key, value, updated_at) VALUES ('folder_wait', 'week', ${new Date().toISOString()})`
  })

  it.live('removes a task whose wait is not up, on the same disk, and says it ran low on space', () =>
    Effect.gen(function* () {
      const one = yield* settled('done', 1, 'Low on space')
      yield* aWeek
      const cleanup = yield* FolderCleanup
      yield* cleanup.sweep
      assert.strictEqual(yield* cleanedOf(one.folderId), 'cleaned')
      assert.isFalse(existsSync(one.worktree))
    }).pipe(Effect.provide(runtime(':memory:', {}, { disk: () => Effect.succeed(LOW_DISK), device: () => Effect.succeed(7) }))),
  )

  it.live('leaves one alone where the disk’s device cannot be told', () =>
    Effect.gen(function* () {
      const one = yield* settled('done', 1, 'Unknown device')
      yield* aWeek
      yield* (yield* FolderCleanup).sweep
      assert.strictEqual(yield* cleanedOf(one.folderId), 'ready')
    }).pipe(Effect.provide(runtime(':memory:', {}, { disk: () => Effect.succeed(LOW_DISK), device: () => Effect.succeed(null) }))),
  )

  it.live('leaves one on another disk than the folders new tasks go to', () =>
    Effect.gen(function* () {
      const one = yield* settled('done', 1, 'Other disk')
      yield* aWeek
      yield* (yield* FolderCleanup).sweep
      assert.strictEqual(yield* cleanedOf(one.folderId), 'ready')
    }).pipe(
      Effect.provide(
        runtime(
          ':memory:',
          {},
          { disk: () => Effect.succeed(LOW_DISK), device: (path) => Effect.succeed(path.includes('althar-repo') ? 2 : 1) },
        ),
      ),
    ),
  )

  it.live('keeps everything when the person chose never, and lists what holds a folder', () =>
    Effect.gen(function* () {
      const one = yield* settled('abandoned', 30, 'Never removed')
      const cleanup = yield* FolderCleanup
      yield* cleanup.setWait('never')
      assert.strictEqual(yield* cleanup.wait, 'never')
      yield* cleanup.sweep
      assert.strictEqual(yield* cleanedOf(one.folderId), 'ready')
      writeFileSync(join(one.worktree, 'unsaved.txt'), 'not committed\n')
      const folders = yield* cleanup.list
      assert.strictEqual(folders.folders.length, 1)
      assert.strictEqual(folders.folders[0]?.kind, 'abandoned')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('removes by hand only what the person was told it would lose', () =>
    Effect.gen(function* () {
      const one = yield* settled('abandoned', 30, 'By hand')
      const cleanup = yield* FolderCleanup
      yield* cleanup.setWait('never')
      assert.deepStrictEqual(yield* cleanup.remove('task_00000000000000000000000000000000', null, one.person), { freed: 0, failed: 0 })
      writeFileSync(join(one.worktree, 'unsaved.txt'), 'not committed\n')
      const refused = yield* Effect.flip(cleanup.remove(one.taskId, null, one.person))
      assert.strictEqual((refused as { _tag: string })._tag, 'ChangedSinceSeen')
      assert.strictEqual(yield* cleanedOf(one.folderId), 'ready')
      const freed = yield* cleanup.remove(one.taskId, { why: 'uncommitted', count: 1 }, one.person)
      assert.strictEqual(freed.failed, 0)
      assert.strictEqual(yield* cleanedOf(one.folderId), 'cleaned')
    }).pipe(Effect.provide(runtime())),
  )
})

describe('what finished tasks’ folders say', () => {
  it('words sizes and how long a folder waited', () => {
    assert.strictEqual(sizeWords(0), '0 MB')
    assert.strictEqual(sizeWords(500), 'under 1 MB')
    assert.strictEqual(sizeWords(512 * 1024 ** 2), '512 MB')
    assert.strictEqual(sizeWords(1.5 * 1024 ** 3), '1.5 GB')
    assert.strictEqual(goneWords('wait', 7, 2 * 1024 ** 2), 'Folder removed a week after the task finished · 2 MB')
    assert.strictEqual(goneWords('wait', 21, null), 'Folder removed 3 weeks after the task finished')
    assert.strictEqual(goneWords('low', 0, 3 * 1024 ** 3), 'Folder removed when this computer ran low on space · 3.0 GB')
    assert.strictEqual(goneWords('clean', 0, 0), 'Folder removed when you cleaned up')
    assert.strictEqual(goneWords('hand', 0, 20 * 1024 ** 3), 'You removed its folder · 20 GB')
  })

  it('waits as long as each choice says, smart not at all, however the task ended', () => {
    assert.deepStrictEqual(
      (['review', 'merged', 'done', 'abandoned'] as const).map((kind) => waitDays('smart', kind)),
      [0, 0, 0, 0],
    )
    assert.deepStrictEqual(
      (['day', 'week', 'month', 'never'] as const).map((wait) => waitDays(wait, 'merged')),
      [1, 7, 30, Infinity],
    )
  })
})

describe('what a permission answer says', () => {
  it('words a refusal by the person’s own rule, naming a command or a kind', () => {
    assert.strictEqual(refusedWords("The project's rules never allow `rm -rf ~/Library`."), 'Refused by your rule `rm -rf ~/Library`.')
    assert.strictEqual(refusedWords("The project's rules never allow deleting files."), 'Refused by your rule against deleting files.')
    assert.strictEqual(refusedWords('Something else.'), 'Something else.')
    assert.include(setAsideWords, 'The person is away')
  })

  it('keeps an always answer only where its scope was offered', () => {
    const always = { command: 'npm test', prefix: 'npm', kind: null, allow: ['exact', 'kind'], deny: ['prefix'] } as unknown as Parameters<
      typeof rememberedOf
    >[0]
    assert.deepStrictEqual(rememberedOf(always, 'allow', 'exact'), { decision: 'allow', pattern: 'npm test', match: 'exact' })
    // Offered, but the call has no kind to keep it by.
    assert.isUndefined(rememberedOf(always, 'allow', 'kind'))
    assert.isUndefined(rememberedOf(always, 'allow', 'prefix'))
    assert.deepStrictEqual(rememberedOf(always, 'reject', 'prefix'), { decision: 'never', pattern: 'npm', match: 'prefix' })
    assert.isUndefined(rememberedOf(always, 'reject', 'exact'))
  })

  it('ties a decision to exactly the action asked', () => {
    const request = (command: string) =>
      ({ sessionId: 's', toolCallId: 'c', title: command, kind: 'execute', paths: [], rawInput: { command }, options: [] }) as Parameters<
        typeof actionDigest
      >[0]
    assert.strictEqual(actionDigest(request('npm test')), actionDigest(request('npm test')))
    assert.notStrictEqual(actionDigest(request('npm test')), actionDigest(request('npm run lint')))
    assert.match(actionDigest(request('x')), /^[0-9a-f]{64}$/)
    // Whose tool it is, where its server came from and whether its agent changed what it says are part of the action.
    const asked = request('x')
    const notes = { ...asked, mcp: { server: 'notes', tool: 'list' }, serverFrom: 'user' }
    const each = [
      asked,
      { ...asked, althar: 'list' },
      notes,
      { ...notes, mcp: { server: 'github', tool: 'list' } },
      { ...notes, mcp: { server: 'notes', tool: 'remove' } },
      { ...notes, serverFrom: 'project' },
      { ...notes, changed: true as const },
      { ...notes, changed: true as const, named: 'one' },
      { ...notes, changed: true as const, named: 'another' },
    ].map(actionDigest)
    assert.strictEqual(new Set(each).size, each.length)
  })
})

describe('where waiting work stands', () => {
  it('puts an automation’s work last, unless the person started it', () => {
    const automated = new Set(['task_a'])
    assert.strictEqual(orderIn('person', 'task_a', automated), 'person')
    assert.strictEqual(orderIn('new', 'task_a', automated), 'automation')
    assert.strictEqual(orderIn('underway', 'task_a', automated), 'automation')
    assert.strictEqual(orderIn('new', 'task_b', automated), 'new')
    assert.strictEqual(orderIn('underway', 'task_b', automated), 'underway')
  })
})

describe('moving a task whose worker cannot push, or whose plan stays workspace', () => {
  it.live('refuses a plan that runs only on the workspace, wherever it is asked to go', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const instance = yield* Instance
      const places = makeTaskPlaces({ sessions })
      const { task: made } = yield* task('Home only')
      yield* accepted(made.taskId, { steps: STEPS, workspaceOnly: true })
      const refused = yield* Effect.flip(places.place({ taskId: made.taskId, to: RUNNER_1, actorId: instance.personId }))
      assert.strictEqual((refused as { reason: string }).reason, 'Invalid')
      assert.isString((refused as { message: string }).message)
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers }))),
  )

  it.live('stays on a connected worker that can’t push its work, and moves from its last push off one that isn’t connected', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const instance = yield* Instance
      const places = makeTaskPlaces({ sessions })
      const { task: made } = yield* task('No pushes')
      yield* accepted(made.taskId, {
        steps: [...STEPS, { key: 'review', agentId: 'claude-code', model: null, skipped: false }],
        workerId: RUNNER_1,
      })
      // Connected, its work there is the task's newest: it stays with it, whatever is said of its last turn, and says why.
      const kept = 'runner-1 has work that hasn’t come back yet, so the task stays there with it: runner-1 runs an older release'
      for (const fromLastTurn of [false, true]) {
        const stays = yield* Effect.flip(places.place({ taskId: made.taskId, to: 'workspace', fromLastTurn, actorId: instance.personId }))
        assert.include((stays as { message: string }).message, kept)
      }
      // Not connected, it stays unless asked to move from its last push.
      wandering.away = true
      const stays = yield* Effect.flip(places.place({ taskId: made.taskId, to: 'workspace', actorId: instance.personId }))
      assert.include((stays as { message: string }).message, 'couldn’t bring its work back just now')
      const moved = yield* places.place({
        taskId: made.taskId,
        to: 'workspace',
        fromLastTurn: true,
        lead: { effort: 'high' },
        actorId: instance.personId,
      })
      assert.strictEqual(moved.kind, 'placed')
      assert.include((moved as { said: string }).said, 'Moved to this workspace')
      assert.isUndefined(yield* placingOf(made.taskId))
    }).pipe(
      Effect.ensuring(Effect.sync(() => (wandering.away = false))),
      Effect.provide(runtime(':memory:', {}, { workers: { open: workers.open, list: workers.list } })),
    ),
  )
})
