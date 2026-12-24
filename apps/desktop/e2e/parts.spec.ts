import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Loc, type Win } from './driver/driver'
import { connectGitHub, openFirstProject, say, SHIP_ON_CARD, shown, showPanes, toConversation } from './driver/flows'

/*
 * Every part of a task changes either way, just by the person telling its lead (a task is a conversation plus parts; the
 * person's note of 12 November), in a real window with the fake agent and the fake GitHub. Each direction is driven only by
 * what the person writes in the task's composer: the fake lead does what it is told, `[lead:call <tool> <json>]`, as a lead
 * acts on the person's word, and nothing asks them again. A prototype becomes a change, its reviewer and pull request ending on
 * at once, and its visible Ship action reviews it and opens the pull request; a change with an open pull request steps back
 * into prototyping, its review off and its pull request left as it is, and on into a change again, which the same pull request
 * carries on; a chat becomes a change and a chat again; the review, the ending, the lead and where it works change. The
 * menu's Make it a change does the first in one press. Its shots are test-results/parts-*.png.
 */

const setup = async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const remote = join(home, 'api.git')
  execFileSync('git', ['init', '-q', '--bare', remote])
  execFileSync('git', ['remote', 'add', 'origin', 'https://github.test/kestrel/api.git'], { cwd: repo })
  const app = await launch(home, { ALTHAR_FAKE_REMOTE: remote })
  const page = app.window
  await page.setSize(1200, 800)
  await openFirstProject(app, repo)
  await connectGitHub(page)
  return { app, page }
}

/**
 * A task the coordinator plans and the person starts at once, opened on its conversation once it is done: its pull request
 * open, or, for one that ends with its branch, ready with its branch pushed.
 */
const planned = async (page: Win, words: string, ends: 'pull request' | 'branch') => {
  await say(page, words)
  await page.getByRole('button', { name: 'Start now' }).last().click()
  const title = words.split('.')[0] ?? ''
  const card = page.getByRole('article', { name: title })
  await expect(ends === 'pull request' ? card.getByText('PR #1') : card.getByText('Ready', { exact: true })).toBeVisible()
  await card.getByRole('button', { name: /Open task/ }).click()
  await toConversation(page)
  if (ends === 'branch') await expect(shown(page, /Pushed althar\//).first()).toBeVisible()
}

/** What the person tells the task's lead, from its composer. */
const tell = async (page: Win, words: string) => {
  const box = page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })
  await box.click()
  await box.fill(words)
  await box.press('Enter')
}

/** The marker the fake lead takes as the person's word to call a tool, with its arguments. */
const call = (tool: string, args: Record<string, unknown> = {}) =>
  `[lead:call ${tool} ${JSON.stringify({ ...args, why: 'the person asked' })}]`

/** The line the task's thread says a change of its parts in, as Althar writes it. */
const line = (page: Win, words: RegExp) => shown(page, words).first()

/** A line of the thread, at 1×, across the thread's column (as wide as its composer), with what stands above it. */
const shoot = async (page: Win, what: Loc, name: string) => {
  await page.mouse.move(1190, 300)
  await what.scrollIntoViewIfNeeded()
  const box = await what.boundingBox()
  const column = await page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ }).boundingBox()
  const x = Math.max(0, (column?.x ?? 200) - 40)
  await page.screenshot({
    path: `test-results/parts-${name}.png`,
    animations: 'disabled',
    clip: { x, y: Math.max(0, (box?.y ?? 400) - 220), width: Math.min(1200 - x, (column?.width ?? 700) + 80), height: 300 },
  })
}

test('a prototype becomes a change in one move on the person’s word, and Ship reviews it and opens its pull request', async () => {
  const { app, page } = await setup()
  try {
    // A prototype: no review, ending with its branch, pushed and nothing more.
    await planned(
      page,
      'Prototype the refunds page. [coordinator:plan-no-review] [coordinator:plan-branch] [coordinator:plan] [lead:finish] [lead:edit] [review:pass]',
      'branch',
    )
    await expect(page.getByText('PR #1')).toHaveCount(0)

    // "Yep, make it a real change": its lead does it at once, and says so in a line; nothing is asked of the person.
    await tell(
      page,
      `Yep, make it a real change with Codex reviewing at medium. ${call('change_part', {
        part: 'preset',
        preset: 'Change',
        review: { agent: 'codex', model: 'large', effort: 'medium' },
      })}`,
    )
    const made = line(page, /Its lead made it a Change: reviewer set to .+ \(effort medium\), ending in a draft pull request/)
    await expect(made).toBeVisible()
    // No Add / No thanks offer: the person said it already.
    await expect(page.getByRole('button', { name: 'No thanks' })).toHaveCount(0)
    await shoot(page, made, 'prototype-to-change')

    // The same Ship named by the lead is available in Outputs, and performs the configured review before opening the PR.
    await page
      .getByRole('radiogroup', { name: 'Face' })
      .getByRole('radio', { name: /Outputs/ })
      .click()
    const ship = page.getByRole('button', { name: SHIP_ON_CARD })
    await expect(ship).toBeVisible()
    await expect(page.getByRole('button', { name: 'Open a draft pull request', exact: true })).toHaveCount(0)
    await expect(page.getByRole('button', { name: /^Push to origin/ })).toHaveCount(0)
    await expect(page.getByRole('button', { name: 'Merge into main on this Mac', exact: true })).toHaveCount(0)
    await page.still()
    await ship.screenshot({ path: 'test-results/parts-ship-action.png' })
    await ship.click()
    await toConversation(page)
    const passed = page.getByRole('button', { name: /^Review.*Passed/ })
    await expect(passed).toBeVisible()
    await expect(page.getByText('PR #1').first()).toBeVisible()
    await expect(shown(page, /Opened draft pull request #1/).first()).toBeVisible()
    await shoot(page, shown(page, /Opened draft pull request #1/).first(), 'shipped')
  } finally {
    await app.close()
  }
})

test('a change with an open pull request steps back into prototyping and on into a change again, on one task, branch and pull request', async () => {
  const { app, page } = await setup()
  try {
    await planned(page, 'Rate-limit refunds per partner. [coordinator:plan] [lead:finish] [lead:edit] [review:pass]', 'pull request')
    const title = 'Rate-limit refunds per partner'
    const header = page.getByRole('banner', { name: title })
    const work = page.getByRole('region', { name: 'The project’s work' })
    const card = work.getByRole('article').filter({ has: page.getByRole('button', { name: title }) })
    const toBoard = async () => {
      await page.getByRole('button', { name: /^Back to / }).click()
      await showPanes(page, { conversation: false, board: true })
    }
    const toTask = async () => {
      await work.getByRole('button', { name: title }).click()
      await toConversation(page)
    }
    const shootCard = async (name: string) => {
      await expect(card).toBeVisible()
      await page.mouse.move(1190, 780)
      await card.screenshot({ path: `test-results/parts-card-${name}.png`, animations: 'disabled' })
    }

    // Its ending: from a draft to ready for review, the open draft marked ready; then another reviewer for what ships next.
    await tell(page, `Make it ready for review. ${call('change_part', { part: 'ending', end: 'ready' })}`)
    await expect(line(page, /Its lead changed its parts: ending in a pull request ready for review, PR #1 marked ready/)).toBeVisible()
    await tell(page, `Have Claude review it from now on. ${call('change_part', { part: 'checked_by', review: { agent: 'claude-code' } })}`)
    await expect(line(page, /Its lead changed its parts: reviewer set to .+, reading what ships next/)).toBeVisible()

    // Its track shows while its lead is at work: in the header and on the board's card, with Review where it has one.
    const track = header.getByRole('listitem')
    const review = track.filter({ hasText: /^Review/ })
    const cardReview = card.getByRole('listitem').filter({ hasText: /^Review/ })
    /** A turn of its lead's, shot at work, header and card: Review on its track or not, as `reviews` says. */
    const atWork = async (words: string, name: string, reviews: boolean, commits: number) => {
      await tell(page, `${words} [lead:slowly] [lead:commit]`)
      // At work: a track of its steps where it has more than one; without its review, its lead's step alone, so its word.
      await expect(reviews ? track.first() : header.getByText(/^(Following up|Working|Implementing)$/)).toBeVisible()
      await expect(review).toHaveCount(reviews ? 1 : 0)
      await page.mouse.move(1190, 780)
      await header.screenshot({ path: `test-results/parts-header-${name}.png`, animations: 'disabled' })
      await toBoard()
      if (reviews) await expect(card.getByRole('listitem').first()).toBeVisible()
      await expect(cardReview).toHaveCount(reviews ? 1 : 0)
      await shootCard(name)
      await expect(card.getByText(`${commits} commit${commits === 1 ? '' : 's'} not shipped`)).toBeVisible()
      await toTask()
    }

    // A change: Review on its track, and what its lead commits waits for Ship.
    await atWork('Tighten the limit.', 'change', true, 1)

    // "Let's step back and prototype this": the same task, in place. No review, its pull request open as it is.
    await tell(page, `Let's step back and prototype the design. ${call('change_part', { part: 'preset', preset: 'Prototype' })}`)
    const back = line(page, /Its lead made it a Prototype: no review, ending with its branch, PR #1 stays open as it is/)
    await expect(back).toBeVisible()
    await shoot(page, back, 'change-to-prototype')

    // Prototyping: no Review step on its track, and what its lead tries stays on the branch here.
    await atWork('Try a flatter panel.', 'prototyping', false, 2)

    // The person picks a direction: a change again, on the same task; the same pull request carries on.
    await tell(page, `Go with the flat one, build it. ${call('change_part', { part: 'preset', preset: 'Change' })}`)
    const on = line(page, /Its lead made it a Change: reviewer set to .+, its work goes on in PR #1 again/)
    await expect(on).toBeVisible()
    await shoot(page, on, 'prototype-to-change-again')
    await atWork('Build the flat panel.', 'change-again', true, 3)

    // Shipped: one review over what came since the last, then up to the same pull request; no other opens.
    await header.getByRole('button', { name: 'Ship', exact: true }).click()
    await expect(shown(page, /Shipped 3 commits to PR #1/).first()).toBeVisible()
    await expect(page.getByText('PR #2')).toHaveCount(0)
    await expect(header.getByText(/not shipped/)).toHaveCount(0)
    await toBoard()
    await shootCard('shipped')
  } finally {
    await app.close()
  }
})

test('a chat becomes a change on the person’s word, ships as one, and becomes a chat again', async () => {
  const { app, page } = await setup()
  try {
    await page.getByRole('radio', { name: 'Tasks' }).click()
    await showPanes(page, { conversation: true, board: true })
    const work = page.getByRole('region', { name: 'The project’s work' })
    await say(page, 'Sketch the refunds export [coordinator:start] [lead:finish] [lead:edit] [review:pass]')
    await expect(work.getByText('Finished', { exact: true })).toBeVisible()
    await work.getByRole('button', { name: 'Sketch the refunds export' }).click()
    await expect(page.getByRole('radio', { name: /Conversation/ })).toHaveAttribute('aria-checked', 'true')

    await tell(page, `Let's keep this, make it a real change. ${call('change_part', { part: 'preset', preset: 'Change' })}`)
    await expect(line(page, /Its lead made it a Change: reviewer set to .+, ending in a draft pull request/)).toBeVisible()
    await tell(page, `Ship it. ${call('ship_task')}`)
    await expect(page.getByText('PR #1').first()).toBeVisible()

    await tell(page, `Make it just a chat again. ${call('change_part', { part: 'preset', preset: 'Chat' })}`)
    const chat = line(page, /Its lead made it a Chat: no review, nothing going up until it ships, PR #1 stays open as it is/)
    await expect(chat).toBeVisible()
    await shoot(page, chat, 'change-to-chat')
  } finally {
    await app.close()
  }
})

test('its review, its lead and where it works change both ways on the person’s word, on the lead’s own task', async () => {
  const { app, page } = await setup()
  try {
    await planned(page, 'Retry the checkout call. [coordinator:plan] [lead:finish] [lead:edit] [review:pass]', 'pull request')

    // The review off, and on again: the project's rules pick its reviewer.
    await tell(page, `No review on this one. ${call('change_part', { part: 'checked_by', review: null })}`)
    await expect(line(page, /Its lead changed its parts: no review/)).toBeVisible()
    await tell(page, `On second thought, review it. ${call('add_part', { part: 'checked_by' })}`)
    await expect(line(page, /Its lead changed its parts: reviewer set to /)).toBeVisible()

    // Its own lead's model and effort, from its next turn.
    await tell(
      page,
      `Switch to the large model, thinking hard. ${call('change_lead', { lead: { agent: 'claude-code', model: 'large', effort: 'high' } })}`,
    )
    await expect(shown(page, /changed the lead to .+\. It takes over from its next turn/).first()).toBeVisible()

    // Local, in the person's checkout, once its turn ends; and back to a worktree of its own.
    await tell(page, `Work in my checkout. ${call('change_part', { part: 'folder', to: 'checkout' })}`)
    await expect(shown(page, /works Local|moves once it can/).first()).toBeVisible()
    await tell(page, `Back to a worktree. ${call('change_part', { part: 'folder', to: 'worktree' })}`)
    await expect(shown(page, /works in a worktree of its own|moves once it can/).last()).toBeVisible()
  } finally {
    await app.close()
  }
})

test('the menu’s Make it a change makes a prototype a change in one press', async () => {
  const { app, page } = await setup()
  try {
    await planned(
      page,
      'Prototype the payouts page. [coordinator:plan-no-review] [coordinator:plan-branch] [coordinator:plan] [lead:finish] [lead:edit] [review:pass]',
      'branch',
    )
    await page.getByRole('button', { name: 'More for this task' }).click()
    const menu = page.getByRole('menu')
    const item = menu.getByRole('menuitem', { name: 'Make it a change' })
    await expect(item).toBeVisible()
    await item.hover()
    await page.mouse.move(1180, 780)
    await page.still()
    await menu.screenshot({ path: 'test-results/parts-menu.png', animations: 'disabled' })
    await item.click()
    await expect(line(page, /You made it a Change: reviewer set to .+, ending in a draft pull request/)).toBeVisible()
    // Made a change, it isn't offered again.
    await page.getByRole('button', { name: 'More for this task' }).click()
    await expect(page.getByRole('menu').getByRole('menuitem', { name: 'Make it a change' })).toHaveCount(0)
    await page.keyboard.press('Escape')
  } finally {
    await app.close()
  }
})

test('an issue’s link the person pastes reads as its key among their words, and opens it', async () => {
  const { app, page } = await setup()
  try {
    await say(page, 'Read the issue. https://github.test/kestrel/api/issues/12 has it [coordinator:plan-no-review] [lead:finish]')
    const said = page.getByRole('article', { name: /^You/ }).last()
    await expect(said.getByRole('link', { name: /#12/ }).first()).toBeVisible()
    await expect(said.getByText(/https:/)).toHaveCount(0)
    await page.still()
    await shoot(page, said, 'pasted')
  } finally {
    await app.close()
  }
})
