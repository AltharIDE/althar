import { execFileSync } from 'node:child_process'
import { chmodSync, mkdtempSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { budget } from '@althar/testing/budget'
import { completeDevicePairing, createDeviceKey, decodePairingCode } from '@althar/transport-node'
import { test } from '@playwright/test'
import { Effect } from 'effect'

import { type App, appKind, expect } from './driver/driver'
import { launchElectron } from './driver/electron'
import { shown, startTask } from './driver/flows'
import { launchNative } from './driver/native'
import {
  BACK,
  ELECTRONS,
  endOpened,
  inPlace,
  installerGone,
  installElectron,
  logOf,
  macSigner,
  NATIVES,
  NEWER,
  OLDER,
  openElectron,
  PUBLISHED,
  serveRelease,
  throughNative,
} from './driver/packages'
import { pairedHost } from './driver/pairedHost'
import { fillElectron, movingEnv, ownKeyring, sealToken, signedIn, written } from './moved'

/*
 * The switch as one person lives it (docs/plans/native/switch.md): a profile used in the version most people have, 0.13.0 as it was
 * published, updated to the last Electron version, which updates into the native app; that one used for a while; and back.
 *
 * What a person does in between is done by the same versions as the specs drive them, a package having no stand-ins for agents or
 * GitHub: 0.13.0 built from its tag (ALTHAR_PUBLISHED_APP), and this checkout's two. It says each step's seconds and what was there
 * after it, and keeps them in test-results/the-switch.json.
 */

const OLD = process.env.ALTHAR_PUBLISHED_APP
test.skip(
  process.env.ALTHAR_PACKAGED_MOVE !== '1' || appKind() === 'electron' || OLD === undefined || PUBLISHED === undefined,
  'it takes both apps packaged, and 0.13.0 as published and as built from its tag',
)

const freePort = () =>
  new Promise<number>((done, failed) => {
    const server = createServer()
    server.once('error', failed)
    server.listen(0, '127.0.0.1', () => {
      const address = server.address()
      server.close(() => (address === null || typeof address === 'string' ? failed(new Error('No port')) : done(address.port)))
    })
  })

const during = async <A>(app: App, act: () => Promise<A>) => {
  try {
    return await act()
  } finally {
    await app.close()
  }
}
/** Another than moved.ts's, whose words on the disk would be found for it. */
const WORDS = 'Look at the receipts first'
const LATER = 'And the receipts after'
const MADE = 'Made in the native app'
const box = (app: App) => app.window.getByRole('textbox', { name: /^Tell .* something/ })
const toKestrel = async (app: App) => {
  // Wide enough for every tab there is, larger as Electron left it (moved.ts): the bar folds away what it has no room for.
  await app.window.keyboard.press('ControlOrMeta+0')
  await app.window.setSize(1500, 900)
  await app.window
    .getByRole('navigation', { name: 'Projects' })
    .getByRole('button', { name: /^kestrel/ })
    .click()
}

/** What a person has besides (moved.ts): a schedule, a phone that is let in, and another computer's workspace, open in a window. */
const fillMore = async (app: App, code: string) => {
  const page = app.window
  await box(app).fill('')
  const views = page.getByRole('radiogroup', { name: 'View' })
  await views.getByRole('radio', { name: /^Automations/ }).click()
  await page.getByRole('button', { name: 'New automation' }).click()
  await page.getByPlaceholder('Name it').fill('Release notes')
  await page.getByPlaceholder('What should each run do?').fill('Write release notes from what merged.')
  await page.getByRole('button', { name: 'Turn on' }).click()
  await expect(page.getByText(/Runs next/)).toBeVisible()
  await page.getByRole('button', { name: 'Automations', exact: true }).click()
  await views.getByRole('radio', { name: 'Tasks' }).click()
  await page.getByRole('button', { name: 'Computers', exact: true }).click()
  await page.getByRole('menuitem', { name: 'Pair a phone…', exact: true }).click()
  const phone = page.getByRole('dialog', { name: /^Pair a phone with / })
  await phone.getByRole('button', { name: 'Let phones in' }).click()
  const said = await phone.getByText(/^althar-pairing1\./).textContent()
  const pairing = decodePairingCode(`https://althar.ai/pair#${(said ?? '').slice('althar-pairing'.length)}`)
  await Effect.runPromise(Effect.scoped(Effect.flatMap(createDeviceKey, (key) => completeDevicePairing(pairing, key, 'iPhone'))))
  await expect(phone.getByText('iPhone is paired')).toBeVisible()
  await phone.getByRole('button', { name: 'Done' }).click()
  await page.getByRole('button', { name: 'Computers', exact: true }).click()
  await page.getByRole('menuitem', { name: 'Connect a workspace…', exact: true }).click()
  await page.getByRole('dialog', { name: 'Your first workspace' }).getByRole('button', { name: 'Set one up' }).click()
  await page.getByRole('radio', { name: /^With a pairing code/ }).click()
  await page.getByRole('button', { name: 'Paste its code', exact: true }).click()
  await page.getByLabel('Pairing code', { exact: true }).fill(code)
  await page.getByLabel('Name', { exact: true }).fill('My VPS')
  const remote = await app.opening(() => page.getByRole('button', { name: 'Pair and open', exact: true }).click())
  await expect(remote.getByRole('button', { name: 'My VPS, connected. Computers', exact: true })).toBeVisible()
  await box(app).fill(WORDS)
}

/** What of it is there, as a person comes back to it: each looked for, none asked for, so what is lost is said rather than fails. */
const has = async (app: App, tasks: ReadonlyArray<string>) => {
  const page = app.window
  const found: Record<string, unknown> = {}
  const is = async (what: string, looks: () => Promise<unknown>) => {
    found[what] = await looks().then(
      (said) => said ?? true,
      () => false,
    )
  }
  await page.still()
  found['windows open'] = (await app.windows()).length
  await toKestrel(app)
  await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
  await page.screenshot({ path: `test-results/the-switch-${app.kind}-${tasks.length}.png` })
  found['draft'] = await box(app).textContent()
  found['dark'] = (await page.appearance()) === 'dark'
  for (const title of tasks) await is(`task “${title}”`, () => expect(shown(page, title).first()).toBeVisible())
  const views = page.getByRole('radiogroup', { name: 'View' })
  await views.getByRole('radio', { name: /^Automations/ }).click()
  await is('schedule', () => expect(page.getByRole('button', { name: 'Release notes' })).toBeVisible())
  await views.getByRole('radio', { name: 'Tasks' }).click()
  await page.keyboard.press('ControlOrMeta+Shift+Comma')
  const sections = page.getByRole('navigation', { name: 'Settings' })
  await sections.getByRole('button', { name: 'Notifications' }).click()
  await is('a notification turned off', () =>
    expect(page.getByRole('main').getByRole('switch', { name: 'A task is ready for you' })).toHaveAttribute('aria-checked', 'false'),
  )
  await sections.getByRole('button', { name: 'Computers' }).click()
  await is('phone let in', () => expect(page.getByRole('main').getByText('iPhone', { exact: true }).first()).toBeVisible())
  // Last: its window takes this one's place.
  await is('paired computer, connected with no code', async () => {
    await page.getByRole('button', { name: /^This (Mac|PC|computer)\. Computers$/ }).click()
    await page.getByRole('menuitem', { name: 'Manage workspaces…', exact: true }).click()
    const manage = page.getByRole('dialog', { name: 'Workspaces', exact: true })
    const remote = await app.opening(() => manage.getByRole('button', { name: /^remote-project/ }).click())
    await expect(remote.getByRole('button', { name: 'My VPS, connected. Computers', exact: true })).toBeVisible()
  })
  return found
}

/*
 * Each step a test of its own, for the time one has, and each on what the one before left: tried again, it is walked from the start.
 */
test.describe.serial('the switch, walked', () => {
  const steps: Array<{ readonly step: string; readonly seconds?: number; readonly there?: Record<string, unknown> }> = []
  const timed = async <A>(step: string, act: () => Promise<A>): Promise<A> => {
    const began = performance.now()
    const made = await act()
    steps.push({ step, seconds: Math.round((performance.now() - began) / 100) / 10 })
    return made
  }
  /** Says what is there, and holds it to all of it, with these words in the composer. */
  const saw = (step: string, there: Record<string, unknown>, words: string) => {
    steps.push({ step, there })
    expect(Object.keys(there).filter((what) => there[what] === false)).toEqual([])
    expect(there['draft']).toBe(words)
  }
  let home = ''
  let env: Record<string, string> = {}
  let host: Awaited<ReturnType<Awaited<ReturnType<typeof pairedHost>>['start']>> | undefined
  const opens = async (app: ReturnType<typeof openElectron>) => {
    const { page } = await app
    await expect(page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^kestrel/ })).toBeVisible()
    return app
  }
  /** Restarts into the version it has ready, as the bar's Updates does. */
  const restarts = async (app: Awaited<ReturnType<typeof openElectron>>) => {
    await app.page.getByRole('button', { name: /^Updates: / }).click()
    await app.page.getByRole('button', { name: 'Restart', exact: true }).click()
    await app.gone()
  }
  const isReady = (app: Awaited<ReturnType<typeof openElectron>>) =>
    expect.poll(async () => (await app.update())?.ready, { timeout: budget.large }).toBe(NEWER)
  const isInPlace = (which: 'electron' | 'native') => expect.poll(() => inPlace(home), { timeout: budget.large }).toBe(which)
  /** Serves a release while something goes by it. */
  const by = async (folder: string, read: 'althar' | 'latest', act: (url: string) => Promise<void>) => {
    const release = await serveRelease(folder, read)
    try {
      await act(release.url)
    } finally {
      release.close()
    }
  }

  test.afterAll(async () => {
    await host?.stop()
    writeFileSync('test-results/the-switch.json', JSON.stringify(steps, null, 1))
    for (const { step, seconds, there } of steps)
      console.warn(
        'WALK',
        step,
        ...(seconds === undefined ? [] : [`${seconds} s`]),
        ...(there === undefined ? [] : [JSON.stringify(there)]),
      )
  })

  test('a person’s own things, made in 0.13.0', async () => {
    steps.length = 0
    const root = mkdtempSync(join(tmpdir(), 'althar-switch-host-'))
    chmodSync(root, 0o700)
    const project = join(root, 'remote-project')
    execFileSync('git', ['init', '-q', '-b', 'main', project])
    const fixture = ['-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.com']
    execFileSync('git', [...fixture, 'commit', '-q', '--allow-empty', '-m', 'Initial'], { cwd: project })
    const paired = await pairedHost(root)
    host = await paired.start()
    home = mkdtempSync(join(tmpdir(), 'althar-updates-'))
    env = { ...movingEnv(home), ...ownKeyring(), ALTHAR_PHONE_HOST: 'localhost', ALTHAR_PHONE_PORT: String(await freePort()) }
    const old = await launchElectron(home, env, { scheme: 'system', build: OLD ?? '' })
    await during(old, async () => {
      await fillElectron(old, home)
      await fillMore(old, paired.invite())
      await sealToken(old, home)
      await expect.poll(() => written(home, WORDS)).toBe(true)
    })
    await installElectron(home, PUBLISHED)
  })

  test('0.13.0 as published goes to the last Electron version', async () => {
    // By its own updater, which on a Mac takes only what Althar signed: there by hand.
    if (process.platform === 'darwin') return await timed('0.14.0 dragged over 0.13.0', () => installElectron(home))
    await by(ELECTRONS, 'latest', async (url) => {
      const app = await timed('0.13.0 opens', () => opens(openElectron(home, url, env)))
      await timed('0.13.0 finds 0.14.0 and brings it down', () => isReady(app))
      const began = logOf(home).length
      await timed('Restart, until 0.14.0 is in its place', async () => {
        await restarts(app)
        await isInPlace('electron')
        await installerGone()
      })
      await endOpened(home, began)
    })
  })

  test('which goes to the native app', async () => {
    await by(NATIVES, 'althar', async (url) => {
      const app = await timed('0.14.0 opens', () => opens(openElectron(home, url, env)))
      if (process.platform === 'darwin' && macSigner(home) === undefined)
        throw new Error('Signed by nobody: Squirrel takes only an app signed by the one it replaces')
      await timed('0.14.0 finds the native app, brings it down and tries it', () => isReady(app))
      const from = logOf(home).length
      // On Linux it opens there; elsewhere, where the system opens it on the person's own profile, it is opened again on this one.
      const native = await timed('Restart, until the native app has drawn what Electron left', async () => {
        await restarts(app)
        await isInPlace('native')
        return throughNative(home, url, from, env)
      })
      await native.quit()
    })
    const first = await launchNative(home, env, { scheme: 'system' })
    await during(first, async () => saw('in the native app', await has(first, ['Read my planner']), WORDS))
  })

  test('is used there for a while', async () => {
    const used = await launchNative(home, env, { scheme: 'system' })
    await during(used, async () => {
      await used.window.still()
      await toKestrel(used)
      await box(used).fill('')
      await startTask(used.window, MADE)
      await expect(shown(used.window, 'Ready', { exact: true }).last()).toBeVisible()
      await box(used).fill(LATER)
      await used.window.still()
    })
    const again = await launchNative(home, env, { scheme: 'system' })
    await during(again, async () => saw('in the native app, opened again', await has(again, ['Read my planner', MADE]), LATER))
  })

  test('and back to the last Electron version, by the native app’s own updater', async () => {
    await by(BACK, 'althar', async (url) => {
      const from = logOf(home).length
      const native = await throughNative(home, url, from, env, false)
      await timed('the native app finds 0.14.0 again and brings it down', () =>
        expect.poll(() => logOf(home).slice(from).includes('message="Update ready"'), { timeout: budget.large }).toBe(true),
      )
      await timed('quit, until 0.14.0 is in its place', async () => {
        await native.quit(true)
        await isInPlace('electron')
        await installerGone()
      })
    })
    const returned = await timed('0.14.0 opens on what the native app left', () =>
      opens(openElectron(home, 'http://127.0.0.1:47999/', env)),
    )
    await returned.quit()
    signedIn(home)
    // All but what was half written in the native app: each app's window keeps its own.
    const back = await launchElectron(home, env, { scheme: 'system' })
    await during(back, async () => saw('back in 0.14.0', await has(back, ['Read my planner', MADE]), WORDS))
  })
})

test('0.12.1 as published goes to the last Electron version', async () => {
  test.skip(process.platform === 'darwin' || OLDER === undefined, 'a Mac’s takes only what Althar signed')
  const home = mkdtempSync(join(tmpdir(), 'althar-updates-'))
  await installElectron(home, OLDER)
  const release = await serveRelease(ELECTRONS, 'latest')
  try {
    const app = await openElectron(home, release.url, ownKeyring())
    await expect.poll(async () => (await app.update())?.ready, { timeout: budget.large }).toBe(NEWER)
    const began = logOf(home).length
    // Before the first project no bar has its Restart, so what that asks is asked of the window's own bridge.
    await app.page.evaluate('window.althar.update.restart()').catch(() => undefined)
    await app.gone()
    await expect.poll(() => inPlace(home), { timeout: budget.large }).toBe('electron')
    await installerGone()
    await endOpened(home, began)
    // And opens on what that one had made.
    const last = await openElectron(home, 'http://127.0.0.1:47999/', ownKeyring())
    await expect(last.page.getByRole('button', { name: 'Skip', exact: true })).toBeVisible()
    await last.quit()
  } finally {
    release.close()
  }
})
