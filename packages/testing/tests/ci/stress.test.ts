import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test'

import { changedSince, command, moreRuns, plan, withoutRelativePaths } from '../../src/ci/stress'
import { removeTreeSync } from '../../src/setup/files'

describe('the stress plan', () => {
  it('repeats CLI and Node transport tests on Windows while keeping the Linux-only host on Linux', () => {
    const changed = ['apps/cli/tests/attachment.test.ts', 'packages/transport-node/tests/ssh.test.ts', 'apps/host/tests/ssh.test.ts']
    const planned = plan(changed, 'nightly')
    expect(planned.linux.parts.map((part) => part.dir)).toEqual(['apps/cli', 'packages/transport-node', 'apps/host'])
    expect(planned.windows.parts.map((part) => part.dir)).toEqual(['apps/cli', 'packages/transport-node'])
  })
  it('runs a changed test three times on a pull request, and twenty on Linux and ten on Windows at night', () => {
    const changed = ['packages/runtime/tests/limits.test.ts', 'packages/runtime/src/limits.ts']
    const parts = [{ dir: 'packages/runtime', files: ['tests/limits.test.ts'] }]
    expect(plan(changed).linux).toEqual({ parts, runs: 3, seconds: 900 })
    expect(plan(changed, 'nightly').linux).toEqual({ parts, runs: 20, seconds: 2400 })
    expect(plan(changed, 'nightly').windows).toEqual({ parts, runs: 10, seconds: 2400 })
    expect(plan(changed).specs.files).toEqual([])
  })

  it('gives each platform a whole number of runs for its time, Windows too, where a plan without seconds ran NaN', () => {
    const planned = plan(['packages/runtime/tests/limits.test.ts', 'packages/ui/tests/Menu.test.tsx'], 'nightly')
    for (const { parts, runs, seconds } of [planned.linux, planned.windows]) {
      const more = moreRuns(runs, 30, seconds / parts.length)
      expect(Number.isInteger(more)).toBe(true)
      expect(more).toBeGreaterThanOrEqual(2)
    }
  })

  it('runs each of many changed tests fewer times at night, never fewer than three on Linux and two on Windows', () => {
    const many = Array.from({ length: 40 }, (_, index) => `packages/runtime/tests/t${index}.test.ts`)
    expect(plan(many, 'nightly').linux.runs).toBe(5)
    expect(plan(many, 'nightly').windows.runs).toBe(2)
    expect(plan(many).linux.runs).toBe(3)
    const more = Array.from({ length: 150 }, (_, index) => `packages/runtime/tests/t${index}.test.ts`)
    expect(plan(more, 'nightly').linux.runs).toBe(3)
  })

  it("groups the tests by package, and leaves Windows those it doesn't run there", () => {
    const planned = plan(['apps/site/tests/og.test.ts', 'packages/ui/tests/Menu.test.tsx', 'packages/ui/tests/Select.test.tsx'])
    expect(planned.linux.parts).toEqual([
      { dir: 'apps/site', files: ['tests/og.test.ts'] },
      { dir: 'packages/ui', files: ['tests/Menu.test.tsx', 'tests/Select.test.tsx'] },
    ])
    expect(planned.windows.parts).toEqual([{ dir: 'packages/ui', files: ['tests/Menu.test.tsx', 'tests/Select.test.tsx'] }])
  })

  it('leaves out tests of real agents and accounts, fixtures and support files', () => {
    const planned = plan([
      'packages/runtime/tests/agents/claude.test.ts',
      'packages/connectors/tests/real/github.test.ts',
      'packages/testing/tests/fixtures/once.fixture.ts',
      'packages/runtime/tests/support.ts',
    ])
    expect(planned.linux.parts).toEqual([])
  })

  it('runs a changed spec twice on a pull request and up to five times at night, on up to four machines', () => {
    const changed = ['apps/desktop/e2e/limits.spec.ts', 'apps/desktop/e2e/support.ts', 'apps/desktop/e2e/real.spec.ts']
    expect(plan(changed).specs).toEqual({ files: ['e2e/limits.spec.ts'], runs: 2, shards: ['1/1'] })
    expect(plan(changed, 'nightly').specs).toEqual({ files: ['e2e/limits.spec.ts'], runs: 5, shards: ['1/1'] })
    const many = Array.from({ length: 30 }, (_, index) => `apps/desktop/e2e/s${index}.spec.ts`)
    expect(plan(many, 'nightly').specs.runs).toBe(2)
    expect(plan(many, 'nightly').specs.shards).toEqual(['1/4', '2/4', '3/4', '4/4'])
    expect(plan(many).specs.shards).toEqual(['1/4', '2/4', '3/4', '4/4'])
  })

  it('runs a slow file at night as many times as fit in its share of the time, never fewer than three, never more than planned', () => {
    // One file of 220 s, alone: ten runs fit in forty minutes, not twenty.
    expect(1 + moreRuns(20, 220, 2400)).toBe(10)
    // A fast one runs as many times as planned.
    expect(1 + moreRuns(20, 2, 2400)).toBe(20)
    // One slower than its whole share still runs three times, as on a pull request.
    expect(1 + moreRuns(20, 3000, 2400)).toBe(3)
    expect(1 + moreRuns(3, 220, 900)).toBe(3)
    expect(1 + moreRuns(20, 0, 2400)).toBe(20)
  })
})

describe('the stress run', () => {
  let out: Array<string> = []

  beforeEach(() => {
    out = []
    vi.spyOn(process.stdout, 'write').mockImplementation((chunk) => {
      out.push(String(chunk))
      return true
    })
  })

  afterEach(() => vi.restoreAllMocks())

  /** Bun, as each package's tests run under it: the runs asked for, and a status each, failing where `fails` says. */
  const bun = (fails: (cwd: string, repeats: string) => boolean = () => false) => {
    const ran: Array<string> = []
    return {
      ran,
      bun: (args: ReadonlyArray<string>, cwd: string) => {
        const repeats = args.find((arg) => arg.startsWith('--repeats=')) ?? ''
        ran.push(`${cwd} ${args.join(' ')}`)
        return fails(cwd, repeats) ? 1 : 0
      },
    }
  }

  it('runs each package’s tests once, then as many more times as planned, shuffled by the seed it says, with no retry', () => {
    const { ran, bun: runs } = bun()
    const parts = [
      { dir: 'packages/runtime', files: ['tests/limits.test.ts'] },
      { dir: 'packages/ui', files: ['tests/Menu.test.tsx', 'tests/Select.test.tsx'] },
    ]
    expect(command(['run'], { PLAN: JSON.stringify({ parts, runs: 3, seconds: 900 }), GITHUB_RUN_ID: '41' }, undefined, runs)).toBe(true)
    const flags = '--retry=0 --sequence.shuffle --sequence.seed=41 --passWithNoTests'
    expect(ran).toEqual([
      `packages/runtime run test --repeats=0 ${flags} tests/limits.test.ts`,
      `packages/runtime run test --repeats=1 ${flags} tests/limits.test.ts`,
      `packages/ui run test --repeats=0 ${flags} tests/Menu.test.tsx tests/Select.test.tsx`,
      `packages/ui run test --repeats=1 ${flags} tests/Menu.test.tsx tests/Select.test.tsx`,
    ])
    expect(out).toContain('Each test runs up to 3 times, shuffled with seed 41.\n')
    expect(out).toContain('packages/runtime: 3 runs in all.\n')
  })

  it('runs every package though one fails, and fails naming each that did', () => {
    const { ran, bun: runs } = bun((cwd, repeats) => cwd === 'apps/cli' || (cwd === 'packages/ui' && repeats !== '--repeats=0'))
    const parts = ['apps/cli', 'packages/ui', 'packages/runtime'].map((dir) => ({ dir, files: ['tests/a.test.ts'] }))
    expect(command(['run'], { PLAN: JSON.stringify({ parts, runs: 20, seconds: 2400 }) }, undefined, runs)).toBe(false)
    // A package that fails its first run isn't run again: it has failed already.
    expect(ran.map((line) => line.split(' --retry')[0])).toEqual([
      'apps/cli run test --repeats=0',
      'packages/ui run test --repeats=0',
      'packages/ui run test --repeats=18',
      'packages/runtime run test --repeats=0',
      'packages/runtime run test --repeats=18',
    ])
    expect(out.at(-1)).toBe(
      '::error::A changed test failed in one of its runs, in apps/cli, packages/ui. It fails sometimes: find why before it lands.\n',
    )
  })

  it('runs nothing of a plan without its runs or seconds, which would run each test once more and check nothing', () => {
    const { ran, bun: runs } = bun()
    const parts = [{ dir: 'packages/runtime', files: ['tests/limits.test.ts'] }]
    expect(command(['run'], { PLAN: JSON.stringify({ parts, runs: Number.NaN, seconds: 900 }) }, undefined, runs)).toBe(false)
    expect(command(['run'], { PLAN: JSON.stringify({ parts, runs: 3 }) }, undefined, runs)).toBe(false)
    expect(ran).toEqual([])
    expect(out).toEqual([
      '::error::The stress plan needs its runs and seconds, as numbers: {"runs":null,"seconds":900}.\n',
      '::error::The stress plan needs its runs and seconds, as numbers: {"runs":3}.\n',
    ])
  })

  it('writes its plan for the changed paths for the jobs that run it, and says it in the log', () => {
    const dir = mkdtempSync(join(tmpdir(), 'althar-stress-'))
    try {
      const list = join(dir, 'changed')
      writeFileSync(list, 'packages/runtime/tests/limits.test.ts\n\napps/desktop/e2e/limits.spec.ts\n')
      const output = join(dir, 'output')
      expect(command(['plan', list, 'nightly'], { GITHUB_OUTPUT: output })).toBe(true)
      const planned = plan(['packages/runtime/tests/limits.test.ts', 'apps/desktop/e2e/limits.spec.ts'], 'nightly')
      expect(readFileSync(output, 'utf8')).toBe(
        [
          `linux=${JSON.stringify(planned.linux)}`,
          `windows=${JSON.stringify(planned.windows)}`,
          `specs=${JSON.stringify(planned.specs)}`,
          'any-linux=true',
          'any-windows=true',
          'any-specs=true',
          '',
        ].join('\n'),
      )
      expect(JSON.parse(out.join(''))).toEqual(planned)
      writeFileSync(list, 'docs/plans/tests-that-hold.md\n')
      command(['plan', list], { GITHUB_OUTPUT: output })
      expect(readFileSync(output, 'utf8')).toContain('any-linux=false\nany-windows=false\nany-specs=false\n')
      // Without GITHUB_OUTPUT, there is nowhere to write it.
      const written = readFileSync(output, 'utf8')
      command(['plan', list], {})
      expect(readFileSync(output, 'utf8')).toBe(written)
    } finally {
      removeTreeSync(dir)
    }
  })

  it('shuffles by the first seed outside a workflow, prints what changed, and does nothing it isn’t asked', () => {
    const { ran, bun: runs } = bun()
    const parts = [{ dir: 'packages/runtime', files: ['tests/limits.test.ts'] }]
    expect(command(['run'], { PLAN: JSON.stringify({ parts, runs: 3, seconds: 900 }) }, undefined, runs)).toBe(true)
    expect(ran[0]).toContain('--sequence.seed=1 ')
    out = []
    const git = (args: ReadonlyArray<string>) => (args[0] === 'diff' ? 'A\tpackages/runtime/tests/new.test.ts\nA\tdocs/new.md\n' : '')
    expect(command(['changed', 'base'], {}, git)).toBe(true)
    expect(out).toEqual(['packages/runtime/tests/new.test.ts\ndocs/new.md\n'])
    out = []
    expect(command([], {}, git, runs)).toBe(true)
    expect(command(['run'], {}, git, runs)).toBe(true)
    expect(command(['changed'], {}, git, runs)).toBe(true)
    expect(out).toEqual([])
    expect(ran).toHaveLength(2)
  })
})

describe('what the stress run counts as changed', () => {
  it('leaves out what a move rewrites: relative paths, the folders of other files and the order of lines', () => {
    const before = `import { b } from '../src/b'\nimport { a } from '../src/a'\n// See src/area/a.ts.\nconst c = 'packages/c'`
    const after = `import { a } from '../../src/area/a'\nimport { b } from '../../src/area/b'\n// See a.ts.\nconst c = 'packages/c'`
    expect(withoutRelativePaths(before)).toBe(withoutRelativePaths(after))
    expect(withoutRelativePaths(`const c = 'packages/c'`)).not.toBe(withoutRelativePaths(`const c = 'packages/d'`))
  })

  it('counts what was added, and what was changed or moved besides the relative paths it names', () => {
    const files: Record<string, string> = {
      'base:tests/moved.test.ts': `import { a } from '../src/a'\nit('works', () => a())\n`,
      'HEAD:tests/area/moved.test.ts': `import { a } from '../../src/area/a'\nit('works', () => a())\n`,
      'base:tests/edited.test.ts': `import { b } from '../src/b'\nit('works', () => b())\n`,
      'HEAD:tests/area/edited.test.ts': `import { b } from '../../src/area/b'\nit('works again', () => b())\n`,
      'base:tests/changed.test.ts': `import { c } from '../src/c'\nit('works', () => c())\n`,
      'HEAD:tests/changed.test.ts': `import { c } from '../src/c'\nit('works, and more', () => c())\n`,
      'base:tests/repointed.test.ts': `import { d } from '../src/d'\nit('works', () => d())\n`,
      'HEAD:tests/repointed.test.ts': `import { d } from '../src/area/d'\nit('works', () => d())\n`,
    }
    const git = (args: ReadonlyArray<string>) =>
      args[0] === 'diff'
        ? [
            'A\ttests/new.test.ts',
            'M\ttests/changed.test.ts',
            'R097\ttests/moved.test.ts\ttests/area/moved.test.ts',
            'R090\ttests/edited.test.ts\ttests/area/edited.test.ts',
            '',
          ].join('\n')
        : (files[args[1] ?? ''] ?? '')
    expect(changedSince('base', git)).toEqual(['tests/new.test.ts', 'tests/changed.test.ts', 'tests/area/edited.test.ts'])
  })
})
