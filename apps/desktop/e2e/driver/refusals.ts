import { rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

/** What a refused call says (src/runtime/refusals.ts). */
export const REFUSED = 'The test’s workspace refused it.'

/**
 * The calls the runtime refuses, by their names in the contract, in either app: `env` for its launch, `refuse` from the next
 * call on, and `accept` for all of them again.
 */
export const refusals = (home: string) => {
  const file = join(home, 'refuses.json')
  return {
    env: { ALTHAR_REFUSES: file },
    refuse: (...calls: ReadonlyArray<string>) => writeFileSync(file, JSON.stringify(calls)),
    accept: () => rmSync(file, { force: true }),
  }
}
