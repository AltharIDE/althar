/*
 * The two running apps held to each other at every step of the end-to-end specs: before each press, key and picture a
 * spec makes, what the window shows and what a screen reader reads of it (apps/desktop/e2e/driver/steps.ts). It runs the
 * specs in each app, then puts the steps in the order of how far their pictures are apart, and gathers what one app says
 * aloud and the other doesn't. It judges nothing: it says where to look first.
 *
 *   bun apps/native/conformance/steps/steps.ts [--specs 'home*,goals'] [--app electron,native] [--look dark,880x600]
 *     [--parts 2] [--top 60] [--no-run] [--out <dir>]
 *
 * --look opens every window in dark, or at a size, and keeps those steps apart from the rest; --parts is how many runs
 * share each app's specs; --no-run compares what is there. Both apps are built first, as for the specs (e2e/README), the
 * native one with `--features althar-native/test-hooks,althar-web-helper/test-hooks`.
 *
 * It writes <out>/<look>/report.txt, and <out>/<look>/top/<nn>.png, Electron's window left and the native one's right.
 */

import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { availableParallelism } from 'node:os'
import { join, resolve } from 'node:path'
import { parseArgs } from 'node:util'

import { decodePng, encodePng } from '../compare/png'
import { sideBySide } from '../compare/pixels'
import { changes, movedApart, paired } from './lines'
import { spotsApart, type Spot } from './pictures'

const { values } = parseArgs({
  options: {
    specs: { type: 'string', default: '*' },
    app: { type: 'string', default: 'electron,native' },
    look: { type: 'string', default: '' },
    parts: { type: 'string', default: '1' },
    top: { type: 'string', default: '60' },
    'no-run': { type: 'boolean', default: false },
    out: { type: 'string' },
    /** One of several at the comparing: `1/4`. */
    share: { type: 'string' },
  },
})

const desktop = resolve(import.meta.dir, '../../../desktop')
const look = values.look === '' ? 'as-they-are' : values.look.replaceAll(',', '-')
const out = join(resolve(values.out ?? join(import.meta.dir, '../out/steps')), look)
const patterns = values.specs.split(',').map((one) => new RegExp(`^${one.replaceAll(/[.+?^${}()|[\]\\]/g, '\\$&').replaceAll('*', '.*')}$`))

/** Specs of the apps' real agents, and those that take what is read as their own measure, aren't for this. */
const LEFT_OUT = /^(real|readAloud|systemReads|workerLab)/

const run = async () => {
  const specs = readdirSync(join(desktop, 'e2e'))
    .filter((name) => name.endsWith('.spec.ts'))
    .map((name) => name.slice(0, -'.spec.ts'.length))
    .filter((name) => !LEFT_OUT.test(name) && patterns.some((pattern) => pattern.test(name)))
  const parts = Math.max(1, Number(values.parts))
  // On Linux, a display and a bus of their own that no one sees.
  const apart = process.platform === 'linux' ? ['xvfb-run', '-a', '-s', '-screen 0 1600x1100x24 -noreset', 'dbus-run-session', '--'] : []
  await Promise.all(
    values.app.split(',').flatMap((app) => {
      rmSync(join(out, app), { recursive: true, force: true })
      return Array.from({ length: parts }, async (_, part) => {
        const mine = specs.filter((_, at) => at % parts === part)
        if (mine.length === 0) return
        const log = join(out, `${app}-${part + 1}.log`)
        mkdirSync(out, { recursive: true })
        const spec = Bun.spawn(
          [
            ...apart,
            'bunx',
            'playwright',
            'test',
            '--trace',
            'off',
            '--output',
            join(out, `results-${app}-${part + 1}`),
            ...mine.map((name) => `/${name}.spec.ts`),
          ],
          {
            cwd: desktop,
            env: { ...process.env, ALTHAR_E2E_APP: app, ALTHAR_E2E_STEPS: out, ALTHAR_E2E_LOOK: values.look },
            stdout: Bun.file(log),
            stderr: Bun.file(log),
          },
        )
        await spec.exited
        process.stdout.write(`${app}, part ${part + 1}: done; ${log}\n`)
      })
    }),
  )
}

interface Apart {
  readonly spec: string
  readonly electron: string
  readonly native: string
  readonly spots: ReadonlyArray<Spot>
  /** What one says aloud and the other doesn't, line by line. */
  readonly said: ReadonlyArray<readonly [electron: string, native: string]>
}

/**
 * The bar's tabs, meters and buttons, and the project's mark at the head of its page: a project's colour is by chance and
 * the meters are the computer's.
 */
const CHANCE = [
  { x: 0, y: 0, width: 10_000, height: 42 },
  { x: 12, y: 54, width: 28, height: 26 },
]

/**
 * How many pixels two windows may be apart and still show the same thing: past it one app was a moment ahead of the other,
 * and what it says is of that moment.
 */
const SAME_MOMENT = 400

/** In how many tests a difference read aloud is met before it is how an app reads, not what it was a moment ahead with. */
const EVERYWHERE = 3

const specsOf = (app: string) => (existsSync(join(out, app)) ? readdirSync(join(out, app)) : [])

const compare = (spec: string): ReadonlyArray<Apart> => {
  const steps = (app: string) =>
    readdirSync(join(out, app, spec))
      .filter((name) => name.endsWith('.png'))
      .map((name) => name.slice(0, -'.png'.length))
      .toSorted()
  const read = (app: string, step: string) => {
    const path = join(out, app, spec, step)
    return {
      picture: decodePng(readFileSync(`${path}.png`), path),
      said: existsSync(`${path}.txt`) ? readFileSync(`${path}.txt`, 'utf8').trimEnd().split('\n') : null,
    }
  }
  // By what the spec did, as one app may have pressed again where the other didn't.
  return paired(steps('electron'), steps('native'), (step) => step.slice(4)).flatMap(([electron, native]) => {
    try {
      const [one, two] = [read('electron', electron), read('native', native)]
      const alike = one.picture.width === two.picture.width && one.picture.height === two.picture.height
      const whole = { x: 0, y: 0, width: one.picture.width, height: one.picture.height }
      return [
        {
          spec,
          electron,
          native,
          spots: alike ? spotsApart(one.picture, two.picture, CHANCE) : [{ pixels: whole.width * whole.height, box: whole }],
          said: one.said === null || two.said === null ? [] : changes(one.said, two.said),
        },
      ]
    } catch {
      // A picture cut short as its app went.
      return []
    }
  })
}

const share = async () => {
  const native = new Set(specsOf('native'))
  const specs = specsOf('electron').filter((spec) => native.has(spec))
  if (values.share !== undefined) {
    const [mine = 0, of = 1] = values.share.split('/').map(Number)
    process.stdout.write(JSON.stringify(specs.filter((_, at) => at % of === mine).flatMap(compare)))
    return
  }
  const of = Math.max(1, Math.min(availableParallelism(), 8))
  const shares = await Promise.all(
    Array.from({ length: of }, async (_, mine) => {
      const one = Bun.spawn([process.execPath, import.meta.path, ...process.argv.slice(2), '--share', `${mine}/${of}`], {
        stderr: 'inherit',
      })
      return JSON.parse(await new Response(one.stdout).text()) as ReadonlyArray<Apart>
    }),
  )
  report(shares.flat(), specs.length)
}

const report = (steps: ReadonlyArray<Apart>, specs: number) => {
  const pixels = (step: Apart) => step.spots.reduce((sum, spot) => sum + spot.pixels, 0)
  // What both read aloud alike is the same moment, whose pictures should be the same; read otherwise, one app was mostly a
  // moment ahead. What is read otherwise in tests all over is no moment's.
  const otherwise = new Map(steps.map((step) => [step, movedApart(step.said).rest.map(([electron, native]) => `${electron}\n${native}`)]))
  const met = new Map<string, Set<string>>()
  for (const [step, keys] of otherwise) for (const key of keys) met.set(key, (met.get(key) ?? new Set()).add(step.spec))
  const aside = (step: Apart) => (otherwise.get(step) ?? []).filter((key) => (met.get(key)?.size ?? 0) < EVERYWHERE).length > 0
  const ranked = steps
    .filter((step) => step.spots.length > 0)
    .toSorted((a, b) => Number(aside(a)) - Number(aside(b)) || pixels(b) - pixels(a))
  const same = ranked.filter((step) => !aside(step)).length
  const top = ranked.slice(0, Number(values.top))
  rmSync(join(out, 'top'), { recursive: true, force: true })
  mkdirSync(join(out, 'top'), { recursive: true })
  const lines = [
    `${steps.length} steps of ${specs} tests; ${ranked.length} have a spot apart.`,
    '',
    `PICTURES, the furthest apart first: the ${same} where both read the same aloud, then the rest`,
  ]
  for (const [at, step] of top.entries()) {
    const name = `${String(at + 1).padStart(2, '0')}.png`
    const picture = (app: 'electron' | 'native') => decodePng(readFileSync(join(out, app, step.spec, `${step[app]}.png`)))
    writeFileSync(join(out, 'top', name), encodePng(sideBySide(picture('electron'), picture('native'), null, null)))
    const where = step.spots.slice(0, 4).map(({ box, pixels }) => `${pixels} at ${box.x},${box.y} ${box.width}×${box.height}`)
    lines.push(`  ${name} ${step.spec} ${step.electron}${step.electron === step.native ? '' : ` / ${step.native}`}: ${where.join('; ')}`)
  }
  const alike = steps.filter((step) => pixels(step) <= SAME_MOMENT)
  const read = alike.map((step) => ({ step, ...movedApart(step.said) }))
  /** How often each is met, those of the most tests first. */
  const often = (of: (one: (typeof read)[number]) => ReadonlyArray<string>) => {
    const all = new Map<string, { count: number; readonly first: string; readonly specs: Set<string> }>()
    for (const one of read)
      for (const key of of(one)) {
        const held = all.get(key) ?? { count: 0, first: `${one.step.spec} ${one.step.electron}`, specs: new Set<string>() }
        held.count += 1
        held.specs.add(one.step.spec)
        all.set(key, held)
      }
    return [...all]
      .toSorted(([, a], [, b]) => b.specs.size - a.specs.size || b.count - a.count)
      .map(([key, held]) => `  ${key}\n    in ${held.specs.size} tests, ${held.count} steps; first ${held.first}`)
  }
  const or = (line: string) => (line === '' ? '(nothing)' : line)
  const said = often(({ rest }) => rest.map(([electron, native]) => `Electron: ${or(electron)}\n  native:   ${or(native)}`))
  lines.push('', `READ ALOUD otherwise, in the ${alike.length} steps that look alike; what most tests meet first`, ...said)
  lines.push('', 'READ ALOUD in another place', ...often(({ moved }) => moved))
  writeFileSync(join(out, 'report.txt'), `${lines.join('\n')}\n`)
  process.stdout.write(`${lines[0]} ${said.length} differences read aloud. ${join(out, 'report.txt')}\n`)
}

if (values.share === undefined && !values['no-run']) await run()
await share()
