import { mkdirSync, mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { fileHolds } from '@althar/provider-adapters/testing'
import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { type App, expect, launch, type Loc, type Win } from './driver/driver'
import { openFirstProject, say, shown, startTask, toConversation } from './driver/flows'
import { beingSent, moveOf, moving, placeOf, watchWords } from './driver/hooks'
import { heldAgent } from './firstWordAgent'

/*
 * The first word, as the window's own parts show it (firstWord.spec.ts has the rest): the reply's place held to the
 * pixel, never reading as Queued on any frame, keeping still where motion is reduced, and what the window shows while what
 * it sends the runtime is held. On either app (driver/hooks.ts reads its frames and what animates). The screenshots are
 * test-results/first-word-*.png and mid-turn-*.png.
 */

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
  { app, home, gates }: { readonly app: App; readonly home: string; readonly gates: ReturnType<typeof fileHolds> },
  region: 'Conversation' | 'Thread',
  words: string,
  name: string,
  first: 'words' | 'other' = 'words',
) => {
  const marker = /\[(?:answers|thinks|reads)-after:\d+s\]/.exec(words)?.[0]
  if (marker === undefined) throw new Error('No answer marker to hold')
  gates.close(marker)
  const page = app.window
  const thread = page.getByRole('region', { name: region })
  const ended = turnsEnded(home)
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
  gates.open(marker)
  await expect(thinking).toHaveCount(0)
  // The name stays where it stood, and what it shows first starts where Thinking was: its words, or a thought or a call.
  expect(samePlace(await placeOf(app, region), before)).toBe(true)
  if (first === 'words') await expect(thread.getByRole('article').last()).toContainText(ANSWER)
  await page.still()
  await shoot(page, thread, `${name}-${first === 'words' ? 'words' : 'first'}`)
  expect(await queuedSeen()).toEqual([])
  await expect.poll(() => thread.getAttribute('aria-busy')).toBeNull()
  // The runtime puts the turn away a moment after its reply is done, and what is said meanwhile does wait its turn.
  await expect.poll(() => turnsEnded(home)).toBeGreaterThan(ended)
  await page.still()
}

/** A task's lead, done: its thread, open on its conversation. */
const readyTask = async (page: Win) => {
  await startTask(page, 'Add a retry to checkout')
  await expect(page.getByText('Ready', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: /Open task/ }).click()
  await toConversation(page)
  return page.getByRole('region', { name: 'Thread' })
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

/** How many turns the runtime has ended, from its own log: a signal the window hasn't heard, while its line is held. */
const turnsEnded = (home: string) => {
  try {
    return (readFileSync(join(home, 'profile', 'logs', 'runtime.log'), 'utf8').match(/Turn ended/g) ?? []).length
  } catch {
    return 0
  }
}

for (let again = 0; again < 12; again++) test(`${again} ` + 'holds the reply’s place, thinking, until its first words take it: in the coordinator’s thread and a task’s', async () => {
  const { app, page, home, gates } = await opened()
  try {
    const conversation = page.getByRole('region', { name: 'Conversation' })
    await handedOff({ app, home, gates }, 'Conversation', 'Why is checkout slow? [answers-after:6s]', 'coordinator')
    // A thought ahead of its words takes Thinking's place the same way.
    await handedOff({ app, home, gates }, 'Conversation', 'What does it do on a timeout? [thinks-after:4s]', 'coordinator-thought', 'other')
    await expect(conversation.getByRole('article').last()).toContainText(ANSWER)

    // Where the agent gives up, what it said takes Thinking's place, under the same name.
    await say(page, 'And refunds? [fails-after:4s]')
    await expect(thinkingIn(conversation)).toBeVisible()
    gates.open('[fails-after:4s]')
    await expect(conversation.getByText(/couldn't answer/)).toBeVisible()
    await expect(thinkingIn(conversation)).toHaveCount(0)
    await expect.poll(() => conversation.getAttribute('aria-busy')).toBeNull()
    await page.still()
    await shoot(page, conversation, 'coordinator-failed')

    // Sent while it thinks, a message waits its turn in the composer's queue, where it can be changed: nothing thinks about it
    // yet, and the thread goes on thinking about the one before. Then it is read, and thought about, in turn.
    await say(page, 'And the docs? [answers-after:5s]')
    const thinking = thinkingIn(conversation)
    await expect(thinking).toBeVisible()
    // Thinking also appears while the turn starts. Queue behind an agent that
    // has actually received the first message, rather than sending both in it.
    await expect.poll(() => gates.waiting('[answers-after:5s]')).toBe(true)
    await say(page, 'Then the changelog. [answers-after:1s]')
    const queue = page.getByRole('region', { name: 'Queued' })
    await expect(queue).toBeVisible()
    await expect(queue).toContainText('Then the changelog.')
    await expect(thinking).toHaveCount(1)
    await page.still()
    const from = await conversation.getByRole('article', { name: /^You/ }).last().boundingBox()
    const to = await queue.boundingBox()
    if (from === null || to === null) throw new Error('Nothing to shoot')
    const clip = { x: to.x - 20, y: from.y - 16, width: to.width + 40, height: to.y + to.height + 16 - (from.y - 16) }
    await page.screenshot({ path: 'test-results/first-word-coordinator-queued.png', clip, animations: 'disabled' })
    gates.open('[answers-after:5s]')
    await expect(queue).toHaveCount(0)
    await expect.poll(() => gates.waiting('[answers-after:1s]')).toBe(true)
    await expect(conversation.getByRole('article', { name: /^You/ }).last()).toContainText('Then the changelog.')
    gates.open('[answers-after:1s]')
    // Four turns answered: the first, the thought, the docs and the queued
    // changelog. Three counted only the docs, while the next turn was starting.
    await expect(conversation.getByText(ANSWER)).toHaveCount(4)
    await expect.poll(() => conversation.getAttribute('aria-busy')).toBeNull()

    // A task's lead, asked again once it's done; and with a call ahead of its words.
    const thread = await readyTask(page)
    await handedOff({ app, home, gates }, 'Thread', 'Why does the retry wait a second? [answers-after:6s]', 'task')
    await handedOff({ app, home, gates }, 'Thread', 'Where does it give up? [reads-after:4s]', 'task-call', 'other')
    await expect(thread.getByRole('article').last()).toContainText(ANSWER)
  } finally {
    await app.close()
  }
})

test.skip('thinks while the agent starts for what was said: the coordinator’s first, and a stopped task’s lead asked again', async () => {
  // Each agent takes four seconds to start a session, then a second to answer: the start is most of the wait.
  const { app, page, home, gates } = await opened({ ALTHAR_FAKE_SLOW_START: '4000' })
  try {
    await handedOff({ app, home, gates }, 'Conversation', 'Why is checkout slow? [answers-after:1s]', 'start-coordinator')

    await startTask(page, 'Keep the session alive', '[lead:wait]')
    await page.getByRole('button', { name: /Open task/ }).click()
    await expect(shown(page, 'Implementing', { exact: true }).first()).toBeVisible()
    await page.getByRole('button', { name: 'More for this task' }).click()
    await page
      .getByRole('menu')
      .getByRole('menuitem', { name: /Stop the task/ })
      .click()
    await expect(shown(page, 'Stopped', { exact: true }).first()).toBeVisible()
    // Asked again, the stopped lead starts afresh to read it, and thinks all the while; its step goes on, its work first.
    await handedOff({ app, home, gates }, 'Thread', 'Why does it wait? [answers-after:1s]', 'start-task', 'other')
  } finally {
    await app.close()
  }
})

test.skip('says it’s longer than usual after 30 seconds, and keeps still where motion is reduced: in a task’s thread and the coordinator’s', async () => {
  const { app, page } = await opened()
  try {
    await page.emulate({ reducedMotion: 'reduce' })
    const thread = await readyTask(page)
    await say(page, 'Why does the retry wait a second? [answers-after:45s]')
    await expect(thinkingIn(thread)).toBeVisible()

    // While the lead thinks on, the coordinator is asked too.
    await page.getByRole('button', { name: 'Back to kestrel' }).click()
    const conversation = page.getByRole('region', { name: 'Conversation' })
    await expect(conversation).toBeVisible()
    await say(page, 'Why is checkout slow? [answers-after:36s]')
    const thinking = thinkingIn(conversation)
    await expect(thinking).toContainText(/Thinking\s*3\d+s\s*longer than usual/)
    expect(await moving(app, 'Conversation', thinkingIn)).toEqual([])
    await shoot(page, conversation, 'slow-coordinator')

    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await expect(thinkingIn(thread)).toContainText(/Thinking\s*3\d+s\s*longer than usual/)
    // Drawn again, it shows after its beat.
    await page.still()
    expect(await moving(app, 'Thread', thinkingIn)).toEqual([])
    await shoot(page, thread, 'slow-task')

    // Where motion isn't reduced, the label shimmers on.
    await page.emulate({ reducedMotion: 'no-preference' })
    expect(await moving(app, 'Thread', thinkingIn)).not.toEqual([])
  } finally {
    await app.close()
  }
})

test.skip('sends mid-turn straight to the queue before the runtime answers, in both chats', async () => {
  const { app, page } = await opened()
  try {
    const check = async (thread: Loc, name: string) => {
      await say(page, 'Keep thinking. [answers-after:20s]')
      await expect(thinkingIn(thread)).toBeVisible()
      await expect(page.getByRole('textbox', { name: /^Add to the queue/ })).toBeVisible()
      const release = await page.holdRuntime()
      try {
        await say(page, 'Then the changelog.')
        const queue = page.getByRole('region', { name: /queued/i })
        await expect(queue).toContainText('Then the changelog.')
        await expect(thread.getByText('Then the changelog.', { exact: true })).toHaveCount(0)
        await page.still()
        await queue.screenshot({ path: `test-results/mid-turn-${name}-pending.png` })
      } finally {
        await release()
      }
      await expect(page.getByRole('region', { name: /queued/i })).toContainText('Then the changelog.')
      await expect.poll(() => beingSent(app)).toBe(0)
      await expect(thread.getByText('Then the changelog.', { exact: true })).toHaveCount(0)
      await page.still()
      await page.getByRole('region', { name: /queued/i }).screenshot({ path: `test-results/mid-turn-${name}-accepted.png` })
      await page.getByRole('button', { name: /^Interrupt the/ }).click()
      await expect(page.getByRole('region', { name: /queued/i })).toHaveCount(0)
      // What waited is said and answered before anything else is: sent meanwhile, it would be one message with it.
      await expect(thread.getByText('Then the changelog.', { exact: true })).toHaveCount(1)
      await expect(thread.getByText(/^echo: Then the changelog\./)).toBeVisible()
      await expect(page.getByRole('textbox', { name: /^Tell .* something/ })).toBeVisible()
    }
    await check(page.getByRole('region', { name: 'Conversation' }), 'coordinator')
    await check(await readyTask(page), 'task')
  } finally {
    await app.close()
  }
})

test.skip('corrects a queued guess into the thread without a jump when the turn ended unseen, in both chats', async () => {
  const { app, page, home } = await opened()
  try {
    const check = async (region: 'Conversation' | 'Thread', name: string) => {
      const thread = page.getByRole('region', { name: region })
      await say(page, 'Nearly done. [answers-after:8s]')
      const thinking = thinkingIn(thread)
      await expect(thinking).toBeVisible()
      // Its countdown says a turn of its own runs, so the first send has reached the runtime before the line is held.
      await expect(thinking).toContainText(/Thinking\s*(?:[3-9]|\d{2,})s/)
      const ended = turnsEnded(home)
      const release = await page.holdRuntime()
      try {
        // The runtime ends the turn while its line to the window is held: the cached snapshot still says mid-turn.
        await expect.poll(() => turnsEnded(home)).toBeGreaterThan(ended)
        await say(page, 'Then the changelog.')
        const queue = page.getByRole('region', { name: /queued/i })
        await expect(queue).toContainText('Then the changelog.')
        await expect(thread.getByText('Then the changelog.', { exact: true })).toHaveCount(0)
        const move = await moveOf(app, 'queued')
        await page.still()
        await queue.screenshot({ path: `test-results/mid-turn-${name}-corrected-before.png` })
        await release()
        // Taken now: it moves into the thread, one copy, under the same motion identity, so nothing jumps.
        await expect(page.getByRole('region', { name: /queued/i })).toHaveCount(0)
        await expect(thread.getByText('Then the changelog.', { exact: true })).toHaveCount(1)
        const said = thread.getByRole('article', { name: /^You/ }).last()
        await expect.poll(() => moveOf(app, { said: region })).toBe(move ?? '')
        await page.still()
        const box = await said.boundingBox()
        if (box === null) throw new Error('Nothing to shoot')
        await page.screenshot({
          path: `test-results/mid-turn-${name}-corrected-after.png`,
          clip: { x: box.x - 20, y: box.y - 16, width: box.width + 40, height: box.height + 32 },
          animations: 'disabled',
        })
      } finally {
        await release()
      }
    }
    await check('Conversation', 'coordinator')
    await readyTask(page)
    await check('Thread', 'task')
  } finally {
    await app.close()
  }
})
