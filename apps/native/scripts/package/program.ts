/**
 * Builds the app as what ships is built (Cargo.toml's `dist`), its functions laid out by scripts/order. The package
 * builds it here, and so does the memory budget, with the hooks it is driven by:
 *
 *   bun scripts/package/program.ts --features test-hooks
 *   bun scripts/package/program.ts runtime --features althar-runtime/testing     # the runtime in Rust, as it ships, with its own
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

/** The runtime in Rust, as cargo names it. */
export const RUNTIME_PROGRAM = process.platform === 'win32' ? 'althar-runtime.exe' : 'althar-runtime'

/**
 * Builds the runtime in Rust as it ships, from the repository's own workspace, whose `dist` says how; the folder it is in.
 * What it signs people in by is given in `env`, as the bundle's is (runtimes.ts).
 */
export const buildRuntime = (
  triple: string | undefined,
  env: NodeJS.ProcessEnv = process.env,
  options: ReadonlyArray<string> = [],
): string => {
  const root = join(native, '..', '..')
  const processor = triple === undefined ? [] : ['--target', triple]
  execFileSync('cargo', ['build', '--locked', '--profile', PROFILE, '-p', 'althar-runtime', ...processor, ...options], {
    cwd: root,
    stdio: 'inherit',
    // A Mac's with thin LTO: fat's, on GitHub's Mac runner, takes an hour longer for each processor, and the program starts and
    // holds the same (docs/plans/native/runtime.md, 2).
    env: process.platform === 'darwin' ? { CARGO_PROFILE_DIST_LTO: 'thin', ...env } : env,
  })
  return join(env.CARGO_TARGET_DIR ?? join(root, 'target'), ...(triple === undefined ? [] : [triple]), PROFILE)
}

if (import.meta.main) {
  const [first, ...rest] = process.argv.slice(2)
  if (first === 'runtime') buildRuntime(undefined, process.env, rest)
  else buildProgram(process.argv.slice(2))
}
