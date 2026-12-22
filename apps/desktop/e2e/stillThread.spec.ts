import { execFileSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, shown, startTask } from './driver/flows'
import { stillWatch } from './driver/stillWatch'

/*
 * A still thread stays still: with nothing said, nothing streamed and nothing
 * scrolled, nothing in the coordinator's conversation starts an animation and
 * nothing in view moves, for a whole minute, in a window as the person keeps
 * it: a dev server running, so the thread's clocks tick each second, and a
 * task's card above the view that changes and grows as its task finishes
 * halfway through. Every animation started in the thread is heard (Web
 * Animations, CSS animations and transitions), and where each block in view
 * stands is read each frame. Each of the person's messages is an item the
 * window moves (ListMotion), and the thread followed its bottom only after
 * that read where each stood: a card above that grew read as every message
 * under it moving, and each jumped and slid back (VirtualBlocks keeps what is
 * in view in place within the commit now).
 */

/** A dev server on a free port that says where it answers, as Vite does. */
const SERVER = `require('node:http').createServer((_, res) => res.end('kestrel')).listen(0, function () {
  console.log('  Local:   http://localhost:' + this.address().port + '/')
})
`

const WATCH = Number.parseInt(process.env.ALTHAR_STILL_FOR ?? '', 10) || 60_000

test('a still coordinator thread stays still for a minute', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  // A dev server to run, as the person runs theirs: while it runs, the thread's clocks tick each second.
  writeFileSync(join(repo, 'package.json'), JSON.stringify({ name: 'kestrel', private: true, scripts: { dev: 'node serve.js' } }, null, 2))
  writeFileSync(join(repo, 'serve.js'), SERVER)
  const env = {
    ...process.env,
    GIT_AUTHOR_NAME: 'Test',
    GIT_AUTHOR_EMAIL: 't@althar.test',
    GIT_COMMITTER_NAME: 'Test',
    GIT_COMMITTER_EMAIL: 't@althar.test',
  }
  execFileSync('git', ['add', '.'], { cwd: repo, env })
  execFileSync('git', ['commit', '-q', '-m', 'Serve'], { cwd: repo, env })
  // The lead of a task above the messages in view works until the spec lets it finish, halfway through the minute.
  const done = join(home, 'lead-done')
  const app = await launch(home, { ALTHAR_FAKE_AGENT_HELD: JSON.stringify({ '[lead:slowly]': done }) })
  const page = app.window
  try {
    await page.setSize(1280, 900)
    await openFirstProject(app, repo)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    // A thread with some of everything: the person's words, replies, a plan and a task under way.
    await page.getByRole('button', { name: 'Run', exact: true }).click()
    await page.getByRole('dialog', { name: 'What it runs' }).getByRole('button', { name: 'Run npm run dev' }).click()
    await page.keyboard.press('Escape')
    await expect(page.getByRole('article', { name: 'Run of main' }).getByRole('button', { name: /^Open localhost:\d+$/ })).toBeVisible()
    for (let i = 1; i <= 8; i++) {
      await say(page, `Question number ${i} about the project?`)
      await expect(shown(page, `Question number ${i} about the project?`).first()).toBeVisible()
    }
    await startTask(page, 'Tidy the readme')
    await startTask(page, 'Keep working on the docs', '[lead:slowly] [lead:finish]')
    for (let i = 9; i <= 12; i++) {
      await say(page, `Question number ${i} about the project?`)
      await expect(shown(page, `Question number ${i} about the project?`).first()).toBeVisible()
    }
    const lastReply = page.getByRole('article', { name: 'Coordinator' }).filter({ hasText: 'Question number 12' }).last()
    await expect(lastReply).toBeVisible()
    await expect(page.getByRole('region', { name: 'Conversation' })).not.toHaveAttribute('aria-busy', 'true')
    const watch = stillWatch(app)
    // Settled: the replies are in, the first task has finished, and nothing is still moving in.
    await watch.reveal('tidy-the-readme')
    await expect(watch.card('tidy-the-readme')).toContainText('Did the task.')
    await page.still()
    await watch.growFinishedCards()
    await page.still()
    await watch.atWork('keep-working-on-the-docs')
    // Above the view, while what is in view is the person's last questions and their answers.
    await watch.scrollToEnd('Question number 12')
    await expect.poll(() => watch.above('keep-working-on-the-docs')).toBe(true)
    await page.still()
    await watch.listen('keep-working-on-the-docs')
    await watch.watchFor(WATCH / 3)
    writeFileSync(done, '')
    await watch.finished('keep-working-on-the-docs')
    await watch.watchFor((2 * WATCH) / 3)
    expect(await watch.heard()).toEqual({ animations: [], moves: [] })
  } finally {
    await app.close()
  }
})
