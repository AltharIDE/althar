import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { fileHolds } from '@althar/provider-adapters/testing'
import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { type App, expect, launch, type Loc, type Win } from './driver/driver'
import { openFirstProject, say } from './driver/flows'
import { placeOf, watchWords } from './driver/hooks'
import { heldAgent } from './firstWordAgent'


/** An article's place and size: not null where a re-render moves it between the read and the shot. */
const boxOf = async (article: Loc) => {
  const box = await article.boundingBox()
  if (box === null) throw new Error('Nothing to shoot')
  return box
}

/** The person's last message and what follows it, at 1×. */
const shoot = async (page: Win, thread: Loc, name: string) => {
  const from = await boxOf(thread.getByRole('article', { name: /^You/ }).last())
  const to = await boxOf(thread.getByRole('article').last())
  const x = Math.min(from.x, to.x) - 20
  const right = Math.max(from.x + from.width, to.x + to.width) + 20
  const clip = { x, y: from.y - 16, width: right - x, height: to.y + to.height + 20 - (from.y - 16) }
  await page.screenshot({ path: `test-results/first-word-${name}.png`, clip, animations: 'disabled' })
}

/* The place is read to the pixel, and layout may round an element either way between two reads: a pixel apart is still
 * the place it stood in, where Thinking's own place is taken by what comes next. */
const samePlace = (now: { readonly name: number; readonly first: number }, before: { readonly name: number; readonly first: number }) =>
  Math.abs(now.name - before.name) <= 1 && Math.abs(now.first - before.first) <= 1

/** What the agent is thinking where its reply will start. */
const thinkingIn = (thread: Loc) => thread.getByRole('status').filter({ hasText: 'Thinking' })

/** The words the fake agent answers with, after its wait. */
const ANSWER = 'Looked into it: the payment call has no retry'

/**
 * Sends, and follows the reply from its first sign to the first thing it
 * shows, which must take its place: its words, or a thought or a call ahead
 * of them, under the name that stood there, starting where Thinking did.
 */
const handedOff = async (
  app: App,
  region: 'Conversation' | 'Thread',
  words: string,
  name: string,
  gates: ReturnType<typeof fileHolds>,
  first: 'words' | 'other' = 'words',
) => {
  const marker = /\[(?:answers|thinks|reads)-after:\d+s\]/.exec(words)?.[0]
  if (marker === undefined) throw new Error('No answer marker to hold')
  gates.close(marker)
  const page = app.window
  const thread = page.getByRole('region', { name: region })
  const queuedSeen = await watchWords(app, 'Queued')
  await say(page, words)
  const thinking = thinkingIn(thread)
  await expect(thinking).toBeVisible()
  // Its beat, then its fade.
  await page.still()
  await shoot(page, thread, `${name}-thinking`)
  // How long, once that's worth saying.
  await expect(thinking).toContainText(/Thinking\s*(?:[3-9]|\d{2,})s/)
  await shoot(page, thread, `${name}-counted`)
  const before = await placeOf(app, region)
  console.log(`TRIAL ${name} before the answer: ${JSON.stringify(await queuedSeen())}`)
  gates.open(marker)
  await expect(thinking).toHaveCount(0)
  // The name stays where it stood, and what it shows first starts where Thinking was: its words, or a thought or a call.
  expect(samePlace(await placeOf(app, region), before)).toBe(true)
  if (first === 'words') await expect(thread.getByRole('article').last()).toContainText(ANSWER)
  await page.still()
  await shoot(page, thread, `${name}-${first === 'words' ? 'words' : 'first'}`)
  const atWords = await queuedSeen()
  await expect.poll(() => thread.getAttribute('aria-busy')).toBeNull()
  return atWords
}

const opened = async (env: Record<string, string> = {}) => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const held = heldAgent(home)
  const app = await launch(home, { ...held.env, ...env })
  await openFirstProject(app, repository(projects))
  return { app, page: app.window, home, gates: held.gates }
}


for (let n = 0; n < 36; n++)
  test(`the words said after a turn ends, ${n}`, async () => {
    test.setTimeout(240_000)
    const { app, gates } = await opened()
    try {
      const all = [
        await handedOff(app, 'Conversation', 'Why is checkout slow? [answers-after:6s]', 'coordinator', gates),
        await handedOff(app, 'Conversation', 'What does it do on a timeout? [thinks-after:4s]', 'coordinator-thought', gates, 'other'),
      ]
      for (const [at, seen] of all.entries())
        console.log(
          ['TRIAL', `try ${n}, message ${at}: ${seen.filter((line) => line === 'Queued').length} frames`, ...seen.filter((line) => line !== 'Queued')].join('\nTRIAL '),
        )
    } finally {
      await app.close()
    }
  })
