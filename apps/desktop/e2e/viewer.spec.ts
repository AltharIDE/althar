import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { docx, ipynb, pdf, pptx, svg, wav, xlsx } from '@althar/documents/testing'
import { test } from '@playwright/test'

import { author, repository } from '../tests/repository'
import { expect } from './driver/driver'
import { launchWithFiles } from './driver/files'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'

/*
 * Files opened in the window's viewer, in the real app, with the engines that read them in their workers: a PDF, a Word
 * document, a workbook, slides, a notebook, a drawing and a sound an agent hands back; one sent with a message; one
 * published as an artifact; and a PDF and a drawing the task changed, as they were and as they are. A file that names a
 * server asks it nothing.
 */

/** A server that says who asked it anything. */
const listening = async () => {
  const asked: string[] = []
  const server = createServer((request, response) => {
    asked.push(request.url ?? '')
    response.writeHead(404).end()
  })
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
  return { asked, server, url: `http://127.0.0.1:${(server.address() as AddressInfo).port}` }
}

test('shows PDF, Office, notebook, picture and sound files wherever they open, and asks no server', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const repo = repository(projects)
  writeFileSync(join(repo, 'form.pdf'), pdf([{ lines: ['The old form'] }]))
  writeFileSync(join(repo, 'logo.svg'), svg('#7a3ff0'))
  const git = (cwd: string, ...args: string[]) => execFileSync('git', args, { cwd, env: { ...process.env, ...author } })
  git(repo, 'add', '.')
  git(repo, 'commit', '-qm', 'Add a form and a logo')
  const { asked, server, url } = await listening()
  const { app, files } = await launchWithFiles(home)
  const { window: page } = app
  try {
    await openFirstProject(app, repo)
    await page.setSize(1440, 900)
    await startTask(page, 'Write up the refunds')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
    const { path } = store.prepare('SELECT path FROM folders LIMIT 1').get() as { path: string }
    store.close()

    const made: Record<string, string | Uint8Array> = {
      'report.pdf': pdf([{ lines: ['Refund report', 'See the terms'], link: 2 }, { lines: ['The terms', 'A refund waits its turn'] }]),
      'locked.pdf': pdf([{ lines: ['Only for Ada'] }], { locked: true }),
      'letter.docx': docx([{ text: 'Dear partner', heading: true }, 'Refunds share one budget.']),
      'refunds.xlsx': xlsx({
        Refunds: [
          ['partner', 'amount'],
          ['Globex', 12.5],
        ],
        Partners: [['Initech']],
      }),
      'plan.pptx': pptx([{ title: 'What changes', notes: 'Say why first.' }, { title: 'What stays' }]),
      'outside.svg': `<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><script>fetch("${url}/script")</script><image href="${url}/image.png" width="20" height="20"/><rect width="200" height="100" fill="#2f7d4f"/></svg>`,
      'analysis.ipynb': ipynb([
        { words: `# Refunds by day\n\n![elsewhere](${url}/markdown.png)` },
        {
          code: 'refunds.head()',
          ran: 3,
          html: `<table><tr><td>Umbrella</td></tr></table><img src="${url}/output.png"><script>fetch("${url}/run")</script>`,
        },
      ]),
      'chime.wav': wav(),
      // More than is read of a file at a time.
      'talk.wav': wav(200),
      'broken.docx': 'not a document',
    }
    for (const [name, bytes] of Object.entries(made)) writeFileSync(join(path, name), bytes)

    const panel = (name: string) => page.getByRole('complementary', { name })
    const open = async (name: string) => {
      const card = page.getByRole('article', { name, exact: true })
      // More files' cards than the thread shows at once: scrolled to, down from its start.
      const shows = card.getByRole('button', { name: 'View' })
      for (let at = 0; at <= 6_000 && !(await shows.isVisible()); at += 300) {
        await page.scrollTo(at)
        await page.still()
      }
      await shows.click()
      await expect(panel(name)).toBeVisible()
      return panel(name)
    }
    const view = async (name: string) => files.shownIn(await open(name))
    await say(page, `points at ${Object.keys(made).join('; ')}`)
    await expect(page.getByRole('article', { name: 'broken.docx', exact: true })).toBeVisible()

    // A PDF: its picture and its words over it, found, followed and gone through.
    const report = await view('report.pdf')
    await expect(report.locator('canvas').first()).toBeVisible()
    await expect(report.getByText('Refund report')).toBeAttached()
    await report.getByRole('button', { name: 'Find', exact: true }).click()
    const find = report.getByRole('textbox', { name: 'Find in this file' })
    await find.fill('refund')
    await expect(report.getByText('1 of 2', { exact: true })).toBeVisible()
    await find.press('Enter')
    await expect(report.getByText('2 of 2', { exact: true })).toBeVisible()
    await find.press('Escape')
    const at = report.getByRole('textbox', { name: 'Page' })
    await at.fill('1')
    await at.press('Enter')
    await expect(at).toHaveValue('1')
    await report.locator('a[data-area]').first().click()
    await expect(report.getByRole('textbox', { name: 'Page' })).toHaveValue('2')
    await page.still()
    await page.screenshot({ path: 'test-results/viewer-pdf.png' })

    const locked = await view('locked.pdf')
    await locked.getByLabel('Password').fill('open')
    await locked.getByLabel('Password').press('Enter')
    await expect(locked.getByText('That isn’t its password.')).toBeVisible()
    await locked.getByLabel('Password').fill('sesame')
    await locked.getByLabel('Password').press('Enter')
    await expect(locked.getByText('Only for Ada')).toBeAttached()

    const letter = await view('letter.docx')
    await expect(letter.locator('canvas').first()).toBeVisible()
    await expect(letter.getByText(/Dear partner/)).toBeAttached()

    // A workbook: the sheet pressed shows, and the cell the person is on says what is in it.
    const workbook = await view('refunds.xlsx')
    await expect(workbook.getByRole('tab', { name: 'Refunds' })).toHaveAttribute('aria-selected', 'true')
    await expect(workbook.getByRole('gridcell', { name: 'Globex' })).toBeAttached()
    await workbook.getByRole('tab', { name: 'Partners' }).click()
    await expect(workbook.getByRole('gridcell', { name: 'Initech' })).toBeAttached()

    const slides = await view('plan.pptx')
    await expect(slides.getByText('Say why first.')).toBeVisible()
    await expect(slides.getByText('What changes')).toBeAttached()

    const notebook = await view('analysis.ipynb')
    await expect(notebook.getByRole('heading', { name: 'Refunds by day' })).toBeVisible()
    await expect(notebook.getByRole('cell', { name: 'Umbrella' })).toBeVisible()

    // A picture is drawn by the window itself.
    const drawing = await open('outside.svg')
    await expect(drawing.getByRole('img', { name: 'outside.svg' })).toBeVisible()
    await expect(drawing.getByText('200 × 100')).toBeVisible()

    const chime = await view('chime.wav')
    const sound = chime.locator('audio')
    await expect.poll(() => sound.evaluate((one: HTMLAudioElement) => one.duration)).toBeGreaterThan(0)
    await sound.evaluate((one: HTMLAudioElement) => one.play())
    await expect.poll(() => sound.evaluate((one: HTMLAudioElement) => one.currentTime)).toBeGreaterThan(0)

    // A long one is gone through to where not all of it has come.
    const talk = (await view('talk.wav')).locator('audio')
    await expect.poll(() => talk.evaluate((one: HTMLAudioElement) => Math.round(one.duration))).toBe(200)
    await talk.evaluate((one: HTMLAudioElement) => void (one.currentTime = 190))
    await expect.poll(() => talk.evaluate((one: HTMLAudioElement) => !one.seeking && one.readyState >= 2 && one.currentTime)).toBe(190)

    const broken = await view('broken.docx')
    await expect(broken.getByRole('button', { name: 'Try again' })).toBeVisible()

    // Published as an artifact, it opens beside the conversation in the same viewer.
    await say(page, 'Publish the form. [lead:canvas-file form.pdf]')
    const published = await files.shownIn(page.getByRole('complementary').last(), 'form.pdf')
    await expect(published.locator('canvas').first()).toBeVisible()
    await expect(published.getByText('The old form')).toBeAttached()

    // Sent with a message, it opens from its chip.
    const brief = join(home, 'brief.pdf')
    writeFileSync(brief, pdf([{ lines: ['The brief'] }]))
    const mark = join(home, 'mark.svg')
    writeFileSync(mark, svg('#2f7d4f'))
    await page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ }).dropFiles([brief, mark])
    await expect(page.getByRole('list', { name: '2 attachments to send' })).toBeVisible()
    await say(page, 'What does this say?')
    await page.getByRole('button', { name: 'Open brief.pdf' }).click()
    await expect((await files.shownIn(panel('brief.pdf'))).getByText('The brief')).toBeAttached()
    // It says its size once it is drawn: its address says what it is, or it wouldn't be.
    await page.getByRole('button', { name: 'Open mark.svg' }).click()
    await expect(panel('mark.svg').getByRole('img', { name: 'mark.svg' })).toBeVisible()
    await expect(panel('mark.svg').getByText(/^\d+ × \d+$/)).toBeVisible()

    // Changed by the task, it shows as it was before and as it is after.
    writeFileSync(join(path, 'form.pdf'), pdf([{ lines: ['The new form'] }]))
    writeFileSync(join(path, 'logo.svg'), svg('#2f7d4f'))
    git(path, 'add', 'form.pdf', 'logo.svg')
    git(path, 'commit', '-qm', 'A new form and logo')
    await say(page, 'Thanks')
    const changes = page.getByRole('dialog', { name: 'Changes' })
    // The keys open nothing until the window has heard what the task changed.
    await expect
      .poll(async () => {
        await page.keyboard.press('ControlOrMeta+d')
        await page.still()
        return changes.isVisible()
      })
      .toBe(true)
    await changes.getByRole('button', { name: /form\.pdf/ }).click()
    // Found again as it changes: each version of it may be drawn afresh.
    const says = async (words: string) => (await files.shownIn(changes, 'form.pdf')).getByText(words).count()
    await expect.poll(() => says('The new form')).toBeGreaterThan(0)
    await changes.getByRole('radio', { name: 'Before' }).click()
    await expect.poll(() => says('The old form')).toBeGreaterThan(0)
    // What reads them couldn't reach a server if it tried: the page's policy holds in a worker it starts.
    const tried = await (
      await files.shownIn(changes, 'form.pdf')
    ).evaluate(
      (_, to) =>
        new Promise((resolve) => {
          const script = `fetch(${JSON.stringify(to)}, { mode: 'no-cors' }).then(() => postMessage('reached'), () => postMessage('refused'))`
          const worker = new Worker(URL.createObjectURL(new Blob([script], { type: 'text/javascript' })))
          worker.addEventListener('message', (event) => resolve(event.data))
        }),
      `${url}/worker`,
    )
    expect(tried).toBe('refused')

    await changes.getByRole('button', { name: /logo\.svg/ }).click()
    await expect(changes.getByRole('img', { name: 'logo.svg' })).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/viewer-changes.png' })

    expect(asked).toEqual([])
  } finally {
    await files.close()
    await app.close()
    server.close()
  }
})

test('a file beside a thread is found in by its key, and opens in its own app where it can’t be shown', async () => {
  // Another system's opener isn't a program a spec can stand in for: it would open the file here.
  test.skip(process.platform !== 'linux', 'What opens a file in its app is found on the path on Linux alone')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const [bin, asked] = [join(home, 'bin'), join(home, 'asked')]
  mkdirSync(bin)
  writeFileSync(asked, '')
  writeFileSync(join(bin, 'xdg-open'), `#!/bin/sh\nprintf '%s\\n' "$1" >> '${asked}'\n`, { mode: 0o755 })
  const repo = repository(home)
  const { app, files } = await launchWithFiles(home, { PATH: `${bin}:${process.env.PATH ?? ''}` })
  const { window: page } = app
  await app.catchOutside()
  /** What the system was asked to open since: by the program on the path, or the driver's own in front of it. */
  const outside: string[] = []
  const opened = async () => {
    outside.push(...(await app.outside()))
    return [...readFileSync(asked, 'utf8').split('\n'), ...outside]
  }
  try {
    await openFirstProject(app, repo)
    await page.setSize(1440, 900)
    await startTask(page, 'Write up the refunds')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
    const { path } = store.prepare('SELECT path FROM folders LIMIT 1').get() as { path: string }
    store.close()
    writeFileSync(join(path, 'broken.docx'), 'not a document')
    writeFileSync(join(path, 'gone.pdf'), pdf([{ lines: ['Soon gone'] }]))
    await say(page, 'points at broken.docx; gone.pdf')
    const card = (name: string) => page.getByRole('article', { name, exact: true })
    await expect(card('gone.pdf')).toBeVisible()

    // Damaged: its page says so.
    await card('broken.docx').getByRole('button', { name: 'View' }).click()
    const broken = await files.shownIn(page.getByRole('complementary', { name: 'broken.docx' }))
    await expect(broken.getByRole('button', { name: 'Try again' })).toBeVisible()
    const own = broken.locator('[class*="failed"]').getByRole('button', { name: 'Open in its app' })
    // Not there, the viewer is an older build than the app: `bun run viewer` in apps/native.
    await expect(own).toBeVisible()
    await own.click()
    await expect.poll(async () => (await opened()).join(' ')).toContain('broken.docx')

    // The find key is the file's as its panel opens and once its page is pressed, and nobody's from the composer.
    const fine = page.getByRole('complementary', { name: 'gone.pdf' })
    await card('gone.pdf').getByRole('button', { name: 'View' }).click()
    const read = await files.shownIn(fine)
    await expect(read.getByText('Soon gone')).toBeAttached()
    const find = read.getByRole('textbox', { name: 'Find in this file' })
    await page.keyboard.press('ControlOrMeta+f')
    await expect(find).toBeVisible()
    await find.press('Escape')
    await expect(find).toHaveCount(0)
    const box = (await fine.boundingBox())!
    await page.mouse.click(box.x + 60, box.y + box.height - 60)
    await page.keyboard.press('ControlOrMeta+f')
    await expect(find).toBeVisible()
    await find.press('Escape')
    await expect(find).toHaveCount(0)
    await page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ }).click()
    await page.keyboard.press('ControlOrMeta+f')
    await page.still()
    await expect(find).toHaveCount(0)
    await fine.getByRole('button', { name: 'Close the panel' }).click()

    // Not there to be read: the window says so, and offers the same.
    rmSync(join(path, 'gone.pdf'))
    await card('gone.pdf').getByRole('button', { name: 'View' }).click()
    const panel = page.getByRole('complementary', { name: 'gone.pdf' })
    await expect(panel.getByRole('button', { name: 'Try again' })).toBeVisible()
    await expect(panel.getByRole('button', { name: 'Open in its app' })).toHaveCount(2)
  } finally {
    await files.close()
    await app.close()
  }
})
