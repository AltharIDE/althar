/*
 * The ledger (README, "The ledger"): how far each component of the kit is, generated, never kept by hand. From the
 * gallery's stories (`althar-gallery list --json`: which are ported, which have a play, what the rest lack) and the
 * last comparison (out/compare.json, which compare.ts writes), it writes conformance/ledger.json: per component, its
 * stories and cases, how many pass and fail each check, how many are accepted, and what is owed.
 *
 *   bun apps/native/conformance/ledger/ledger.ts [--compare <compare.json>] [--out <ledger.json>] [--gallery <binary>]
 *
 * Without --gallery it runs the gallery through Cargo (`cargo run --release`), in $CARGO_TARGET_DIR as ever.
 */

import { spawnSync } from 'node:child_process'
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { join, relative, resolve } from 'node:path'

const conformance = resolve(import.meta.dir, '..')
const native = resolve(conformance, '..')

const fail = (why: string): never => {
  process.stderr.write(`ledger: ${why}\n`)
  process.exit(2)
}

const options = (() => {
  const given = new Map<string, string>()
  const argv = process.argv.slice(2)
  for (let index = 0; index < argv.length; index += 2) {
    const name = argv[index]?.replace(/^--/, '') ?? ''
    if (!['compare', 'out', 'gallery'].includes(name)) fail(`there is no ${argv[index]}`)
    given.set(name, argv[index + 1] ?? fail(`--${name} needs a value`))
  }
  return {
    compare: resolve(given.get('compare') ?? join(conformance, 'out/compare.json')),
    out: resolve(given.get('out') ?? join(conformance, 'ledger.json')),
    gallery: given.get('gallery'),
  }
})()

interface Listed {
  readonly id: string
  readonly area: string
  readonly file: string
  readonly play: boolean
  readonly lacks: readonly string[]
}

interface Compared {
  readonly result: 'pass' | 'fail' | 'accepted' | 'web error' | 'native error'
  readonly failed: readonly { readonly rule: string; readonly accepted: boolean }[]
}

const listed: Listed[] = (() => {
  const args = ['list', '--json']
  const run = options.gallery
    ? spawnSync(options.gallery, args, { encoding: 'utf8', maxBuffer: 1 << 28 })
    : spawnSync('cargo', ['run', '--release', '--quiet', '-p', 'althar-gallery', '--', ...args], {
        cwd: native,
        encoding: 'utf8',
        maxBuffer: 1 << 28,
        stdio: ['ignore', 'pipe', 'inherit'],
      })
  if (run.status !== 0) fail(`althar-gallery list --json failed (${run.status})`)
  return run.stdout
    .split('\n')
    .filter((line) => line.startsWith('{'))
    .map((line) => JSON.parse(line) as Listed)
})()

if (!existsSync(options.compare)) fail(`${relative(process.cwd(), options.compare)} isn't there: run compare.ts first`)
const compared = JSON.parse(readFileSync(options.compare, 'utf8')) as {
  readonly cases: Readonly<Record<string, Compared>>
  readonly onlyWeb: readonly string[]
  readonly onlyNative: readonly string[]
}

const rules = ['tree', 'boxes', 'texts', 'pixels', 'focus', 'motion', 'play'] as const

/** A story's component: its id before `--`, Storybook's title, as compare.ts groups them. */
const componentOf = (id: string) => id.split('--')[0] ?? id
const storyOf = (key: string) => key.split('/')[0] ?? key

interface Ledger {
  file: string
  stories: { all: number; ported: number; plays: number }
  cases: { compared: number; pass: number; accepted: number; fail: number; errors: number; onlyWeb: number }
  checks: Record<string, { pass: number; fail: number; accepted: number }>
  owed: { notPorted: Record<string, readonly string[]>; failing: Record<string, readonly string[]>; errors: string[] }
}

const ledger = new Map<string, Ledger>()
const entry = (component: string, file: string) => {
  const found = ledger.get(component)
  if (found) return found
  const made: Ledger = {
    file,
    stories: { all: 0, ported: 0, plays: 0 },
    cases: { compared: 0, pass: 0, accepted: 0, fail: 0, errors: 0, onlyWeb: 0 },
    checks: Object.fromEntries(rules.map((rule) => [rule, { pass: 0, fail: 0, accepted: 0 }])),
    owed: { notPorted: {}, failing: {}, errors: [] },
  }
  ledger.set(component, made)
  return made
}

const files = new Map<string, string>()
for (const story of listed) {
  const one = entry(componentOf(story.id), story.file)
  files.set(story.id, story.file)
  one.stories.all += 1
  if (story.lacks.length === 0) one.stories.ported += 1
  else one.owed.notPorted[story.id] = story.lacks
  if (story.play) one.stories.plays += 1
}
for (const [key, outcome] of Object.entries(compared.cases)) {
  const one = entry(componentOf(storyOf(key)), files.get(storyOf(key)) ?? '')
  one.cases.compared += 1
  if (outcome.result === 'web error' || outcome.result === 'native error') {
    one.cases.errors += 1
    one.owed.errors.push(`${key}: ${outcome.result}`)
    continue
  }
  if (outcome.result === 'pass') one.cases.pass += 1
  else if (outcome.result === 'accepted') one.cases.accepted += 1
  else {
    one.cases.fail += 1
    one.owed.failing[key] = outcome.failed.filter((failed) => !failed.accepted).map((failed) => failed.rule)
  }
  for (const rule of rules) {
    const failed = outcome.failed.find((one) => one.rule === rule)
    const check = one.checks[rule]!
    if (!failed) check.pass += 1
    else if (failed.accepted) check.accepted += 1
    else check.fail += 1
  }
}
for (const key of compared.onlyWeb) entry(componentOf(storyOf(key)), files.get(storyOf(key)) ?? '').cases.onlyWeb += 1

const components = [...ledger].toSorted(([one], [two]) => one.localeCompare(two))
const total = (pick: (one: Ledger) => number) => components.reduce((sum, [, one]) => sum + pick(one), 0)
const written = {
  about: 'Generated by `bun run ledger` from `althar-gallery list --json` and out/compare.json: never edit it by hand.',
  totals: {
    components: components.length,
    done: components.filter(
      ([, one]) =>
        one.stories.ported === one.stories.all && one.cases.compared > 0 && one.cases.fail + one.cases.errors + one.cases.onlyWeb === 0,
    ).length,
    stories: total((one) => one.stories.all),
    ported: total((one) => one.stories.ported),
    cases: total((one) => one.cases.compared),
    pass: total((one) => one.cases.pass),
    accepted: total((one) => one.cases.accepted),
    fail: total((one) => one.cases.fail),
    errors: total((one) => one.cases.errors),
    onlyWeb: total((one) => one.cases.onlyWeb),
  },
  components: Object.fromEntries(components),
}
writeFileSync(options.out, `${JSON.stringify(written, null, 1)}\n`)
const t = written.totals
process.stdout.write(
  `ledger: ${t.components} components, ${t.done} done; ${t.ported} of ${t.stories} stories ported; ` +
    `${t.cases} cases: ${t.pass} pass, ${t.accepted} accepted, ${t.fail} fail, ${t.errors} errors; ${t.onlyWeb} only on the web\n` +
    `  ${relative(process.cwd(), options.out)}\n`,
)
