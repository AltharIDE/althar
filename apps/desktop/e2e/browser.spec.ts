import { execFileSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'
import sharp from 'sharp'

import { repository } from '../tests/repository'
import { expect, type Loc } from './driver/driver'
import { expectPanes, openFirstProject, say, showPanes, shown, startTask, toConversation } from './driver/flows'
import { type Inside, launchWithPage } from './driver/page'

/*
 * The browser beside the conversation (ADR-100), in a real window: a task's
 * run opens beside its thread, in a page that can reach nothing of Althar's;
 * a comment pointed on it goes in the composer, with its card, and reaches
 * the lead with its selector, text, address, size and crop; Viewport lays
 * the page out as a phone, a touch screen with a mobile browser's agent;
 * files, scripts and other schemes are refused, as is the camera; and from
 * the coordinator's run, the project goes to its conversation for its page.
 */

/** The run's page: a banner, a camera button, and links to a file, a script and a pop-up. */
const PAGE = `<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>Refunds</title><style>
  body { margin: 0; font: 15px/1.4 -apple-system, Helvetica, sans-serif; background: #f7f6f2; color: #26262b }
  header { height: 56px; display: flex; align-items: center; padding: 0 24px; background: #fff; font-weight: 600 }
  main { padding: 24px }
  .banner { margin: 16px 0; padding: 18px 20px; border-radius: 8px; background: #f6e3e1 }
  li { list-style: none; margin: 0 0 12px; padding: 16px 20px; border: 1px solid #e4e2dc; border-radius: 8px; background: #fff }
  ul { padding: 0 }
</style></head><body>
<header>Acme · Refunds</header>
<main>
  <h1 id="title">Refunds</h1>
  <div class="banner" data-testid="error">Something went wrong. Try again.</div>
  <ul class="refunds"><li class="refund">re_3Pq · order 88210 · €42.00</li><li class="refund">re_3Pp · order 88211 · €35.00</li></ul>
  <p><a id="file" href="file:///etc/hosts">A file</a> · <a id="other" href="vscode://file/etc/hosts">Another app</a>
  · <button id="camera">Camera</button> · <button id="popup">Pop-up</button></p>
</main>
<script>
  document.getElementById('camera').onclick = () =>
    navigator.mediaDevices.getUserMedia({ video: true }).then(() => (document.title = 'camera: allowed'), (e) => (document.title = 'camera: ' + e.name))
  document.getElementById('popup').onclick = () => window.open('data:text/html,<p>popped</p>')
</script>
</body></html>`

/** A dev server on a free port that says where it answers, as Vite does, serving the page. */
const SERVER = `const page = require('node:fs').readFileSync(require('node:path').join(__dirname, 'page.html'))
require('node:http').createServer((_, res) => { res.setHeader('content-type', 'text/html'); res.end(page) }).listen(0, function () {
  console.log('  Local:   http://localhost:' + this.address().port + '/')
})
`

/** Waits for the page beside the conversation to have loaded afresh after what is done: a mark left on its document goes with it. */
const pageReloading = async (inside: Inside, act: () => Promise<unknown>) => {
  await inside.run('window.beforeReload = true')
  await act()
  // Asked mid-reload, the page may have no document to answer from: still reloading.
  await expect
    .poll(() => inside.run<string>("'beforeReload' in window ? 'before' : document.readyState").catch(() => 'reloading'))
    .toBe('complete')
}

/** Whether the page is laid exactly where its panel keeps its place: under its bar and line, across the panel inside its edge. */
const onItsPlace = async (inside: Inside, panel: Loc) => {
  const [view, box] = [await inside.drawn(), await panel.boundingBox()]
  if (view === null || box === null) return false
  return Math.abs(view.x - box.x) <= 1 && Math.abs(view.x + view.width - (box.x + box.width)) <= 1
}

/** Whether a comment's chip shows its crop: some of it is the banner's own red, which nothing of Althar's is. */
const showsCrop = async (chip: Loc) => {
  const path = join(mkdtempSync(join(tmpdir(), 'althar-chip-')), 'chip.png')
  await chip.screenshot({ path })
  const { data } = await sharp(path).removeAlpha().raw().toBuffer({ resolveWithObject: true })
  const banner = [0xf6, 0xe3, 0xe1]
  let red = 0
  for (let at = 0; at < data.length; at += 3) if (banner.every((ink, channel) => Math.abs(data[at + channel]! - ink) <= 4)) red += 1
  return red > 50
}

test('a task’s run opens beside its thread, isolated; a comment pointed on it reaches the lead with its crop; Viewport, refusals and permissions', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  writeFileSync(join(repo, 'package.json'), JSON.stringify({ name: 'kestrel', private: true, scripts: { dev: 'node serve.js' } }, null, 2))
  writeFileSync(join(repo, 'serve.js'), SERVER)
  writeFileSync(join(repo, 'page.html'), PAGE)
  const env = {
    ...process.env,
    GIT_AUTHOR_NAME: 'Test',
    GIT_AUTHOR_EMAIL: 't@althar.test',
    GIT_COMMITTER_NAME: 'Test',
    GIT_COMMITTER_EMAIL: 't@althar.test',
  }
  execFileSync('git', ['add', '.'], { cwd: repo, env })
  execFileSync('git', ['commit', '-q', '-m', 'Serve'], { cwd: repo, env })
  // Chromium's own camera, there on any machine: without one, as on CI's, a page asking for it is told there is none, and
  // the session's permission handler, which the camera's step below is about, is never asked.
  const { app, inside } = await launchWithPage(home, { camera: true })
  let { window: page } = app
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repo)
    await startTask(page, 'Fix the refunds banner')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)

    // The task's run, from its menu: its card in the thread opens it beside the conversation.
    await page.getByRole('button', { name: 'Run', exact: true }).click()
    await page.getByRole('dialog', { name: 'What it runs' }).getByRole('button', { name: 'Run npm run dev' }).click()
    await page.keyboard.press('Escape')
    const open = page.getByRole('button', { name: /^Open localhost:\d+$/ }).last()
    await expect(open).toBeVisible()
    const address = (await open.getAttribute('aria-label'))?.replace('Open ', '') ?? ''
    await open.click()
    let panel = page.getByRole('complementary', { name: 'Page' })
    await expect(panel.getByRole('textbox', { name: 'Address' })).toHaveValue(address)
    await expect.poll(() => inside.run<string>('document.title')).toBe('Refunds')
    // The thread and its composer stay beside it, and the page is laid on its panel's place.
    await expect(page.getByRole('textbox', { name: /^Tell .* something/ })).toBeVisible()
    await expect.poll(() => onItsPlace(inside, panel)).toBe(true)
    await page.still()
    await inside.screenshot('test-results/browser-beside.png')

    // The page reaches nothing of Althar's: no bridge, no Node, no pictures of Althar's own.
    expect(
      await inside.run<object>(
        `(async () => ({
          bridge: typeof window.althar,
          node: typeof require + ' ' + typeof process,
          picture: await fetch('althar-picture://shot/' + '0'.repeat(64)).then(() => 'read', () => 'refused'),
        }))()`,
      ),
    ).toEqual({ bridge: 'undefined', node: 'undefined undefined', picture: 'refused' })

    // p takes the page away, and brings it back as it was.
    await page.blur()
    await page.keyboard.press('p')
    await expect(panel).toHaveCount(0)
    await page.keyboard.press('p')
    await expect(panel.getByRole('textbox', { name: 'Address' })).toHaveValue(address)

    // The page belongs to the conversation: Outputs and Graph leave it out, its space with it, and Conversation brings it back as it was.
    await expect(page.getByRole('radio', { name: /Graph/ })).toBeVisible()
    await page.keyboard.press('o')
    await expect(panel).toHaveCount(0)
    await expect.poll(() => inside.drawn()).toBeNull()
    await page.keyboard.press('g')
    await expect(panel).toHaveCount(0)
    await expect.poll(() => inside.drawn()).toBeNull()
    await page.keyboard.press('c')
    await expect(panel.getByRole('textbox', { name: 'Address' })).toHaveValue(address)
    await expect.poll(() => inside.drawn()).not.toBeNull()
    expect(await inside.run<string>('location.href')).toBe(`http://${address}/`)

    // Comment points at the page; a press on the banner opens the comment box over a picture of it.
    await panel.getByRole('button', { name: 'Comment' }).click()
    await expect(panel.getByRole('button', { name: 'Comment' })).toHaveAttribute('aria-pressed', 'true')
    await inside.press('.banner')
    const box = page.getByRole('textbox', { name: 'Comment on div.banner' })
    await expect(box).toBeFocused()
    await box.fill('Say what happened: too many refunds at once.')
    await page.still()
    await panel.screenshot({ path: 'test-results/browser-commenting.png', animations: 'disabled' })
    await box.press('Enter')
    // It waits in the composer with its crop and number; pointed at, its card says what the lead will get.
    let chip = page.getByRole('button', { name: 'Comment 1: Say what happened: too many refunds at once.' })
    await expect(chip).toBeVisible()
    await expect.poll(() => showsCrop(chip)).toBe(true)
    await expect.poll(() => inside.run<number>('document.querySelectorAll("althar-overlay").length')).toBe(1)
    await chip.hover()
    await expect(shown(page, 'div[data-testid="error"]').first()).toBeVisible()
    await page.still()
    await inside.screenshot('test-results/browser-comment-card.png')
    await page.mouse.move(10, 10)

    // Reloading the renderer brings back the chip and its crop before anything is sent.
    // (Found again in it: the native app's is another window.)
    page = await inside.windowAgain()
    panel = page.getByRole('complementary', { name: 'Page' })
    chip = page.getByRole('button', { name: 'Comment 1: Say what happened: too many refunds at once.' })
    await expect(chip).toBeVisible()
    await expect.poll(() => showsCrop(chip)).toBe(true)
    await chip.screenshot({ path: 'test-results/browser-comment-restored.png' })

    // Its element gone from the page, its chip still opens it there, over the page as it is, to change or remove.
    await inside.run(`document.querySelector('.banner').remove()`)
    await chip.click()
    const again = page.getByRole('textbox', { name: 'Comment on div.banner' })
    await expect(again).toHaveValue('Say what happened: too many refunds at once.')
    await panel.screenshot({ path: 'test-results/browser-comment-gone.png', animations: 'disabled' })
    await again.press('Escape')
    await expect(again).toHaveCount(0)
    await panel.getByRole('button', { name: 'Reload' }).click()
    await expect.poll(() => inside.run<number>(`document.querySelectorAll('.banner').length`)).toBe(1)

    // Sent, the person's words go first, then the comment, with its crop as a picture: the lead gets them all.
    await say(page, 'Two things on the refunds page.')
    await expect(shown(page, /saw images: image\/png \d+ B/).last()).toBeVisible()
    // What the lead says back is what it was sent, its paragraphs as the message's, which no one else says.
    await expect(shown(page, 'echo: Two things on the refunds page.', { exact: true }).last()).toBeVisible()
    for (const sent of [
      'Say what happened: too many refunds at once.',
      'div[data-testid="error"]',
      `Page: http://${address}/`,
      / at \d+ × \d+/,
      'Picture 1 of those attached.',
    ])
      await expect(shown(page, sent).last()).toBeVisible()
    await expect(page.getByRole('button', { name: /^Comment 1/ })).toHaveCount(0)

    // Viewport: a phone's size, laid out as one, with touch and a mobile browser's agent, drawn whole beside the thread.
    // A site reads the agent as it serves the page, so the page loads afresh as one.
    await panel.getByRole('button', { name: 'Viewport' }).click()
    await pageReloading(inside, () => page.getByRole('menuitemradio', { name: /Phone/ }).click())
    await expect(panel.getByRole('button', { name: 'Viewport: Phone' })).toBeVisible()
    await expect
      .poll(() =>
        inside.run(
          '({ width: innerWidth, screen: screen.width, touch: navigator.maxTouchPoints > 0, mobile: /Mobile/.test(navigator.userAgent) })',
        ),
      )
      .toEqual({ width: 390, screen: 390, touch: true, mobile: true })
    await page.still()
    await inside.screenshot('test-results/browser-phone.png')
    // Back to the panel's own size: a computer's agent again, the page loaded afresh for it.
    await panel.getByRole('button', { name: 'Viewport: Phone' }).click()
    await pageReloading(inside, () => page.getByRole('menuitemradio', { name: /Fit the panel/ }).click())
    expect(await inside.run<number>('navigator.maxTouchPoints')).toBe(0)
    // The menu gives focus back to its button once it has gone, as the person sees it go before typing elsewhere.
    await expect(panel.getByRole('button', { name: 'Viewport' })).toBeFocused()

    // Refused: a file and a script typed in the address, a file and another app's link on the page, a pop-up of data. The page stays.
    const field = panel.getByRole('textbox', { name: 'Address' })
    await field.fill('file:///etc/hosts')
    await field.press('Enter')
    await expect(panel.getByText('Files on this computer don’t open here.')).toBeVisible()
    await field.fill('javascript:alert(1)')
    await field.press('Enter')
    await expect(panel.getByText('Only web pages open here.')).toBeVisible()
    await inside.press('#file')
    await expect(panel.getByText('Files on this computer don’t open here.')).toBeVisible()
    await inside.press('#other')
    await expect(panel.getByText('Only web pages open here.')).toBeVisible()
    await inside.press('#popup')
    await expect(panel.getByText('Only web pages open here.')).toBeVisible()
    expect(await inside.run<string>('location.href')).toBe(`http://${address}/`)
    expect(await inside.outside()).toEqual([])

    // The camera, asked for: refused, and said.
    await inside.press('#camera')
    await expect.poll(() => inside.run('document.title')).toBe('camera: NotAllowedError')
    await expect(panel.getByText(`${address} asked for the camera, which pages here don’t get.`)).toBeVisible()

    // A sign-in to one of Althar's services opens in the person's browser, and the page stays.
    await field.fill('https://github.com/login')
    await field.press('Enter')
    await expect(panel.getByText('GitHub’s sign-in opened in your browser.')).toBeVisible()
    // Said as it is pressed, a moment before the browser has it.
    await expect.poll(() => inside.outside()).toEqual(['https://github.com/login'])
    // Open in your browser hands it the page's own address.
    await panel.getByRole('button', { name: 'Open in your browser' }).click()
    await expect.poll(() => inside.outside()).toEqual(['https://github.com/login', `http://${address}/`])

    // ⌘L pressed in the page gives the keyboard to the window, and its address field: what is typed next goes there, not to the page.
    await page.getByRole('textbox', { name: /^Tell .* something/ }).focus()
    await inside.key('ControlOrMeta+l')
    await expect(field).toBeFocused()
    expect(await inside.hasKeys()).toBe(false)
    await page.blur()

    // Open as a tab: the page takes a tab of its own after the projects', where it was, and Back beside the task returns it.
    await panel.getByRole('button', { name: 'Open as a tab' }).click()
    // Named by its page's title, which the camera's answer above set.
    const tab = page.getByRole('list', { name: 'Pages' }).getByRole('button', { name: 'camera: NotAllowedError', exact: true })
    await expect(tab).toHaveAttribute('aria-current', 'page')
    const tabbed = page.getByRole('complementary', { name: 'Page' })
    await expect(tabbed.getByRole('textbox', { name: 'Address' })).toHaveValue(address)
    await expect.poll(async () => (await inside.drawn())?.width ?? 0).toBeGreaterThan(1200)
    await expect.poll(() => onItsPlace(inside, tabbed)).toBe(true)
    expect(await inside.run<string>('location.href')).toBe(`http://${address}/`)
    await page.still()
    await inside.screenshot('test-results/browser-tab.png')
    await tabbed.getByRole('button', { name: 'Back beside the task' }).click()
    await expect(page.getByRole('list', { name: 'Pages' })).toHaveCount(0)
    await expect(panel.getByRole('textbox', { name: 'Address' })).toHaveValue(address)
    await expect.poll(async () => (await inside.drawn())?.width ?? 9999).toBeLessThan(800)

    // The session's facts, over the page: nothing of it covers them.
    await panel.getByRole('button', { name: 'Its own session' }).click()
    await expect(page.getByText('Cookies kept until the task is done.')).toBeVisible()
    await expect.poll(() => inside.covers(page.getByText('Cookies kept until the task is done.'))).toBe(false)
    await page.still()
    await page.screenshot({ path: 'test-results/browser-session.png', animations: 'disabled' })
    await page.keyboard.press('Escape')
    await expect.poll(() => inside.drawn()).not.toBeNull()

    // Settings › Browser, from Change: where links open, how long cookies are kept, and clearing them all.
    await panel.getByRole('button', { name: 'Its own session' }).click()
    await page.getByRole('button', { name: 'Change' }).click()
    await expect(page.getByRole('heading', { name: 'Pages beside conversations' })).toBeVisible()
    await expect(page.getByRole('radio', { name: 'Local only' })).toBeChecked()
    await expect(page.getByRole('radio', { name: 'All beside' })).not.toBeChecked()
    await expect(page.getByRole('radio', { name: 'All in your browser' })).not.toBeChecked()
    await page.still()
    await page.screenshot({ path: 'test-results/browser-settings.png', animations: 'disabled' })
  } finally {
    await app.close()
  }
})

test('from the coordinator, the project’s run opens beside its conversation, the board stepping aside', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  writeFileSync(join(repo, 'package.json'), JSON.stringify({ name: 'kestrel', private: true, scripts: { dev: 'node serve.js' } }, null, 2))
  writeFileSync(join(repo, 'serve.js'), SERVER)
  writeFileSync(join(repo, 'page.html'), PAGE)
  const env = {
    ...process.env,
    GIT_AUTHOR_NAME: 'Test',
    GIT_AUTHOR_EMAIL: 't@althar.test',
    GIT_COMMITTER_NAME: 'Test',
    GIT_COMMITTER_EMAIL: 't@althar.test',
  }
  execFileSync('git', ['add', '.'], { cwd: repo, env })
  execFileSync('git', ['commit', '-q', '-m', 'Serve'], { cwd: repo, env })
  const { app, inside } = await launchWithPage(home)
  let { window: page } = app
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repo)
    // The board is beside the conversation as the project opens, on its Home view.
    await expect(page.getByRole('radio', { name: 'Tasks', checked: true })).toBeVisible()
    await page.getByRole('button', { name: 'Run', exact: true }).click()
    await page.getByRole('dialog', { name: 'What it runs' }).getByRole('button', { name: 'Run npm run dev' }).click()
    await page.keyboard.press('Escape')
    const open = page.getByRole('article', { name: 'Run of main' }).getByRole('button', { name: /^Open localhost:\d+$/ })
    await expect(open).toBeVisible()
    const address = (await open.getAttribute('aria-label'))?.replace('Open ', '') ?? ''
    await open.click()
    // The project goes to its conversation, and the page opens beside it, in the project's own session.
    let panel = page.getByRole('complementary', { name: 'Page' })
    await expect(panel.getByRole('textbox', { name: 'Address' })).toHaveValue(address)
    await expectPanes(page, { conversation: true, board: false })
    await expect.poll(() => inside.run<string>('document.title')).toBe('Refunds')
    await expect.poll(() => onItsPlace(inside, panel)).toBe(true)
    await page.still()
    await inside.screenshot('test-results/browser-coordinator.png')
    // Its session is the project's, kept until the project is removed where the person keeps cookies until a task is done.
    await panel.getByRole('button', { name: 'Its own session' }).click()
    await expect(page.getByText('The project’s own session')).toBeVisible()
    await expect(page.getByText('Cookies kept until the project is removed.')).toBeVisible()
    await page.keyboard.press('Escape')
    await expect.poll(() => inside.drawn()).not.toBeNull()

    // A window reloaded that doesn't know where the page showed has none drawn over it: main hid it as the document went.
    // Only Electron's can forget what the app still has: in the native app, which draws the page itself, the person closes it.
    if (app.kind === 'electron') {
      await page.keep('althar.pages', '{}')
      page = await inside.windowAgain()
      panel = page.getByRole('complementary', { name: 'Page' })
      await expectPanes(page, { conversation: true, board: false })
      await expect.poll(() => inside.drawn()).toBeNull()
    } else await panel.getByRole('button', { name: 'Close' }).click()
    await expect(panel).toHaveCount(0)
    // Opened again, it is where it was.
    await showPanes(page, { conversation: true, board: true })
    await open.click()
    await expect(panel.getByRole('textbox', { name: 'Address' })).toHaveValue(address)
    // Loaded before its server goes with the runtime: one that hadn't has nothing to show, and no title.
    await expect.poll(() => inside.run<string>('document.title')).toBe('Refunds')
    await expect.poll(() => onItsPlace(inside, panel)).toBe(true)

    // The runtime stops and starts again (its run with it), and the window reloads: the page shows again beside the conversation, where it was.
    await app.crashRuntime()
    await expectPanes(page, { conversation: true, board: false })
    await expect(panel.getByRole('textbox', { name: 'Address' })).toHaveValue(address)
    await expect.poll(() => onItsPlace(inside, panel)).toBe(true)
    await expect.poll(() => inside.drawn()).not.toBeNull()

    // In a tab of its own, it is there again as the window reloads on it; the bar's Close closes it and goes back to the conversation it came from.
    // ⋯ closed by Escape leaves its button focused, its tooltip over the page's bar under it: off it, the tooltip goes.
    await page.blur()
    await panel.getByRole('button', { name: 'Open as a tab' }).click()
    let tab = page.getByRole('list', { name: 'Pages' }).getByRole('button', { name: 'Refunds', exact: true })
    await expect(tab).toHaveAttribute('aria-current', 'page')
    page = await inside.windowAgain()
    panel = page.getByRole('complementary', { name: 'Page' })
    tab = page.getByRole('list', { name: 'Pages' }).getByRole('button', { name: 'Refunds', exact: true })
    await expect(tab).toHaveAttribute('aria-current', 'page')
    await expect(panel.getByRole('textbox', { name: 'Address' })).toHaveValue(address)
    await expect.poll(() => onItsPlace(inside, panel)).toBe(true)
    await page.getByRole('complementary', { name: 'Page' }).getByRole('button', { name: 'Close' }).click()
    await expect(page.getByRole('list', { name: 'Pages' })).toHaveCount(0)
    await expectPanes(page, { conversation: true, board: false })
    await expect(page.getByRole('complementary', { name: 'Page' })).toHaveCount(0)
    await expect.poll(() => inside.drawn()).toBeNull()
  } finally {
    await app.close()
  }
})

test('the page takes its own keys to load again and go back and forward, and one that slept wakes where it was', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const server = createServer((request, response) => {
    const place = ['/one', '/two', '/other'].find((one) => one === request.url) ?? 'Elsewhere'
    response.writeHead(200, { 'content-type': 'text/html' })
    response.end(`<title>${place}</title><h1>${place}</h1>`)
  })
  await new Promise<void>((listening) => server.listen(0, '127.0.0.1', listening))
  const at = `http://localhost:${(server.address() as AddressInfo).port}`
  const { app, inside } = await launchWithPage(home)
  const { window: page } = app
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repo)
    await startTask(page, 'Look at a page')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(page, `[lead:page] page: ${at}/one shot: ${join(home, 'shot.png')}`)
    const panel = page.getByRole('complementary', { name: 'Page' })
    await expect(panel).toBeVisible()
    await expect(shown(page, /^page_screenshot: /).last()).toBeVisible()
    const owner = await inside.owner()
    const path = () => inside.run<string>('location.pathname').catch(() => 'loading')
    await inside.drive(owner, { op: 'open', url: `${at}/two` })
    await expect.poll(path).toBe('/two')

    await inside.key('Alt+ArrowLeft')
    await expect.poll(path).toBe('/one')
    await inside.key('Alt+ArrowRight')
    await expect.poll(path).toBe('/two')
    await inside.key('ControlOrMeta+[')
    await expect.poll(path).toBe('/one')
    await inside.key('ControlOrMeta+]')
    await expect.poll(path).toBe('/two')
    await pageReloading(inside, () => inside.key('ControlOrMeta+r'))
    await pageReloading(inside, () => inside.key('F5'))
    expect(await path()).toBe('/two')

    // Out of sight behind the task's Outputs, and past the few pages kept awake, it sleeps; its conversation shown again
    // wakes it where it was. Electron's sleeps only as another is hidden after it, which one task can't bring about.
    if (app.kind === 'electron') return
    await page.blur()
    await page.keyboard.press('o')
    await expect(panel).toHaveCount(0)
    const others = [1, 2, 3, 4].map((n) => `task_${String(n).repeat(32)}`)
    for (const other of others) expect((await inside.drive(other, { op: 'open', url: `${at}/other` })).error).toBeUndefined()
    await expect.poll(async () => (await inside.drive(owner, { op: 'state' })).value?.text).toContain('Shown: asleep')
    await page.keyboard.press('c')
    await expect(panel.getByRole('textbox', { name: 'Address' })).toHaveValue(`${at.replace('http://', '')}/two`)
    await expect.poll(path).toBe('/two')
    await expect.poll(() => onItsPlace(inside, panel)).toBe(true)
  } finally {
    await app.close()
    server.close()
  }
})
