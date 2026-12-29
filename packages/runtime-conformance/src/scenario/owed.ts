import { readFileSync } from 'node:fs'
import { join } from 'node:path'

/** Whether only what the Rust runtime serves is run (`ALTHAR_SCENARIOS_SERVED=1`), as the rest of it says it doesn't yet. */
export const servedOnly = () => process.env.ALTHAR_SCENARIOS_SERVED === '1'

/** The calls the Rust runtime doesn't serve yet (apps/runtime/owed.json). */
export const owed = (): ReadonlySet<string> => {
  const file = join(import.meta.dirname, '../../../../apps/runtime/owed.json')
  return new Set((JSON.parse(readFileSync(file, 'utf8')) as { readonly calls: ReadonlyArray<string> }).calls)
}
