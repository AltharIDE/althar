import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject, planTask, say, shown, startTask, toConversation } from './driver/flows'
import { paper } from './driver/internals'
import { startWhileOut } from './driver/outOfUsage'
import { smallProxy } from './driver/proxy'
import {
  inTheDark,
  inZone,
  mayChange,
  proxyDesktop,
  screenIs,
  setScreen,
  SMALL_SCREEN,
  smallDisk,
  throughProxy,
} from './driver/thisComputer'
import { withFeatures } from './support'

/*
 * What a computer goes through while Althar is open on it, brought about in the computer itself: a laptop that lands in another
 * time zone. What the driver can stand for is in the other specs.
 */

test.skip(!mayChange(), 'it changes the computer it runs on (scripts/inARoom.sh)')

test('says its times by the clock where the computer is, as that changes', async () => {
  test.skip(
    appKind() === 'electron',
    'Electron’s window says a time again only when something else draws it anew, so the old one stays until then',
  )
  const { app, page } = await startWhileOut('claude-code:3600', { waits: true })
  const backs: Array<() => void> = []
  try {
    await page.getByRole('button', { name: /^Open task/ }).click()
    const waits = page.getByRole('button', { name: /^Wait until / })
    await expect(waits).toBeVisible()
    const said = async () => (await waits.textContent()) ?? ''
    const first = await said()
    // The reset is an hour from the step that found it out: which minute, by what is said here.
    const says = (at: number, zone?: string) =>
      new Date(at).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit', ...(zone === undefined ? {} : { timeZone: zone }) })
    const [, hour = '', minute = '', half] = /(\d+):(\d+)\W*([AP]M)?/i.exec(first) ?? []
    const minutes = (Number(hour) % (half === undefined ? 24 : 12)) * 60 + Number(minute) + (/p/i.test(half ?? '') ? 720 : 0)
    const hereNow = (at: number) =>
      says(at)
        .split(':')
        .reduce((all, part) => all * 60 + Number(part), 0)
    const resets = Array.from({ length: 70 }, (_, back) => Date.now() + (65 - back) * 60_000).find((at) => hereNow(at) === minutes)
    if (resets === undefined) throw new Error(`Not a time an hour from here: ${first}`)
    for (const zone of ['Asia/Kathmandu', 'America/Phoenix'] as const) {
      backs.unshift(inZone(zone))
      const [there = '', past = ''] = says(resets, zone).split(':')
      // Whichever way the hour is written here.
      const twelve = String(Number(there) % 12 === 0 ? 12 : Number(there) % 12)
      await expect.poll(said).toMatch(new RegExp(`\\b(${there}|${Number(there)}|${twelve}):${past}\\b`))
      await page.screenshot({ path: `test-results/time-zone-${appKind()}-${zone.replace('/', '-')}.png` })
    }
    for (const back of backs.splice(0)) back()
    await expect.poll(said).toBe(first)
    await expect(shown(page, /^Claude Code is out of usage until /)).toBeVisible()
  } finally {
    for (const back of backs) back()
    await app.close()
  }
})

test('goes out by the computer’s proxy, as it is set, changed and taken away', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'Projects'))
  withFeatures(home, { accounts: true })
  const office = await smallProxy()
  const cafe = await smallProxy()
  const locked = await smallProxy('mara:kestrel')
  const proxies = [
    { name: 'office', proxy: office },
    { name: 'cafe', proxy: cafe },
    { name: 'locked', proxy: locked },
  ]
  /** Which proxy was asked for a host, and whether it wanted a password first. */
  const saidBy = (host: string) => {
    const by = proxies.find(({ proxy }) => proxy.asked(host) || proxy.turnedAway(host))
    return by === undefined ? 'none' : by.proxy.asked(host) ? by.name : `${by.name}, turned away`
  }
  // Set before it starts, as on a computer already at the office.
  throughProxy(home, office.port)
  const app = await launch(home, { ALTHAR_CLOUD_ORIGIN: 'https://cloud.outside.test', ...proxyDesktop(home) })
  const { window: page, canvas } = app
  const main = page.getByRole('main')
  try {
    await page.getByRole('button', { name: /^Use Althar on this / }).click()
    await openFirstProject(app, repository(join(home, 'Projects')))
    await startTask(page, 'Redesign sign-in')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(page, 'Draw the sign-in directions. [lead:canvas]')
    await expect(shown(page, /^canvas_publish: Published sign-in-page v1/)).toBeVisible()
    await expect.poll(() => canvas.shown()).not.toBeNull()

    /** By which the canvas goes out now, each time to a host of its own, as an answer is kept a little while. */
    let asks = 0
    const canvasBy = async () => {
      const host = `fonts-${(asks += 1)}.outside.test`
      await canvas.run(`fetch('https://${host}/one.css').catch(() => 0).then(() => true)`)
      return saidBy(host)
    }
    /** By which the runtime's own calls go out now: asking Althar Cloud, which is out there, for a code to sign in by. */
    const runtimeBy = async () => {
      for (const { proxy } of proxies) proxy.forget()
      await main.getByRole('button', { name: 'Sign in', exact: true }).click()
      // It fails either way, and offers itself again.
      await expect(main.getByRole('button', { name: 'Sign in', exact: true })).toBeVisible()
      return saidBy('cloud.outside.test')
    }

    /**
     * The runtime's calls go over Node's own network, which Electron's never gives a proxy: only the native app does, and there
     * only a Linux desktop's own settings.
     */
    const runtimeFollows = appKind() === 'native' && process.platform === 'linux'
    const conversation = page.getByRole('button', { name: /^kestrel/ })
    const both = async (by: string) => {
      await conversation.click()
      await expect.poll(() => canvas.shown()).not.toBeNull()
      await expect.poll(canvasBy).toBe(by)
      await page.keyboard.press('ControlOrMeta+Shift+Comma')
      await page.getByRole('button', { name: /^Sign in to Althar/ }).click()
      await expect.poll(runtimeBy).toBe(runtimeFollows ? by : 'none')
    }

    await both('office')
    throughProxy(home, cafe.port)
    await both('cafe')
    // One that asks for a password lets nothing out without it: neither app has a way to be told it yet.
    throughProxy(home, locked.port)
    await both('locked, turned away')
    await page.screenshot({ path: `test-results/proxy-${appKind()}.png` })
    throughProxy(home, null)
    await both('none')
  } finally {
    throughProxy(home, null)
    await app.close()
    for (const { proxy } of proxies) proxy.close()
  }
})

test('goes dark and light as the computer does', async () => {
  test.skip(process.platform === 'linux', 'a desktop says it by its portal, which the specs’ session has none of')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'), { recursive: true })
  writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ appearance: 'system' }))
  inTheDark(false)
  const app = await launch(home, {}, { scheme: 'system' })
  try {
    await expect.poll(() => app.window.appearance()).toBe('light')
    inTheDark(true)
    await expect.poll(() => app.window.appearance()).toBe('dark')
    await expect.poll(() => paper(app)).toContain('#1C1A17')
    await app.window.screenshot({ path: `test-results/dark-${appKind()}.png` })
    inTheDark(false)
    await expect.poll(() => app.window.appearance()).toBe('light')
    await expect.poll(() => paper(app)).toContain('#F4F2EC')
  } finally {
    inTheDark(false)
    await app.close()
  }
})

test('says what stopped a message on a full disk, keeps its words, and takes them once there is', async () => {
  test.skip(
    process.platform === 'win32',
    'a fault of the runtime’s, in both apps: git still finds room there, the store has none, and the conversation is “Thinking” for good (docs/plans/native/shell.md)',
  )
  const disk = smallDisk(900)
  try {
    const home = join(disk.at, 'home')
    mkdirSync(join(home, 'Projects'), { recursive: true })
    const app = await launch(home)
    const { window: page } = app
    try {
      await openFirstProject(app, repository(join(home, 'Projects')))
      disk.fill()
      await planTask(page, 'Redesign sign-in')
      // Whose words they are, git's or the store's, is by where the room ran out; they are said over the composer.
      await expect(page.getByRole('button', { name: 'Dismiss', exact: true })).toBeVisible()
      await page.screenshot({ path: `test-results/full-disk-${appKind()}.png` })
      const box = page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })
      await expect(box).toContainText('Redesign sign-in')
      disk.empty()
      await page.getByRole('button', { name: 'Send', exact: true }).click()
      // The coordinator hears it, and drafts the task in its answer.
      await expect(shown(page, 'Redesign sign-in', { exact: true }).last()).toBeVisible()
      await expect(box).not.toContainText('Redesign sign-in')
    } finally {
      disk.empty()
      await app.close()
    }
  } finally {
    disk.close()
  }
})

test('goes on in its window as the screen turns smaller under it, and larger again', async () => {
  test.skip(process.platform === 'linux', 'a window manager’s to answer, which the specs’ display has none of')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const { window: page } = app
  const larger = screenIs()
  try {
    await openFirstProject(app, repository(home))
    // It still draws and answers, at each size.
    setScreen(SMALL_SCREEN)
    await expect.poll(screenIs).toEqual(SMALL_SCREEN)
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    const settings = page.getByRole('navigation', { name: 'Settings' })
    await expect(settings).toBeVisible()
    await page.screenshot({ path: `test-results/screen-smaller-${appKind()}.png` })
    setScreen(larger)
    await expect.poll(screenIs).toEqual(larger)
    await settings.getByRole('button', { name: 'Appearance' }).click()
    await expect(page.getByRole('main').getByRole('radiogroup', { name: 'Light or dark' })).toBeVisible()
    await page.screenshot({ path: `test-results/screen-larger-${appKind()}.png` })
  } finally {
    setScreen(larger)
    await app.close()
  }
})
