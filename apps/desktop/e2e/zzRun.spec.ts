import { execFileSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'

// A real process, advanced by the spec rather than by a timer: every batch
// arrives after the preceding one has reached the console through polling.
const SERVER = `let line = 0
require('node:http').createServer((req, res) => {
  const count = Number(new URL(req.url, 'http://localhost').searchParams.get('count') || 0)
  for (let i = 0; i < count; i++) console.log('line ' + String(++line).padStart(4, '0') + ' ' + 'x'.repeat(117))
  res.end(String(line))
}).listen(0, function () {
  console.log('Local: http://localhost:' + this.address().port + '/')
})
process.once('SIGTERM', () => process.stdout.write('FINAL shutdown\\n', () => process.exit(0)))
`

for (let again = 0; again < 10; again++) test(`${again} ` + 'a real run crosses its output tail limit over several polls, follows, holds the reader’s place and reads its shutdown', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  writeFileSync(join(repo, 'package.json'), JSON.stringify({ name: 'kestrel', private: true, scripts: { dev: 'node serve.cjs' } }))
  writeFileSync(join(repo, 'serve.cjs'), SERVER)
  // npm says there is a newer one as it ends, now and then, which would push a line off the tail's head.
  writeFileSync(join(repo, '.npmrc'), 'update-notifier=false\n')
  const env = {
    ...process.env,
    GIT_AUTHOR_NAME: 'Test',
    GIT_AUTHOR_EMAIL: 't@althar.test',
    GIT_COMMITTER_NAME: 'Test',
    GIT_COMMITTER_EMAIL: 't@althar.test',
  }
  execFileSync('git', ['add', '.'], { cwd: repo, env })
  execFileSync('git', ['commit', '-q', '-m', 'Serve output in batches'], { cwd: repo, env })
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1440, 1000)
    await openFirstProject(app, repo)
    await page.getByRole('button', { name: 'Run', exact: true }).click()
    await page.getByRole('dialog', { name: 'What it runs' }).getByRole('button', { name: 'Run npm run dev' }).click()
    await page.keyboard.press('Escape')
    const card = page.getByRole('article', { name: 'Run of main' })
    const open = card.getByRole('button', { name: /^Open localhost:\d+$/ })
    await expect(open).toBeVisible()
    const address = (await open.getAttribute('aria-label'))?.replace('Open ', '') ?? ''
    await card.getByRole('button', { name: 'Output' }).click()
    const output = page.getByRole('dialog', { name: 'Output of npm run dev' })
    await expect(output).toContainText(`http://${address}/`)
    const latest = output.getByRole('button', { name: 'Latest' })
    /** Its lines as they are read: a long one is set over several, so spaces and breaks are left out. */
    const read = (text: string) => text.replaceAll(/\s/g, '').match(/line\d{4}x+|FINALshutdown/g) ?? []
    const printed = async () => read((await output.textContent()) ?? '')
    /** How far the end of what it printed stands over the console's foot, once it follows. */
    const foot = async (last: string) => {
      const [box, line] = [await output.boundingBox(), await output.getByText(last).last().boundingBox()]
      return box === null || line === null ? Number.NaN : box.y + box.height - (line.y + line.height)
    }
    const line = (i: number) => `line ${String(i).padStart(4, '0')} ${'x'.repeat(117)}\n`
    let all = ''
    let count = 0
    const tail = () => all.slice(-16_384).split('\n').slice(1).join('\n')
    const batch = async (n: number) => {
      await fetch(`http://${address}/?count=${n}`)
      all += Array.from({ length: n }, (_, i) => line(count + i + 1)).join('')
      count += n
      await expect.poll(printed).toEqual(read(tail()))
    }
    await batch(160) // 20 KB: the address and earliest lines are already gone.
    await expect(latest).toHaveCount(0)
    await page.still()
    const rests = await foot(line(count).slice(0, 9))
    /** It follows: its last line stands as far over the console's foot as it first did, and there is no way down to offer. */
    const follows = async () => {
      await expect.poll(async () => Math.abs((await foot(line(count).slice(0, 9))) - rests)).toBeLessThanOrEqual(1)
      await expect(latest).toHaveCount(0)
    }
    await batch(8)
    await follows()
    await page.still()
    await output.screenshot({ path: 'test-results/run-output-following.png' })

    // Keep a retained line at the same place while the head of the tail rolls off.
    await output.hover()
    await page.mouse.wheel(0, -600)
    await expect(latest).toBeVisible()
    await page.still()
    const middle = await output.boundingBox()
    if (middle === null) throw new Error('The console is not laid out')
    // The last of its lines that starts in the console's upper half, as the reader has it.
    let anchor = { text: '', y: Number.POSITIVE_INFINITY }
    for (let i = count; anchor.y > middle.y + middle.height / 2; i--) {
      const text = line(i).slice(0, 9)
      const found = output.getByText(text)
      // One scrolled past the console's foot may not be there to ask.
      const box = await found.boxNow()
      if (i < 1) throw new Error('None of its lines shows')
      if (box === null) continue
      anchor = { text, y: box.y }
    }
    await batch(8)
    await expect
      .poll(async () => Math.abs(((await output.getByText(anchor.text).boundingBox())?.y ?? Number.NaN) - anchor.y))
      .toBeLessThanOrEqual(1)
    await expect(latest).toBeVisible()
    await page.still()
    await output.screenshot({ path: 'test-results/run-output-scrolled.png' })
    await latest.click()
    await follows()
    await batch(8)
    await follows()

    // Stop from the real card. Pressing outside the popover closes it; opening
    // the stopped card's console must retain the SIGTERM handler's last line.
    await page.keyboard.press('Escape')
    await card.getByRole('button', { name: 'Stop npm run dev' }).click()
    await expect(card).toContainText('Stopped')
    await card.getByRole('button', { name: 'Output' }).click()
    // Windows ends a program without a word it could answer: what it had printed stays, and there is no last line.
    const final = process.platform === 'win32' ? line(count).slice(0, 9) : 'FINAL shutdown'
    if (process.platform !== 'win32') all += `${final}\n`
    await new Promise((r) => setTimeout(r, 3000))
    console.log('END ' + JSON.stringify(((await output.textContent()) ?? '').replaceAll(/x{20,}/g, 'x').slice(-700)))
    await expect.poll(printed).toEqual(read(tail()))
    // Its end still shows, nearer the foot: nothing is being written under it any more.
    await expect.poll(() => foot(final)).toBeGreaterThanOrEqual(0)
    expect(await foot(final)).toBeLessThanOrEqual(rests + 1)
    await expect(latest).toHaveCount(0)
    await page.still()
    await output.screenshot({ path: 'test-results/run-output-stopped.png' })
    writeFileSync(
      'test-results/run-output.json',
      JSON.stringify({ printedBytes: all.length, keptBytes: tail().length, batches: [160, 8, 8, 8], finalLine: final }),
    )
  } finally {
    await app.close()
  }
})
