import { mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { FullConfig, Suite, TestCase, TestResult } from '@playwright/test/reporter'
import { afterEach, beforeEach, expect, test, vi } from 'vite-plus/test'

import { titleOf } from '../../src/quarantine/flaky'
import type { Quarantine } from '../../src/quarantine/quarantine'
import PlaywrightReporter from '../../src/reporters/playwright'
import { removeTreeSync } from '../../src/setup/files'

const root = join(import.meta.dirname, '../../../..')

/** A spec's test as the reporter sees it: titled under its file, with what each try did. */
const spec = (title: string, ...results: ReadonlyArray<Partial<TestResult>>) =>
  ({
    ok: () => results.at(-1)?.status === 'passed',
    titlePath: () => ['', '', 'graph.spec.ts', 'a lane', title],
    location: { file: join(root, 'apps/desktop/e2e/graph.spec.ts'), line: 1, column: 1 },
    results,
  }) as unknown as TestCase

let dir = ''
const said: Array<string> = []

// What it writes stays here: in CI, the job's FLAKY_REPORT and TEST_TIMINGS would read it as ours.
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'althar-playwright-'))
  vi.stubEnv('FLAKY_REPORT', join(dir, 'flaky.jsonl'))
  vi.stubEnv('TEST_TIMINGS', join(dir, 'timings.jsonl'))
  vi.stubEnv('GITHUB_WORKSPACE', root)
  said.length = 0
  vi.spyOn(process.stdout, 'write').mockImplementation((chunk) => {
    said.push(String(chunk))
    return true
  })
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllEnvs()
  removeTreeSync(dir)
})

const lines = (name: string) =>
  readFileSync(join(dir, name), 'utf8')
    .trim()
    .split('\n')
    .map((line) => JSON.parse(line) as Record<string, unknown>)

test('reports a spec that failed, then passed on its retry, with what it failed with first, and keeps each try’s time', () => {
  const reporter = new PlaywrightReporter({ quarantine: undefined })
  const flaky = spec('for each agent', { status: 'failed', error: { message: 'first', stack: '' } }, { status: 'passed' })
  reporter.onTestEnd(flaky, { status: 'failed', retry: 0, duration: 300 } as TestResult)
  reporter.onTestEnd(flaky, { status: 'passed', retry: 1, duration: 200 } as TestResult)
  reporter.onTestEnd(spec('at once', { status: 'passed' }), { status: 'passed', retry: 0, duration: 100 } as TestResult)
  expect(lines('flaky.jsonl')).toEqual([
    { runner: 'playwright', file: 'apps/desktop/e2e/graph.spec.ts', name: 'a lane › for each agent', error: 'first' },
  ])
  expect(said).toEqual([
    '::warning file=apps/desktop/e2e/graph.spec.ts,title=Flaky test::a lane › for each agent failed, then passed on its retry.%0Afirst\n',
  ])
  expect(lines('timings.jsonl').map(({ file, milliseconds }) => [file, milliseconds])).toEqual([
    ['apps/desktop/e2e/graph.spec.ts', 300],
    ['apps/desktop/e2e/graph.spec.ts', 200],
    ['apps/desktop/e2e/graph.spec.ts', 100],
  ])
})

test('leaves a run failed that stopped at its most failures, where the tests it never ran may have failed too', async () => {
  const failed = spec(
    'for each agent',
    { status: 'failed', error: { message: 'first' } },
    { status: 'failed', error: { message: 'again' } },
  )
  const quarantine: Quarantine = {
    issues: [
      {
        number: 7,
        title: titleOf({ file: 'apps/desktop/e2e/graph.spec.ts', name: 'a lane › for each agent' }),
        opened: new Date().toISOString(),
        by: 'github-actions[bot]',
        labels: ['flaky'],
      },
    ],
    at: Date.now(),
  }
  const end = async (maxFailures: number) => {
    const reporter = new PlaywrightReporter({ quarantine })
    reporter.onBegin({ maxFailures } as FullConfig, { allTests: () => [failed] } as unknown as Suite)
    return reporter.onEnd({ status: 'failed', startTime: new Date(0), duration: 0 })
  }
  expect(await end(0)).toEqual({ status: 'passed' })
  expect(await end(2)).toEqual({ status: 'passed' })
  expect(await end(1)).toBeUndefined()
  // A run that ended before it began has nothing to let through.
  expect(await new PlaywrightReporter({ quarantine }).onEnd({ status: 'failed', startTime: new Date(0), duration: 0 })).toBeUndefined()
})
