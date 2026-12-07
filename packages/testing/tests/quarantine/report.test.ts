import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, beforeEach, describe, expect, test, vi } from 'vite-plus/test'

import type { Flaky } from '../../src/quarantine/flaky'
import { day, lapsesAt } from '../../src/quarantine/quarantine'
import { report } from '../../src/quarantine/report'
import { removeTreeSync } from '../../src/setup/files'

const NEW: Flaky = { runner: 'vitest', file: 'packages/runtime/tests/a.test.ts', name: 'new', error: 'expected 1 to be 2' }
const SEEN: Flaky = { runner: 'vitest', file: 'packages/runtime/tests/a.test.ts', name: 'seen' }
const HELD: Flaky = { runner: 'playwright', file: 'apps/desktop/e2e/home.spec.ts', name: 'held', error: 'boom', quarantined: 11 }

let dir = ''
const out: Array<string> = []

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'althar-report-'))
  out.length = 0
  vi.spyOn(process.stdout, 'write').mockImplementation((chunk) => {
    out.push(String(chunk))
    return true
  })
})

afterEach(() => {
  vi.restoreAllMocks()
  removeTreeSync(dir)
})

/** A job, on a pull request, whose reporters wrote these lines, and which read this quarantine as it started. */
const job = (lines: ReadonlyArray<Flaky | string>, more: Record<string, string> = {}) => {
  writeFileSync(join(dir, 'flaky.jsonl'), lines.map((line) => `${typeof line === 'string' ? line : JSON.stringify(line)}\n`).join(''))
  writeFileSync(join(dir, 'quarantine.json'), JSON.stringify({ issues: [], at: Date.now() }))
  return {
    GITHUB_SERVER_URL: 'https://github.com',
    GITHUB_REPOSITORY: 'AltharIDE/althar',
    GITHUB_RUN_ID: '99',
    GITHUB_SHA: 'tested',
    RUNNER_OS: 'Linux',
    GITHUB_JOB: 'unit',
    GITHUB_REF: 'refs/pull/1234/merge',
    FLAKY_REPORT: join(dir, 'flaky.jsonl'),
    QUARANTINE: join(dir, 'quarantine.json'),
    GITHUB_STEP_SUMMARY: join(dir, 'summary.md'),
    ...more,
  }
}

/**
 * GitHub, with these issues labelled flaky: what was written to it. A closed issue's fix is `fix-<number>`, and how the
 * tested commit compares with it is `compared`'s; one it has none for can't be asked.
 */
const github = (
  known: ReadonlyArray<{ number: number; title: string; state: 'OPEN' | 'CLOSED' }>,
  compared: Record<number, string> = {},
) => {
  const wrote: Array<ReadonlyArray<string>> = []
  const gh = (...args: ReadonlyArray<string>) => {
    if (args[0] === 'issue' && args[1] === 'list') return JSON.stringify(known)
    if (args[1] === 'graphql') {
      const number = Number(args.find((arg) => arg.startsWith('number='))?.slice('number='.length))
      if (compared[number] === undefined) throw new Error('gh: HTTP 502')
      return JSON.stringify({ data: { repository: { issue: { timelineItems: { nodes: [{ closer: { oid: `fix-${number}` } }] } } } } })
    }
    if (args[0] === 'api') return compared[Number(/compare\/fix-(\d+)\.\.\./.exec(args[1] ?? '')?.[1])] ?? ''
    wrote.push(args)
    return ''
  }
  return { gh, wrote }
}

const PULL = 'Linux, job unit, pull request #1234.\n\nhttps://github.com/AltharIDE/althar/actions/runs/99'
const FLAKY = `Failed, then passed on its retry: ${PULL}`
const QUARANTINED = `Failed, on its retry too, and didn't fail the job: it's quarantined while this is open. ${PULL}`

describe('what a job’s tests found', () => {
  test('files a new flaky test as an issue that says when its quarantine ends, and comments on the open issue of each other', () => {
    const { gh, wrote } = github([
      { number: 10, title: 'Flaky: packages/runtime/tests/a.test.ts › seen', state: 'OPEN' },
      { number: 11, title: 'Flaky: apps/desktop/e2e/home.spec.ts › held', state: 'OPEN' },
    ])
    const filed = Date.now()
    // A job that runs a test more than once reports it once.
    report(job([NEW, SEEN, HELD, NEW]), gh)
    expect(wrote.map((args) => args.slice(0, 3))).toEqual([
      ['label', 'create', 'flaky'],
      ['issue', 'create', '--title'],
      ['issue', 'comment', '10'],
      ['issue', 'comment', '11'],
    ])
    expect(wrote[1]?.slice(3, 6)).toEqual(['Flaky: packages/runtime/tests/a.test.ts › new', '--label', 'flaky'])
    const body = wrote[1]?.[7] ?? ''
    expect(body).toMatch(/^`packages\/runtime\/tests\/a\.test\.ts` › new failed in CI, then passed when it ran again\./)
    expect([day(lapsesAt({ opened: new Date(filed).toISOString() })), day(lapsesAt({ opened: new Date().toISOString() }))]).toContain(
      /The quarantine lasts until (\S+), a week/.exec(body)?.[1],
    )
    expect(body.endsWith(`\n\n${FLAKY}\n\nThe first run failed with:\n\n\`\`\`\nexpected 1 to be 2\n\`\`\``)).toBe(true)
    expect(wrote[2]).toEqual(['issue', 'comment', '10', '--body', FLAKY])
    expect(wrote[3]).toEqual(['issue', 'comment', '11', '--body', `${QUARANTINED}\n\nIt failed with:\n\n\`\`\`\nboom\n\`\`\``])
    // The quarantined test is on the job's summary, so its red doesn't read as a failure of the job.
    expect(readFileSync(join(dir, 'summary.md'), 'utf8')).toContain(
      '| `apps/desktop/e2e/home.spec.ts` › held | [#11](https://github.com/AltharIDE/althar/issues/11) |',
    )
    expect(out).toEqual([])
  })

  test('reopens a closed issue where the run had the change that closed it, and leaves it closed where it didn’t', () => {
    const { gh, wrote } = github(
      [
        { number: 20, title: 'Flaky: packages/runtime/tests/a.test.ts › seen', state: 'CLOSED' },
        { number: 21, title: 'Flaky: apps/desktop/e2e/home.spec.ts › held', state: 'CLOSED' },
        { number: 22, title: 'Flaky: packages/runtime/tests/a.test.ts › new', state: 'CLOSED' },
      ],
      { 20: 'ahead', 21: 'behind' },
    )
    const merge = 'refs/heads/gh-readonly-queue/main/pr-1234-0123456789abcdef'
    report(job([SEEN, HELD, NEW], { GITHUB_REF: merge, RUNNER_OS: 'Windows' }), gh)
    const queue = 'Windows, job unit, the merge queue, for #1234.\n\nhttps://github.com/AltharIDE/althar/actions/runs/99'
    expect(wrote.slice(1)).toEqual([
      ['issue', 'reopen', '20', '--comment', `Flaky again.\n\nFailed, then passed on its retry: ${queue}`],
      [
        'issue',
        'comment',
        '21',
        '--body',
        `This run did not contain the change that closed this issue; leaving it closed.\n\nFailed, on its retry too, and didn't fail the job: it's quarantined while this is open. ${queue}\n\nIt failed with:\n\n\`\`\`\nboom\n\`\`\``,
      ],
      // Where it can't tell, the failure stays in sight.
      [
        'issue',
        'reopen',
        '22',
        '--comment',
        `Flaky again.\n\nFailed, then passed on its retry: ${queue}\n\nThe first run failed with:\n\n\`\`\`\nexpected 1 to be 2\n\`\`\``,
      ],
    ])
    expect(out).toEqual(["::warning title=Flaky tests::Couldn't check whether #22's fix was tested: Error: gh: HTTP 502\n"])
  })

  test('says a run on a branch ran on it, and what the job doesn’t say as unknown', () => {
    const { gh, wrote } = github([{ number: 21, title: 'Flaky: apps/desktop/e2e/home.spec.ts › held', state: 'CLOSED' }], {
      21: 'identical',
    })
    report({ ...job([HELD]), GITHUB_REF: 'refs/heads/main', GITHUB_REF_NAME: 'main' }, gh)
    expect(wrote[1]).toEqual([
      'issue',
      'reopen',
      '21',
      '--comment',
      `Failed again.\n\n${QUARANTINED.replace('pull request #1234', 'main')}\n\nIt failed with:\n\n\`\`\`\nboom\n\`\`\``,
    ])
    const { gh: other, wrote: also } = github([{ number: 10, title: 'Flaky: packages/runtime/tests/a.test.ts › seen', state: 'OPEN' }])
    report({ ...job([SEEN]), RUNNER_OS: undefined, GITHUB_JOB: undefined, GITHUB_REF: undefined }, other)
    expect(also[1]?.[4]).toBe('Failed, then passed on its retry: CI, job ?, .\n\nhttps://github.com/AltharIDE/althar/actions/runs/99')
  })
})

describe('a job that found nothing to file', () => {
  test('asks nothing of GitHub, and writes no summary where it has nothing to say', () => {
    const { gh, wrote } = github([])
    const asked: Array<ReadonlyArray<string>> = []
    const counted = (...args: ReadonlyArray<string>) => {
      asked.push(args)
      return gh(...args)
    }
    report({ ...job([]), QUARANTINE: '' }, counted)
    report({ ...job([]), FLAKY_REPORT: undefined, QUARANTINE: undefined }, counted)
    expect(asked).toEqual([])
    expect(wrote).toEqual([])
    expect(existsSync(join(dir, 'summary.md'))).toBe(false)
  })

  test('never fails its job: it warns of what it couldn’t read, file or write, and goes on', () => {
    const failing = () => {
      throw new Error('gh: could not create issues in a fork')
    }
    report(job(['{ not json']), failing)
    report(job([NEW]), failing)
    // The quarantine it couldn't read, said on a summary it can't write.
    mkdirSync(join(dir, 'summary'))
    report({ ...job([]), QUARANTINE: join(dir, 'missing.json'), GITHUB_STEP_SUMMARY: join(dir, 'summary') }, failing)
    expect(out).toEqual([
      expect.stringMatching(/^::warning title=Flaky tests::Couldn't read what the tests reported: SyntaxError: /),
      "::warning title=Flaky tests::Couldn't file the flaky tests as issues: Error: gh: could not create issues in a fork\n",
      expect.stringMatching(/^::warning title=Quarantined tests::Couldn't write the job's summary: Error: EISDIR/),
    ])
  })
})
