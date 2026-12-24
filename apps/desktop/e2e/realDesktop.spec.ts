import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import {
  anotherApp,
  clearsNotices,
  clickMark,
  copied,
  copies,
  heldAwake,
  inFrontNow,
  keys,
  launching,
  mark,
  noticed,
  onWayland,
  picker,
  picks,
  plays,
  press,
  pressByReader,
  pressNotice,
  read,
  sleeps,
  startsScreenReader,
  types,
  windowsOf,
} from './driver/byHand'
import { appKind, expect, launch, type Win } from './driver/driver'
import { openFirstProject, openMadeProject, say, startTask, toConversation, toFirstProject, workingLead } from './driver/flows'

/*
 * What the driver, a fake or a flag answers for the system in every other spec, asked of a real Linux desktop: its own file
 * pickers, notifications, clipboard, tray, keys and microphone. The parts are pressed with the display's own pointer. It needs a
 * desktop of its own, which scripts/onADesktop.sh makes; CI runs it apart for that (native-specs.yml).
 */

test.skip(process.env.ALTHAR_E2E_DESKTOP === undefined || appKind() !== 'native', 'needs a desktop of its own (scripts/onADesktop.sh)')

const composer = (window: Win) => window.getByRole('textbox', { name: /^Tell .* something/ })

/** A PNG a window draws: one white pixel. */
const PIXEL = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII=', 'base64')

/** Half a minute of beeps, one a second, as Chromium's fake microphone gives: a WAV. */
const beeps = () => {
  const rate = 16_000
  const samples = Buffer.alloc(rate * 30 * 2)
  for (let at = 0; at < rate * 30; at++)
    if (at % rate < rate * 0.6) samples.writeInt16LE(Math.round(Math.sin((at / rate) * 440 * 2 * Math.PI) * 12_000), at * 2)
  const head = Buffer.alloc(44)
  head.write('RIFF', 0)
  head.writeUInt32LE(36 + samples.length, 4)
  head.write('WAVEfmt ', 8)
  head.writeUInt32LE(16, 16)
  for (const [at, value] of [
    [20, 1],
    [22, 1],
    [32, 2],
    [34, 16],
  ] as const)
    head.writeUInt16LE(value, at)
  head.writeUInt32LE(rate, 24)
  head.writeUInt32LE(rate * 2, 28)
  head.write('data', 36)
  head.writeUInt32LE(samples.length, 40)
  return Buffer.concat([head, samples])
}

const UNOPENED = 'The file picker couldn’t be opened.'

test('the desktop’s picker opens, is called off, and gives the folder of a first project', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const path = repository(home)
  const app = await launch(home)
  const { window } = app
  try {
    await toFirstProject(window)
    const choose = window.getByRole('button', { name: /Choose a folder/ })
    await press(app, choose)
    await picker()
    keys('Escape')
    await expect.poll(() => windowsOf('xdg-desktop-portal-gtk').length).toBe(0)
    await expect(window.getByText(UNOPENED)).toHaveCount(0)
    await press(app, choose)
    await picks(path)
    await press(app, window.getByRole('button', { name: /Make the project/ }))
    await openMadeProject(window)
    await expect(window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
  } finally {
    await app.close()
  }
})

test('the desktop’s picker gives the composer its files', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const downloads = join(home, 'Downloads')
  mkdirSync(downloads, { recursive: true })
  writeFileSync(join(downloads, 'refunds.log'), 'error: payment call timed out\n')
  const app = await launch(home)
  const { window } = app
  try {
    await openFirstProject(app, repository(home))
    await press(app, window.getByRole('button', { name: 'Add files' }))
    await picks(join(downloads, 'refunds.log'))
    await expect(window.getByRole('list', { name: '1 attachment to send' }).getByText('refunds.log', { exact: true })).toBeVisible()
  } finally {
    await app.close()
  }
})

test('the desktop’s picker says where a picture is saved', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const picture = join(home, 'refunds.png')
  writeFileSync(picture, PIXEL)
  const app = await launch(home)
  const { window } = app
  try {
    await openFirstProject(app, repository(home))
    await composer(window).dropFiles([picture])
    await expect(window.getByRole('list', { name: '1 attachment to send' }).getByRole('img', { name: 'refunds.png' })).toBeVisible()
    await startTask(window, 'Fix the refunds layout')
    await press(app, window.getByRole('button', { name: 'View refunds.png' }).first())
    await press(app, window.getByRole('dialog').getByRole('button', { name: 'Download', exact: true }))
    await picks(join(home, 'kept.png'))
    await expect.poll(() => readFileSync(join(home, 'kept.png')).equals(PIXEL)).toBe(true)
  } finally {
    await app.close()
  }
})

test('the desktop shows a finished task, and a press on it brings Althar to that task', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const { window } = app
  const other = await anotherApp()
  try {
    await openFirstProject(app, repository(home))
    clearsNotices()
    other.comesForward()
    expect(inFrontNow(app)).toBe(false)
    await startTask(window, 'Add a retry to the checkout call')
    await expect.poll(noticed).toBe(1)
    pressNotice()
    await expect.poll(() => inFrontNow(app)).toBe(true)
    await expect(window.getByRole('heading', { name: 'Add a retry to the checkout call' })).toBeVisible()
  } finally {
    other.quits()
    await app.close()
  }
})

test('words, a picture and a file go through the desktop’s clipboard', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const file = join(home, 'refunds.log')
  writeFileSync(file, 'error: payment call timed out\n')
  const app = await launch(home)
  const { window } = app
  try {
    await openFirstProject(app, repository(home))
    await press(app, composer(window))
    types('Retry the payment')
    await expect(composer(window)).toHaveValue('Retry the payment')
    keys('ctrl+a', 'ctrl+c')
    await expect.poll(() => copied()).toBe('Retry the payment')
    keys('ctrl+x')
    await expect(composer(window)).toHaveValue('')
    copies('text/plain', 'From another app')
    keys('ctrl+v')
    await expect(composer(window)).toHaveValue('From another app')
    copies('image/png', PIXEL)
    keys('ctrl+v')
    await expect(window.getByRole('list', { name: '1 attachment to send' })).toBeVisible()
    copies('text/uri-list', `file://${file}\r\n`)
    keys('ctrl+v')
    await expect(window.getByRole('list', { name: '2 attachments to send' }).getByText('refunds.log', { exact: true })).toBeVisible()
  } finally {
    await app.close()
  }
})

test('the desktop’s microphone is heard, and dictation writes at the cursor', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  // The model stands in for the 670 MB one; the microphone is the system's.
  const app = await launch(home, { ALTHAR_FAKE_SPEECH: '1', ALTHAR_FAKE_MICROPHONE: '0' })
  const { window } = app
  const sound = join(home, 'beeps.wav')
  writeFileSync(sound, beeps())
  let quiets = () => {}
  try {
    await openFirstProject(app, repository(home))
    await press(app, window.getByRole('button', { name: 'Dictate', exact: true }))
    await press(app, window.getByRole('group', { name: 'Dictation' }).getByRole('button', { name: 'Download' }))
    const stop = window.getByRole('button', { name: /^Stop dictating/ })
    await expect(stop).toHaveAccessibleName('Stop dictating, 0:01')
    // Nothing said, nothing written.
    await expect(window.getByText(/webhook retry path/)).toHaveCount(0)
    quiets = plays(sound)
    await expect(window.getByText(/webhook retry path/)).toBeVisible()
    await press(app, stop)
    await expect(composer(window)).toHaveValue('Also check the webhook retry path.')
  } finally {
    quiets()
    await app.close()
  }
})

for (const [how, stops, said] of [
  ['Ctrl+Shift+Esc, with another app in front,', () => keys('ctrl+shift+Escape'), 'Computer access stopped by you.'],
  ['The computer going to sleep', sleeps, 'The computer went to sleep.'],
] as const)
  test(`${how} stops an agent using the computer`, async () => {
    test.skip(onWayland && how.startsWith('Ctrl'), 'Wayland gives an app no key pressed in another, but by a portal Althar doesn’t ask')
    const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
    const app = await launch(home, { ALTHAR_TEST_COMPUTER: '1' })
    const { window } = app
    const other = await anotherApp()
    try {
      await openFirstProject(app, repository(home))
      await startTask(window, 'Verify the desktop report')
      await expect(window.getByText('Ready', { exact: true })).toBeVisible()
      await window.getByRole('button', { name: /Open task/ }).click()
      await toConversation(window)
      await say(window, '[lead:computer] Verify the report using Writer and Reader.')
      const computer = window.getByRole('region', { name: 'Computer use' })
      await expect(computer.getByRole('button', { name: 'Allow for this turn' })).toBeVisible()
      other.comesForward()
      stops()
      await expect(window.getByText(said).first()).toBeVisible()
    } finally {
      other.quits()
      await app.close()
    }
  })

test('the desktop’s session holds the computer awake while a lead works, and lets it go after', async () => {
  const held = heldAwake()
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  try {
    await openFirstProject(app, repository(home))
    expect(held()).toBe(0)
    await workingLead(app.window, home)
    await expect.poll(held).toBe(1)
    await app.window.getByRole('button', { name: /Open task/ }).click()
    await press(app, app.window.getByRole('button', { name: 'More for this task' }))
    await press(app, app.window.getByRole('menuitem', { name: /Stop the task/ }))
    await expect.poll(held).toBe(0)
  } finally {
    await app.close()
  }
})

test('Althar’s mark is in the desktop’s tray, and a click on it opens its sheet and closes it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home, { ALTHAR_FAKE_TRAY: '' })
  try {
    await openFirstProject(app, repository(home))
    const before = windowsOf('althar').length
    const item = await mark()
    clickMark(item)
    await expect.poll(() => windowsOf('althar').length).toBe(before + 1)
    clickMark(item)
    await expect.poll(() => windowsOf('althar').length).toBe(before)
  } finally {
    await app.close()
  }
})

test('a screen reader started while Althar is open reads its window, and presses a part of it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const { window } = app
  try {
    await openFirstProject(app, repository(home))
    startsScreenReader()
    await expect.poll(read).toContain('heading kestrel')
    expect(read()).toEqual(expect.arrayContaining(['push button New project', 'entry Tell the coordinator something', 'landmark Up next']))
    // A press on a field puts the caret in it, and sends nothing.
    await composer(window).fill('Not said yet')
    expect(pressByReader('entry', 'Tell the coordinator something')).toBe(true)
    await expect(composer(window)).toBeFocused()
    await expect(composer(window)).toHaveValue('Not said yet')
    expect(pressByReader('radio button', 'Settings')).toBe(true)
    await expect(window.getByRole('radio', { name: 'Settings' })).toBeChecked()
    await expect.poll(read).toContain('heading General')
  } finally {
    await app.close()
  }
})

test('a link to Althar, opened as the system does while it is open, comes to the window that is there', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const { window } = app
  const other = await anotherApp()
  try {
    const path = repository(home)
    execFileSync('git', ['remote', 'add', 'origin', 'git@github.com:acme/kestrel.git'], { cwd: path })
    await openFirstProject(app, path)
    other.comesForward()
    expect(await app.launchAgain('althar://new?project=acme/kestrel&text=Retry%20the%20payment', launching())).toBe(0)
    await expect.poll(() => inFrontNow(app)).toBe(true)
    await expect(composer(window)).toHaveValue('Retry the payment')
  } finally {
    other.quits()
    await app.close()
  }
})

test('a folder of Althar’s and a page outside open with the desktop’s own programs', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const { window } = app
  try {
    await openFirstProject(app, repository(home))
    await window.keyboard.press('ControlOrMeta+Shift+Comma')
    await window.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'About Althar' }).click()
    const main = window.getByRole('main')
    await press(app, main.getByRole('button', { name: 'Show in Files' }).last())
    await expect.poll(() => app.outside()).toEqual([join(home, 'profile', 'logs')])
    await press(app, main.getByRole('link', { name: 'Website' }))
    await expect.poll(() => app.outside()).toEqual(['https://althar.ai/'])
  } finally {
    await app.close()
  }
})
