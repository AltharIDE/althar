import { mkdtempSync, readFileSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'
import sharp from 'sharp'

import { repository } from '../tests/repository'
import { expect, type Win } from './driver/driver'
import { ELECTRON } from './driver/electron'
import { openFirstProject, say, shown, startTask, toConversation } from './driver/flows'
import { apart, launchWithPage } from './driver/page'

/*
 * The lead drives the page beside its task (ADR-100): asked to, the fake lead
 * opens a page there through Althar's own tools, reads its snapshot, types in
 * its field and presses its button with the real mouse, reads it again and
 * takes its screenshot, which is the page as it shows beside the thread. Then,
 * as a tool of the runtime's would, through the main process's bridge: a
 * phone's viewport takes a press where the element is, a page out of sight
 * is still read, pressed and drawn, and the guards hold for what the lead
 * asks and for where its clicks lead, each told in words.
 */

/** A refunds page: a note, a button that says what was approved, a far button, and links a guard holds. */
const PAGE = `<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>Refunds</title><style>
  body { margin: 0; font: 15px/1.4 -apple-system, Helvetica, sans-serif; background: #f7f6f2; color: #26262b }
  header { height: 56px; display: flex; align-items: center; padding: 0 24px; background: #fff; font-weight: 600 }
  main { padding: 24px }
  input { font: inherit; padding: 6px 8px; margin-left: 8px }
  button { font: inherit; padding: 6px 14px; margin: 12px 0 }
  #far { margin-top: 1400px }
</style></head><body>
<header>Acme · Refunds</header>
<main>
  <h1>Refunds</h1>
  <label>Note <input id="note"></label>
  <p><button id="approve" type="button">Approve</button></p>
  <p id="status" role="status">Waiting</p>
  <p><a id="file" href="file:///etc/hosts">A file</a> · <a id="github" href="https://github.com/login">Sign in with GitHub</a></p>
  <iframe id="preview" title="Preview" style="width: 320px; height: 80px; border: 1px solid #ccc" srcdoc="<input id='inside' aria-label='Inside'>"></iframe>
  <button id="far" type="button">Far down</button>
</main>
<script>
  document.getElementById('approve').onclick = (event) => {
    document.getElementById('status').textContent = 'Approved: ' + document.getElementById('note').value
    console.warn('approved, trusted: ' + event.isTrusted)
  }
  document.getElementById('far').onclick = () => (document.getElementById('status').textContent = 'Far pressed')
</script>
</body></html>`

/** What the lead said that has `words` in it, as it is on show. */
const leadSaid = async (page: Win, words: RegExp) => {
  const said = shown(page, words).last()
  await expect(said).toBeAttached()
  return (await said.textContent()) ?? ''
}

test('a lead opens the page beside its task, reads it, types and clicks, and its screenshot is the page beside the thread', async () => {
  const server = createServer((_, response) => {
    response.writeHead(200, { 'content-type': 'text/html' })
    response.end(PAGE)
  })
  await new Promise<void>((listening) => server.listen(0, '127.0.0.1', listening))
  const address = `http://localhost:${(server.address() as AddressInfo).port}/`
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const shot = join(mkdtempSync(join(tmpdir(), 'althar-shot-')), 'lead.png')
  const repo = repository(home)
  const { app, inside } = await launchWithPage(home)
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repo)
    await startTask(page, 'Approve the refund')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)

    // Asked, the lead opens the page beside its conversation, as Run's card would, with nothing open there before.
    await say(page, `[lead:page] page: ${address} shot: ${shot}`)
    await leadSaid(page, /^page_screenshot: A screenshot of/)
    const panel = page.getByRole('complementary', { name: 'Page' })
    await expect(panel.getByRole('textbox', { name: 'Address' })).toHaveValue(address.replace('http://', '').replace(/\/$/, ''))

    // What the lead read: the page, with references; and what it did, with the real mouse, which the page trusts.
    // (A web address in the thread is a link, which says where it opens.)
    const opened = await leadSaid(page, /^page_open: /)
    expect(opened).toMatch(/page_open: Opened http:\/\/localhost:\d+\/.* \(“Refunds”\), beside the conversation, on screen\./)
    expect(opened).not.toContain('still loading')
    expect(await leadSaid(page, /textbox "Note"/)).toMatch(/textbox "Note" \[ref=e\d+\]/)
    const button = await leadSaid(page, /button "Approve"/)
    expect(button).toMatch(/button "Approve" (\[focused\] )?\[ref=e\d+\]/)
    await leadSaid(page, /status: Approved: Refund approved/)
    expect(await inside.run<string>('document.getElementById("status").textContent')).toBe('Approved: Refund approved')
    expect(await inside.run<string>('document.getElementById("note").value')).toBe('Refund approved')

    // From here, as a tool of the runtime's would, through the main process's bridge, for the task's own page.
    const owner = await inside.owner()
    expect(owner).toMatch(/^task_[0-9a-f]{32}$/)

    // Its screenshot is the page as it shows beside the thread, at 1×: taken with the line that says the lead is at work
    // over it, which goes a moment after its last call and leaves the page taller, so the lead reads the page again first.
    const taken = readFileSync(shot)
    const { height } = await sharp(taken).metadata()
    await expect
      .poll(async () => {
        expect((await inside.drive(owner, { op: 'snapshot', target: null })).error).toBeUndefined()
        return Math.round((await inside.drawn())?.height ?? 0)
      })
      .toBe(height)
    expect(await apart(taken, await inside.picture())).toBeLessThan(0.01)
    await leadSaid(page, /as drawn beside the conversation/)

    // The person sees the lead at work: the element it acts on outlined, and a line under the bar, which goes once it is done.
    await expect(panel.getByText(/The lead is at work on this page/)).toHaveCount(0)
    expect((await inside.drive(owner, { op: 'hover', target: { selector: '#note' } })).error).toBeUndefined()
    await expect(panel.getByText(/The lead is at work on this page/)).toBeVisible()
    await inside.screenshot('test-results/lead-at-work.png', panel)
    await expect(panel.getByText(/The lead is at work on this page/)).toHaveCount(0)

    // The console says what the press did, and the page took it as a person's.
    const logs = await inside.drive(owner, { op: 'logs', since: 0, kind: 'console' })
    expect(logs.value?.text).toContain('approved, trusted: true')

    // Every guard holds for what the lead asks: a file, a script, another app; a sign-in goes to the person's browser.
    for (const url of ['file:///etc/hosts', 'javascript:alert(1)', 'vscode://file/etc/hosts'])
      expect((await inside.drive(owner, { op: 'open', url })).error).toMatch(/stayed where it was|Only http and https/)
    const signIn = await inside.drive(owner, { op: 'open', url: 'https://github.com/login' })
    expect(signIn.error).toContain('GitHub’s sign-in')
    await expect.poll(() => inside.outside()).toContain('https://github.com/login')
    // And for where its clicks lead: the file link leaves the page where it was, and the lead is told.
    const fileLink = await inside.drive(owner, { op: 'click', target: { selector: '#file' }, button: 'left', double: false })
    expect(fileLink.value?.text ?? fileLink.error).toMatch(/file/i)
    expect(await inside.run<string>('location.href')).toBe(address)

    // A reference from an old snapshot that left the page says so in words.
    await inside.run('document.getElementById("approve").remove()')
    const approve = /\[ref=(e\d+)\]/.exec(button)?.[1] ?? 'e1'
    const stale = await inside.drive(owner, { op: 'click', target: { ref: approve }, button: 'left', double: false })
    expect(stale.error).toContain('isn’t on the page any more')

    // A confirm the page opens as the lead presses: the lead hears what it asks, the page waits on it, and the lead answers it.
    await inside.run(
      `document.getElementById('far').insertAdjacentHTML('beforebegin', '<button id="remove" type="button">Remove</button>');
      document.getElementById('remove').onclick = () => { document.getElementById('status').textContent = confirm('Remove the note?') ? 'Removed' : 'Kept' }; true`,
    )
    const electronApp = ELECTRON.get(app)?.electronApp
    await electronApp?.evaluate(({ BrowserWindow }) => {
      const sheets: Array<string> = []
      ;(globalThis as unknown as { sheets: Array<string> }).sheets = sheets
      for (const window of BrowserWindow.getAllWindows()) {
        window.on('sheet-begin', () => sheets.push('begin'))
        window.on('sheet-end', () => sheets.push('end'))
      }
    })
    // CI's Linux answers the page's confirm before the lead gets a turn (no window manager holds Electron's own
    // box open), so there the lead's answer may find it gone: the answer itself is checked on a Mac and Windows,
    // where the box waits, and main's unit tests hold it on every platform. Either way the lead hears the dialog.
    const confirming = await inside.drive(owner, { op: 'click', target: { selector: '#remove' }, button: 'left', double: false })
    expect(confirming.value?.text).toContain('As you acted, the page opened a confirm dialog saying “Remove the note?”')
    if (process.platform === 'linux' && app.kind === 'electron') {
      const accepted = await inside.drive(owner, { op: 'dialog', accept: true, text: null })
      expect(accepted.error ?? accepted.value?.text).toMatch(/^Answered OK to the confirm dialog|^No dialog is open on the page now\./)
      await expect.poll(() => inside.run<string>('document.getElementById("status").textContent')).toMatch(/^(Removed|Kept)$/)
    } else {
      expect((await inside.drive(owner, { op: 'snapshot', target: null })).error).toContain(
        'The page shows a confirm dialog saying “Remove the note?”',
      )
      const accepted = await inside.drive(owner, { op: 'dialog', accept: true, text: null })
      expect(accepted.error ?? accepted.value?.text).toContain('Answered OK to the confirm dialog “Remove the note?”.')
      await expect.poll(() => inside.run<string>('document.getElementById("status").textContent')).toBe('Removed')
      // Electron's own sheet of the dialog on the window goes with the lead's answer, which it doesn't undo.
      if (process.platform === 'darwin' && electronApp !== undefined)
        await expect
          .poll(() => electronApp.evaluate(() => (globalThis as unknown as { sheets: Array<string> }).sheets))
          .toEqual(['begin', 'end'])
    }

    // A page that asks to stay, as one with something unsaved does, is left as the lead goes on, and the lead hears it;
    // a ref from before it loaded again is refused, as it may name something else now.
    await inside.drive(owner, { op: 'snapshot', target: null })
    await inside.run(`addEventListener('beforeunload', (event) => { event.preventDefault(); event.returnValue = '' }); true`)
    const reloaded = await inside.drive(owner, { op: 'move', move: 'reload' })
    expect(reloaded.value?.text).toContain(
      'The page asked to stay, as a page does when something in it isn’t saved; it was left all the same.',
    )
    await expect.poll(() => inside.run<string>('document.getElementById("status").textContent')).toBe('Waiting')
    const before = await inside.drive(owner, { op: 'click', target: { ref: approve }, button: 'left', double: false })
    expect(before.error).toContain('before it loaded again')

    // Under a phone's viewport, drawn smaller than its size, a press lands on the element it names.
    expect((await inside.drive(owner, { op: 'viewport', viewport: 'phone' })).value?.text).toContain('phone')
    await expect.poll(() => inside.run<number>('innerWidth')).toBe(390)
    const far = await inside.drive(owner, { op: 'click', target: { selector: '#far' }, button: 'left', double: false })
    expect(far.error).toBeUndefined()
    await expect.poll(() => inside.run<string>('document.getElementById("status").textContent')).toBe('Far pressed')
    await inside.drive(owner, { op: 'viewport', viewport: 'fit' })

    // The person's own input wins, in the page and in a frame of its own origin (Storybook's preview): as the lead types,
    // its text insertion is held in flight, the person loads another document in the frame and types there with a real
    // key, and the lead's action stops, and the line under the bar goes.
    await inside.run(`document.getElementById('preview').contentWindow.location.href = 'about:blank'; true`)
    await expect
      .poll(() =>
        inside.run<boolean>(
          `document.getElementById('preview').contentDocument?.readyState === 'complete' && document.getElementById('preview').contentDocument.body !== null`,
        ),
      )
      .toBe(true)
    await inside.run(
      `const inside = document.getElementById('preview').contentDocument;
      inside.body.innerHTML = "<input id='inside' aria-label='Inside'>";
      inside.getElementById('inside').focus();
      true`,
    )
    const text = await inside.holdText()
    const leadTyping = inside.drive(owner, {
      op: 'type',
      target: { selector: '#note' },
      text: 'Typed by the lead',
      replace: true,
      submit: false,
    })
    await expect(panel.getByText(/The lead is at work on this page/)).toBeVisible()
    // The lead's text is in flight, as if the page were slow to take it.
    await expect.poll(() => text.held()).toBe(true)
    await inside.run(`document.getElementById('preview').contentDocument.getElementById('inside').focus(); true`)
    // A real key, as a person's is: trusted, and in the frame's document.
    await inside.key('y')
    await text.letGo()
    expect((await leadTyping).error).toContain('The person clicked, typed or scrolled in the page while you acted on it')
    // The page shows the person's work, not the lead's, and the lead isn't said to be there any more.
    expect(await inside.run<string>('document.getElementById("note").value')).not.toContain('Typed by the lead')
    expect(await inside.run<string>(`document.getElementById('preview').contentDocument.getElementById('inside').value`)).toContain('y')
    await expect(panel.getByText(/The lead is at work on this page/)).toHaveCount(0)

    // Out of sight (the task's Outputs in front), the page is still there to read and press. Its picture too, where
    // the platform draws one: a view taken out of its window draws none on Linux, which every CI shard runs on.
    // The page has the keys since the person typed in it: the window takes them back.
    await page.blur()
    await page.keyboard.press('o')
    await expect(panel).toHaveCount(0)
    await expect.poll(async () => (await inside.drive(owner, { op: 'state' })).value?.text).toMatch(/not on screen|out of sight|waiting/i)
    const typed = await inside.drive(owner, {
      op: 'type',
      target: { selector: '#note' },
      text: 'Typed out of sight',
      replace: true,
      submit: false,
    })
    expect(typed.error).toBeUndefined()
    expect(await inside.run<string>('document.getElementById("note").value')).toBe('Typed out of sight')
    if (process.platform !== 'linux' || app.kind === 'native') {
      const unseen = await inside.drive(owner, { op: 'screenshot', target: null, fullPage: false })
      expect(unseen.value?.picture?.width ?? 0).toBeGreaterThan(0)
      expect(unseen.value?.text).toContain('off screen')
    }
    await page.keyboard.press('c')
    await expect(panel.getByRole('textbox', { name: 'Address' })).toBeVisible()
  } finally {
    await app.close()
    server.close()
  }
})
