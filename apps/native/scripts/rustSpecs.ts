import { spawnSync } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

/*
 * The app's end-to-end specs on the native app with its runtime in Rust (apps/runtime) in place of the TypeScript's:
 * `bun run specs:rust` builds all of it and runs those held to pass (apps/runtime/specs.json), `bun run specs:rust home goals`
 * these alone, held or not, and `--built` takes what is built already. An option of Playwright's goes after `--`. What
 * they show, and why one isn't held yet, is in that file; in CI, native.yml's `rust` and runtime.yml's `specs` do the same.
 */

const native = join(import.meta.dirname, '..')
const root = join(native, '../..')
const desktop = join(root, 'apps/desktop')
const conformance = join(root, 'packages/runtime-conformance')
const exe = process.platform === 'win32' ? '.exe' : ''

const given = process.argv.slice(2)
const end = given.indexOf('--')
const [ours, playwrights] = end === -1 ? [given, []] : [given.slice(0, end), given.slice(end + 1)]
const named = ours.filter((one) => one !== '--built')

const run = (program: string, args: ReadonlyArray<string>, cwd: string, env: Readonly<Record<string, string>> = {}) => {
  const { status } = spawnSync(program, args, { cwd, stdio: 'inherit', env: { ...process.env, ...env } })
  if (status !== 0) process.exit(status ?? 1)
}

if (!ours.includes('--built')) {
  run(process.execPath, ['scripts/app.ts', '--build', '--test-hooks'], native)
  run('cargo', ['build', '--locked', '-p', 'althar-runtime', '--features', 'althar-runtime/testing'], root)
  run(process.execPath, ['x', 'vp', 'build', '--config', 'vite.agent.config.ts'], conformance)
}

const { held } = JSON.parse(readFileSync(join(root, 'apps/runtime/specs.json'), 'utf8')) as { readonly held: ReadonlyArray<string> }
// Pairing keeps its key in the system's keyring, which has to be there and unlocked: run by name alone.
const specs = (named.length === 0 ? held.filter((one) => one !== 'pairing') : named).map((name) => `e2e/${name}.spec.ts`)
// Given no file, Playwright runs them all.
if (specs.length === 0) {
  console.error('None is held to pass on the runtime in Rust yet (apps/runtime/specs.json): name those to run')
  process.exit(1)
}
for (const spec of specs)
  if (!existsSync(join(desktop, spec))) {
    console.error(`There is no ${spec}`)
    process.exit(1)
  }

// Cargo's folder is one for both where a computer names one, and each workspace's own otherwise.
const target = (of: string) => process.env.CARGO_TARGET_DIR ?? join(of, 'target')
const test = ['x', 'playwright', 'test', ...specs, '--workers=1', '--trace', 'off', ...playwrights]
// On Linux with no display, one of its own that no one sees, as CI's.
const display =
  process.platform === 'linux' && process.env.DISPLAY === undefined
    ? ['xvfb-run', '-a', '-s', '-screen 0 1600x1000x24 -noreset', 'dbus-run-session', '--']
    : []
const [program = process.execPath, ...args] = [...display, process.execPath, ...test]
run(program, args, desktop, {
  ALTHAR_E2E_APP: 'native',
  ALTHAR_NATIVE_APP: join(target(native), 'release', `althar-native${exe}`),
  ALTHAR_RUNTIME_PROGRAM: join(target(root), 'debug', `althar-runtime${exe}`),
  // Read by the runtime in Rust, whose agents are each a process; the TypeScript's has the same one within it.
  ALTHAR_FAKE_AGENT: join(conformance, 'dist/fakeAgent.js'),
})
