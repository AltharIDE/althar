/*
 * Whether each play's script means what its play means (docs/plans/native.md, C1). Every story whose play was
 * translated whole (crates/gallery/data/plays, `bun run plays`) is captured twice by capture.ts, in light at scale 1:
 * once played by Storybook, once by its script (capture.ts --plays, plays.ts), and the two captures are held to each
 * other. They agree when they have the same accessibility tree (every node's role, name, description, value, level,
 * states, props, depth and layer) and the same lines of text; whether their boxes agree too, within the comparison's
 * tolerances (a node's 1 px, a line's 2 px), is said beside it.
 *
 *   bun apps/native/conformance/web/playsAgree.ts [--stories 'primitives-*,thread-*'] [--input real|testing-library]
 *     [--static <dir>] [--pages 1|2] [--batch 200] [--again] [--script-only | --storybook-only | --compare-only] [--fresh]
 *     [--out <dir>]
 *
 * --input says how the script's actions are made: as a person makes them, through Playwright's mouse and keyboard
 * (`real`, the default, which is what the native driver does), or through user-event, as the play made them.
 * --again captures Storybook's side a second time and holds it to the first, to tell a story that differs from itself
 * from one whose script differs from its play. --script-only captures only the scripts' side, beside a Storybook side
 * captured before, and --storybook-only only Storybook's (the two can run at once); --compare-only compares what is
 * already captured. Storybook's side of a story already captured is
 * kept (its play doesn't change with the translator) unless --fresh.
 *
 * Captures go to out/plays/<side>/ here, and what was found to out/plays/agreement-<input>.json.
 */

import { spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { delimiter, join, relative, resolve, sep } from 'node:path'

import type { BrowserType, Page } from 'playwright'

import type { Box, Case, CaseNode } from '../compare/case'
import { renderPhase } from './inPage'
import { allScripts, type Input, inputs } from './plays'

const conformance = resolve(import.meta.dir, '..')

const fail = (why: string): never => {
  console.error(`playsAgree: ${why}`)
  process.exit(1)
}
const say = (line: string) => process.stdout.write(`${line}\n`)

const options = (() => {
  const given = new Map<string, string>()
  const flags = new Set<string>()
  const argv = process.argv.slice(2)
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index]!
    if (!arg.startsWith('--')) fail(`what is ${arg}? Every option is a --flag`)
    const name = arg.slice(2)
    if (['again', 'compare-only', 'script-only', 'storybook-only', 'fresh'].includes(name)) flags.add(name)
    else given.set(name, argv[++index] ?? fail(`--${name} needs a value`))
  }
  for (const name of given.keys())
    if (!['stories', 'input', 'static', 'pages', 'batch', 'out'].includes(name)) fail(`there is no --${name}`)
  const input = inputs.find((one) => one === (given.get('input') ?? 'real')) ?? fail('--input is real or testing-library')
  return {
    stories: (given.get('stories') ?? '*').split(',').filter(Boolean),
    input,
    staticDir: resolve(given.get('static') ?? join(conformance, 'out/storybook')),
    pages: given.get('pages') ?? '1',
    batch: Number(given.get('batch') ?? '200'),
    again: flags.has('again'),
    compareOnly: flags.has('compare-only'),
    scriptOnly: flags.has('script-only'),
    storybookOnly: flags.has('storybook-only'),
    fresh: flags.has('fresh'),
    out: resolve(given.get('out') ?? join(conformance, 'out/plays')),
  }
})()

const glob = (pattern: string) =>
  new RegExp(
    `^${pattern
      .replace(/[.+^${}()|[\]\\]/g, '\\$&')
      .replace(/\*/g, '.*')
      .replace(/\?/g, '.')}$`,
  )
const patterns = options.stories.map(glob)
const index = JSON.parse(readFileSync(join(options.staticDir, 'index.json'), 'utf8')) as { entries: Record<string, { type: string }> }
const built = new Set(Object.keys(index.entries))
const stories = [...allScripts().keys()].filter((id) => built.has(id) && patterns.some((pattern) => pattern.test(id))).sort()
if (stories.length === 0) fail(`no story with a whole script matches ${options.stories.join(', ')} (run bun run plays first)`)

/* ---- The captures -------------------------------------------------------------------------------------------------- */

const sides = {
  storybook: join(options.out, 'storybook'),
  again: join(options.out, 'storybook-again'),
  script: join(options.out, `script-${options.input}`),
}

/** Whether a side has a story's capture, or what kept it from one. */
const captured = (side: string, story: string) => ['case.json', 'error.txt'].some((file) => existsSync(join(side, story, 'light@1', file)))

/**
 * capture.ts over the stories, a batch at a time, so a browser that falls over takes only its batch with it; Storybook's
 * side only where it hasn't one yet (its play doesn't change with the translator), unless --fresh.
 */
const captureAll = (out: string, plays: Input | null, again = false) => {
  const wanted = plays || again || options.fresh ? stories : stories.filter((story) => !captured(out, story))
  for (let at = 0; at < wanted.length; at += options.batch) {
    const batch = wanted.slice(at, at + options.batch)
    const args = ['--stories', batch.join(','), '--themes', 'light', '--scales', '1', '--no-focus', '--no-motion']
    args.push('--pages', options.pages, '--static', options.staticDir, '--out', out, ...(plays ? ['--plays', plays] : []))
    say(`  ${relative(conformance, out)}: ${at + batch.length}/${wanted.length}`)
    const ran = spawnSync('bun', [join(import.meta.dir, 'capture.ts'), ...args], { stdio: ['ignore', 'ignore', 'inherit'] })
    if (ran.status !== 0) say(`  capture.ts ended ${ran.status ?? ran.signal} on stories ${at + 1}–${at + batch.length}`)
  }
}

/* ---- Whether Storybook's own play held ----------------------------------------------------------------------------- */

/*
 * The kit's Storybook doesn't stop at a play that throws (storybook/test's annotations set throwPlayFunctionExceptions
 * to false): the story is drawn as the play left it, and capture.ts captures that. So each story's play is run once
 * more here and whether it threw is kept, so that a capture of a play that failed isn't taken for what the play means.
 */
const playsThrew = async (which: readonly string[]): Promise<Record<string, string | null>> => {
  const places = [import.meta.dir, ...(process.env.NODE_PATH ?? '').split(delimiter).filter(Boolean)]
  let chromium: BrowserType | undefined
  for (const place of places) {
    try {
      const found = createRequire(join(place, 'noop.js'))('playwright') as typeof import('playwright')
      if (existsSync(found.chromium.executablePath())) chromium ??= found.chromium
    } catch {
      // Not there; the next place may have one.
    }
  }
  if (!chromium) return fail('no Playwright here has its Chromium installed')
  const server = Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    async fetch(request) {
      let path = decodeURIComponent(new URL(request.url).pathname)
      if (path.endsWith('/')) path += 'index.html'
      const local = resolve(options.staticDir, `.${path}`)
      if (!local.startsWith(options.staticDir + sep)) return new Response('Not found', { status: 404 })
      const file = Bun.file(local)
      return (await file.exists())
        ? new Response(file, { headers: { 'cache-control': 'public, max-age=86400' } })
        : new Response('Not found', { status: 404 })
    },
  })
  const browser = await chromium.launch()
  const threw: Record<string, string | null> = {}
  const queue = [...which]
  // What the play threw, as the preview tells its manager: kept on the window by an init script.
  const listen = () => {
    let channel: { on: (event: string, listener: (error: { message?: string }) => void) => void } | undefined
    Object.defineProperty(window, '__STORYBOOK_ADDONS_CHANNEL__', {
      configurable: true,
      get: () => channel,
      set: (value: typeof channel) => {
        channel = value
        value?.on('playFunctionThrewException', (error) => {
          ;(window as unknown as { __playThrew?: string }).__playThrew = error.message ?? 'it threw'
        })
      },
    })
  }
  const worker = async () => {
    let page: Page = await browser.newPage({ viewport: { width: 900, height: 900 } })
    await page.addInitScript(listen)
    for (let story = queue.shift(); story; story = queue.shift()) {
      try {
        const globals = encodeURIComponent('theme:light;a11y.manual:!true')
        await page.goto(`http://127.0.0.1:${server.port}/iframe.html?id=${encodeURIComponent(story)}&viewMode=story&globals=${globals}`)
        await page.waitForFunction(renderPhase, story, { timeout: 20000, polling: 50 })
        threw[story] = await page.evaluate(() => (window as unknown as { __playThrew?: string }).__playThrew ?? null)
      } catch (error) {
        threw[story] = `it didn't finish: ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`
        await page.close().catch(() => undefined)
        page = await browser.newPage({ viewport: { width: 900, height: 900 } })
        await page.addInitScript(listen)
      }
    }
    await page.close().catch(() => undefined)
  }
  await Promise.all(Array.from({ length: Number(options.pages) }, worker))
  await browser.close()
  await server.stop(true)
  return threw
}

const threwFile = join(options.out, 'storybook-plays.json')

if (!options.compareOnly) {
  const began = performance.now()
  say(`playsAgree: ${stories.length} stories with whole scripts, captured by Storybook's play and by their scripts (${options.input})`)
  if (!options.scriptOnly) {
    captureAll(sides.storybook, null)
    say('  whether each of their plays throws, played by Storybook')
    const known = existsSync(threwFile) ? (JSON.parse(readFileSync(threwFile, 'utf8')) as Record<string, string | null>) : {}
    mkdirSync(options.out, { recursive: true })
    writeFileSync(
      threwFile,
      `${JSON.stringify({ ...known, ...(await playsThrew(options.fresh ? stories : stories.filter((story) => !(story in known)))) }, null, 1)}\n`,
    )
  }
  if (options.again) captureAll(sides.again, null, true)
  if (!options.storybookOnly) captureAll(sides.script, options.input)
  say(`  captured in ${((performance.now() - began) / 1000).toFixed(0)} s`)
}

/* ---- Holding one capture to the other ------------------------------------------------------------------------------ */

type Read = { readonly kind: 'case'; readonly case: Case } | { readonly kind: 'error'; readonly why: string } | { readonly kind: 'missing' }

const read = (side: string, story: string): Read => {
  const folder = join(side, story, 'light@1')
  if (existsSync(join(folder, 'case.json')))
    return { kind: 'case', case: JSON.parse(readFileSync(join(folder, 'case.json'), 'utf8')) as Case }
  if (existsSync(join(folder, 'error.txt')))
    return { kind: 'error', why: readFileSync(join(folder, 'error.txt'), 'utf8').split('\n')[0]!.slice(0, 300) }
  return { kind: 'missing' }
}

const nodeWords = (node: CaseNode, focus = true) =>
  [
    `${node.layer}/${node.depth}`,
    node.role,
    JSON.stringify(node.name),
    node.description ? `desc ${JSON.stringify(node.description)}` : '',
    node.value === null ? '' : `value ${JSON.stringify(node.value)}`,
    node.level === null ? '' : `level ${node.level}`,
    node.states.filter((state) => focus || state !== 'focused').join(','),
    Object.keys(node.props).length > 0 ? JSON.stringify(node.props) : '',
  ]
    .filter(Boolean)
    .join(' ')

const near = (one: Box, two: Box, within: number) =>
  Math.abs(one.x - two.x) <= within &&
  Math.abs(one.y - two.y) <= within &&
  Math.abs(one.x + one.width - (two.x + two.width)) <= within &&
  Math.abs(one.y + one.height - (two.y + two.height)) <= within

/** The first place two lists differ, as words, or null where they are the same. */
const firstDifference = (left: readonly string[], right: readonly string[]): string | null => {
  for (let at = 0; at < Math.max(left.length, right.length); at += 1)
    if (left[at] !== right[at]) return `at ${at}: ${left[at] ?? '(none)'}  ≠  ${right[at] ?? '(none)'}  (${left.length} vs ${right.length})`
  return null
}

/**
 * How a story's two captures compare: the same (`agree`), or differing only in where focus is (`focus`: the preview's
 * afterEach puts focus down as a closing popup gives it back, so which of the two comes last is a race the play's
 * pace decides), in the tree, in the texts; or one side not captured.
 */
type Result = 'agree' | 'focus' | 'tree' | 'texts' | 'script failed' | 'storybook failed' | 'missing'

interface Held {
  readonly story: string
  readonly result: Result
  readonly boxes?: boolean
  readonly why?: string
}

const hold = (story: string, oracleSide: string, otherSide: string): Held => {
  const oracle = read(oracleSide, story)
  const other = read(otherSide, story)
  if (oracle.kind !== 'case')
    return {
      story,
      result: oracle.kind === 'error' ? 'storybook failed' : 'missing',
      ...(oracle.kind === 'error' ? { why: oracle.why } : {}),
    }
  if (other.kind !== 'case')
    return { story, result: other.kind === 'error' ? 'script failed' : 'missing', ...(other.kind === 'error' ? { why: other.why } : {}) }
  const tree = firstDifference(
    oracle.case.nodes.map((node) => nodeWords(node)),
    other.case.nodes.map((node) => nodeWords(node)),
  )
  const unfocused =
    tree &&
    firstDifference(
      oracle.case.nodes.map((node) => nodeWords(node, false)),
      other.case.nodes.map((node) => nodeWords(node, false)),
    )
  if (tree && unfocused) return { story, result: 'tree', why: unfocused }
  const texts = firstDifference(
    oracle.case.texts.map((line) => line.text),
    other.case.texts.map((line) => line.text),
  )
  if (texts) return { story, result: 'texts', why: texts }
  const boxes =
    near(oracle.case.root, other.case.root, 1) &&
    oracle.case.nodes.every((node, at) => near(node.box, other.case.nodes[at]!.box, 1)) &&
    oracle.case.texts.every((line, at) => near(line.box, other.case.texts[at]!.box, 2))
  return tree ? { story, result: 'focus', boxes, why: tree } : { story, result: 'agree', boxes }
}

const threw = existsSync(threwFile) ? (JSON.parse(readFileSync(threwFile, 'utf8')) as Record<string, string | null>) : {}
const results = stories.map((story) => hold(story, sides.storybook, sides.script))
const unstable = options.again || existsSync(sides.again) ? stories.map((story) => hold(story, sides.storybook, sides.again)) : []
const unstableIds = new Set(unstable.filter((one) => one.result !== 'agree' && one.result !== 'missing').map((one) => one.story))

const count = (list: readonly Held[], ...wanted: Result[]) => list.filter((one) => wanted.includes(one.result)).length
const differing: Result[] = ['tree', 'texts']
const compared = results.filter((one) => ['agree', 'focus', 'tree', 'texts'].includes(one.result))
// What Storybook's own play threw is told apart: its capture isn't what the play means.
const failedPlays = compared.filter((one) => typeof threw[one.story] === 'string')
const sound = compared.filter((one) => typeof threw[one.story] !== 'string')
const totals = {
  stories: results.length,
  compared: compared.length,
  agree: count(compared, 'agree'),
  agreeInBoxes: compared.filter((one) => one.result === 'agree' && one.boxes).length,
  focusOnly: count(compared, 'focus'),
  tree: count(compared, 'tree'),
  texts: count(compared, 'texts'),
  storybookPlayThrew: failedPlays.length,
  soundCompared: sound.length,
  soundAgree: count(sound, 'agree', 'focus'),
  scriptFailed: count(results, 'script failed'),
  storybookFailed: count(results, 'storybook failed'),
  missing: count(results, 'missing'),
  unstable: unstableIds.size,
}

const percent = (part: number, whole: number) => (whole === 0 ? '–' : `${((100 * part) / whole).toFixed(1)}%`)
say(`playsAgree (${options.input}): ${totals.stories} stories with whole scripts, ${totals.compared} captured on both sides`)
say(
  `  ${totals.agree} agree in tree and texts, ${totals.focusOnly} more in all but where focus is (${percent(totals.agree + totals.focusOnly, totals.compared)}); ${totals.agreeInBoxes} agree in their boxes too`,
)
say(
  `  ${totals.tree} differ in the tree, ${totals.texts} in the texts; the script failed on ${totals.scriptFailed}, Storybook on ${totals.storybookFailed}; ${totals.missing} not captured`,
)
say(
  `  Storybook's own play threw on ${totals.storybookPlayThrew} of those compared; of the other ${totals.soundCompared}, ${totals.soundAgree} agree (${percent(totals.soundAgree, totals.soundCompared)})`,
)
if (unstable.length > 0)
  say(
    `  Storybook's side differs from itself on ${unstableIds.size} stories, ${count(
      results.filter((one) => unstableIds.has(one.story)),
      ...differing,
    )} of those differ here`,
  )
const shown = results.filter((one) => one.result !== 'agree' && one.result !== 'focus' && one.result !== 'storybook failed')
for (const one of shown.slice(0, 60)) {
  const notes = [
    typeof threw[one.story] === 'string' ? `its play threw: ${String(threw[one.story]).slice(0, 80)}` : '',
    unstableIds.has(one.story) ? 'Storybook differs from itself' : '',
  ]
  say(`  ${one.result}: ${one.story}: ${one.why ?? ''}${notes.some(Boolean) ? `  [${notes.filter(Boolean).join('; ')}]` : ''}`)
}
if (shown.length > 60) say(`  … and ${shown.length - 60} more (agreement-${options.input}.json)`)

mkdirSync(options.out, { recursive: true })
writeFileSync(
  join(options.out, `agreement-${options.input}.json`),
  `${JSON.stringify({ input: options.input, totals, unstable: [...unstableIds], threw, results }, null, 1)}\n`,
)
