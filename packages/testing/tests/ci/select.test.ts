import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { isBuiltin } from 'node:module'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test'

import {
  batches,
  command,
  covered,
  gated,
  graph,
  names,
  plan,
  type Plan,
  queueEntries,
  queuePlan,
  type Repository,
  repository,
  type Workflow,
} from '../../src/ci/select'
import { removeTreeSync } from '../../src/setup/files'

const json = (value: unknown) => JSON.stringify(value)

/** Many runtime tests that use its support, as most do, and a few that use only what they test. */
const RUNTIME_TESTS = Object.fromEntries([
  ...Array.from({ length: 160 }, (_, index) => [`packages/runtime/tests/run${index}.test.ts`, "import { start } from './support'"]),
  ...Array.from({ length: 3 }, (_, index) => [`packages/runtime/tests/words${index}.test.ts`, "import { said } from '../src/words'"]),
])

/** A repository shaped like this one, small. */
const FILES: Record<string, string> = {
  'package.json': json({ workspaces: ['apps/*', 'packages/*'] }),
  'bun.lock': '',
  'README.md': '# Althar',
  'docs/plans/tests-that-hold.md': '# A plan',
  'packages/testing/package.json': json({ name: '@althar/testing', exports: { '.': './src/index.ts' } }),
  'packages/testing/src/index.ts': 'export const waitFor = () => {}',
  'packages/domain/package.json': json({ name: '@althar/domain', exports: { '.': './src/index.ts' } }),
  'packages/domain/src/index.ts': "export * from './ids'",
  'packages/domain/src/ids.ts': 'export const id = 1',
  'packages/domain/tests/ids.test.ts': "import { id } from '../src/ids'",
  'packages/provider-adapters/package.json': json({
    name: '@althar/provider-adapters',
    exports: { '.': './src/index.ts', './testing': './src/testing/index.ts' },
    dependencies: { '@althar/domain': 'workspace:*' },
  }),
  'packages/provider-adapters/src/index.ts': "export * from './process.js'",
  'packages/provider-adapters/src/process.ts': "import type { Id } from '@althar/domain'\nexport const spawn = () => {}",
  'packages/provider-adapters/src/testing/index.ts':
    "import { fileURLToPath } from 'node:url'\nexport const fakeAgentMain = fileURLToPath(new URL('./fakeAgentMain.ts', import.meta.url))",
  'packages/provider-adapters/src/testing/fakeAgentMain.ts': "process.stdout.write('ready')",
  'packages/provider-adapters/tests/process.test.ts': "import { spawn } from '../src/process'",
  'packages/runtime/package.json': json({
    name: '@althar/runtime',
    exports: { '.': './src/index.ts' },
    dependencies: { '@althar/domain': 'workspace:*', '@althar/provider-adapters': 'workspace:*' },
  }),
  'packages/runtime/src/index.ts': "export * from './Runtime'",
  'packages/runtime/src/Runtime.ts':
    "import { id } from '@althar/domain'\nimport { spawn } from '@althar/provider-adapters'\nimport { commit } from './git'",
  'packages/runtime/src/git.ts': 'export const commit = () => {}',
  'packages/runtime/src/words.ts': "export const said = 'Sent back'",
  'packages/runtime/src/unused.ts': 'export const nobody = 1',
  'packages/runtime/tests/support.ts':
    "import { layer } from '../src/Runtime'\nimport { fakeAgentMain } from '@althar/provider-adapters/testing'",
  ...RUNTIME_TESTS,
  'packages/ui/package.json': json({ name: '@althar/ui', exports: { '.': './src/index.ts', './styles.css': './src/styles/global.css' } }),
  'packages/ui/vite.config.ts': "export default { test: { setupFiles: ['tests/setup.ts'] } }",
  'packages/ui/README.md': '# The UI kit',
  'packages/ui/src/index.ts': "export * from './chrome/TaskHeader/TaskHeader'\nexport * from './primitives/Button/Button'",
  'packages/ui/src/chrome/TaskHeader/TaskHeader.tsx':
    "import styles from './TaskHeader.module.css'\nexport const TaskHeader = () => 'Waiting for you'",
  'packages/ui/src/chrome/TaskHeader/TaskHeader.module.css': '.header { composes: quiet from "../../styles/type.css"; }',
  'packages/ui/src/chrome/TaskHeader/TaskHeader.stories.tsx': "import { TaskHeader } from './TaskHeader'",
  'packages/ui/src/styles/type.css': '.quiet { color: gray }',
  'packages/ui/src/styles/global.css': "@import './type.css';",
  'packages/ui/src/primitives/Button/Button.tsx': "export const Button = () => 'Start'",
  'packages/ui/tests/setup.ts': '',
  'packages/ui/tests/TaskHeader.test.tsx': "import { TaskHeader } from '../src/chrome/TaskHeader/TaskHeader'",
  'packages/ui/tests/Button.test.tsx': "import { Button } from '../src/primitives/Button/Button'",
  'packages/ui/tests/stories.chrome.test.tsx':
    "runStories(import.meta.glob<StoryFile>(['../src/chrome/**/*.stories.tsx'], { eager: true }))",
  'apps/desktop/package.json': json({
    name: '@althar/desktop',
    dependencies: { '@althar/runtime': 'workspace:*', '@althar/ui': 'workspace:*', '@althar/provider-adapters': 'workspace:*' },
  }),
  'apps/desktop/release-notes/0.6.0.md': '# 0.6.0',
  'apps/desktop/src/main/main.ts': "import { seal } from './keyring'\nconst here = import.meta.dirname",
  'apps/desktop/src/main/keyring.ts': 'export const seal = () => {}',
  'apps/desktop/src/runtime/runtime.ts': "import { layer } from '@althar/runtime'",
  'apps/desktop/src/renderer/main.tsx': "import { Home } from './features/home'\nimport '@althar/ui/styles.css'",
  'apps/desktop/src/renderer/features/home.tsx': "import { TaskHeader } from '@althar/ui'",
  'apps/desktop/src/renderer/features/plan.ts': "export const planWords = 'Out of usage'",
  'apps/desktop/tests/keyring.test.ts': "import { seal } from '../src/main/keyring'",
  'apps/desktop/tests/home.test.tsx': "import { Home } from '../src/renderer/features/home'",
  'apps/desktop/tests/plan.test.ts': "import { planWords } from '../src/renderer/features/plan'",
  'apps/desktop/tests/runtime.test.ts': "import { start } from '../src/runtime/runtime'",
  'apps/desktop/e2e/support.ts': "import { join } from 'node:path'\nconst app = join(import.meta.dirname, '..')",
  'apps/desktop/e2e/smoke.spec.ts': "import { launch } from './support'",
  'apps/desktop/e2e/home.spec.ts': "import { launch } from './support'",
}

const REPO: Repository = { files: Object.keys(FILES), read: (path) => FILES[path] ?? '' }

/** What a plan runs, by job: each part's package, with checks or not, and which of its tests. */
const runs = (jobs: Plan['jobs']) =>
  Object.fromEntries(
    jobs.map((job) => [
      job.name,
      job.parts.map((part) => `${part.dir}${part.check ? ' checked' : ''}: ${part.tests === 'all' ? 'all' : part.tests.join(' ')}`),
    ]),
  )

const RUNTIME_PARTS = ['packages/runtime 1/4', 'packages/runtime 2/4', 'packages/runtime 3/4', 'packages/runtime 4/4']

describe('the merge queue’s selection', () => {
  it('runs only the tests that both an entry and what landed beneath it reach', () => {
    // A runtime change beneath a UI change: the app's workspace test reaches both, the runtime's own tests only one.
    const entries = [
      { pr: 2, changes: ['packages/ui/src/chrome/TaskHeader/TaskHeader.tsx'], since: ['apps/desktop/src/renderer/features/home.tsx'] },
    ]
    expect(runs(queuePlan(entries, REPO, 'desktop').jobs)).toEqual({ 'apps/desktop': ['apps/desktop checked: tests/home.test.tsx'] })
    // The UI kit builds on nothing the app changed: its tests and checks ran on its own pull request.
    expect(queuePlan(entries, REPO, 'ui').jobs).toEqual([])
    expect(queuePlan(entries, REPO, 'harness').jobs).toEqual([])
  })

  it('runs only the checks for an entry whose tests nothing that landed beneath it reaches', () => {
    const queued = queuePlan(
      [{ pr: 3, changes: ['packages/runtime/src/words.ts'], since: ['packages/domain/src/ids.ts', 'README.md'] }],
      REPO,
      'harness',
    )
    // The runtime builds on the domain, so its checks run; its words tests don't import the domain.
    expect(runs(queued.jobs)).toEqual({ 'packages/runtime': ['packages/runtime checked: '] })
    expect(queuePlan([{ pr: 4, changes: ['packages/runtime/src/git.ts'], since: [] }], REPO, 'harness')).toMatchObject({
      jobs: [],
      why: ['#4: nothing landed beneath it since it branched.'],
    })
  })

  it('runs no end-to-end run, which the pull request and post-merge run', () => {
    const queued = queuePlan(
      [{ pr: 5, changes: ['apps/desktop/src/main/keyring.ts'], since: ['apps/desktop/src/main/main.ts'] }],
      REPO,
      'desktop',
    )
    expect(queued).toMatchObject({ e2e: false, windowsE2e: false })
  })

  it('runs what an entry reaches when what landed beneath it may change any test, and the other way round', () => {
    const changes = ['packages/runtime/src/words.ts']
    const words = { 'packages/runtime': ['packages/runtime checked: tests/words0.test.ts tests/words1.test.ts tests/words2.test.ts'] }
    expect(runs(queuePlan([{ pr: 6, changes, since: ['bun.lock'] }], REPO, 'harness').jobs)).toEqual(words)
    expect(runs(queuePlan([{ pr: 7, changes: ['bun.lock'], since: changes }], REPO, 'harness').jobs)).toEqual(words)
  })

  it('reads the entries queue-entries.py wrote, and none from a file that isn’t them', () => {
    const dir = mkdtempSync(join(tmpdir(), 'althar-entries-'))
    const write = (name: string, text: string) => {
      writeFileSync(join(dir, name), text)
      return join(dir, name)
    }
    const entries = [{ pr: 1, changes: ['a.ts'], since: [] }]
    expect(queueEntries(write('good.json', JSON.stringify(entries)))).toEqual(entries)
    // Each falls back to everything the group changes.
    expect(queueEntries(join(dir, 'missing.json'))).toBeUndefined()
    expect(queueEntries(write('empty.json', '[]'))).toBeUndefined()
    expect(queueEntries(write('broken.json', '[{'))).toBeUndefined()
    expect(queueEntries(write('shape.json', JSON.stringify([{ pr: '1', changes: [], since: [] }])))).toBeUndefined()
    expect(queueEntries(write('null.json', 'null'))).toBeUndefined()
  })

  it('takes every entry of the group together', () => {
    const queued = queuePlan(
      [
        { pr: 8, changes: ['packages/runtime/src/words.ts'], since: ['packages/runtime/tests/words0.test.ts'] },
        { pr: 9, changes: ['packages/runtime/src/words.ts'], since: ['packages/runtime/src/words.ts'] },
      ],
      REPO,
      'harness',
    )
    expect(runs(queued.jobs)).toEqual({
      'packages/runtime': ['packages/runtime checked: tests/words0.test.ts tests/words1.test.ts tests/words2.test.ts'],
    })
    expect(queued.why).toHaveLength(2)
  })
})

describe('the selection', () => {
  it('checks and tests Node transports and their runtime/desktop consumers on Linux and Windows', () => {
    const files = {
      ...FILES,
      'packages/transport-node/package.json': json({ name: '@althar/transport-node', exports: { '.': './src/index.ts' } }),
      'packages/transport-node/src/index.ts': "export * from './ssh'",
      'packages/transport-node/src/ssh.ts': 'export const connect = () => {}',
      'packages/transport-node/tests/ssh.test.ts': "import { connect } from '../src/ssh'",
      'packages/runtime/package.json': json({
        name: '@althar/runtime',
        exports: { '.': './src/index.ts' },
        dependencies: { '@althar/transport-node': 'workspace:*' },
      }),
      'packages/runtime/src/Runtime.ts': "import { connect } from '@althar/transport-node'",
    }
    const at = { files: Object.keys(files), read: (path: string) => files[path as keyof typeof files] ?? '' }
    const changed = ['packages/transport-node/src/ssh.ts']
    for (const workflow of ['harness', 'windows'] as const) {
      const selected = plan(changed, at, workflow).jobs.flatMap((job) => job.parts)
      expect(selected.find((part) => part.dir === 'packages/transport-node')).toMatchObject({ check: workflow === 'harness', tests: 'all' })
      expect(selected.some((part) => part.dir === 'packages/runtime')).toBe(true)
    }
    expect(plan(changed, at, 'desktop')).toMatchObject({ e2e: true, windowsE2e: true })
  })
  it('keeps checks and other packages when full runtime coverage replaces the selected tests', () => {
    const selected = plan(['packages/runtime/src/git.ts'], REPO, 'harness').jobs
    const jobs = covered(selected, ['packages/runtime'])
    expect(jobs.filter((job) => job.name === 'packages/runtime checks')).toHaveLength(1)
    expect(jobs.flatMap((job) => job.parts).filter((part) => part.dir === 'packages/runtime')).toEqual([
      { dir: 'packages/runtime', check: true, tests: [] },
    ])
    expect(jobs.flatMap((job) => job.parts).filter((part) => part.dir !== 'packages/runtime')).toEqual(
      selected.flatMap((job) => job.parts).filter((part) => part.dir !== 'packages/runtime'),
    )
    // A test-only dependency can reach runtime tests without requiring a runtime check.
    expect(
      covered([{ name: 'runtime', parts: [{ dir: 'packages/runtime', check: false, tests: ['tests/x.test.ts'] }] }], ['packages/runtime']),
    ).toEqual([])
  })

  it('gates the coverage of each package the change reaches that has a gate of its own, and leaves its tests to it', () => {
    const files = {
      ...FILES,
      'packages/domain/package.json': json({
        name: '@althar/domain',
        exports: { '.': './src/index.ts' },
        scripts: { test: 'vp test run', 'test:coverage': 'vp test run --coverage' },
      }),
      'packages/runtime/package.json': json({
        name: '@althar/runtime',
        exports: { '.': './src/index.ts' },
        scripts: { 'test:coverage': 'vp test run --coverage' },
        dependencies: { '@althar/domain': 'workspace:*', '@althar/provider-adapters': 'workspace:*' },
      }),
      'packages/testing/package.json': json({
        name: '@althar/testing',
        exports: { '.': './src/index.ts' },
        scripts: { test: 'vp test run', 'test:coverage': 'vp test run --coverage' },
      }),
    }
    const at = { files: Object.keys(files), read: (path: string) => files[path as keyof typeof files] ?? '' }
    const changed = ['packages/domain/src/ids.ts']
    const selected = plan(changed, at, 'harness').jobs
    // The domain has a gate; provider-adapters, which it reaches, has none; the runtime's runs in parts of its own.
    expect(gated(selected, at, changed)).toEqual(['packages/domain'])
    const jobs = covered(selected, gated(selected, at, changed))
    expect(jobs.flatMap((job) => job.parts).find((part) => part.dir === 'packages/domain')).toEqual({
      dir: 'packages/domain',
      check: true,
      tests: [],
    })
    expect(gated(plan(['README.md'], at, 'harness').jobs, at, ['README.md'])).toEqual([])
    expect(gated(plan(['packages/runtime/src/words.ts'], at, 'harness').jobs, at, ['packages/runtime/src/words.ts'])).toEqual([])
    // A package the change only reaches, here through its lockfile, keeps its coverage: its own code and tests are as they were.
    expect(gated(plan(['bun.lock'], at, 'harness').jobs, at, ['bun.lock'])).toEqual([])
    // A change to how tests run runs everything, and gates the coverage of @althar/testing alone.
    const harness = ['packages/testing/src/setup/files.ts']
    expect(gated(plan(harness, at, 'harness').jobs, at, harness)).toEqual(['packages/testing'])
    // So does a change to a lint rule or a root script, whose coverage @althar/testing measures where their tests are.
    const rule = ['lint/press.js']
    expect(gated(plan(rule, at, 'harness').jobs, at, rule)).toEqual(['packages/testing'])
    const script = ['scripts/structure/references.ts', 'packages/domain/src/ids.ts']
    expect(gated(plan(script, at, 'harness').jobs, at, script)).toEqual(['packages/domain', 'packages/testing'])
  })
  it('runs a UI copy change in the tests that reach it and the app’s end-to-end run, but not Windows’ smoke test', () => {
    const changed = ['packages/ui/src/chrome/TaskHeader/TaskHeader.tsx']
    expect(runs(plan(changed, REPO, 'ui').jobs)).toEqual({
      'packages/ui': ['packages/ui checked: tests/TaskHeader.test.tsx tests/stories.chrome.test.tsx'],
    })
    // The app builds on the UI kit, so its checks run too, and its tests that reach the header.
    expect(plan(changed, REPO, 'desktop')).toMatchObject({ e2e: true, windowsE2e: false })
    expect(runs(plan(changed, REPO, 'desktop').jobs)).toEqual({ 'apps/desktop': ['apps/desktop checked: tests/home.test.tsx'] })
  })

  it('splits the desktop app’s tests between up to three machines, the checks and the specs’ guard with the first', () => {
    const withTests = (count: number): Repository => {
      const files: Record<string, string> = { ...FILES, 'packages/testing/tests/e2eImports.test.ts': '' }
      for (let index = 0; index < count; index += 1)
        files[`apps/desktop/tests/many/${index}.test.ts`] = "import { seal } from '../../src/main/keyring'"
      return { files: Object.keys(files), read: (path) => files[path] ?? '' }
    }
    const parts = (count: number) =>
      plan(['apps/desktop/package.json'], withTests(count), 'desktop').jobs.map((job) => [
        job.name,
        ...job.parts.map((part) => `${part.dir}${part.check ? ' checked' : ''} ${part.shard ?? 'whole'}`),
      ])
    expect(parts(0)).toEqual([['apps/desktop', 'apps/desktop checked whole', 'packages/testing whole']])
    expect(parts(400)).toEqual([
      ['apps/desktop 1/3', 'apps/desktop checked 1/3', 'packages/testing whole'],
      ['apps/desktop 2/3', 'apps/desktop 2/3'],
      ['apps/desktop 3/3', 'apps/desktop 3/3'],
    ])
  })

  it('runs a runtime change in the tests that reach it, split as they take, and both end-to-end runs', () => {
    const changed = ['packages/runtime/src/git.ts']
    const harness = plan(changed, REPO, 'harness')
    expect(harness.jobs.map((job) => job.name)).toEqual(RUNTIME_PARTS)
    // The checks don't change by part: the first runs them.
    expect(harness.jobs.map(({ parts: [part] }) => [part?.check, part?.shard])).toEqual([
      [true, '1/4'],
      [false, '2/4'],
      [false, '3/4'],
      [false, '4/4'],
    ])
    expect(harness.jobs[0]?.parts[0]?.tests).toHaveLength(160)
    const desktop = plan(changed, REPO, 'desktop')
    expect(runs(desktop.jobs)).toEqual({ 'apps/desktop': ['apps/desktop checked: tests/runtime.test.ts'] })
    expect([desktop.e2e, desktop.windowsE2e]).toEqual([true, true])
  })

  it('runs a few affected runtime tests in one job, not four', () => {
    expect(runs(plan(['packages/runtime/src/words.ts'], REPO, 'harness').jobs)).toEqual({
      'packages/runtime': ['packages/runtime checked: tests/words0.test.ts tests/words1.test.ts tests/words2.test.ts'],
    })
  })

  it('runs a change to the main process in its tests, and the smoke test on Windows', () => {
    const desktop = plan(['apps/desktop/src/main/keyring.ts'], REPO, 'desktop')
    expect(runs(desktop.jobs)).toEqual({ 'apps/desktop': ['apps/desktop checked: tests/keyring.test.ts'] })
    expect([desktop.e2e, desktop.windowsE2e]).toEqual([true, true])
  })

  it('runs a renderer change without Windows’ smoke test', () => {
    const desktop = plan(['apps/desktop/src/renderer/features/plan.ts'], REPO, 'desktop')
    expect(runs(desktop.jobs)).toEqual({ 'apps/desktop': ['apps/desktop checked: tests/plan.test.ts'] })
    expect([desktop.e2e, desktop.windowsE2e]).toEqual([true, false])
  })

  it('runs the affected Windows unit tests, on drafts too, with runtime sharding and no duplicate type checks', () => {
    const windows = plan(['packages/runtime/src/git.ts'], REPO, 'windows', { draft: true })
    expect(windows.jobs.filter((job) => job.name.startsWith('packages/runtime')).map((job) => job.name)).toEqual(RUNTIME_PARTS)
    expect(windows.jobs.every((job) => job.parts.every((part) => !part.check))).toBe(true)
    expect(runs(windows.jobs).desktop).toEqual(['apps/desktop: tests/runtime.test.ts'])
    expect([windows.e2e, windows.windowsE2e]).toEqual([false, false])
    expect(runs(plan(['packages/runtime/tests/words1.test.ts'], REPO, 'windows').jobs)).toEqual({
      'packages/runtime': ['packages/runtime: tests/words1.test.ts'],
    })
  })

  it('splits the runtime’s tests into up to six parts on Windows, and four on Linux', () => {
    const files: Record<string, string> = {
      ...FILES,
      ...Object.fromEntries(
        Array.from({ length: 300 }, (_, index) => [`packages/runtime/tests/more${index}.test.ts`, "import { start } from './support'"]),
      ),
    }
    const at = { files: Object.keys(files), read: (path: string) => files[path] ?? '' }
    const parts = (workflow: 'harness' | 'windows') =>
      plan(['packages/runtime/src/git.ts'], at, workflow).jobs.filter((job) => job.name.startsWith('packages/runtime')).length
    expect(parts('harness')).toBe(4)
    expect(parts('windows')).toBe(6)
  })

  it('runs Windows for main-process changes and shared tooling, leaving renderer-only work and docs out', () => {
    expect(runs(plan(['apps/desktop/src/main/keyring.ts'], REPO, 'windows').jobs)).toEqual({
      desktop: ['apps/desktop: tests/keyring.test.ts'],
    })
    for (const changed of [
      ['apps/desktop/src/renderer/features/plan.ts'],
      ['packages/ui/src/chrome/TaskHeader/TaskHeader.tsx'],
      ['README.md'],
    ])
      expect(plan(changed, REPO, 'windows').jobs).toEqual([])
    for (const changed of [['bun.lock'], ['.github/workflows/windows.yml'], ['packages/testing/src/setup/files.ts'], ['*']])
      expect(plan(changed, REPO, 'windows').jobs.length).toBeGreaterThan(0)
  })

  it('runs nothing for docs, a README or release notes no test reads', () => {
    const changed = ['docs/plans/tests-that-hold.md', 'README.md', 'packages/ui/README.md', 'apps/desktop/release-notes/0.6.0.md']
    for (const workflow of ['harness', 'desktop', 'ui'] as const)
      expect(plan(changed, REPO, workflow)).toMatchObject({ jobs: [], e2e: false, windowsE2e: false })
  })

  it('runs everything when the lockfile, @althar/testing or a workflow changes, or what changed is unknown', () => {
    for (const changed of [['bun.lock'], ['*'], ['packages/testing/src/index.ts'], ['.github/workflows/desktop.yml']]) {
      expect(plan(changed, REPO, 'desktop')).toMatchObject({ e2e: true, windowsE2e: true })
      expect(runs(plan(changed, REPO, 'desktop').jobs)).toEqual({ 'apps/desktop': ['apps/desktop checked: all'] })
      expect(runs(plan(changed, REPO, 'harness').jobs)).toEqual({
        packages: ['packages/domain checked: all', 'packages/provider-adapters checked: all', 'packages/testing checked: '],
        ...Object.fromEntries(RUNTIME_PARTS.map((name, index) => [name, [`packages/runtime${index === 0 ? ' checked' : ''}: all`]])),
      })
    }
  })

  it('runs a test helper’s change in the tests that use it, with no end-to-end run', () => {
    const changed = ['packages/runtime/tests/support.ts']
    expect(plan(changed, REPO, 'harness').jobs.map((job) => job.name)).toEqual(RUNTIME_PARTS)
    expect(plan(changed, REPO, 'harness').jobs[0]?.parts[0]?.tests).toHaveLength(160)
    // The app doesn't use the tests' support, and the packages that build on the runtime don't see it.
    expect(plan(changed, REPO, 'desktop')).toEqual({ why: [], jobs: [], e2e: false, windowsE2e: false })
  })

  it('runs one changed test alone', () => {
    expect(runs(plan(['packages/runtime/tests/words1.test.ts'], REPO, 'harness').jobs)).toEqual({
      'packages/runtime': ['packages/runtime checked: tests/words1.test.ts'],
    })
  })

  it('takes a file nothing reaches for its whole package', () => {
    const harness = plan(['packages/runtime/src/unused.ts'], REPO, 'harness')
    expect(harness.why).toEqual(['packages/runtime/src/unused.ts reaches no test and not the app: it stands for all of packages/runtime.'])
    expect(harness.jobs[0]?.parts[0]?.tests).toBe('all')
    // Said once for the package, however many of its files do.
    expect(plan(['packages/runtime/src/unused.ts', 'packages/runtime/package.json'], REPO, 'harness').why).toEqual(harness.why)
    // Every test that reaches the runtime runs too.
    expect(runs(plan(['packages/runtime/src/unused.ts'], REPO, 'desktop').jobs)).toEqual({
      'apps/desktop': ['apps/desktop checked: tests/runtime.test.ts'],
    })
  })

  it('takes a package’s config or test setup for every test of it, and every test that reaches it', () => {
    for (const changed of [['packages/ui/vite.config.ts'], ['packages/ui/tests/setup.ts']])
      expect(runs(plan(changed, REPO, 'ui').jobs)).toEqual({ 'packages/ui': ['packages/ui checked: all'] })
    expect(runs(plan(['packages/ui/vite.config.ts'], REPO, 'desktop').jobs)).toEqual({
      'apps/desktop': ['apps/desktop checked: tests/home.test.tsx'],
    })
    // Its tests' setup is its own: what builds on it sees nothing new to check.
    expect(runs(plan(['packages/ui/tests/setup.ts'], REPO, 'desktop').jobs)).toEqual({
      'apps/desktop': ['apps/desktop: tests/home.test.tsx'],
    })
  })

  it('follows the fake agent, which tests start by its path, to the tests that start it', () => {
    expect(plan(['packages/provider-adapters/src/testing/fakeAgentMain.ts'], REPO, 'harness').jobs.map((job) => job.name)).toEqual([
      'packages',
      ...RUNTIME_PARTS,
    ])
  })

  it('runs no end-to-end run on a draft, and all that the change reaches once it is ready', () => {
    const changed = ['packages/runtime/src/git.ts']
    const draft = plan(changed, REPO, 'desktop', { draft: true })
    expect(draft).toMatchObject({ e2e: false, windowsE2e: false, why: ['A draft: the end-to-end runs wait until it is ready for review.'] })
    // The checks and the unit tests run on a draft as on any pull request.
    expect(draft.jobs).toEqual(plan(changed, REPO, 'desktop').jobs)
    expect(plan(changed, REPO, 'desktop', { draft: false })).toMatchObject({ e2e: true, windowsE2e: true })
  })

  it('leaves a change to specs alone to stress.yml, but runs everything for their support, and Windows’ smoke test for its own', () => {
    expect(plan(['apps/desktop/e2e/home.spec.ts'], REPO, 'desktop')).toMatchObject({ e2e: false, windowsE2e: false })
    expect(plan(['apps/desktop/e2e/support.ts'], REPO, 'desktop')).toMatchObject({ e2e: true, windowsE2e: true })
    expect(plan(['apps/desktop/e2e/smoke.spec.ts'], REPO, 'desktop')).toMatchObject({ e2e: false, windowsE2e: true })
  })
})

describe('what a workflow is given', () => {
  let dir = ''
  let out: Array<string> = []

  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), 'althar-plan-'))
    out = []
    vi.spyOn(process.stdout, 'write').mockImplementation((chunk) => {
      out.push(String(chunk))
      return true
    })
  })

  afterEach(() => {
    vi.restoreAllMocks()
    removeTreeSync(dir)
  })

  /** The plan `workflow` writes for a change, in this environment: its outputs, by name, and its summary. */
  const written = (workflow: Workflow, changed: ReadonlyArray<string>, env: Record<string, string> = {}, repo: Repository = REPO) => {
    const list = join(dir, 'changed')
    writeFileSync(list, `${changed.join('\n')}\n`)
    const output = join(dir, `output-${workflow}`)
    const summary = join(dir, `summary-${workflow}`)
    expect(command(['plan', workflow, list], { GITHUB_OUTPUT: output, GITHUB_STEP_SUMMARY: summary, ...env }, () => repo)).toBe(true)
    const outputs = Object.fromEntries(
      readFileSync(output, 'utf8')
        .trim()
        .split('\n')
        .map((line) => [line.slice(0, line.indexOf('=')), JSON.parse(line.slice(line.indexOf('=') + 1)) as unknown]),
    )
    return { outputs, summary: readFileSync(summary, 'utf8') }
  }

  it('writes a pull request’s plan for its jobs, and says what each runs and why', () => {
    const { outputs, summary } = written('desktop', ['apps/desktop/src/main/keyring.ts'])
    expect(outputs).toEqual({
      jobs: [{ name: 'apps/desktop', parts: [{ dir: 'apps/desktop', check: true, tests: ['tests/keyring.test.ts'] }] }],
      any: true,
      runtime: false,
      coverage: [],
      e2e: true,
      'windows-e2e': true,
    })
    expect(summary).toBe(
      [
        '### What desktop runs',
        '',
        '- apps/desktop: checks, 1 of its tests',
        "- The end-to-end run: yes. Windows' smoke test: yes.",
        '',
      ].join('\n'),
    )
    expect(out).toEqual([`${summary}\n`])
  })

  it('leaves a ready pull request’s tests to the coverage gates of the packages it changes, the runtime’s too', () => {
    const files = {
      ...FILES,
      'packages/domain/package.json': json({ name: '@althar/domain', scripts: { 'test:coverage': 'vp test run --coverage' } }),
    }
    const repo = { files: Object.keys(files), read: (path: string) => files[path as keyof typeof files] ?? '' }
    const { outputs, summary } = written('harness', ['packages/domain/src/ids.ts'], { COVERAGE: 'true' }, repo)
    expect(outputs).toMatchObject({ runtime: true, coverage: ['packages/domain'] })
    expect(outputs.jobs).toEqual([
      {
        name: 'packages',
        parts: [
          { dir: 'packages/domain', check: true, tests: [] },
          { dir: 'packages/provider-adapters', check: true, tests: [] },
        ],
      },
      { name: 'packages/runtime checks', parts: [{ dir: 'packages/runtime', check: true, tests: [] }] },
    ])
    expect(summary).toContain('- The runtime’s full suite runs once with coverage; its selected tests are covered there.\n')
    expect(summary).toContain('- packages/domain: its whole suite, with its coverage gate, in a job of its own.\n')
    // A draft measures nothing, and runs what the change reaches.
    expect(written('harness', ['packages/domain/src/ids.ts'], {}, repo).outputs).toMatchObject({ coverage: [] })
  })

  it('says a change that reaches nothing runs nothing, and a draft no end-to-end run', () => {
    const { outputs, summary } = written('ui', ['README.md'])
    expect(outputs).toMatchObject({ jobs: [], any: false })
    expect(summary).toBe('### What ui runs\n\n- No checks or tests: nothing it changed reaches them.\n')
    expect(written('windows', ['README.md']).outputs).toMatchObject({ jobs: [], any: false })
    const draft = written('desktop', ['apps/desktop/src/main/keyring.ts'], { DRAFT: 'true' })
    expect(draft.outputs).toMatchObject({ e2e: false, 'windows-e2e': false })
    expect(draft.summary).toContain(
      "- A draft: the end-to-end runs wait until it is ready for review.\n- apps/desktop: checks, 1 of its tests\n- The end-to-end run: no. Windows' smoke test: no.\n",
    )
  })

  it('writes the merge queue’s share of each entry, and what the group changes where the entries can’t be told apart', () => {
    const entries = join(dir, 'entries.json')
    writeFileSync(
      entries,
      json([
        { pr: 2, changes: ['packages/ui/src/chrome/TaskHeader/TaskHeader.tsx'], since: ['apps/desktop/src/renderer/features/home.tsx'] },
      ]),
    )
    const changed = ['packages/ui/src/chrome/TaskHeader/TaskHeader.tsx', 'apps/desktop/src/renderer/features/home.tsx']
    const queued = written('desktop', changed, { QUEUE_ENTRIES: entries })
    expect(queued.outputs).toMatchObject({ e2e: false, 'windows-e2e': false })
    expect(queued.outputs.jobs).toEqual([
      { name: 'apps/desktop', parts: [{ dir: 'apps/desktop', check: true, tests: ['tests/home.test.tsx'] }] },
    ])
    expect(queued.summary).toContain('- #2, and the 1 files that landed beneath it since it branched, both reach 1 tests here')
    writeFileSync(entries, '[]')
    expect(written('desktop', changed, { QUEUE_ENTRIES: entries }).outputs).toMatchObject({ e2e: true })
    expect(written('desktop', changed, { QUEUE_ENTRIES: '' }).outputs).toMatchObject({ e2e: true })
  })

  it('runs each part’s checks and its tests, by file or folder and its share of a split package, and says each that failed', () => {
    const ran: Array<string> = []
    const bun = (args: ReadonlyArray<string>, cwd: string) => {
      ran.push(`${cwd}: bun ${args.join(' ')}`)
      return cwd === 'packages/ui' && args[1] === 'check' ? 1 : 0
    }
    const jobs = [
      { name: 'packages/runtime 2/4', parts: [{ dir: 'packages/runtime', check: false, tests: 'all', shard: '2/4' }] },
      {
        name: 'packages/ui',
        parts: [{ dir: 'packages/ui', check: true, tests: ['tests/Button.test.tsx', 'tests/TaskHeader.test.tsx'] }],
      },
      {
        name: 'apps/desktop',
        parts: [
          { dir: 'apps/desktop', check: true, tests: [] },
          {
            dir: 'apps/desktop',
            check: false,
            tests: ['tests/home.test.tsx', 'tests/keyring.test.ts', 'tests/plan.test.ts', 'tests/runtime.test.ts'],
          },
        ],
      },
    ]
    expect(command(['run'], { PLAN: json(jobs) }, () => REPO, bun)).toBe(false)
    expect(ran).toEqual([
      'packages/runtime: bun run test --shard=2/4',
      'packages/ui: bun run check',
      // Every part runs, though one before it failed.
      'packages/ui: bun run test --passWithNoTests tests/Button.test.tsx tests/TaskHeader.test.tsx',
      'apps/desktop: bun run check',
      'apps/desktop: bun run test --passWithNoTests tests/',
    ])
    expect(out.filter((line) => line.startsWith('::'))).toEqual([
      '::group::packages/runtime: all its tests, part 2/4\n',
      '::endgroup::\n',
      '::group::packages/ui: checks, 2 of its tests\n',
      '::endgroup::\n',
      '::group::apps/desktop: checks, 0 of its tests\n',
      '::endgroup::\n',
      '::group::apps/desktop: 4 of its tests\n',
      '::endgroup::\n',
      '::error::Failed: packages/ui\n',
    ])
    // A job of a matrix is given alone.
    const one = { name: 'apps/desktop', parts: [{ dir: 'apps/desktop', check: true, tests: [] }] }
    expect(
      command(
        ['run'],
        { PLAN: json(one) },
        () => REPO,
        () => 0,
      ),
    ).toBe(true)
  })

  it('does nothing it isn’t asked: no plan for a workflow it doesn’t know or without GITHUB_OUTPUT, and no run without a PLAN', () => {
    const list = join(dir, 'changed')
    writeFileSync(list, 'apps/desktop/src/main/keyring.ts\n')
    const output = join(dir, 'output')
    const repo = () => {
      throw new Error('Nothing should read the repository.')
    }
    const runs = () => {
      throw new Error('Nothing should run.')
    }
    expect(command(['plan', 'e2e', list], { GITHUB_OUTPUT: output }, repo, runs)).toBe(true)
    expect(command(['plan', 'desktop'], { GITHUB_OUTPUT: output }, repo, runs)).toBe(true)
    expect(command(['plan', 'desktop', list], {}, repo, runs)).toBe(true)
    expect(command(['run'], {}, repo, runs)).toBe(true)
    expect(command([], { PLAN: '[]' }, repo, runs)).toBe(true)
    expect(out).toEqual([])
  })
})

describe('the tests a part is given', () => {
  const all = ['tests/api/one.test.ts', 'tests/api/two.test.ts', 'tests/kit/three.test.ts', 'tests/kit/four.test.ts']

  it('names a folder once where all its tests are chosen, and the rest by file', () => {
    expect(batches(['tests/api/one.test.ts', 'tests/api/two.test.ts', 'tests/kit/three.test.ts'], all)).toEqual([
      ['tests/api/', 'tests/kit/three.test.ts'],
    ])
  })

  it('names no folder whose name a test not chosen holds, elsewhere in its path', () => {
    const nested = ['tests/api/one.test.ts', 'tests/kit/tests/api/two.test.ts']
    expect(batches(['tests/api/one.test.ts'], nested)).toEqual([['tests/api/one.test.ts']])
  })

  it('puts what is too long for one command on more, each within the limit and all named once', () => {
    const many = Array.from({ length: 400 }, (_, index) => `tests/area${index % 40}/test${index}.test.ts`)
    // A third of each folder's tests: no folder is named for them all.
    const chosen = many.filter((_, index) => index % 3 === 0)
    const given = batches(chosen, many, 1_000)
    expect(given.length).toBeGreaterThan(1)
    for (const batch of given) expect(batch.join(' ').length).toBeLessThanOrEqual(1_000)
    expect(given.flat().toSorted()).toEqual(chosen.toSorted())
  })

  it('gives no command where no test is chosen', () => {
    expect(batches([], all)).toEqual([])
  })
})

describe('what a file names', () => {
  it('reads imports and re-exports, mocks, CSS, globs and paths from where it is, but not imports of types alone', () => {
    const named = names(
      'packages/ui/tests/x.test.tsx',
      [
        "import type { Story } from '../src/storybook/types'",
        "import { type Id, Button } from '../src/primitives/Button/Button'",
        "export * from './more'",
        "vi.mock('../src/clock', () => ({}))",
        "const raw = import.meta.glob('../src/**/*.tsx', { query: '?raw' })",
        "const tokens = readFileSync(join(import.meta.dirname, '../src/styles', 'tokens.css'))",
        'const page = resolve(import.meta.dirname, `../public${image}`)',
        "const fake = new URL('./fake.ts', import.meta.url)",
        'const require = createRequire(import.meta.url)',
      ].join('\n'),
    )
    expect(named.specifiers).toEqual(['../src/primitives/Button/Button', './more', '../src/clock'])
    expect(named.prefixes).toEqual([
      'packages/ui/tests/fake.ts',
      'packages/ui/src/',
      'packages/ui/src/styles/tokens.css',
      'packages/ui/public',
    ])
    expect(named.anywhere).toBe(false)
  })

  it('reads anything in its package when it builds a path from where it is some other way', () => {
    expect(names('apps/desktop/src/main/main.ts', 'const here = import.meta.dirname').anywhere).toBe(true)
    expect(names('apps/desktop/scripts/load.ts', 'await import(pathToFileURL(file).href)').anywhere).toBe(true)
  })

  it('reads under the folder a glob starts from, and anything in its package where the glob isn’t written out', () => {
    expect(names('packages/ui/tests/x.test.tsx', "import.meta.glob(['../src/**/*.tsx', '!../src/**/*.stories.tsx'])")).toEqual({
      specifiers: [],
      prefixes: ['packages/ui/src/'],
      anywhere: false,
    })
    for (const source of [
      'import.meta.glob(patterns)',
      "import.meta.glob(['../src/*.tsx', more])",
      'import.meta.glob(`../src/${area}/*.tsx`)',
    ])
      expect(names('packages/ui/tests/x.test.tsx', source).anywhere).toBe(true)
  })
})

describe('the packages', () => {
  it('are each folder’s package.json that names one, whose exports lead through their conditions', () => {
    const files: Record<string, string> = {
      'packages/kit/package.json': json({
        name: '@althar/kit',
        exports: { '.': { types: './src/index.d.ts', default: './src/index.ts' }, './gone': null },
      }),
      'packages/kit/src/index.ts': 'export const kit = 1',
      'packages/broken/package.json': '{ "name": ',
      'packages/unnamed/package.json': json({ private: true }),
      'apps/site/package.json': json({ name: '@althar/site', dependencies: { '@althar/kit': 'workspace:*' } }),
      'apps/site/tests/kit.test.ts': "import { kit } from '@althar/kit'",
    }
    const known = graph({ files: Object.keys(files), read: (path) => files[path] ?? '' })
    expect(known.packages.map((one) => one.dir)).toEqual(['packages/kit', 'apps/site'])
    expect(known.importers.get('packages/kit/src/index.ts')).toEqual(new Set(['apps/site/tests/kit.test.ts']))
  })
})

describe('this repository', () => {
  const repo = repository(join(import.meta.dirname, '../../../..'))
  const known = graph(repo)

  it('runs the guard of the specs’ imports with the app’s tests when a change reaches a spec, as nearly any but docs does', () => {
    const guard = (changed: ReadonlyArray<string>) =>
      plan(changed, repo, 'desktop')
        .jobs.flatMap((job) => job.parts)
        .find((part) => part.dir === 'packages/testing')
    expect(guard(['apps/desktop/e2e/smoke.spec.ts'])).toEqual({
      dir: 'packages/testing',
      check: false,
      tests: ['tests/e2eImports.test.ts'],
    })
    // The kit's device helpers, which the specs' support imports.
    expect(guard(['packages/ui/src/foundations/device.ts'])?.tests).toEqual(['tests/e2eImports.test.ts'])
    // What the app's support reads by its path, the app's own files, may be what a spec imports.
    expect(guard(['apps/desktop/src/renderer/features/settings/sections.ts'])?.tests).toEqual(['tests/e2eImports.test.ts'])
    expect(guard(['README.md'])).toBeUndefined()
  })

  it('runs none of the runtime’s tests for a change it doesn’t reach, though a script reads from the root', () => {
    const runtime = (changed: ReadonlyArray<string>) =>
      plan(changed, repo, 'harness')
        .jobs.flatMap((job) => job.parts)
        .filter((part) => part.dir === 'packages/runtime')
        .flatMap((part) => part.tests)
    // provider-adapters' pin script reads bun.lock from the root by a path built as it runs, which names nothing: taken
    // as reading every file, it brought every test of the runtime, which builds on provider-adapters, to any change.
    expect(runtime(['apps/site/src/content/facts.ts'])).toEqual([])
    expect(runtime(['apps/desktop/src/renderer/features/phones/usePairing.ts']).length).toBeLessThan(10)
  })

  it('runs that guard in the merge queue when both an entry and what landed beneath it reach a spec', () => {
    const guard = (changes: ReadonlyArray<string>, since: ReadonlyArray<string>) =>
      queuePlan([{ pr: 1, changes, since }], repo, 'desktop')
        .jobs.flatMap((job) => job.parts)
        .find((part) => part.dir === 'packages/testing')
    expect(guard(['apps/desktop/e2e/smoke.spec.ts'], ['packages/ui/src/foundations/device.ts'])?.tests).toEqual([
      'tests/e2eImports.test.ts',
    ])
    // A spec that one of them reaches ran with the guard on its own pull request.
    expect(guard(['apps/desktop/e2e/smoke.spec.ts'], ['README.md'])).toBeUndefined()
  })
  /**
   * Illustrative code isn't part of the import graph: samples a story shows, a file a spec, the worktrees' vectors
   * or the native windows' seed writes into a test repository, prototypes, the small repositories of this file, the stress plan's, the night's
   * tending's and the mover's, the modules the runtime's structure test and the lint rules' cases give those rules to read,
   * the program the runtimes' comparison stands in for one, and the native kit's highlighting corpus, which is code to colour.
   */
  const sample = (one: string) =>
    /^(?:packages\/ui\/src\/fixtures\/|apps\/native\/crates\/kit\/tests\/syntax\/corpus\/|packages\/ui\/prototypes\/|apps\/desktop\/e2e\/outputs\.spec\.ts:|apps\/desktop\/tests\/scripts\/nativeRuntimes\.test\.ts:|apps\/native\/conformance\/windows\/seed\.ts:|packages\/testing\/tests\/(?:ci\/select|ci\/stress|quarantine\/tend|lintRules|structureMove)\.test\.ts:|packages\/runtime-conformance\/tests\/processRuntime\.test\.ts:|packages\/runtime\/tests\/(?:structure|workspace\/worktrees\/vectors\/worktreeVectors)\.test\.ts:)/.test(
      one,
    )

  it('has every relative import lead to a file', () => {
    expect(known.unresolved.filter((one) => !sample(one))).toEqual([])
    // What git doesn't have reads as nothing.
    expect(repo.read('packages/testing/src/gone.ts')).toBe('')
  })

  it('has every other import name a workspace package, a dependency or Node’s own', () => {
    // An import this doesn't know (an alias, say) would go unseen, and the tests that rest on it with it.
    expect(
      known.bare.filter((one) => !sample(one) && !known.dependencies.has(one.split(': ')[1] ?? '') && !isBuiltin(one.split(': ')[1] ?? '')),
    ).toEqual([])
  })
})
