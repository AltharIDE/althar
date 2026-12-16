import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { docx, ipynb, pdf, pptx, svg, wav, xlsx } from '@althar/documents/testing'
import { expect, test } from '@playwright/test'

import { author, repository } from '../tests/repository'
import { launch, openFirstProject, say, sizeWindow, startTask, still, toConversation } from './support'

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
  const { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, repo)
    await sizeWindow(electronApp, page, 1440, 900)
    await startTask(page, 'Write up the refunds')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
    const { path } = store.prepare('SELECT path FROM workspaces LIMIT 1').get() as { path: string }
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
      'broken.docx': 'not a document',
    }
    for (const [name, bytes] of Object.entries(made)) writeFileSync(join(path, name), bytes)

    const panel = (name: string) => page.getByRole('complementary', { name })
    const view = async (name: string) => {
      const card = page.getByRole('article', { name, exact: true })
      await card.getByRole('button', { name: 'View' }).click()
      await expect(panel(name)).toBeVisible()
      return panel(name)
    }
    await say(page, `points at ${Object.keys(made).join('; ')}`)

    // A PDF: its picture and its words over it, found, followed and gone through.
    const report = await view('report.pdf')
    await expect(report.locator('canvas').first()).toBeVisible()
    await expect(report.getByText('Refund report')).toBeAttached()
    await report.getByRole('button', { name: 'Find', exact: true }).click()
    await report.getByRole('textbox', { name: 'Find in this file' }).fill('refund')
    await expect(report.getByText('1 of 2', { exact: true })).toBeVisible()
    await page.keyboard.press('Enter')
    await expect(report.getByText('2 of 2', { exact: true })).toBeVisible()
    await page.keyboard.press('Escape')
    await report.getByRole('textbox', { name: 'Page' }).fill('1')
    await page.keyboard.press('Enter')
    await expect(report.getByRole('textbox', { name: 'Page' })).toHaveValue('1')
    await report.locator('a[data-area]').first().click()
    await expect(report.getByRole('textbox', { name: 'Page' })).toHaveValue('2')
    await still(page)
    await page.screenshot({ path: 'test-results/viewer-pdf.png' })

    const locked = await view('locked.pdf')
    await locked.getByLabel('Password').fill('open')
    await page.keyboard.press('Enter')
    await expect(locked.getByText('That isn’t its password.')).toBeVisible()
    await locked.getByLabel('Password').fill('sesame')
    await page.keyboard.press('Enter')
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

    const drawing = await view('outside.svg')
    await expect(drawing.getByRole('img', { name: 'outside.svg' })).toBeVisible()
    await expect(drawing.getByText('200 × 100')).toBeVisible()

    const chime = await view('chime.wav')
    const sound = chime.locator('audio')
    await expect.poll(() => sound.evaluate((one: HTMLAudioElement) => one.duration)).toBeGreaterThan(0)
    await sound.evaluate((one: HTMLAudioElement) => one.play())
    await expect.poll(() => sound.evaluate((one: HTMLAudioElement) => one.currentTime)).toBeGreaterThan(0)

    const broken = await view('broken.docx')
    await expect(broken.getByRole('button', { name: 'Try again' })).toBeVisible()

    // Published as an artifact, it opens beside the conversation in the same viewer.
    await say(page, 'Publish the form. [lead:canvas-file form.pdf]')
    await expect(page.getByRole('complementary').locator('canvas').first()).toBeVisible()
    await expect(page.getByRole('complementary').getByText('The old form')).toBeAttached()

    // Sent with a message, it opens from its chip.
    const form = page.locator('form').filter({ has: page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ }) })
    const brief = join(home, 'brief.pdf')
    writeFileSync(brief, pdf([{ lines: ['The brief'] }]))
    const mark = join(home, 'mark.svg')
    writeFileSync(mark, svg('#2f7d4f'))
    await form.locator('input[type="file"]').setInputFiles([brief, mark])
    await expect(page.getByRole('list', { name: '2 attachments to send' })).toBeVisible()
    await say(page, 'What does this say?')
    await page.getByRole('button', { name: 'Open brief.pdf' }).click()
    await expect(panel('brief.pdf').getByText('The brief')).toBeAttached()
    // Its address says what it is, or the browser wouldn't draw it.
    await page.getByRole('button', { name: 'Open mark.svg' }).click()
    const drawn = panel('mark.svg').getByRole('img', { name: 'mark.svg' })
    await expect.poll(() => drawn.evaluate((one: HTMLImageElement) => one.naturalWidth)).toBeGreaterThan(0)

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
        await still(page)
        return changes.isVisible()
      })
      .toBe(true)
    await changes.getByRole('button', { name: /form\.pdf/ }).click()
    await expect(changes.getByText('The new form')).toBeAttached()
    await changes.getByRole('radio', { name: 'Before' }).click()
    await expect(changes.getByText('The old form')).toBeAttached()
    await changes.getByRole('button', { name: /logo\.svg/ }).click()
    await expect(changes.getByRole('img', { name: 'logo.svg' })).toBeVisible()
    await still(page)
    await page.screenshot({ path: 'test-results/viewer-changes.png' })

    // What reads them couldn't reach a server if it tried: the page's policy holds in a worker it starts.
    const tried = await page.evaluate(
      (to) =>
        new Promise((resolve) => {
          const script = `fetch(${JSON.stringify(to)}, { mode: 'no-cors' }).then(() => postMessage('reached'), () => postMessage('refused'))`
          const worker = new Worker(URL.createObjectURL(new Blob([script], { type: 'text/javascript' })))
          worker.addEventListener('message', (event) => resolve(event.data))
        }),
      `${url}/worker`,
    )
    expect(tried).toBe('refused')
    expect(asked).toEqual([])
  } finally {
    await electronApp.close()
    server.close()
  }
})
