/**
 * Builds the app as what ships is built (Cargo.toml's `dist`), its functions laid out by scripts/order. The package
 * builds it here, and so does the memory budget, with the hooks it is driven by:
 *
 *   bun scripts/package/program.ts --features test-hooks
 */
import { execFileSync } from 'node:child_process'
import { join } from 'node:path'

const native = join(import.meta.dirname, '../..')

/** How cargo builds what ships. */
export const PROFILE = 'dist'

// Windows' linker isn't asked for an order yet.
const ordered = process.platform === 'win32' ? [] : ['-C', `linker=${join(native, 'scripts/order/ordered.ts')}`]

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
