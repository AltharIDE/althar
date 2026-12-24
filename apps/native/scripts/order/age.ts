/**
 * How old functions.txt is, for a package to say so. A function written since it was recorded is left where the linker
 * puts it, and the pages round it come into memory with it: 171 changes to the app's crates held 23 MB on Linux
 * before it was recorded again.
 */
import { execFileSync } from 'node:child_process'
import { join } from 'node:path'

const native = join(import.meta.dirname, '../..')

/** The changes to the app's crates it may be behind by. */
const MOST = 50

const git = (...args: ReadonlyArray<string>) => execFileSync('git', args, { cwd: native, encoding: 'utf8' }).trim()

/** What a package says of the list's age: nothing where it is new enough, or was recorded for this very build and isn't committed. */
export const agedWords = (): string | undefined => {
  try {
    if (git('status', '--porcelain', '--', 'scripts/order/functions.txt') !== '') return undefined
    if (git('rev-parse', '--is-shallow-repository') === 'true')
      return 'How old scripts/order/functions.txt is can’t be told: this clone is shallow. Before a release, run `bun run order` in apps/native.'
    const recorded = git('log', '-1', '--format=%H', '--', 'scripts/order/functions.txt')
    const behind = Number(git('rev-list', '--count', '--no-merges', `${recorded}..HEAD`, '--', 'crates', 'vendor'))
    return behind <= MOST
      ? undefined
      : `scripts/order/functions.txt is ${behind} changes to the app old, ${MOST} at most: the app holds more memory than it needs. Before a release, run \`bun run order\` in apps/native, on Linux.`
  } catch (error) {
    return `How old scripts/order/functions.txt is can’t be told: ${String(error)}`
  }
}
