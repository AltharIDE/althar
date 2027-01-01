import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, rmSync } from 'node:fs'
import { join } from 'node:path'

import { loadEnv } from 'vite-plus'

import { buildRuntime, RUNTIME_PROGRAM } from './program.ts'
import { carriedIn, idsIn } from './runtimes.ts'
import { desktop } from './stage.ts'
import { SYMBOLS_ENV } from './symbols.ts'

/*
 * The runtime in Rust built for one of a Mac's processors, apart from its package: some 40 minutes for each on GitHub's Mac runner,
 * which the two then take side by side, each on a runner of its own, rather than one after the other in the package's job.
 *
 *   node scripts/package/runtimeApart.ts --arch=arm64      # out/runtimes/arm64.tar.gz: the program and its symbols
 *
 * The package takes them from the folder ALTHAR_RUNTIMES names, unsigned as cargo made them, and signs them with the rest. A build whose
 * package carries the TypeScript's alone (ALTHAR_PACKAGE_RUNTIME) makes none.
 */

const native = join(import.meta.dirname, '..', '..')
const RUST: Readonly<Record<string, string>> = { arm64: 'aarch64-apple-darwin', x64: 'x86_64-apple-darwin' }

/** Cargo's target for another processor than this Mac's; none for its own. */
export const tripleFor = (arch: string): string | undefined => {
  if (arch === process.arch) return undefined
  const triple = process.platform === 'darwin' ? RUST[arch] : undefined
  if (triple === undefined) throw new Error(`A Mac's build is for arm64 or x64, not ${arch}.`)
  return triple
}

/** What every build of the runtime is given: Althar's apps' ids, from apps/desktop/.env too, as the bundle's build reads them, and its symbols kept. */
export const runtimeEnv = () => ({ ...process.env, ...idsIn(loadEnv('package', desktop, 'ALTHAR_')), ...SYMBOLS_ENV })

/** The folder the runtime for a processor is in, as cargo leaves it: built apart, where the environment says so, or here and now. */
export const runtimeIn = (arch: string, env: NodeJS.ProcessEnv): string => {
  const apart = process.env.ALTHAR_RUNTIMES ?? ''
  if (apart === '') return buildRuntime(tripleFor(arch), env)
  const made = join(apart, `${arch}.tar.gz`)
  if (!existsSync(made)) throw new Error(`No runtime for ${arch} in ${apart}, where it was to be built apart.`)
  const into = join(native, 'out', 'runtimes', arch)
  rmSync(into, { recursive: true, force: true })
  mkdirSync(into, { recursive: true })
  execFileSync('tar', ['-xzf', made, '-C', into])
  return into
}

if (import.meta.main) {
  const arch = process.argv.find((arg) => arg.startsWith('--arch='))?.slice('--arch='.length) ?? process.arch
  if (carriedIn(process.env) === 'node') process.stdout.write('The package carries the TypeScript runtime: none in Rust is built.\n')
  else {
    const programs = buildRuntime(tripleFor(arch), runtimeEnv())
    const into = join(native, 'out', 'runtimes')
    mkdirSync(into, { recursive: true })
    // Cargo's symbols are a link to where it made them.
    execFileSync('tar', ['-czhf', join(into, `${arch}.tar.gz`), '-C', programs, RUNTIME_PROGRAM, `${RUNTIME_PROGRAM}.dSYM`])
  }
}
