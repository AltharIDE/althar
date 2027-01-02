import type { ChildProcess } from 'node:child_process'
import {
  accessSync,
  constants,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs'
import { delimiter, dirname, join } from 'node:path'

import { budget } from '@althar/testing/budget'
import { _electron as electron, type ElectronApplication, type Locator, type Page, expect as playwright, test } from '@playwright/test'

import { ALL_OFF, type FeatureFlags } from '../src/main/preferences/featureFlags'

/* What the end-to-end tests share: the app launched on a profile of its own, with the fake agents, and the person's ways in. */

/** Waits as the tests' config has it (playwright.config.ts), where a script outside them seeds a profile with these too. */
const expect = playwright.configure({ timeout: budget.medium })

const app = join(import.meta.dirname, '..')

/**
 * Althar's own window. Not `firstWindow()`: where the edge is the menu bar
 * (Linux), its sheet is a page of its own made as the app starts, and on a
 * busy machine it can be the first to appear. A window's address can come
 * after the window, so it reads them all until one is Althar's, and says
 * which were open if none is.
 */
export const mainWindow = async (electronApp: ElectronApplication): Promise<Page> => {
  const isMain = (page: Page) => page.url().split(/[?#]/)[0]?.endsWith('/renderer/index.html') === true
  let found: Page | undefined
  await expect
    .poll(
      () => {
        found = electronApp.windows().find(isMain)
        return found === undefined ? electronApp.windows().map((page) => page.url()) : 'open'
      },
      { message: "Althar's window opens" },
    )
    .toBe('open')
  return found as Page
}

/**
 * Quiet on a Mac unless ALTHAR_E2E_FOREGROUND=1: the app runs clear of the
 * person's desktop, never taking focus or a place on the Dock, so tests can
 * run while they work. In the foreground it shows and behaves as it does for
 * a person. Elsewhere it runs in the foreground: on CI's Linux, under a
 * virtual display with no one at it, quiet runs took three times as long.
 */
const quiet = process.platform === 'darwin' && process.env.ALTHAR_E2E_FOREGROUND !== '1'

/**
 * Chromium's switches for the display the run was given (scripts/display.ts): on Linux without Xvfb, its headless
 * Ozone platform, which draws the windows in memory and shows them on no display, on a screen as big as Xvfb's (it
 * would be 1 × 1 px otherwise).
 */
export const displaySwitches: ReadonlyArray<string> =
  process.platform === 'linux' && process.env.ALTHAR_E2E_OZONE === 'headless'
    ? ['--ozone-platform=headless', '--ozone-override-screen-size=1280,1024']
    : process.platform === 'linux' && process.env.DISPLAY === undefined && process.env.WAYLAND_DISPLAY !== undefined
      ? ['--ozone-platform=wayland']
      : []

/** The commands the app runs as it would on any computer: git, Node and its npm, and Bun. */
const TOOLS = ['git', 'node', 'npm', 'npx', 'bun', 'bunx'] as const

/** Where `command` is on the tests' own PATH, if it is. */
const which = (command: string): string | undefined => {
  const name = process.platform === 'win32' ? `${command}.exe` : command
  for (const dir of (process.env.PATH ?? process.env.Path ?? '').split(delimiter)) {
    if (dir === '') continue
    try {
      accessSync(join(dir, name), constants.X_OK)
      return join(dir, name)
    } catch {
      // Not here.
    }
  }
  return undefined
}

/**
 * The PATH the app is given: the tools it runs (`TOOLS`), as the tests find them, and the system's own folders, never the
 * folders the tools came from, which on a person's computer hold their agents too (Homebrew's, `~/.local/bin`). Each tool
 * is linked into a folder of `home`'s own. On Windows, where a program linked elsewhere no longer finds what it ships
 * with, each tool's own folder instead, beside the system's.
 */
export const appPath = (home: string): string => {
  if (process.platform === 'win32') {
    const system = (process.env.SystemRoot ?? 'C:\\Windows').toLowerCase()
    const own = (process.env.Path ?? process.env.PATH ?? '').split(delimiter).filter((dir) => dir.toLowerCase().startsWith(system))
    const tools = TOOLS.flatMap((tool) => {
      const at = which(tool)
      return at === undefined ? [] : [dirname(at)]
    })
    return [...new Set([...tools, ...own])].join(delimiter)
  }
  const linked = join(home, '.e2e-path')
  mkdirSync(linked, { recursive: true })
  for (const tool of TOOLS) {
    const at = which(tool)
    if (at !== undefined && !existsSync(join(linked, tool))) symlinkSync(at, join(linked, tool))
  }
  return [linked, '/usr/bin', '/bin', '/usr/sbin', '/sbin'].join(delimiter)
}

/**
 * A stand-in for the person's editor, and for the Mac's `open`, which starts one there: first on the app's PATH, each
 * writes down what it was asked to open, a line each, its paths with `/` on every system, and opens nothing. It is found as
 * Cursor: on Linux and Windows by its command, Windows' a script, and on a Mac by an app in the home's own folder, before
 * whichever the computer has.
 */
export const standInEditor = (home: string): { readonly path: string; readonly asked: () => string } => {
  const [bin, log] = [join(home, 'bin'), join(home, 'opened.log')]
  mkdirSync(bin)
  mkdirSync(join(home, 'Applications', 'Cursor.app'), { recursive: true })
  for (const name of ['open', 'cursor']) writeFileSync(join(bin, name), `#!/bin/sh\nprintf '%s\\n' "$*" >> '${log}'\n`, { mode: 0o755 })
  writeFileSync(join(bin, 'cursor.cmd'), `@echo %*>> "${log}"\r\n`)
  return {
    path: `${bin}${delimiter}${appPath(home)}`,
    asked: () => (existsSync(log) ? readFileSync(log, 'utf8').replaceAll('\\', '/') : ''),
  }
}

/**
 * Where the app's home is: `home`, so nothing of the person's (their agents' folders and sign-ins, their git config,
 * `~/Documents`) is what a test finds. On Windows Node reads it from USERPROFILE, and npm's global commands from APPDATA.
 */
export const homeIn = (home: string): Record<string, string> =>
  process.platform === 'win32' ? { HOME: home, USERPROFILE: home, APPDATA: join(home, 'AppData', 'Roaming') } : { HOME: home }

/**
 * Launches the app on `home`'s profile, with `home` as its home and a PATH without the person's agents (`appPath`), so
 * what a test finds is what it set up, not what this computer has installed. Playwright has the window's `prefers-color-scheme` say light unless told otherwise;
 * `scheme: 'system'` leaves it to the app's own appearance, as it is outside a test.
 */
/** What names the desktop to the app (main/windows/desktop.ts), left out of what a spec's app inherits. */
const DESKTOP_NAMES = [
  'XDG_CURRENT_DESKTOP',
  'XDG_SESSION_DESKTOP',
  'DESKTOP_SESSION',
  'KDE_FULL_SESSION',
  'KDE_SESSION_VERSION',
  'GNOME_SHELL_SESSION_MODE',
  'SWAYSOCK',
  'I3SOCK',
  'HYPRLAND_INSTANCE_SIGNATURE',
  'NIRI_SOCKET',
]

/**
 * The moves the app's runtime refused as its lifecycles don't draw them (the runtime's records.ts, `move`), each a line
 * of the file its launch names, taken so each is said once, however often the app is launched on `home`.
 */
const refusedIn = (file: string): ReadonlyArray<string> => {
  if (!existsSync(file)) return []
  const said = readFileSync(file, 'utf8')
    .split('\n')
    .filter((line) => line !== '')
  rmSync(file, { force: true })
  return said
}

/**
 * Fails the spec that made a move its lifecycle doesn't draw, as the unit tests' setup does: once the app has closed,
 * however it closed, softly, so what else failed is said too. Outside a spec, as Playwright closes an app it left
 * open, there is none to fail, and the file is left as it is.
 */
export const failRefused = (file: string) => {
  try {
    test.info()
  } catch {
    return
  }
  const refused = refusedIn(file)
  if (refused.length === 0) return
  expect.soft(refused, 'Moves the app’s runtime refused, which their lifecycles don’t draw').toEqual([])
}

/**
 * The environment the app is launched with on `home`, whichever app it is (e2e/driver: Electron's, or the native app's,
 * whose runtime and shell read the same): `home` as its home, a PATH without the person's agents, the fake agents, and
 * what the spec adds.
 */
export const appEnv = (home: string, env: Record<string, string> = {}): Record<string, string> => {
  // Run from inside an Electron app, as a lead in Althar is, the shell says to run Electron as Node; the app must run as itself.
  // And from inside an agent's sandbox, git is configured for the agent (its proxy, its safe folders): the app's git is its own.
  // Windows names it Path, and a second spelling beside it would leave which one the app reads to chance.
  // And the desktop it runs on is none the app knows (main/windows/desktop.ts), as CI's virtual display is: the window draws its own
  // buttons, all three, whatever desktop the person running the specs is on (KWin's frame would draw none, GNOME close alone).
  const inherited = Object.fromEntries(
    Object.entries(process.env).filter(
      (entry): entry is [string, string] =>
        entry[1] !== undefined &&
        entry[0] !== 'ELECTRON_RUN_AS_NODE' &&
        // The real keychain is for a spec that asks for it (pairing.spec.ts), never one inherited from the shell.
        entry[0] !== 'ALTHAR_NATIVE_KEYRING' &&
        !entry[0].startsWith('GIT_') &&
        entry[0].toUpperCase() !== 'PATH' &&
        !DESKTOP_NAMES.includes(entry[0]),
    ),
  )
  return {
    ...inherited,
    ...homeIn(home),
    PATH: appPath(home),
    ALTHAR_PROFILE: join(home, 'profile'),
    ALTHAR_WORKTREES: join(home, 'worktrees'),
    ALTHAR_FAKE_AGENTS: '1',
    ALTHAR_CODE_HOME: home,
    // Closing the app with work running would otherwise wait on Quit's question; only quit.spec.ts asks it (ALTHAR_QUIT_WITHOUT_ASKING=0).
    ALTHAR_QUIT_WITHOUT_ASKING: '1',
    // No tray, whatever the computer running the specs has, so closing the last window quits off a Mac, as on CI's display;
    // inTray.spec.ts gives it one (ALTHAR_FAKE_TRAY=1). A Mac's menu bar is always there.
    ...(process.platform === 'darwin' ? {} : { ALTHAR_FAKE_TRAY: '0' }),
    // Its runtime refuses a move its lifecycles don't draw, as the unit tests' does, saying each in a file read as it
    // closes (`failRefused`). A packaged app is a release, which never refuses whatever this says.
    ALTHAR_REFUSE_FORBIDDEN_MOVES: '1',
    ALTHAR_REFUSED_MOVES: refusedLog(home),
    ...(quiet ? { ALTHAR_QUIET: '1' } : {}),
    ...env,
  }
}

/**
 * The environment of an app that works with the person's own agents, signed in as they are on this computer: the shell's, its
 * home and its PATH among it, on a profile of its own in `home`. For the specs of real agents, run by hand.
 */
export const ownEnv = (home: string, env: Record<string, string> = {}): Record<string, string> => ({
  ...Object.fromEntries(
    Object.entries(process.env).filter(
      (entry): entry is [string, string] =>
        entry[1] !== undefined &&
        entry[0] !== 'ELECTRON_RUN_AS_NODE' &&
        entry[0] !== 'ALTHAR_FAKE_AGENTS' &&
        // As git hands them to what it runs: the app's git is its own.
        !entry[0].startsWith('GIT_'),
    ),
  ),
  ALTHAR_PROFILE: join(home, 'profile'),
  ALTHAR_WORKTREES: join(home, 'worktrees'),
  ALTHAR_CODE_HOME: home,
  ALTHAR_QUIT_WITHOUT_ASKING: '1',
  ...env,
})

/** Where the app's runtime on `home` says the moves it refused. */
export const refusedLog = (home: string) => join(home, 'refused-moves.log')

export const launch = async (
  home: string,
  env: Record<string, string> = {},
  {
    scheme,
    switches = [],
    own = false,
    build = app,
  }: { readonly scheme?: 'system'; readonly switches?: ReadonlyArray<string>; readonly own?: boolean; readonly build?: string } = {},
) => {
  const refused = refusedLog(home)
  const electronApp = await electron.launch({
    timeout: budget.medium,
    // Chromium refuses to run as root with its sandbox, as in a container: there, without it.
    // And Chromium's switches a spec asks for, as for a camera where the machine has none.
    args: [build, ...(process.getuid?.() === 0 ? ['--no-sandbox'] : []), ...displaySwitches, ...switches],
    ...(scheme === 'system' ? { colorScheme: null } : {}),
    env: own ? ownEnv(home, env) : appEnv(home, env),
  })
  electronApp.once('close', () => failRefused(refused))
  // With no graphics card, as in a headless Wayland session, Chromium never says a hidden window has drawn, which the app waits for to show it.
  if (displaySwitches.includes('--ozone-platform=wayland'))
    await electronApp.evaluate(({ app, BrowserWindow }) => {
      for (const window of BrowserWindow.getAllWindows()) window.show()
      app.on('browser-window-created', (_event, window) => window.show())
    })
  // And once a spec's own close has ended, should the app's end come after it.
  const close = electronApp.close.bind(electronApp)
  electronApp.close = async () => {
    await close()
    failRefused(refused)
  }
  // Playwright gives the config's times to the browsers it starts, not to an app it launches, whose actions would each have
  // 30 s on any machine: a click, or a wait for the window, takes the medium budget, as an assertion does (playwright.config.ts).
  electronApp.context().setDefaultTimeout(budget.medium)
  // Keep the process while the transport is live: process() itself is unavailable after the app quits.
  const child = electronApp.process()
  return { electronApp, child, page: await mainWindow(electronApp) }
}

/**
 * Turns feature flags on in the profile's desktop.json before the app launches, as the Feature flags menu of a build
 * from source keeps them (main/preferences/featureFlags.ts): every spec's app is one, and has them all off otherwise.
 */
export const withFeatures = (home: string, flags: Partial<FeatureFlags>) => {
  const profile = join(home, 'profile')
  mkdirSync(profile, { recursive: true })
  const file = join(profile, 'desktop.json')
  const kept = existsSync(file) ? (JSON.parse(readFileSync(file, 'utf8')) as Record<string, unknown>) : {}
  writeFileSync(file, JSON.stringify({ ...kept, featureFlags: { ...ALL_OFF, ...flags } }))
}

/** Answers the folder picker with `path`, or several, as if the person chose them. */
export const chooseFolder = (electronApp: ElectronApplication, path: string | ReadonlyArray<string>) =>
  electronApp.evaluate(
    ({ dialog }, chosen) => {
      dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: chosen })) as typeof dialog.showOpenDialog
    },
    typeof path === 'string' ? [path] : [...path],
  )

/**
 * Past the door before the welcome and its tour, where they show: on a profile that hasn't passed them, Althar used here
 * with no account. Then the welcome is on its agents.
 */
export const pastTheTour = async (page: Page) => {
  const local = page.getByRole('button', { name: /^Use Althar on this / })
  const skip = page.getByRole('button', { name: 'Skip', exact: true })
  const agents = page.getByRole('heading', { name: 'Your agents', level: 1 })
  await expect(local.or(skip).or(agents).first()).toBeVisible()
  if (await local.isVisible()) await local.click()
  await expect(skip.or(agents).first()).toBeVisible()
  if (await skip.isVisible()) await skip.click()
  await expect(agents).toBeVisible()
}

/** Past the welcome's tour and its agents, to its first project's step. */
export const toFirstProject = async (page: Page) => {
  await pastTheTour(page)
  await page.getByRole('button', { name: /^Continue/ }).click()
}

/** Past the welcome's code host and tracker, where a tracker can be connected, opening the project made on it. */
export const openMadeProject = async (page: Page) => {
  const on = page.getByRole('button', { name: /^(Not now|Continue)$/ })
  const open = page.getByRole('button', { name: /^Open (?!a project$)/ })
  await expect(on.or(open).first()).toBeVisible()
  if (await on.isVisible()) await on.click()
  await open.click()
}

/** Makes the first project of the folder at `path`, added on the welcome as the person would, and opens it. */
export const openFirstProject = async (electronApp: ElectronApplication, page: Page, path: string) => {
  await toFirstProject(page)
  await chooseFolder(electronApp, path)
  await page.getByRole('button', { name: /Choose a folder/ }).click()
  // Ticked once found: one repository, or each of a folder of several.
  await expect(
    page.getByRole('list', { name: 'Repositories for the project' }).getByRole('checkbox', { checked: true }).first(),
  ).toBeVisible()
  await page.getByRole('button', { name: /Make the project/ }).click()
  await openMadeProject(page)
}

/**
 * Text on show. The window keeps the screens of the places the person was on
 * in the page, hidden (`KeptScreens`), and getByText finds text there too: a
 * board's card behind its task, the coordinator's thread behind a lead's.
 */
export const shown = (page: Page, text: string | RegExp, options?: { readonly exact?: boolean }) =>
  page.getByText(text, options).filter({ visible: true })

/**
 * Ship on a change's card, named by its route: its stops after Ship, as "Ship push" or "Ship review, then push, then
 * ready". The header's and the board card's say how many commits instead.
 */
export const SHIP_ON_CARD = /^Ship (review|push)(, then (push|ready|merge))*$/

/**
 * Once the window is still, for a screenshot: the launch has played over it,
 * and every animation and transition that ends (a fold opening, a dialog
 * fading in, lanes easing to their widths) has ended. One that loops, as a
 * spinner does, never ends, and isn't waited for; nor is one in what
 * `besides` matches, as a clock that eases down each second does, which
 * stops only when its time is up.
 */
export const still = (page: Page, besides?: string) =>
  page.waitForFunction(
    (besides) =>
      document.querySelector('[class*="veil"]') === null &&
      document
        .getAnimations()
        .every(
          (one) =>
            one.playState !== 'running' ||
            one.effect?.getComputedTiming().endTime === Infinity ||
            (besides !== undefined && one.effect instanceof KeyframeEffect && one.effect.target?.closest(besides) != null),
        ),
    besides,
  )

/**
 * A plan card's countdown to its start: the ring in its foot and the bar along it, which ease down each second until the
 * plan starts by itself. Those two alone: the card's other decorations, such as the lines between its roster's rows, come
 * to rest, and are waited for.
 */
export const COUNTDOWN = '[class*="foot"] > svg[class*="ring"], [class*="foot"] > i[class*="bar"]'

/** Reveal the current node without waiting on one that a streamed update can replace while it settles. */
export const reveal = async (page: Page, what: Locator) => {
  await expect(what).toBeVisible()
  await still(page)
  await expect(async () => {
    await what.evaluate((element) => element.scrollIntoView({ block: 'center', behavior: 'instant' }), undefined, { timeout: budget.small })
    await expect(what).toBeInViewport({ timeout: budget.small })
  }).toPass({ timeout: budget.medium })
}

/** Althar's own windows shown now, by their ids: a workspace's window parked behind another isn't (main/windows/windowPlaces.ts). */
export const shownWindows = (electronApp: ElectronApplication) =>
  electronApp.evaluate(({ BrowserWindow }) =>
    BrowserWindow.getAllWindows()
      .filter((one) => !one.isDestroyed() && one.isVisible() && one.webContents.getURL().split(/[?#]/)[0]?.endsWith('/renderer/index.html'))
      .map((one) => one.id)
      .toSorted((a, b) => a - b),
  )

/** The id of the window a page is in. */
export const windowIdOf = async (electronApp: ElectronApplication, page: Page) =>
  (await electronApp.browserWindow(page)).evaluate((one) => one.id)

/**
 * Sizes Althar's window, and waits until its page is laid out as large. How large that is is read again each time: a display
 * with less room for it cuts the window a moment after it was sized.
 */
export const sizeWindow = async (electronApp: ElectronApplication, page: Page, width: number, height: number) => {
  const made = await electronApp.browserWindow(page)
  await made.evaluate((one, [wide, high]) => one.setSize(wide, high), [width, height] as const)
  await expect
    .poll(
      async () => {
        const [wide, high] = await made.evaluate((one) => one.getContentSize())
        return page.evaluate(([wide, high]) => window.innerWidth === wide && window.innerHeight === high, [wide, high] as const)
      },
      { timeout: budget.large, intervals: [16, 50, 100, 250] },
    )
    .toBe(true)
}

/**
 * Holds what the window sends the runtime, as a runtime too busy to answer
 * would, until the function it gives back is called; what the runtime sends
 * still arrives. What the window shows meanwhile it had already. React's
 * scheduler wakes itself through a port too, with nothing in the message:
 * that goes through.
 */
export const holdRuntime = async (page: Page, only?: string) => {
  await page.evaluate((only) => {
    const held: Array<() => void> = []
    // oxlint-disable-next-line typescript/unbound-method -- applied to the port it was called on
    const post = MessagePort.prototype.postMessage
    MessagePort.prototype.postMessage = function (this: MessagePort, ...args: Parameters<MessagePort['postMessage']>) {
      const holds = only === undefined || JSON.stringify(args[0])?.includes(`"tag":"${only}"`)
      if (args[0] === null || args[0] === undefined || !holds) post.apply(this, args)
      else held.push(() => post.apply(this, args))
    } as MessagePort['postMessage']
    Object.assign(window, {
      release: () => {
        MessagePort.prototype.postMessage = post
        for (const send of held.splice(0)) send()
      },
    })
  }, only)
  return () => page.evaluate(() => (window as unknown as { release: () => void }).release())
}

/** The header's ⋯, where the home's layout is: its panes, and which side the conversation is on. */
const moreMenu = (page: Page) => page.getByRole('menu', { name: 'More' })
export type LayoutItem = 'Conversation' | 'Board' | 'Conversation on the right'
export const layoutItem = (page: Page, name: LayoutItem) => moreMenu(page).getByRole('menuitemcheckbox', { name, exact: true })

/** Opens the header's ⋯ at its Layout. */
export const openLayout = async (page: Page) => {
  await page.getByRole('button', { name: 'More', exact: true }).click()
  await expect(moreMenu(page)).toBeVisible()
}

/** Closes the header's ⋯ unpicked. */
export const closeLayout = async (page: Page) => {
  await page.keyboard.press('Escape')
  await expect(moreMenu(page)).toHaveCount(0)
}

/** Picks one of the Layout checks in the header's ⋯: a pane, to show or hide it, or which side the conversation is on. */
export const pickLayout = async (page: Page, name: LayoutItem) => {
  await openLayout(page)
  await layoutItem(page, name).click()
  await expect(moreMenu(page)).toHaveCount(0)
}

/** The project's workspace with these of its panes showing, from ⋯: those wanted on first, so one always shows. */
export const showPanes = async (page: Page, want: { conversation: boolean; board: boolean }) => {
  const panes = [['Conversation', want.conversation] as const, ['Board', want.board] as const]
  for (const [name, on] of [...panes.filter(([, on]) => on), ...panes.filter(([, on]) => !on)]) {
    await openLayout(page)
    const item = layoutItem(page, name)
    if (((await item.getAttribute('aria-checked')) === 'true') !== on) {
      await item.press('Enter')
      await expect(moreMenu(page)).toHaveCount(0)
    } else await closeLayout(page)
  }
  await expectPanes(page, want)
}

/** The workspace's panes showing are these, as ⋯ says. */
export const expectPanes = async (page: Page, shown: { conversation: boolean; board: boolean }) => {
  await openLayout(page)
  await expect(layoutItem(page, 'Conversation')).toHaveAttribute('aria-checked', String(shown.conversation))
  await expect(layoutItem(page, 'Board')).toHaveAttribute('aria-checked', String(shown.board))
  await closeLayout(page)
}

export const say = async (page: Page, words: string) => {
  const box = page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })
  // A click waits until the window takes input, as it doesn't while the launch plays over it; typing alone wouldn't.
  await box.click()
  await box.fill(words)
  await box.press('Enter')
}

/**
 * Opens an aside beside the coordinator's conversation, as the person does: from the pill floating over it, whose menu lists
 * every conversation; one open already is left as it is.
 */
export const openAside = async (page: Page, title: string | RegExp) => {
  const pills = page.getByRole('tablist', { name: 'Conversations' }).filter({ visible: true })
  const named = typeof title === 'string' ? new RegExp(`^${title.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}`) : title
  const pill = pills.getByRole('tab', { selected: true })
  if (named.test((await pill.textContent()) ?? '')) return
  await pill.click()
  await page.getByRole('option', { name: named }).click()
  await expect(pills.getByRole('tab', { name: title, selected: true })).toBeVisible()
}

/**
 * Moves a chat the coordinator started at once off Scratch and onto the board, as the person does (a task is a
 * conversation plus parts, "Asides"): beside the conversation, from its pill over it, then Make it a task; the board alone,
 * from the chip heading Up next, its row, then More for this task, and back.
 */
export const toBoard = async (page: Page, title: string) => {
  const work = page.getByRole('region', { name: 'The project’s work' })
  const asides = page.getByRole('tablist', { name: 'Conversations' }).filter({ visible: true })
  if ((await asides.count()) > 0) {
    await openAside(page, title)
    await page.getByRole('button', { name: 'Make it a task' }).click()
    // It opens as the task it is now.
    await page.getByRole('button', { name: /^Back to / }).click()
    await expect(asides.getByRole('tab', { name: title })).toHaveCount(0)
    return
  }
  await work.getByRole('button', { name: /^Asides · / }).click()
  await page.getByRole('list', { name: 'Asides' }).getByRole('listitem').filter({ hasText: title }).getByRole('button').first().click()
  await page.getByRole('button', { name: 'More for this task' }).click()
  await page
    .getByRole('menu')
    .getByRole('menuitem', { name: /^Move to the board/ })
    .click()
  await page.getByRole('button', { name: /^Back to / }).click()
  await expect(work.getByRole('button', { name: /^Asides · / })).toHaveCount(0)
}

/**
 * Asks the project's coordinator for a task, as the person does: it drafts
 * the task and proposes its plan, a card that starts on its own after a
 * countdown. The fake coordinator titles the task with what is said up to
 * its first . ! or ? (at most 60 characters, as coordinators draft them),
 * plans no review (`[coordinator:plan-no-review]`), and passes `lead`'s
 * markers on to the lead in the task's description.
 */
export const planTask = (page: Page, title: string, lead = '[lead:finish]') => say(page, `${title} [coordinator:plan-no-review] ${lead}`)

/** Starts a task: asks the coordinator for it, and starts its plan at once rather than waiting out the countdown. */
export const startTask = async (page: Page, title: string, lead = '[lead:finish]') => {
  await planTask(page, title, lead)
  await startPlan(page, title)
}

/** The card of the plan for the task titled `title`. */
export const planCard = (page: Page, title: string) =>
  page.locator('[data-rhythm="card"]').filter({ has: page.getByText(title, { exact: true }), visible: true })

/** Presses Start now on the plan for the task titled `title`, once its card has come in. */
export const startPlan = async (page: Page, title: string) => {
  const start = planCard(page, title).getByRole('button', { name: 'Start now', exact: true })
  // Pressed once the card has come in and folded what it folds, as the person presses it. Pressed while the thread still
  // moves under it, Playwright finds the button unstable and retries, scrolling it to the middle of the view: the thread,
  // scrolled up from its bottom, rightly stops following it, and a reply said after is drawn nowhere (#453). Its countdown
  // isn't waited for: once it ticks, it moves until the plan starts by itself, which takes Start now away (#1493).
  await start.waitFor()
  await still(page, COUNTDOWN)
  await start.click()
}

/** Quits with work running, as a second Quit does: it says yes to the question the first asks. */
export const quitAnyway = async (electronApp: ElectronApplication, child: ChildProcess) => {
  if (child.exitCode !== null || child.signalCode !== null) return
  const exited = new Promise<void>((resolve) => child.once('exit', () => resolve()))
  // Teardown may reach an app already quitting; either Quit can close the transport before its evaluation answers.
  await electronApp.evaluate(({ app }) => app.quit()).catch(() => undefined)
  if (child.exitCode === null && child.signalCode === null) await electronApp.evaluate(({ app }) => app.quit()).catch(() => undefined)
  // An evaluation failing is not enough: the process must actually exit.
  await exited
}

/**
 * Closes the window as the person does, by its close button, and waits until it is gone. Playwright's own close ends the
 * page under the window, which never hears that it is closing: whether an activation or a Quit just after finds it gone,
 * and opens another, hangs on how far its teardown got, and one that finds it still there opens none. Closed as a person
 * closes it, it is closing from the first.
 */
export const closeWindow = async (electronApp: ElectronApplication, page: Page) => {
  const closed = page.waitForEvent('close')
  await (await electronApp.browserWindow(page)).evaluate((window) => window.close())
  await closed
}

/** A section of the project's settings: Settings, the last of its views in its header, then the section down the side. */
export const projectSettings = async (page: Page, section: 'General' | 'Code and issues' | 'Tasks' | 'Rules' | 'Running' | 'Notes') => {
  await page
    .getByRole('radiogroup', { name: 'View' })
    .getByRole('radio', { name: /^Settings/ })
    .click()
  await page
    .getByRole('navigation', { name: 'Project settings' })
    .getByRole('button', { name: new RegExp(`^${section}`) })
    .click()
}

/**
 * From the project's settings back to its work: workspace, its conversation with its coordinator alone, as from anywhere in the
 * project; ⋯ picks only what isn't so already.
 */
export const backToWork = (page: Page) => showPanes(page, { conversation: true, board: false })

/**
 * Has the project ask about more than what can't be undone, as it did before
 * allowing everything was the default (ADR-097): its Rules' Do anything without asking, switched off;
 * then back to the conversation.
 */
export const askAboutMore = async (page: Page) => {
  await projectSettings(page, 'Rules')
  await page.getByRole('switch', { name: 'Do anything without asking' }).click()
  await page.getByRole('combobox', { name: 'Anything else', exact: true }).waitFor()
  await backToWork(page)
}

/** Leaves what the lead commits for the person's Push, as before it went up on its own (ADR-072); then back to the conversation. */
export const pushByHand = async (page: Page) => {
  await projectSettings(page, 'Tasks')
  const pushes = page.getByRole('switch', { name: 'Push the lead’s commits as it works' })
  await pushes.click()
  await expect(pushes).not.toBeChecked()
  await backToWork(page)
}

/**
 * Connects the fake GitHub, where the project's work goes, from where its
 * settings say so, with a token pasted as the person would; then back to
 * the conversation.
 */
export const connectGitHub = async (page: Page) => {
  await projectSettings(page, 'Code and issues')
  await page.getByRole('region', { name: 'GitHub' }).getByRole('button', { name: 'Connect GitHub' }).click()
  const connecting = page.getByRole('dialog', { name: 'GitHub' })
  await connecting
    .getByRole('group', { name: 'Ways to connect GitHub' })
    .getByRole('button', { name: /Make a token/ })
    .click()
  await connecting.getByRole('button', { name: 'Paste it myself' }).click()
  await connecting.getByLabel('Paste it').fill('github_pat_e2e')
  await connecting.getByRole('button', { name: 'Check' }).click()
  await expect(connecting.getByRole('heading', { name: 'Connected as you' })).toBeVisible()
  await connecting.getByRole('button', { name: 'Done' }).click()
  await expect(connecting).toHaveCount(0)
  await backToWork(page)
}

/** A ready task opens on what it made: its conversation is the header's other face, not the project's view of that name. */
export const toConversation = async (page: Page) => {
  await page
    .getByRole('radiogroup', { name: 'Face' })
    .getByRole('radio', { name: /Conversation/ })
    .click()
}

/** The worktree Althar made for a repository of a task, by the task's slug and the repository's name: a folder with its `.git`, under the task's folder. */
export const worktreeOf = (home: string, task: string, name: string): string => {
  const look = (path: string, depth: number, inTask: boolean): string | undefined => {
    if (depth > 6 || !existsSync(path)) return undefined
    for (const entry of readdirSync(path, { withFileTypes: true })) {
      if (!entry.isDirectory()) continue
      const inside = join(path, entry.name)
      if (inTask && entry.name === name && existsSync(join(inside, '.git')) && statSync(join(inside, '.git')).isFile()) return inside
      const found = look(inside, depth + 1, inTask || entry.name === task)
      if (found !== undefined) return found
    }
    return undefined
  }
  return look(join(home, 'worktrees'), 0, false) ?? ''
}
