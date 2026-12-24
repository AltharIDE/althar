/**
 * Builds the app as what ships is built (Cargo.toml's `dist`), its functions laid out by scripts/order. The package
 * builds it here, and so does the memory budget, with the hooks it is driven by:
 *
 *   bun scripts/package/program.ts --features test-hooks
 */
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'

const native = join(import.meta.dirname, '../..')

/** How cargo builds what ships. */
export const PROFILE = 'dist'

// Windows' linker isn't asked for an order yet.
const order = join(native, 'scripts/order')
/** Said to the compiler for cargo to link anew as the list is another, which it knows nothing of: nothing reads it. */
const recorded = createHash('sha256')
  .update(readFileSync(join(order, 'functions.txt')))
  .digest('hex')
  .slice(0, 16)
const ordered = process.platform === 'win32' ? [] : ['-C', `linker=${join(order, 'ordered.ts')}`, '--cfg', `functions_order="${recorded}"`]

export const buildProgram = (
  options: ReadonlyArray<string>,
  env: NodeJS.ProcessEnv = process.env,
  rustc: ReadonlyArray<string> = ordered,
) =>
  execFileSync(
    'cargo',
    ['rustc', '--locked', '--profile', PROFILE, '-p', 'althar-native', '--bin', 'althar-native', ...options, '--', ...rustc],
    { cwd: native, stdio: 'inherit', env },
  )

if (import.meta.main) buildProgram(process.argv.slice(2))
