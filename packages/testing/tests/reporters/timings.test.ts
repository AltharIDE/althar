import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, expect, test, vi } from 'vite-plus/test'

import { recordTiming } from '../../src/reporters/timings'
import { removeTreeSync } from '../../src/setup/files'

const root = join(import.meta.dirname, '../../../..')

// In CI the job names its own TEST_TIMINGS: what these record stays here.
afterEach(() => vi.unstubAllEnvs())

test('records a test file’s time from the repository’s root, with the run and job that measured it', () => {
  const dir = mkdtempSync(join(tmpdir(), 'althar-timings-'))
  try {
    const report = join(dir, 'timings', 'test-timings.jsonl')
    vi.stubEnv('TEST_TIMINGS', report)
    vi.stubEnv('GITHUB_RUN_ID', '41')
    vi.stubEnv('GITHUB_JOB', 'unit')
    recordTiming(join(root, 'packages/runtime/tests/limits.test.ts'), 1200)
    recordTiming(join(root, 'apps/desktop/e2e/home.spec.ts'), 30_000)
    expect(
      readFileSync(report, 'utf8')
        .trim()
        .split('\n')
        .map((line) => JSON.parse(line)),
    ).toEqual([
      { platform: process.platform, file: 'packages/runtime/tests/limits.test.ts', milliseconds: 1200, run: '41', job: 'unit' },
      { platform: process.platform, file: 'apps/desktop/e2e/home.spec.ts', milliseconds: 30_000, run: '41', job: 'unit' },
    ])
  } finally {
    removeTreeSync(dir)
  }
})

test('records nothing for a file that is no test, a time that is none, or a job that keeps no timings', () => {
  const dir = mkdtempSync(join(tmpdir(), 'althar-timings-'))
  try {
    const report = join(dir, 'test-timings.jsonl')
    vi.stubEnv('TEST_TIMINGS', report)
    recordTiming(join(root, 'packages/testing/tests/fixtures/once.fixture.ts'), 10)
    for (const milliseconds of [0, -5, Number.NaN, Infinity])
      recordTiming(join(root, 'packages/runtime/tests/limits.test.ts'), milliseconds)
    expect(existsSync(report)).toBe(false)
    vi.stubEnv('TEST_TIMINGS', undefined)
    recordTiming(join(root, 'packages/runtime/tests/limits.test.ts'), 10)
    expect(existsSync(report)).toBe(false)
  } finally {
    removeTreeSync(dir)
  }
})

test('says it couldn’t record a time, and goes on: a timing is never a reason to fail a test', () => {
  const dir = mkdtempSync(join(tmpdir(), 'althar-timings-'))
  const said: Array<string> = []
  const write = vi.spyOn(process.stderr, 'write').mockImplementation((chunk) => {
    said.push(String(chunk))
    return true
  })
  try {
    // A file where its folder should be.
    writeFileSync(join(dir, 'blocked'), '')
    vi.stubEnv('TEST_TIMINGS', join(dir, 'blocked', 'test-timings.jsonl'))
    expect(() => recordTiming(join(root, 'packages/runtime/tests/limits.test.ts'), 10)).not.toThrow()
    expect(said).toEqual([expect.stringMatching(/^Could not record test timing: Error: .*\n$/)])
  } finally {
    write.mockRestore()
    removeTreeSync(dir)
  }
})
