import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

import { describe, expect, it } from 'vite-plus/test'

/*
 * The app's end-to-end specs on the native app with the Rust runtime (apps/runtime/specs.json): each is held to pass there,
 * or named with why it isn't yet, so none is left out unsaid. runtime.yml's `specs` runs those held.
 */

const root = join(import.meta.dirname, '../../..')

interface Ledger {
  readonly held: ReadonlyArray<string>
  readonly left: ReadonlyArray<{ readonly specs: ReadonlyArray<string>; readonly why: string }>
}

const { held, left } = JSON.parse(readFileSync(join(root, 'apps/runtime/specs.json'), 'utf8')) as Ledger
const named = [...held, ...left.flatMap((one) => one.specs)]
const specs = readdirSync(join(root, 'apps/desktop/e2e'))
  .filter((name) => name.endsWith('.spec.ts'))
  .map((name) => name.slice(0, -'.spec.ts'.length))

describe('the app’s specs on the runtime in Rust', () => {
  it('are each held to pass, or said why not', () => {
    expect(specs.filter((name) => !named.includes(name))).toEqual([])
    expect(left.filter((one) => one.why.trim() === '')).toEqual([])
  })

  it('are named once, and are there', () => {
    expect(named.filter((name, at) => named.indexOf(name) !== at)).toEqual([])
    expect(named.filter((name) => !specs.includes(name))).toEqual([])
  })
})
