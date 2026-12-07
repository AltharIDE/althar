import type { Gate, Run } from '@althar/connectors'
import { describe, expect, it } from 'vitest'

import { approvalOf, waitingGate } from '../../../src/workflow/pullRequests/errandOutcome'

/*
 * What an approval step asks of a tag's runs, and the gate it waits for there now: its workflow's newest run, and the gate it
 * names, by name in any case. One kept without its workflow, as older versions kept it, waits for no gate of another's.
 */

const gate = (name: string, approvable = true): Gate => ({ id: name, name, kind: 'environment', approvable, url: null })

const run = (id: string, name: string, gates: ReadonlyArray<Gate>): Run => ({
  id,
  name,
  ref: 'v0.11.0',
  sha: null,
  state: 'running',
  url: null,
  gates,
})

describe('what an approval step asks', () => {
  it('reads its tag, and its workflow and gate in lower case, trimmed', () => {
    expect(approvalOf({ tag: 'v0.11.0', workflow: ' Release ', gate: 'Production' })).toEqual({
      tag: 'v0.11.0',
      workflow: 'release',
      gate: 'production',
    })
  })

  it('names none of them where they are missing, empty or not words', () => {
    expect(approvalOf({ tag: 11, workflow: '  ', gate: 3 })).toEqual({ tag: null, workflow: null, gate: null })
    expect(approvalOf({})).toEqual({ tag: null, workflow: null, gate: null })
  })
})

describe('the gate an approval waits for', () => {
  const runs = [
    run('2', 'Release', [gate('staging'), gate('Production')]),
    run('1', 'release', [gate('production')]),
    run('3', 'tests', [gate('any')]),
  ]

  it('is the one it names on its workflow’s newest run, or that run’s first where it names none', () => {
    expect(waitingGate(runs, { tag: 'v0.11.0', workflow: 'release', gate: 'production' })).toEqual({
      run: runs[0],
      gate: gate('Production'),
    })
    expect(waitingGate(runs, { tag: 'v0.11.0', workflow: 'release', gate: null })).toEqual({ run: runs[0], gate: gate('staging') })
  })

  it('is none where the run waits on no gate of that name, its workflow has no run, or it names no workflow', () => {
    expect(waitingGate(runs, { tag: 'v0.11.0', workflow: 'release', gate: 'canary' })).toBeUndefined()
    expect(waitingGate(runs, { tag: 'v0.11.0', workflow: 'deploy', gate: null })).toBeUndefined()
    // Another workflow's gate is never its own.
    expect(waitingGate(runs, { tag: 'v0.11.0', workflow: null, gate: 'any' })).toBeUndefined()
  })
})
