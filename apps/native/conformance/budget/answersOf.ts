/*
 * The kinds of press answers.ts times, and how each is come to, said once for both apps: the names are what a screen reader
 * hears in either. What is only on the way isn't timed.
 */

import type { Loc } from '../../../desktop/e2e/driver/app'
import type { Hand } from './answers'
import { KESTREL, TALKED_TASKS } from './scenarios'

const [LONG = '', OTHER = ''] = TALKED_TASKS

/** How long an agent's answer goes on: words all through a run, as a model writes them. */
const TALKS = '[streams:6000]'

const button = ({ page }: Hand, name: string | RegExp) =>
  page
    .getByRole('button', { name, ...(typeof name === 'string' ? { exact: true } : {}) })
    .filter({ visible: true })
    .first()
const rail = (hand: Hand, name: RegExp) => () =>
  hand.page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name }).first()
const radio = (hand: Hand, name: RegExp) => () => hand.page.getByRole('radio', { name }).filter({ visible: true }).first()
const item = (hand: Hand, name: RegExp) => () => hand.page.getByRole('menuitem', { name }).filter({ visible: true }).first()

const go = async (hand: Hand, address: string) => {
  await hand.page.go(address)
  await hand.rests()
}
const project = (hand: Hand) => go(hand, hand.project(KESTREL))

const talk = async (field: Loc, words: string) => {
  await field.click()
  await field.fill(words)
}
/** A chat on Home, begun with these words. */
const ask = async ({ page }: Hand, words: string) => {
  await page.go('#/')
  const field = page.getByRole('textbox', { name: 'Ask anything' })
  await talk(field, words)
  await field.press('Enter')
  await page.getByRole('button', { name: /^Lead: / }).waitFor()
}

/** Ten agents at work, each saying words all through: the eight tasks talked with, and two chats. */
export const busy = async (hand: Hand) => {
  const { page } = hand
  for (const title of TALKED_TASKS) {
    await page.go(hand.thread(title))
    await radio(hand, /^Conversation/)().click()
    const field = page.getByRole('textbox', { name: /^Tell .* something/ })
    await talk(field, `Go on ${TALKS}`)
    await field.press('Enter')
    await page.getByRole('button', { name: /^Interrupt/ }).waitFor()
  }
  for (const about of ['refunds', 'invoices']) await ask(hand, `Say all of it about ${about} ${TALKS}`)
  await hand.rests()
}

/** Each named part that opens something Escape closes. */
const openers = async (hand: Hand, of: Readonly<Record<string, () => Loc>>) => {
  for (const [name, one] of Object.entries(of)) await hand.turns(`${name}, opened`, one, `${name}, closed`, 'Escape')
}

export const KINDS: Readonly<Record<string, (hand: Hand) => Promise<void>>> = {
  /** Nothing pressed, to say what the figures are worth: every row but this one should have an answer. */
  nothing: async (hand) => {
    await project(hand)
    await hand.turns('Nothing pressed, on a project', 'wait 1500', 'Nothing pressed, again', 'wait 1500')
  },
  places: async (hand) => {
    await project(hand)
    await hand.turns('Home, from a project', rail(hand, /^Home/), 'A project, from Home', rail(hand, /^kestrel/))
    await hand.turns('Artifacts', radio(hand, /^Artifacts/), 'Tasks, from Artifacts', radio(hand, /^Tasks/))
    await hand.turns('Automations', radio(hand, /^Automations/), 'Tasks, from Automations', radio(hand, /^Tasks/))
    await hand.turns('A project’s settings', radio(hand, /^Settings/), 'Tasks, from its settings', radio(hand, /^Tasks/))
    await hand.turns('The Althar tab', rail(hand, /^Althar/), 'A project, from Althar’s', rail(hand, /^kestrel/))
  },
  task: async (hand) => {
    await go(hand, hand.thread(LONG))
    await hand.turns('A task’s conversation', radio(hand, /^Conversation/), 'A task’s outputs', radio(hand, /^Outputs/))
    await hand.turns('A task’s graph', radio(hand, /^Graph/), 'A task’s outputs, from its graph', radio(hand, /^Outputs/))
    await openers(hand, { 'A task’s menu': () => button(hand, 'More for this task') })
  },
  finder: async (hand) => {
    await project(hand)
    await hand.turns('The finder, opened', 'ctrl+k', 'The finder, closed', 'Escape')
  },
  menus: async (hand) => {
    await project(hand)
    await openers(hand, {
      'Quick settings': () => button(hand, /^Althar settings/),
      'A project’s menu': () => button(hand, 'More'),
      'What Run runs': () => button(hand, /^Run$/),
      'Where Run runs': () => button(hand, /^main$/),
      'The model picker': () => button(hand, /^Coordinator model|Claude Small/),
      'Open a project': () => button(hand, 'Open a project'),
      Computers: () => button(hand, 'Computers'),
      'A card’s menu': () => button(hand, 'The team'),
    })
    await button(hand, 'Computers').click()
    await hand.rests()
    for (let n = 0; n < hand.rounds; n++) {
      await hand.timed('A dialog, from a menu', item(hand, /^Connect a workspace/), { again: true })
      await hand.timed('A dialog, closed', 'Escape')
      await button(hand, 'Computers').click()
      await hand.rests()
    }
  },
  board: async (hand) => {
    await project(hand)
    for (const lane of ['Up next', 'Needs you'])
      await hand.turns(
        `The ${lane} lane, folded`,
        () => button(hand, `Collapse ${lane}`),
        `The ${lane} lane, unfolded`,
        () => button(hand, new RegExp(`^Expand ${lane}`)),
      )
    const grip = async (nth: number) => {
      const box = await hand.page
        .getByRole('button', { name: /^Move Plan the next change.* in the line$/ })
        .nth(nth)
        .boundingBox()
      if (box === null) throw new Error('No card to move')
      return [Math.round(box.x + box.width / 2), Math.round(box.y + box.height / 2)] as const
    }
    const [[x, y], [, under]] = [await grip(0), await grip(2)]
    await hand.rests()
    for (let n = 0; n < hand.rounds; n++) {
      await hand.timed('A card, picked up', `hold ${x} ${y} ${x + 6} ${under + 10}`, { itself: true })
      await hand.timed('A card, put down in another place', 'drop', { itself: true })
    }
    for (let n = 0; n < Math.min(hand.rounds, 5); n++) {
      await button(hand, 'The team').click()
      await hand.timed('A card, started', item(hand, /^Start/), { again: true })
      await hand.rests()
    }
  },
  chat: async (hand) => {
    for (let n = 0; n < hand.rounds; n++) {
      await go(hand, '#/')
      await talk(hand.page.getByRole('textbox', { name: 'Ask anything' }), `Why does the basket say ${n}? [answers-after:1s]`)
      await hand.rests()
      await hand.timed('A chat, started', 'Return')
      await hand.page
        .getByText(/^Looked into it|answer/i)
        .first()
        .waitFor({ timeout: 8000 })
        .catch(() => undefined)
      const field = hand.page.getByRole('textbox', { name: 'Reply' })
      await field.waitFor()
      await talk(field, 'And the other one? [answers-after:1s]')
      await hand.rests()
      await hand.timed('A message, sent', 'Return')
    }
  },
  queue: async (hand) => {
    await go(hand, hand.thread(OTHER))
    await radio(hand, /^Conversation/)().click()
    for (let n = 0; n < hand.rounds; n++) {
      await talk(hand.page.getByRole('textbox', { name: /^Add to the queue/ }), 'And later')
      await hand.rests()
      await hand.timed('A message, queued', 'Return')
      await hand.timed('A message, taken out of the queue', () => button(hand, /out of the queue$/), { again: true })
    }
  },
  asked: async (hand) => {
    for (let n = 0; n < hand.rounds; n++) {
      await ask(hand, `Which one, ${n}? [lead:ask]`)
      await radio(hand, /SQLite/)().waitFor()
      await hand.rests()
      await hand.timed('A question’s answer, picked', radio(hand, /SQLite/), { again: true, itself: true })
      await hand.timed('A question, answered', () => button(hand, /^Answer/), { again: true })
    }
  },
  diff: async (hand) => {
    await go(hand, hand.thread(LONG))
    await radio(hand, /^Outputs/)().click()
    await hand.rests()
    await hand.turns('The changes, opened', 'ctrl+d', 'The changes, closed', 'Escape')
    await hand.act('key ctrl+d')
    await hand.rests()
    const file = (name: string) => () =>
      hand.page
        .getByRole('navigation', { name: 'Changed files' })
        .getByRole('button', { name: new RegExp(`${name}\\.ts`) })
        .first()
    await hand.turns('A file of the changes', file('part11'), 'Another file of the changes', file('part12'))
    // Each round on a line of its own: a comment added stays, waiting to be sent.
    for (let n = 1; n <= hand.rounds; n++) {
      const name = `Comment on line ${n}`
      await hand.timed('A line, to comment on', () => hand.page.getByRole('button', { name, exact: true }).first(), { again: true })
      await hand.page.getByRole('textbox', { name }).fill('Say why')
      await hand.rests()
      await hand.timed('A comment, added', () => button(hand, 'Comment'), { again: true })
    }
  },
  settings: async (hand) => {
    await project(hand)
    await button(hand, /^Althar settings/).click()
    for (let n = 0; n < hand.rounds; n++) {
      await hand.timed('Settings, opened', () => button(hand, /^All settings/))
      await hand.timed('Settings, left for a project', rail(hand, /^kestrel/), { again: true })
      await button(hand, /^Althar settings/).click()
      await hand.rests()
    }
    await button(hand, /^All settings/).click()
    await hand.rests()
    const section = (name: string) => () =>
      hand.page.getByRole('navigation', { name: 'Settings', exact: true }).getByRole('button', { name, exact: true })
    const sections = [
      'MCP servers',
      'Skills',
      'Instructions',
      'Code hosts and trackers',
      'Tasks',
      'Pull requests',
      'Computers',
      'Work on this computer',
      'Notifications',
      'Appearance',
      'Editor and browser',
      'About Althar',
      'Agents',
    ].map((name) => ({ name, at: section(name) }))
    for (let n = 0; n < hand.rounds; n++) for (const { name, at } of sections) await hand.timed(`Settings: ${name}`, at)
    await section('Notifications')().click()
    await hand.rests()
    const first = () => hand.page.getByRole('switch').filter({ visible: true }).last()
    await hand.turns('A switch, turned', first, 'A switch, turned back', first, { itself: true })
  },
  appearance: async (hand) => {
    await project(hand)
    await button(hand, /^Althar settings/).click()
    await button(hand, /^All settings/).click()
    await hand.page
      .getByRole('navigation', { name: 'Settings', exact: true })
      .getByRole('button', { name: 'Appearance', exact: true })
      .click()
    await hand.rests()
    await hand.turns('The dark theme', radio(hand, /^Dark/), 'The light theme', radio(hand, /^Light/))
    await project(hand)
    await hand.turns('Text, larger', 'ctrl+plus', 'Text, as it was', 'ctrl+0')
  },
  /** The project asks before what can't be undone from here on, so it is last. */
  allowed: async (hand) => {
    await project(hand)
    await radio(hand, /^Settings/)().click()
    await hand.page.getByRole('navigation', { name: 'Project settings' }).getByRole('button', { name: 'Rules', exact: true }).click()
    await hand.page.getByRole('switch', { name: 'Do anything without asking' }).click()
    await radio(hand, /^Tasks/)().click()
    for (let n = 0; n < hand.rounds; n++) {
      await hand.rests()
      await hand.timed('An aside, opened', () => button(hand, 'New aside'), { again: true })
      const field = hand.page.getByRole('textbox', { name: 'Ask on the side' })
      await talk(field, `Deploy ${n} [lead:permission]`)
      await hand.rests()
      await hand.timed('An aside’s first words, sent', 'Return')
      await button(hand, /^Allow(?! all)/).waitFor()
      await hand.rests()
      await hand.timed('A permission, allowed', () => button(hand, /^Allow(?! all)/), { again: true })
    }
  },
}
