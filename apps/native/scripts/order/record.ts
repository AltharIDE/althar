/**
 * Writes functions.txt: the functions the app runs from its start through two of the memory budget's scenarios
 * (conformance/budget), ten tasks opened and a long thread scrolled through, and around its other screens (around.ts).
 * The budget's other scenarios aren't recorded, `readme-pictures` and `board-1200` among them: they say what the order
 * gives a screen it wasn't made from.
 *
 *   bun run order
 *
 * The app is built as what ships is, with its names and its test hooks, and run by the budget's driver under ran.c. On
 * Linux and x86-64, as root (ran.c). Run it when much of the app has changed: until then, a function that is new to it is left where
 * the linker puts it, and costs memory, never a wrong build.
 */
import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { buildProgram, PROFILE } from '../package/program.ts'
import { keyOf } from './names.ts'

const native = join(import.meta.dirname, '../..')
const out = join(native, 'conformance/out/order')
const SCENARIOS = ['ten-tasks', 'thread-282']
const node = execFileSync('node', ['-p', 'process.execPath'], { encoding: 'utf8' }).trim()

if (process.getuid?.() !== 0)
  throw new Error('The order is recorded as root, whom alone the app lets see into it: sudo -E env PATH="$PATH" HOME="$HOME" bun run order')
mkdirSync(out, { recursive: true })
buildProgram(['--features', 'test-hooks'], process.env, ['-C', 'strip=none'])
const app = join(out, 'althar-native')
copyFileSync(join(process.env.CARGO_TARGET_DIR ?? join(native, 'target'), PROFILE, 'althar-native'), app)
const ran = join(out, 'ran')
execFileSync('cc', ['-O2', '-o', ran, join(import.meta.dirname, 'ran.c')], { stdio: 'inherit' })

/** Each function's names, by its address: one that is the same as another's is kept once, under both. */
const names = new Map<string, Array<string>>()
for (const line of execFileSync('nm', ['--defined-only', '-S', app], { encoding: 'utf8', maxBuffer: 2 ** 30 }).split('\n')) {
  const [address, size, kind, name] = line.split(' ')
  if (address === undefined || name === undefined || !/^[tT]$/.test(kind ?? '') || /^0+$/.test(size ?? '')) continue
  names.set(address, [...(names.get(address) ?? []), name])
}
const addresses = join(out, 'addresses')
writeFileSync(addresses, `${[...names.keys()].toSorted().join('\n')}\n`)

const keys = new Set<string>()
/** Runs `script` with the app under ran.c as its command, and takes down what ran. */
const record = (name: string, script: ReadonlyArray<string>) => {
  const into = join(out, name)
  execFileSync('bun', [...script, ran, addresses, into, app], { cwd: native, stdio: 'inherit' })
  for (const address of readFileSync(into, 'utf8').trim().split('\n'))
    for (const one of names.get(address.padStart(16, '0')) ?? []) keys.add(keyOf(one))
  console.warn(`${name}: ${keys.size} functions so far`)
}
for (const scenario of SCENARIOS)
  record(scenario, ['run', 'budget', scenario, '--app', 'native', '--cold', '--node', node, '--settle', '10', '--samples', '1', '--'])
record('around', [join(import.meta.dirname, 'around.ts')])

writeFileSync(
  join(import.meta.dirname, 'functions.txt'),
  `# The functions the app runs, in the order they first do, by their short names (names.ts). Written by record.ts: \`bun run order\`.\n${[...keys].join('\n')}\n`,
)
