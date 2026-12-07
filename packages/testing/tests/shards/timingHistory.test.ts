import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, test } from 'vite-plus/test'

import { removeTreeSync } from '../../src/setup/files'
import { refresh, timingHistory } from '../../src/shards/timingHistory'

const record = (milliseconds: number, platform = 'linux', file = 'apps/desktop/e2e/a.spec.ts') =>
  JSON.stringify({ platform, file, milliseconds })

test('sums a spec’s attempts per job, uses the median across jobs, and keeps OS timings separate', () => {
  expect(timingHistory([`${record(10)}\n${record(20)}`, record(50), record(900), record(100, 'win32')])).toEqual({
    linux: { 'apps/desktop/e2e/a.spec.ts': 50 },
    win32: { 'apps/desktop/e2e/a.spec.ts': 100 },
  })
  // Between two jobs, halfway; and each file and platform in order, whatever order the jobs gave them in.
  const b = 'packages/runtime/tests/b.test.ts'
  const history = timingHistory([
    `${record(30, 'linux', b)}\n${record(10)}\n${record(5, 'darwin')}`,
    `${record(41, 'linux', b)}\n${record(20)}`,
  ])
  expect(history).toEqual({ darwin: { 'apps/desktop/e2e/a.spec.ts': 5 }, linux: { 'apps/desktop/e2e/a.spec.ts': 15, [b]: 36 } })
  expect(Object.keys(history)).toEqual(['darwin', 'linux'])
  expect(Object.keys(history.linux ?? {})).toEqual(['apps/desktop/e2e/a.spec.ts', b])
})

test('refuses invalid data and paths instead of turning them into execution instructions', () => {
  for (const line of [record(-1), record(0), '{', JSON.stringify({ platform: 'linux', file: '../../a', milliseconds: 1 })])
    expect(() => timingHistory([line])).toThrow()
})

test('refreshes the durations from a run’s artifacts over those they held, and says which run they came from', () => {
  const dir = mkdtempSync(join(tmpdir(), 'althar-timings-'))
  try {
    const durations = join(dir, 'durations.json')
    writeFileSync(
      durations,
      JSON.stringify({
        source: 'an older run',
        platforms: { linux: { 'apps/desktop/e2e/a.spec.ts': 1, 'apps/desktop/e2e/old.spec.ts': 7 } },
      }),
    )
    const artifacts = join(dir, 'timings')
    mkdirSync(join(artifacts, 'test-timings-e2e-1'), { recursive: true })
    mkdirSync(join(artifacts, 'test-timings-windows'), { recursive: true })
    writeFileSync(join(artifacts, 'test-timings-e2e-1', 'timings.jsonl'), `${record(40)}\n${record(2)}\n`)
    writeFileSync(join(artifacts, 'test-timings-windows', 'timings.jsonl'), record(90, 'win32'))
    refresh(artifacts, 'post-merge run 7', durations)
    expect(JSON.parse(readFileSync(durations, 'utf8'))).toEqual({
      source: 'post-merge run 7',
      platforms: {
        linux: { 'apps/desktop/e2e/a.spec.ts': 42, 'apps/desktop/e2e/old.spec.ts': 7 },
        win32: { 'apps/desktop/e2e/a.spec.ts': 90 },
      },
    })
    // Without a source, the folder it read.
    refresh(artifacts, undefined, durations)
    expect(JSON.parse(readFileSync(durations, 'utf8'))).toMatchObject({ source: artifacts })
    // A run whose artifacts are gone leaves the durations as they were.
    mkdirSync(join(dir, 'empty'))
    expect(() => refresh(join(dir, 'empty'), 'post-merge run 8', durations)).toThrow('No timing artifacts found')
    expect(JSON.parse(readFileSync(durations, 'utf8'))).toMatchObject({ source: artifacts })
  } finally {
    removeTreeSync(dir)
  }
})
