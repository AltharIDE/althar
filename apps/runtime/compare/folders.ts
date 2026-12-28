import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterAll } from '@effect/vitest'

const made: Array<string> = []

afterAll(() => {
  for (const folder of made) rmSync(folder, { recursive: true, force: true, maxRetries: 3 })
})

/** A folder of a comparison's own, gone once the run is over: a store and its worktrees are tens of megabytes. */
export const folder = (name: string) => {
  const path = mkdtempSync(join(tmpdir(), `althar-compare-${name}-`))
  made.push(path)
  return path
}
