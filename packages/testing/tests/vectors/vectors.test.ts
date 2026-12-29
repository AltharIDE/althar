import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { describe, expect, it } from 'vitest'

import { vectors } from '../../src/vectors/vectors'

/*
 * Vectors (src/vectors/vectors.ts): written where the run asks, and otherwise held to what the TypeScript answers now.
 */

const folder = () => mkdtempSync(join(tmpdir(), 'althar-vectors-'))

describe('vectors', () => {
  it('writes one case a line where the run asks, and holds the file to them after', () => {
    const file = join(folder(), 'nested', 'cases.json')
    const writing = vectors(file, { ALTHAR_WRITE_VECTORS: '1' })
    writing.vector('one', { a: 1 }, true)
    writing.vector('two', [undefined, 2], -0)
    writing.kept()
    expect(readFileSync(file, 'utf8')).toBe(
      '[\n{"name":"one","input":{"a":1},"output":true},\n{"name":"two","input":[null,2],"output":0}\n]\n',
    )
    const checking = vectors(file, {})
    checking.vector('one', { a: 1 }, true)
    checking.vector('two', [null, 2], 0)
    expect(() => checking.kept()).not.toThrow()
  })

  it('fails where the file is stale or missing, and on a name used twice', () => {
    const file = join(folder(), 'cases.json')
    expect(() => vectors(file, {}).kept()).toThrow(/isn't there/)
    writeFileSync(file, '[\n{"name":"one","input":1,"output":1}\n]\n')
    const checking = vectors(new URL(`file://${file}`), {})
    checking.vector('one', 1, 2)
    expect(() => checking.kept()).toThrow(/isn't what the TypeScript answers now[^]*\n  was: .*"output":1}\n  now: .*"output":2}$/)
    expect(() => checking.vector('one', 1, 1)).toThrow(/Two vectors are named one/)
  })
})
