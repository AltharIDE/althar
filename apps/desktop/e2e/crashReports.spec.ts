import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect as expectDriven, launch as launchDriven, type Win } from './driver/driver'
import { openMadeProject as openDriven, pastTheTour as pastTourDriven, toFirstProject as toFirstDriven } from './driver/flows'
import { panicNative } from './driver/hooks'
import { crashNative } from './driver/internals'
import { posthog, type Sent } from './fakePosthog'
import { launch, openMadeProject, pastTheTour, still, toFirstProject } from './support'

/*
 * Crash reports (ADR-046), from the app as it fails: the window's error, a
 * rejection in main, and the window's page crashing reach PostHog from the
 * main process as $exception events, masked, while their switch is on; the
 * page's crash, a native one, is said again on the next launch from its
 * minidump. Once the switch is off, nothing leaves. PostHog here is a
 * server on this computer (fakePosthog.ts). On Electron's own driver, as the errors are thrown in the page and in main,
 * and the page's process is crashed; crashes.spec.ts has a handled error, on either app.
 *
 * The native app is one process with no page: its counterpart crashes it (SIGSEGV), and reads the crash said on the next
 * launch, once, and nothing said of one had while the switch is off. What it throws and nothing catches is a panic, raised
 * by its test hooks (driver/hooks.ts): said as it happens, with the same masked, and nothing of it while the switch is off.
 */

/** The crash reports among what PostHog was sent, as which process and what type. */
const crashes = (events: ReadonlyArray<Sent>) =>
  events
    .filter((event) => event.event === '$exception')
    .map((event) => `${event.properties.process} ${event.properties.$exception_list?.[0]?.type}`)

test('sends crash reports, masked, while their switch is on, a native crash on the next launch, and nothing once it is off', async () => {
  test.skip(appKind() === 'native', 'Errors are thrown in Electron’s page and main; the native app’s test is below')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  repository(projects)
  const fake = await posthog()
  mkdirSync('test-results', { recursive: true })
  let { electronApp, page } = await launch(home, { ALTHAR_FAKE_POSTHOG: fake.url })
  try {
    // Asked once, on the welcome's agents, as one quiet line with its switch: on until it is turned off.
    await pastTheTour(page)
    const line = page.getByRole('switch', { name: 'Crash reports' })
    await expect(line).toHaveAttribute('aria-checked', 'true')
    await expect(page.getByRole('dialog')).toHaveCount(0)
    // Once the launch has played over the screen and the agents have answered.
    await expect(page.getByRole('list', { name: /^Agents on/ })).toBeVisible()
    await still(page)
    await line.locator('xpath=ancestor::section[1]').screenshot({
      path: 'test-results/crash-reports-first-screen.png',
      scale: 'css',
      animations: 'disabled',
    })

    // The window's own error, with a path under the home folder in it, and a rejection nobody handled in main.
    await page.evaluate((where) => {
      queueMicrotask(() => {
        throw new TypeError(`Couldn’t read ${where}/Projects/kestrel/app.ts`)
      })
    }, home)
    await electronApp.evaluate(() => {
      queueMicrotask(() => void Promise.reject(new RangeError('Main went out of range')))
    })
    await expect.poll(() => crashes(fake.events)).toEqual(expect.arrayContaining(['window TypeError', 'main RangeError']))

    // The window's page crashing: said now as a process gone, and on the next launch from its minidump. A segfault, as a
    // real crash is: on a Mac, forcefullyCrashRenderer ends the page as killed, which isn't reported.
    await electronApp.evaluate(({ BrowserWindow }) => {
      const pid = BrowserWindow.getAllWindows()[0]?.webContents.getOSProcessId()
      if (pid !== undefined) process.kill(pid, 'SIGSEGV')
    })
    await expect.poll(() => crashes(fake.events)).toContain('window Process gone')
    const sent = JSON.stringify(fake.events)
    expect(sent).not.toContain(home)
    expect(sent).toContain('Couldn’t read ~/…/app.ts')
    expect(sent).not.toMatch(/context_line|pre_context|post_context/)
    expect(fake.events.every((event) => event.properties.$process_person_profile === false)).toBe(true)
    writeFileSync('test-results/crash-reports.json', `${JSON.stringify(fake.events, null, 2)}\n`)
  } finally {
    await electronApp.close()
  }

  // Opened again: the native crash, once, with no minidump in it.
  ;({ electronApp, page } = await launch(home, { ALTHAR_FAKE_POSTHOG: fake.url }))
  try {
    await expect.poll(() => crashes(fake.events)).toContain('window Native crash')
    expect(crashes(fake.events).filter((crash) => crash === 'window Native crash')).toHaveLength(1)

    // Once there is a project, its name and its repository's are hidden too.
    await toFirstProject(page)
    await page
      .getByRole('list', { name: 'Repositories for the project' })
      .getByRole('checkbox', { name: /kestrel/ })
      .click()
    await page.getByRole('button', { name: /Make the project/ }).click()
    await openMadeProject(page)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await page.evaluate(() => {
      queueMicrotask(() => {
        throw new SyntaxError('kestrel’s settings didn’t parse')
      })
    })
    await expect.poll(() => crashes(fake.events)).toContain('window SyntaxError')
    const named = fake.events.find((event) => event.properties.$exception_list?.[0]?.type === 'SyntaxError')
    expect(named?.properties.$exception_list?.[0]?.value).toMatch(/^\[(project|repository)-1\]’s settings didn’t parse$/)

    // Off in Settings, under About Althar, beside usage data: nothing more leaves. ⌘⇧, goes there once the bar is there.
    await expect(page.getByRole('button', { name: /^Althar settings/ })).toBeVisible()
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'About Althar' }).click()
    const crashReports = page.getByRole('main').getByRole('switch', { name: 'Crash reports' })
    await expect(crashReports).toHaveAttribute('aria-checked', 'true')
    await crashReports.locator('xpath=ancestor::div[2]').screenshot({ path: 'test-results/crash-reports-settings.png', scale: 'css' })
    // The file can change before its write's promise resumes main. Wait for both the file and main's applied choice;
    // the window's optimistic switch moves before either, and the next error must belong to the new choice.
    const kept = () => (JSON.parse(readFileSync(join(home, 'profile', 'desktop.json'), 'utf8')) as { crashReports?: boolean }).crashReports
    const applied = () => page.evaluate(async () => (await window.althar.preferences()) as { crashReports: boolean })
    await crashReports.click()
    await expect(crashReports).toHaveAttribute('aria-checked', 'false')
    await expect.poll(kept).toBe(false)
    await expect.poll(applied).toMatchObject({ crashReports: false })
    // Usage data has a switch of its own, and its events on their way may still go: only crash reports must not.
    const before = fake.events.length
    // Of two kinds, so neither is taken for the other: a report goes once a launch for each failure.
    const thrown = (message: string, kind: 'TypeError' | 'Error') =>
      page.evaluate(
        ([said, as]) => {
          queueMicrotask(() => {
            throw as === 'TypeError' ? new TypeError(said) : new Error(said)
          })
        },
        [message, kind] as const,
      )
    await thrown('After the switch went off', 'TypeError')
    // On again, the next one is sent: what was thrown while it was off would have come before it.
    await crashReports.click()
    await expect(crashReports).toHaveAttribute('aria-checked', 'true')
    await expect.poll(kept).toBe(true)
    await expect.poll(applied).toMatchObject({ crashReports: true })
    await thrown('After the switch went on again', 'Error')
    const values = () =>
      fake.events.slice(before).flatMap((event) => (event.event === '$exception' ? [event.properties.$exception_list?.[0]?.value] : []))
    await expect.poll(values).toContain('After the switch went on again')
    expect(values()).toEqual(['After the switch went on again'])
  } finally {
    await electronApp.close()
    await fake.close()
  }
})

/** Crash reports' switch under About Althar, where ⌘⇧, goes once the bar is there. */
const aboutSwitch = async (page: Win) => {
  await page.getByRole('button', { name: /^Althar settings/ }).waitFor()
  await page.keyboard.press('ControlOrMeta+Shift+Comma')
  await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'About Althar' }).click()
  return page.getByRole('main').getByRole('switch', { name: 'Crash reports' })
}

test('sends the native app’s panics and crash reports, masked, and nothing of one had while the switch is off', async () => {
  test.skip(appKind() !== 'native', 'The native app’s; Electron’s test is above')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  repository(projects)
  const fake = await posthog()
  const open = () => launchDriven(home, { ALTHAR_FAKE_POSTHOG: fake.url })
  let app = await open()
  try {
    // Asked once, on the welcome's agents, as one quiet line with its switch: on until it is turned off.
    await pastTourDriven(app.window)
    await expectDriven(app.window.getByRole('switch', { name: 'Crash reports' })).toHaveAttribute('aria-checked', 'true')
    await expectDriven(app.window.getByRole('dialog')).toHaveCount(0)
    await expectDriven(app.window.getByRole('list', { name: /^Agents on/ })).toBeVisible()
    // Something thrown that nothing catches, with a path under the home folder in it.
    await panicNative(app, `Couldn’t read ${home}/Projects/kestrel/app.ts`)
    await expect.poll(() => crashes(fake.events)).toContain('main panic')
    expect(JSON.stringify(fake.events)).not.toContain(home)
    expect(JSON.stringify(fake.events)).toContain('Couldn’t read ~/…/app.ts')
    await crashNative(home)
  } finally {
    await app.close()
  }

  // Opened again: the crash, once.
  app = await open()
  try {
    await expect.poll(() => crashes(fake.events)).toContain('main Native crash')
    expect(crashes(fake.events).filter((crash) => crash === 'main Native crash')).toHaveLength(1)
    const sent = JSON.stringify(fake.events)
    expect(sent).not.toContain(home)
    expect(sent).not.toMatch(/context_line|pre_context|post_context/)
    expect(fake.events.every((event) => event.properties.$process_person_profile === false)).toBe(true)

    // Off in Settings, then a crash: nothing of it is sent, on the next launch either.
    await toFirstDriven(app.window)
    await app.window
      .getByRole('list', { name: 'Repositories for the project' })
      .getByRole('checkbox', { name: /kestrel/ })
      .click()
    await app.window.getByRole('button', { name: /Make the project/ }).click()
    await openDriven(app.window)
    // Once there is a project, its name and its repository's are hidden too.
    await panicNative(app, 'kestrel’s settings didn’t parse')
    const values = (from = 0) =>
      fake.events.slice(from).flatMap((event) => (event.event === '$exception' ? [event.properties.$exception_list?.[0]?.value ?? ''] : []))
    // A panic says where it was, after its words.
    await expect
      .poll(() => values())
      .toContainEqual(expect.stringMatching(/^\[(project|repository)-1\]’s settings didn’t parse \(at .+\)$/))
    const crashReports = await aboutSwitch(app.window)
    await expectDriven(crashReports).toHaveAttribute('aria-checked', 'true')
    await crashReports.click()
    await expectDriven(crashReports).toHaveAttribute('aria-checked', 'false')
    const kept = () => (JSON.parse(readFileSync(join(home, 'profile', 'desktop.json'), 'utf8')) as { crashReports?: boolean }).crashReports
    await expect.poll(kept).toBe(false)
    await panicNative(app, 'After the switch went off')
    await crashNative(home)
  } finally {
    await app.close()
  }

  // Opened with it off, then turned on: a crash had while it was off is never sent, and the next one is, once.
  const before = fake.events.length
  app = await open()
  try {
    const crashReports = await aboutSwitch(app.window)
    await expectDriven(crashReports).toHaveAttribute('aria-checked', 'false')
    await crashReports.click()
    await expectDriven(crashReports).toHaveAttribute('aria-checked', 'true')
    await expect
      .poll(() => (JSON.parse(readFileSync(join(home, 'profile', 'desktop.json'), 'utf8')) as { crashReports?: boolean }).crashReports)
      .toBe(true)
    await panicNative(app, 'After the switch went on again')
    await expect.poll(() => crashes(fake.events.slice(before))).toContain('main panic')
    await crashNative(home)
  } finally {
    await app.close()
  }
  app = await open()
  try {
    await expect.poll(() => crashes(fake.events.slice(before))).toContain('main Native crash')
    // The panic and the crash had while it was on, and nothing from while it was off.
    expect(crashes(fake.events.slice(before))).toEqual(['main panic', 'main Native crash'])
    const sinceOn = fake.events.slice(before).flatMap((event) => event.properties.$exception_list?.[0]?.value ?? [])
    expect(sinceOn[0]).toMatch(/^After the switch went on again \(at .+\)$/)
    expect(JSON.stringify(fake.events)).not.toContain('went off')
    expect(JSON.stringify(fake.events)).not.toContain(home)
  } finally {
    await app.close()
    await fake.close()
  }
})
