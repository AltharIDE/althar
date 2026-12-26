/*
 * The running apps compared whole: Electron's and the native one, each opened on the same seeded home, brought to the
 * same screens at the same sizes in light and dark, and read as the suite reads a story (README, "A case"): the
 * accessibility tree, the lines of text, the window's pixels. compare/compare.ts then holds the one to the other by the
 * stories' own rules.
 *
 *   bun apps/native/conformance/windows/windows.ts [--app electron,native] [--screens 'task--*,home--*']
 *     [--sizes 1280x840,880x600] [--themes light,dark] [--scales 1,2] [--words long|asian|right|marks]
 *     [--reseed] [--no-compare] [--out <dir>]
 *
 * `--words` has the homes say what is hard to draw in place of their plain words (words.ts), kept apart in out/windows/<words>.
 *
 * Electron's app is the desktop's build (`vp run @althar/desktop#build`), the native one `ALTHAR_NATIVE_APP`, or the
 * release build with `--features test-hooks`. On Linux they run on a display of their own that no one sees.
 */

import { cpSync, readdirSync, readFileSync, existsSync, mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

import { chooseDisplay, displayEnv, onPath, startXvfb, type Xvfb } from '../../../desktop/scripts/display'
import { caseKey } from '../compare/case'
import { HARD, use } from './words'

const conformance = resolve(import.meta.dir, '..')

const fail = (why: string): never => {
  console.error(`windows: ${why}`)
  process.exit(2)
}

const say = (words: string) => void process.stdout.write(`${words}\n`)

const options = (() => {
  const given = new Map<string, string>()
  const argv = process.argv.slice(2)
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index]!
    if (!arg.startsWith('--')) fail(`what is ${arg}? Every option is a --flag`)
    const [name = '', inline] = arg.slice(2).split('=', 2)
    if (['reseed', 'no-compare', 'list'].includes(name)) {
      given.set(name, '')
      continue
    }
    index += inline === undefined ? 1 : 0
    given.set(name, inline ?? argv[index] ?? fail(`--${name} needs a value`))
  }
  const known = ['app', 'screens', 'sizes', 'themes', 'scales', 'reseed', 'no-compare', 'list', 'out', 'words']
  for (const name of given.keys()) if (!known.includes(name)) fail(`there is no --${name}`)
  const listed = (name: string, usual: string) => (given.get(name) ?? usual).split(',').map((one) => one.trim())
  const words = given.get('words')
  if (words !== undefined && !Object.hasOwn(HARD, words)) fail(`--words is ${Object.keys(HARD).join(', ')}, not ${words}`)
  if (words !== undefined) use(words)
  return {
    apps: listed('app', 'electron,native').map((one) =>
      one === 'electron' || one === 'native' ? one : fail(`--app is electron or native, not ${one}`),
    ),
    screens: listed('screens', '*').map(
      (pattern) => new RegExp(`^${pattern.replaceAll(/[.+?^${}()|[\]\\]/g, '\\$&').replaceAll('*', '.*')}$`),
    ),
    sizes: listed('sizes', '1280x840,880x600').map((size) => {
      const [, width, height] = /^(\d+)x(\d+)$/.exec(size) ?? fail(`--sizes takes 1280x840, not ${size}`)
      return { width: Number(width), height: Number(height) }
    }),
    themes: listed('themes', 'light,dark').map((one) =>
      one === 'light' || one === 'dark' ? one : fail(`--themes is light or dark, not ${one}`),
    ),
    scales: listed('scales', '1').map((one) =>
      Number(one) > 0 ? Number(one) : fail(`--scales is device pixels to a logical one, not ${one}`),
    ),
    out: join(resolve(given.get('out') ?? join(conformance, 'out/windows')), words ?? ''),
    reseed: given.has('reseed'),
    compares: !given.has('no-compare'),
    lists: given.has('list'),
  }
})()

/* A display of its own: Xvfb on Linux, as the end-to-end run's. The driver reads it as it loads, so it loads after. */

let xvfb: Xvfb | undefined
process.on('exit', () => xvfb?.stop())
const runWith = (next: Readonly<Record<string, string | undefined>>) => {
  for (const name of Object.keys(process.env)) if (!(name in next)) delete process.env[name]
  for (const [name, value] of Object.entries(next))
    if (value === undefined) delete process.env[name]
    else process.env[name] = value
}
const display = chooseDisplay(process.platform, process.env, (program) => onPath(program))
if (!options.lists) {
  if (display.kind === 'fail') fail(display.message)
  if (display.kind === 'xvfb') {
    // Room for the largest window at the densest: the native app's pictures are the display's own.
    const most = (side: 'width' | 'height', usual: number) =>
      Math.max(usual, ...options.sizes.map((size) => Math.ceil(size[side] * Math.max(...options.scales))))
    xvfb = startXvfb(display.program, undefined, `${most('width', 1280)}x${most('height', 1024)}x24`)
    runWith(displayEnv(display, process.env, { display: await xvfb.ready, authority: xvfb.authority }))
  } else if (display.kind === 'headless') runWith(displayEnv(display, process.env))
}

const { launchElectron, ELECTRON } = await import('../../../desktop/e2e/driver/electron')
const { launchNative, NATIVE } = await import('../../../desktop/e2e/driver/native')
const { pointerAway, scaleSteps, setScaleStep } = await import('../../../desktop/e2e/driver/system')
const { shoot } = await import('../../../desktop/e2e/canvasViews')
const { readPage } = await import('../web/readPage')
const { SCREENS } = await import('./screens')
const { empty, envOf, seeded, SEEDED } = await import('./seed')
type On = 'empty' | (typeof SEEDED)[number]
type App = Awaited<ReturnType<typeof launchElectron>>

const wanted = SCREENS.filter((screen) => options.screens.some((pattern) => pattern.test(screen.name)))
if (wanted.length === 0) fail('no screen by that name; --list says them')
if (options.lists) {
  for (const { name, what } of wanted) say(`${name.padEnd(36)} ${what}`)
  process.exit(0)
}

/** What is read of a node here: its place in the tree, and in the window. */
interface Read {
  readonly role: string
  readonly depth: number
  readonly box: { readonly y: number; readonly height: number }
}

/**
 * Without the turns of a conversation that stand wholly outside the window, and all in them: each app draws some past what
 * shows, as many as its own list has it, and no one sees which.
 */
const within = <Node extends Read>(nodes: ReadonlyArray<Node>, height: number): Node[] => {
  let out: number | undefined
  return nodes.filter(({ role, depth, box }) => {
    if (out !== undefined && depth > out) return false
    out = role === 'article' && (box.y + box.height <= 0 || box.y >= height) ? depth : undefined
    return out === undefined
  })
}

/** What the window shows, as `case.json` has it, but for its name and its size. */
const readOf = async (app: App, height: number): Promise<Record<string, unknown>> => {
  const ask = NATIVE.get(app)
  if (ask !== undefined) {
    const { nodes, texts } = await ask('case')
    return { nodes: within(nodes as Read[], height), texts }
  }
  const { page } = ELECTRON.get(app) ?? fail('neither app')
  const cdp = await page.context().newCDPSession(page)
  try {
    await cdp.send('Accessibility.enable')
    await cdp.send('DOM.enable')
    const size = await page.evaluate(() => ({ width: window.innerWidth, height: window.innerHeight }))
    const { caseNodes, texts } = await readPage(page, cdp, { x: 0, y: 0, ...size })
    return { nodes: within(caseNodes, height), texts }
  } finally {
    await cdp.detach()
  }
}

/** A read of the window twice the same, `every` ms apart: what arrives late (a picture, a computer's answer) has. */
const standing = async (app: App, height: number, every = 300, within = 15_000) => {
  let before = ''
  for (const end = performance.now() + within; ;) {
    await app.window.still()
    const read = await readOf(app, height)
    const now = JSON.stringify(read)
    if (now === before) return { read, settled: true }
    if (performance.now() > end) return { read, settled: false }
    before = now
    await Bun.sleep(every)
  }
}

/** Puts the app in a theme: an artifact's page too, a view of its own in Electron, which Playwright holds to a theme of its own. */
const wears = async (app: App, theme: 'light' | 'dark') => {
  await app.window.emulate({ colorScheme: theme })
  const pages = ELECTRON.get(app)?.electronApp.windows() ?? []
  for (const page of pages) if (page.url().startsWith('althar-canvas://')) await page.emulateMedia({ colorScheme: theme })
}

const failures: string[] = []
let taken = 0

/** The engine the native app's pages run on, kept from one run to the next (or `ALTHAR_NATIVE_WEB`): the first fetches it. */
const ENGINE = resolve(process.env.ALTHAR_NATIVE_WEB ?? join(options.out, 'web'))
const engine = () => {
  if (existsSync(ENGINE)) process.env.ALTHAR_NATIVE_WEB = ENGINE
}
const keepEngine = (home: string) => {
  const web = join(home, 'profile', 'web')
  if (existsSync(ENGINE) || !existsSync(web)) return
  const fetched = readdirSync(web, { withFileTypes: true }).filter((one) => one.isDirectory() && /^cef-[^.]*(\.\d+)*-[^.]*$/.test(one.name))
  for (const { name } of fetched) cpSync(join(web, name), join(ENGINE, name), { recursive: true, verbatimSymlinks: true })
}

/**
 * Windows' own scale put at this while something is done: the native app there has its scale from the display alone, so both
 * are read on one that has it. Its steps are counted from the one Windows recommends, the least of them 100 %.
 */
const PERCENTS = [100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500]
const byDisplay = (scale: number) => process.platform === 'win32' && scale !== 1
const atScale = async (scale: number, act: () => Promise<void>) => {
  if (!byDisplay(scale)) return await act()
  const [least = 0, now = 0, most = 0] = scaleSteps()
  const step = least + PERCENTS.indexOf(Math.round(scale * 100))
  if (step < least || step > most) fail(`this display can’t be at ${scale}: its steps go from ${least} to ${most}`)
  const back = () => setScaleStep(now)
  process.once('exit', back)
  setScaleStep(step)
  try {
    await act()
  } finally {
    process.off('exit', back)
    back()
  }
}

const reseeded = new Set<string>()

const capture = async (kind: 'electron' | 'native', scale: number, on: On) => {
  const screens = wanted.filter((screen) => screen.on === on)
  if (screens.length === 0) return
  const home = on === 'empty' ? empty() : await seeded(on, options.out, options.reseed && !reseeded.has(on))
  reseeded.add(on)
  if (kind === 'native') engine()
  // Its own pointer, left wherever it was, is over the native app's window, which answers it as well as the driver's.
  if (process.platform === 'win32') pointerAway()
  // What is at work says for how long: the window's clock stands, at two hours and a half after the lead takes its work up
  // again, so both say the same however long each took to open.
  const clock = on === 'busy' ? Date.now() + 2.5 * 60 * 60 * 1000 : undefined
  const env = { ...envOf(on), ...(clock === undefined ? {} : { ALTHAR_WINDOW_CLOCK: String(clock) }) }
  const app = await (kind === 'electron' ? launchElectron : launchNative)(home, env, scale === 1 || byDisplay(scale) ? {} : { scale })
  const { window } = app
  try {
    // Home's idea is the same in both, not one at random: the native app is told by its environment (envOf).
    const page = ELECTRON.get(app)?.page
    if (page !== undefined) {
      await page.addInitScript((draw) => void (Math.random = () => draw), Number(envOf(on).ALTHAR_FAKE_DRAW))
      if (clock !== undefined) await page.clock.setFixedTime(clock)
      await window.reload()
    }
    // What moves for as long as it is there rests, on both.
    await window.emulate({ colorScheme: 'light', reducedMotion: 'reduce' })
    for (const screen of screens) {
      const names = options.sizes.flatMap(({ width }) => options.themes.map((theme) => caseKey(screen.name, theme, scale, [`w${width}`])))
      try {
        await window.setSize(1280, 840)
        await wears(app, 'light')
        await screen.open(app)
        for (const { width, height } of options.sizes) {
          await window.setSize(width, height)
          if (screen.anew === true) await screen.open(app)
          for (const theme of options.themes) {
            const key = caseKey(screen.name, theme, scale, [`w${width}`])
            const folder = join(options.out, kind, key)
            rmSync(folder, { recursive: true, force: true })
            mkdirSync(folder, { recursive: true })
            await wears(app, theme)
            // On the bar, over nothing that answers it.
            await window.mouse.move(Math.round(width / 2), 2)
            const { read, settled } = await standing(app, height)
            // An artifact's page is a view of its own over Electron's window, which the window's own picture leaves out.
            const paged = (await app.canvas.shown()) !== null
            const shot = { path: join(folder, 'shot.png') }
            // Twice the same too: what fades in is among the lines read before it is seen. What never rests is taken as it is.
            let [before, same] = [Buffer.alloc(0), false]
            for (let time = 0; time < 5 && !same; time += 1) {
              if (time > 0) await Bun.sleep(200)
              const on = ELECTRON.get(app)
              if (on === undefined) await (paged ? app.canvas : window).screenshot(shot)
              else if (paged) await shoot(on.page, on.electronApp, on.page, shot.path, 'device')
              else await on.page.screenshot({ ...shot, scale: 'device' })
              const now = readFileSync(shot.path)
              const wide = now.readUInt32BE(16)
              if (byDisplay(scale) && wide !== Math.round(width * scale)) throw new Error(`drawn ${wide} px wide, not at ${scale}`)
              same = now.equals(before)
              before = now
            }
            const said = {
              story: screen.name,
              theme,
              scale,
              viewport: { width, height },
              layout: 'fullscreen',
              root: { x: 0, y: 0, width, height },
              settled,
              ...read,
            }
            writeFileSync(join(folder, 'case.json'), `${JSON.stringify(said, null, 2)}\n`)
            taken += 1
            say(`${kind} ${key}${settled ? '' : ' (still changing)'}`)
          }
        }
        await window.setSize(1280, 840)
        await screen.close?.(app)
      } catch (error) {
        const why = error instanceof Error ? error.message : String(error)
        failures.push(`${kind} ${screen.name}: ${why.split('\n').slice(0, 6).join('\n    ')}`)
        console.error(`${kind} ${screen.name} failed: ${why.split('\n')[0]}`)
        for (const name of names) {
          const folder = join(options.out, kind, name)
          if (!existsSync(join(folder, 'case.json'))) rmSync(folder, { recursive: true, force: true })
        }
        await window.screenshot({ path: join(options.out, 'failed', `${kind}-${screen.name}.png`) }).catch(() => {})
        // Whatever it left over the window is put away for the next.
        for (let time = 0; time < 3; time++) await window.keyboard.press('Escape').catch(() => {})
      }
    }
  } finally {
    await app.close().catch((error: unknown) => console.error(`Closing ${kind}: ${String(error)}`))
    if (kind === 'native') keepEngine(home)
  }
}

for (const kind of options.apps)
  for (const scale of options.scales)
    await atScale(scale, async () => {
      for (const on of [...SEEDED, 'empty'] as const) await capture(kind, scale, on)
    })

say(`\n${taken} windows read${failures.length > 0 ? `; ${failures.length} screens couldn’t be reached:` : '.'}`)
for (const failure of failures) say(`  ${failure}`)

xvfb?.stop()
let code = failures.length > 0 ? 1 : 0
if (options.compares) {
  const compared = Bun.spawnSync(
    [
      process.execPath,
      join(conformance, 'compare/compare.ts'),
      '--web',
      join(options.out, 'electron'),
      '--native',
      join(options.out, 'native'),
      '--out',
      options.out,
      '--accepted',
      join(conformance, 'windows/accepted.json'),
    ],
    { stdio: ['inherit', 'inherit', 'inherit'] },
  )
  code ||= compared.exitCode
}
process.exit(code)
