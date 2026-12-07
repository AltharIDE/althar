import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { describe, expect, it, vi } from 'vite-plus/test'

import { check, unmeasured } from '../../src/quarantine/workflows'
import { removeTreeSync } from '../../src/setup/files'

const quarantine = { uses: './.github/actions/flaky/quarantine' }

describe('the workflows', () => {
  it('names a job that measures coverage and reads the quarantine without running its lapsed tests', () => {
    expect(
      unmeasured({
        'harness.yml': {
          jobs: {
            coverage: { steps: [quarantine, { run: 'bun run test:coverage' }] },
            measured: { steps: [{ ...quarantine, with: { lapsed: 'run' } }, { run: 'bun run test:coverage --shard=1/4' }] },
          },
        },
        'post-merge.yml': {
          jobs: { packages: { steps: [quarantine, { env: { TESTS: 'test:coverage' }, run: 'bun run "$TESTS"' }] } },
        },
      }),
    ).toEqual(['harness.yml: coverage', 'post-merge.yml: packages'])
  })

  it('leaves a job that only tests, and one that measures coverage without the quarantine', () => {
    expect(
      unmeasured({
        'desktop.yml': {
          jobs: {
            unit: { steps: [quarantine, { run: 'bun run test' }] },
            merged: { steps: [{ run: 'bun run test:coverage --merge-reports=.vitest/blob' }] },
            none: {},
          },
        },
        'empty.yml': {},
      }),
    ).toEqual([])
  })

  it('checks every workflow in the folder, failing the queue on each job that would let a lapsed test fall out of its measurement', () => {
    const dir = mkdtempSync(join(tmpdir(), 'althar-workflows-'))
    const out: Array<string> = []
    const write = vi.spyOn(process.stdout, 'write').mockImplementation((chunk) => {
      out.push(String(chunk))
      return true
    })
    try {
      // JSON is YAML too: written so, Node reads them, where queue.yml runs this with Bun's YAML.
      const workflow = (lapsed?: string) =>
        JSON.stringify({ jobs: { coverage: { steps: [{ ...quarantine, with: { lapsed } }, { run: 'bun run test:coverage' }] } } })
      writeFileSync(join(dir, 'harness.yml'), workflow('skip'))
      writeFileSync(join(dir, 'ui.yml'), JSON.stringify({ jobs: { unit: { steps: [quarantine, { run: 'bun run test' }] } } }))
      writeFileSync(join(dir, 'README.md'), '# Workflows')
      expect(check(dir, JSON.parse)).toBe(false)
      expect(out).toEqual([
        '::error::harness.yml: coverage measures coverage and reads the quarantine without `lapsed: run`: a lapsed test would be skipped there, and what it covers fall out of the measurement.\n',
      ])
      writeFileSync(join(dir, 'harness.yml'), workflow('run'))
      expect(check(dir, JSON.parse)).toBe(true)
      expect(out.at(-1)).toBe('Every job that measures coverage runs its lapsed tests (2 workflows).\n')
    } finally {
      write.mockRestore()
      removeTreeSync(dir)
    }
  })
})
