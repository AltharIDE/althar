import { mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, expect, test, vi } from 'vite-plus/test'

import { record, said } from '../../src/quarantine/flaky'
import { removeTreeSync } from '../../src/setup/files'

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllEnvs()
})

test('says an error by its message and its first three frames in the repository’s own code, short enough for an issue', () => {
  const stack = [
    'Error: expected 1 to be 2',
    '    at node:internal/process/task_queues:95:5',
    '    at Object.run (/repo/node_modules/vitest/dist/runner.js:1:1)',
    '    at <anonymous>',
    '    at first (/repo/packages/runtime/src/a.ts:1:1)',
    '    at second (/repo/packages/runtime/src/b.ts:2:2)',
    '    at third (/repo/packages/runtime/tests/c.test.ts:3:3)',
    '    at fourth (/repo/packages/runtime/tests/d.test.ts:4:4)',
  ].join('\n')
  expect(said({ message: 'expected 1 to be 2', stack })).toBe(
    [
      'expected 1 to be 2',
      '    at first (/repo/packages/runtime/src/a.ts:1:1)',
      '    at second (/repo/packages/runtime/src/b.ts:2:2)',
      '    at third (/repo/packages/runtime/tests/c.test.ts:3:3)',
    ].join('\n'),
  )
  expect(said({ message: 'x'.repeat(2000) })).toHaveLength(1500)
  // Nothing to say is nothing said.
  expect(said(undefined)).toBeUndefined()
  expect(said({})).toBeUndefined()
  expect(said({ message: '', stack: '    at node:internal/main:1:1' })).toBeUndefined()
})

test('says a quarantined test’s failure on the run, escaped for an annotation, and on the line CI files it from', () => {
  const dir = mkdtempSync(join(tmpdir(), 'althar-flaky-'))
  const out: Array<string> = []
  vi.spyOn(process.stdout, 'write').mockImplementation((chunk) => {
    out.push(String(chunk))
    return true
  })
  try {
    const report = join(dir, 'flaky.jsonl')
    vi.stubEnv('FLAKY_REPORT', report)
    const test1 = { runner: 'vitest', file: 'packages/runtime/tests/a.test.ts', name: 'reaches 50%', quarantined: 7 } as const
    record(test1)
    expect(out).toEqual([
      "::warning file=packages/runtime/tests/a.test.ts,title=Quarantined test::reaches 50%25 failed, and doesn't fail the job: it is quarantined while #7 is open.\n",
    ])
    expect(JSON.parse(readFileSync(report, 'utf8'))).toEqual(test1)
    // A job that files nothing only warns.
    vi.stubEnv('FLAKY_REPORT', '')
    record({ ...test1, error: 'expected 1\r\nto be 2' })
    expect(out[1]).toContain('is open.%0Aexpected 1%0D%0Ato be 2\n')
    expect(readFileSync(report, 'utf8').trim().split('\n')).toHaveLength(1)
  } finally {
    removeTreeSync(dir)
  }
})
