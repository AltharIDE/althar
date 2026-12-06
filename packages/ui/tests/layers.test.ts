import { globSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

import { describe, expect, it } from 'vitest'

/*
 * The kit's layers as lint keeps them (ARCHITECTURE.md, "Layers"; layers.js, lint/layers.js): every module of src/ in
 * the table, and each exception an import that is still there, so one paid off leaves the list with it. What the rule
 * fails on and leaves is @althar/testing's (tests/lintRules.test.ts).
 */

interface Exception {
  readonly from: string
  readonly to: string
  readonly why: string
}
interface Table {
  readonly layers: ReadonlyArray<{
    readonly name: string
    readonly modules?: ReadonlyArray<string>
    readonly areas?: Readonly<Record<string, ReadonlyArray<string>>>
  }>
  readonly exceptions: ReadonlyArray<Exception>
}
type PlaceOf = (path: string) => { readonly layer: string } | undefined

/** A module outside the package, by its path from here: the page jsdom gives the tests is not its address. */
const load = (path: string) => import(pathToFileURL(join(import.meta.dirname, path)).href)

const { layers: table } = (await load('../layers.js')) as { layers: Table }
const { placesOf, targetOf } = (await load('../../../lint/layers.js')) as {
  placesOf: (table: Table) => PlaceOf
  targetOf: (placeOf: PlaceOf, from: string, source: string, isFile: (path: string) => boolean) => string | undefined
}

const src = join(import.meta.dirname, '../src')
const placeOf = placesOf(table)

/** Whether a path under src/ is a file. */
const isFile = (path: string) => {
  try {
    return statSync(join(src, path)).isFile()
  } catch {
    return false
  }
}

/** A relative import or re-export's specifier, at the start of a line. */
const IMPORT = /(?:^|\n)\s*(?:import|export)\s[^'"]*?from\s*['"](\.[^'"]+)['"]/g

describe('the layer table', () => {
  it('places every module of src/', () => {
    const modules = globSync('**/*.{ts,tsx}', { cwd: src }).map((path) => path.replaceAll('\\', '/'))
    expect(modules.length).toBeGreaterThan(500)
    expect(modules.filter((path) => placeOf(path) === undefined)).toEqual([])
  })

  it('lists an exception only while its module still imports what it names, and says why', () => {
    const imports = (from: string) =>
      isFile(from)
        ? [...readFileSync(join(src, from), 'utf8').matchAll(IMPORT)].map((match) => targetOf(placeOf, from, match[1]!, isFile))
        : []
    expect(table.exceptions.filter(({ from, to }) => !imports(from).includes(to))).toEqual([])
    expect(table.exceptions.filter(({ why }) => why.length < 40)).toEqual([])
  })
})
