import { execFileSync, spawn, spawnSync } from 'node:child_process'
import { join } from 'node:path'

/*
 * The native app from this repository, built with everything it needs and opened: `bun run app`, on a Mac, Linux and Windows.
 * `cargo run` alone builds neither the helper that draws its pages, without which the built-in browser can't start, nor the
 * runtime and what goes in a page, which are the desktop's bundles. What follows is given to the app: `bun run app althar://…`;
 * `--build` builds and stops there, and `--build --test-hooks` builds what the end-to-end specs drive, as CI does
 * (.github/workflows/native-specs.yml).
 */

const native = join(import.meta.dirname, '..')
const desktop = join(native, '..', 'desktop')
const windows = process.platform === 'win32'
const args = process.argv.slice(2)

const says = (program: string) => {
  const { error, status, stdout } = spawnSync(program, ['--version'], { encoding: 'utf8', shell: windows })
  return error === undefined && status === 0 ? stdout.trim() : undefined
}

/** What builds it, and where each comes from. The engine's own part of the helper is C++, which CMake builds with Ninja. */
const NEEDS: ReadonlyArray<readonly [program: string, from: string]> = [
  ['node', 'Node 24, https://nodejs.org'],
  ['cargo', 'Rust, https://rustup.rs'],
  ...(['cmake', 'ninja'] as const).map(
    (tool) =>
      [
        tool,
        { darwin: `brew install ${tool}`, win32: `choco install ${tool}` }[process.platform as string] ?? `your system's packages`,
      ] as const,
  ),
]
const missing = NEEDS.filter(([program]) => says(program) === undefined)
if (missing.length > 0) {
  console.error(`Althar can't be built here yet. It needs:\n${missing.map(([program, from]) => `  ${program}: ${from}`).join('\n')}`)
  process.exit(1)
}
const node = says('node') ?? ''
if (Number(/^v(\d+)/.exec(node)?.[1]) < 24) {
  console.error(`Althar's runtime needs Node 24, and this is ${node}.`)
  process.exit(1)
}

const run = (program: string, given: ReadonlyArray<string>, cwd: string) => {
  try {
    execFileSync(program, given, { cwd, stdio: 'inherit' })
  } catch {
    // It said why itself.
    console.error(`\n${program} ${given.join(' ')} failed, so Althar isn't opened.`)
    process.exit(1)
  }
}
const bundle = (config: string, cwd: string) => run(process.execPath, ['x', 'vp', 'build', '--config', config], cwd)

for (const config of ['vite.node.config.ts', 'vite.overlay.config.ts', 'vite.ground.config.ts', 'vite.chip.config.ts'])
  bundle(config, desktop)
for (const config of ['vite.diagram.config.ts', 'vite.viewer.config.ts']) bundle(config, native)
const programs = ['althar-native', 'althar-web-helper']
const hooks = args.includes('--test-hooks') ? ['--features', programs.map((name) => `${name}/test-hooks`).join()] : []
run('cargo', ['build', '--locked', '--release', ...programs.flatMap((name) => ['-p', name]), ...hooks], native)

if (args.includes('--build')) process.exit(0)
const program = join(process.env.CARGO_TARGET_DIR ?? join(native, 'target'), 'release', windows ? 'althar-native.exe' : 'althar-native')
const app = spawn(program, args, { stdio: 'inherit' })
// Ctrl+C reaches the app too, which quits as it is asked to.
process.on('SIGINT', () => {})
app.on('exit', (code) => process.exit(code ?? 1))
