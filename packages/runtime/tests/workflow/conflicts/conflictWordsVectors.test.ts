import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

import { type Conflict, fixNoteFor, noteFor, whereLine } from '../../../src/workflow/conflicts/conflicts'

/*
 * What a lead is told of a conflict it is to resolve, kept for the Rust to say the same (apps/runtime/crates/workflow/src/
 * conflicts/words.rs).
 */

const conflict = (repository: string, name: string, files: ReadonlyArray<string>, more: Partial<Conflict> = {}): Conflict => ({
  repository,
  name,
  branch: 'main',
  ref: 'main',
  target: 'b'.repeat(40),
  from: 'a'.repeat(40),
  files,
  ...more,
})

const api = conflict('api', 'API', ['b.txt'])
const web = conflict('web', 'Web', ['src/one.ts', 'src/two.ts'], { branch: 'next', ref: 'next' })
const hosted = conflict('api', 'API', ['b.txt', 'c.txt'], { ref: 'origin/main', pushed: 'c'.repeat(40) })

const PLACES = { here: { change: null }, there: { change: 'PR #2' }, 'one of several': { change: 'api#2' } }
const LOGS = { failing: ['test', 'lint'], logs: ['test, its last lines:\nexpected 1', "Althar couldn't read lint's log: it is gone."] }
const WHY = "origin/main isn't merged into the branch."

describe('What a lead is told of a conflict', () => {
  const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/workflow/tests/vectors/conflicts.json', import.meta.url))
  afterAll(kept)

  it('asks it to resolve it, and again with why', () => {
    for (const [where, place] of Object.entries(PLACES))
      for (const [which, conflicts] of Object.entries({ one: [place.change === null ? api : hosted], two: [api, web] }))
        for (const [how, failure, uncommitted, failed] of [
          ['at first', null, [], null],
          ['with failed checks', null, [], LOGS],
          ['with one failed check', null, [], { failing: ['test'], logs: [] }],
          ['again', WHY, [], null],
          ['again to commit one', WHY, conflicts.slice(0, 1), null],
          ['again to commit each', WHY, conflicts, null],
        ] as const)
          vector(
            `ask ${which} ${where} ${how}`,
            { conflicts, place: place.change, failure, uncommitted, failed },
            noteFor(conflicts, place, failure, uncommitted, failed),
          )
  })

  it('asks it to fix what the merge broke', () => {
    for (const [where, place] of Object.entries(PLACES))
      vector(`fix ${where}`, { place: place.change, failed: LOGS }, fixNoteFor(place, LOGS))
  })

  it('says where it conflicts', () => {
    for (const [name, conflicts] of Object.entries({ one: [api], files: [web], several: [api, web] }))
      vector(`where ${name}`, { conflicts }, whereLine(conflicts))
  })
})
