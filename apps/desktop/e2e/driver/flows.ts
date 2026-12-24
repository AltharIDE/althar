import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import type { App, Loc, Win } from './app'
import { expect } from './driver'

/*
 * The ways in the specs share (support.ts), on the driver: the same steps a person takes, by role and name, so they
 * run on either app.
 */

/**
 * Past the door before the welcome and its tour, where they show: on a profile that hasn't passed them, Althar used here
 * with no account. Then the welcome is on its agents.
 */
export const pastTheTour = async (window: Win) => {
  const local = window.getByRole('button', { name: /^Use Althar on this / })
  const skip = window.getByRole('button', { name: 'Skip', exact: true })
  const agents = window.getByRole('heading', { name: 'Your agents', level: 1 })
  await expect(local.or(skip).or(agents).first()).toBeVisible()
  if (await local.isVisible()) await local.click()
  await expect(skip.or(agents).first()).toBeVisible()
  if (await skip.isVisible()) await skip.click()
  await expect(agents).toBeVisible()
}

/** Past the welcome's tour and its agents, to its first project's step. */
export const toFirstProject = async (window: Win) => {
  await pastTheTour(window)
  await window.getByRole('button', { name: /^Continue/ }).click()
}

/** Past the welcome's code host and tracker, where a tracker can be connected, opening the project made on it. */
export const openMadeProject = async (window: Win) => {
  const on = window.getByRole('button', { name: /^(Not now|Continue)$/ })
  const open = window.getByRole('button', { name: /^Open (?!a project$)/ })
  await expect(on.or(open).first()).toBeVisible()
  if (await on.isVisible()) await on.click()
  await open.click()
}

/** Makes the first project of the folder at `path`, added on the welcome as the person would, and opens it. */
export const openFirstProject = async (app: App, path: string) => {
  const { window } = app
  await toFirstProject(window)
  await app.chooseFolder(path)
  await window.getByRole('button', { name: /Choose a folder/ }).click()
  // Ticked once found: one repository, or each of a folder of several.
  await expect(
    window.getByRole('list', { name: 'Repositories for the project' }).getByRole('checkbox', { checked: true }).first(),
  ).toBeVisible()
  await window.getByRole('button', { name: /Make the project/ }).click()
  await openMadeProject(window)
}

/** A section of the project's settings: Settings, the last of its views in its header, then the section down the side. */
export const projectSettings = async (window: Win, section: 'General' | 'Code and issues' | 'Tasks' | 'Rules' | 'Running' | 'Notes') => {
  await window
    .getByRole('radiogroup', { name: 'View' })
    .getByRole('radio', { name: /^Settings/ })
    .click()
  await window
    .getByRole('navigation', { name: 'Project settings' })
    .getByRole('button', { name: new RegExp(`^${section}`) })
    .click()
}

/** The header's ⋯, where the home's layout is: its panes, and which side the conversation is on. */
const moreMenu = (window: Win) => window.getByRole('menu', { name: 'More' })
export type LayoutItem = 'Conversation' | 'Board' | 'Conversation on the right'
export const layoutItem = (window: Win, name: LayoutItem) => moreMenu(window).getByRole('menuitemcheckbox', { name, exact: true })

/** Opens the header's ⋯ at its Layout. */
export const openLayout = async (window: Win) => {
  await window.getByRole('button', { name: 'More', exact: true }).click()
  await expect(moreMenu(window)).toBeVisible()
}

/** Closes the header's ⋯ unpicked. */
export const closeLayout = async (window: Win) => {
  await window.keyboard.press('Escape')
  await expect(moreMenu(window)).toHaveCount(0)
}

/** The workspace's panes showing are these, as ⋯ says. */
export const expectPanes = async (window: Win, shown: { conversation: boolean; board: boolean }) => {
  await openLayout(window)
  await expect(layoutItem(window, 'Conversation')).toHaveAttribute('aria-checked', String(shown.conversation))
  await expect(layoutItem(window, 'Board')).toHaveAttribute('aria-checked', String(shown.board))
  await closeLayout(window)
}

/** The project's workspace with these of its panes showing, from ⋯: those wanted on first, so one always shows. */
export const showPanes = async (window: Win, want: { conversation: boolean; board: boolean }) => {
  const panes = [['Conversation', want.conversation] as const, ['Board', want.board] as const]
  for (const [name, on] of [...panes.filter(([, one]) => one), ...panes.filter(([, one]) => !one)]) {
    await openLayout(window)
    const item = layoutItem(window, name)
    if (((await item.getAttribute('aria-checked')) === 'true') !== on) {
      await item.press('Enter')
      await expect(moreMenu(window)).toHaveCount(0)
    } else await closeLayout(window)
  }
  await expectPanes(window, want)
}

/**
 * From the project's settings back to its work: workspace, its conversation with its coordinator alone, as from anywhere in the
 * project; ⋯ picks only what isn't so already.
 */
export const backToWork = (window: Win) => showPanes(window, { conversation: true, board: false })

/**
 * Text on show. The window keeps the screens of the places the person was on
 * in the page, hidden (`KeptScreens`), and getByText finds text there too: a
 * board's card behind its task, the coordinator's thread behind a lead's.
 */
export const shown = (window: Win, text: string | RegExp, options?: { readonly exact?: boolean }) =>
  window.getByText(text, options).filter({ visible: true })

/**
 * Ship on a change's card, named by its route: its stops after Ship, as "Ship push" or "Ship review, then push, then
 * ready". The header's and the board card's say how many commits instead.
 */
export const SHIP_ON_CARD = /^Ship (review|push)(, then (push|ready|merge))*$/

export const say = async (window: Win, words: string) => {
  const box = window.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })
  // A click waits until the window takes input, as it doesn't while the launch plays over it; typing alone wouldn't.
  await box.click()
  await box.fill(words)
  await box.press('Enter')
}

/** That a field takes no letter past its longest: filled to one short of it, the first typed goes in and the next doesn't. */
export const holdsTo = async (field: Loc, longest: number) => {
  const words = 'n'.repeat(longest - 1)
  await field.fill(words)
  await field.pressSequentially('ab')
  await expect(field).toHaveValue(`${words}a`)
}

/**
 * Opens an aside beside the coordinator's conversation, as the person does: from the pill floating over it, whose menu lists
 * every conversation; one open already is left as it is.
 */
export const openAside = async (window: Win, title: string | RegExp) => {
  const pills = window.getByRole('tablist', { name: 'Conversations' }).filter({ visible: true })
  const named = typeof title === 'string' ? new RegExp(`^${title.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}`) : title
  const pill = pills.getByRole('tab', { selected: true })
  if (named.test((await pill.textContent()) ?? '')) return
  await pill.click()
  await window.getByRole('option', { name: named }).click()
  await expect(pills.getByRole('tab', { name: title, selected: true })).toBeVisible()
}

/**
 * Moves a chat the coordinator started at once off Scratch and onto the board, as the person does (a task is a
 * conversation plus parts, "Asides"): beside the conversation, from its pill over it, then Make it a task; the board alone,
 * from the chip heading Up next, its row, then More for this task, and back.
 */
export const toBoard = async (window: Win, title: string) => {
  const work = window.getByRole('region', { name: 'The project’s work' })
  const asides = window.getByRole('tablist', { name: 'Conversations' }).filter({ visible: true })
  if ((await asides.count()) > 0) {
    await openAside(window, title)
    await window.getByRole('button', { name: 'Make it a task' }).click()
    // It opens as the task it is now.
    await window.getByRole('button', { name: /^Back to / }).click()
    await expect(asides.getByRole('tab', { name: title })).toHaveCount(0)
    return
  }
  await work.getByRole('button', { name: /^Asides · / }).click()
  await window.getByRole('list', { name: 'Asides' }).getByRole('listitem').filter({ hasText: title }).getByRole('button').first().click()
  await window.getByRole('button', { name: 'More for this task' }).click()
  await window
    .getByRole('menu')
    .getByRole('menuitem', { name: /^Move to the board/ })
    .click()
  await window.getByRole('button', { name: /^Back to / }).click()
  await expect(work.getByRole('button', { name: /^Asides · / })).toHaveCount(0)
}

/**
 * Asks the project's coordinator for a task, as the person does: it drafts
 * the task and proposes its plan, a card that starts on its own after a
 * countdown. The fake coordinator titles the task with what is said up to
 * its first . ! or ? (at most 60 characters, as coordinators draft them),
 * plans no review (`[coordinator:plan-no-review]`), and passes `lead`'s
 * markers on to the lead in the task's description.
 */
export const planTask = (window: Win, title: string, lead = '[lead:finish]') => say(window, `${title} [coordinator:plan-no-review] ${lead}`)

/** Starts a task: asks the coordinator for it, and starts its plan at once rather than waiting out the countdown. */
export const startTask = async (window: Win, title: string, lead = '[lead:finish]') => {
  await planTask(window, title, lead)
  // Its card says the title alone, as what was said doesn't; it is the newest plan, so the last to start.
  await shown(window, title, { exact: true }).last().waitFor()
  const start = window.getByRole('button', { name: 'Start now', exact: true }).filter({ visible: true }).last()
  // Pressed once the card has come in and folded what it folds, as the person presses it. Pressed while the thread still
  // moves under it, Playwright finds the button unstable and retries, scrolling it to the middle of the view: the thread,
  // scrolled up from its bottom, rightly stops following it, and a reply said after is drawn nowhere (#453).
  await start.waitFor()
  await window.still()
  await start.click()
}

/** Starts a task whose lead works until it is stopped (`[lead:wait]`), and waits for its turn to be delivered: work Quit would stop. */
export const workingLead = async (window: Win, home: string) => {
  await startTask(window, 'Keep the session alive', '[lead:wait]')
  await expect
    .poll(() => {
      const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
      try {
        return (
          store
            .prepare(`SELECT t.id FROM turn_deliveries d
          JOIN threads t ON t.id = d.thread_id JOIN tasks k ON k.id = t.task_id
          WHERE k.title = 'Keep the session alive' AND d.state = 'delivered' LIMIT 1`)
            .get() !== undefined
        )
      } finally {
        store.close()
      }
    })
    .toBe(true)
}

/**
 * Has the project ask about more than what can't be undone, as it did before
 * allowing everything was the default (ADR-097): its Rules' Do anything without asking, switched off;
 * then back to the conversation.
 */
export const askAboutMore = async (window: Win) => {
  await projectSettings(window, 'Rules')
  await window.getByRole('switch', { name: 'Do anything without asking' }).click()
  await window.getByRole('combobox', { name: 'Anything else', exact: true }).waitFor()
  await backToWork(window)
}

/** Leaves what the lead commits for the person's Push, as before it went up on its own (ADR-072); then back to the conversation. */
export const pushByHand = async (window: Win) => {
  await projectSettings(window, 'Tasks')
  const pushes = window.getByRole('switch', { name: 'Push the lead’s commits as it works' })
  await pushes.click()
  await expect(pushes).not.toBeChecked()
  await backToWork(window)
}

/**
 * Connects the fake GitHub, where the project's work goes, from where its
 * settings say so, with a token pasted as the person would; then back to
 * the conversation.
 */
export const connectGitHub = async (window: Win) => {
  await projectSettings(window, 'Code and issues')
  await window.getByRole('region', { name: 'GitHub' }).getByRole('button', { name: 'Connect GitHub' }).click()
  const connecting = window.getByRole('dialog', { name: 'GitHub' })
  await connecting
    .getByRole('group', { name: 'Ways to connect GitHub' })
    .getByRole('button', { name: /Make a token/ })
    .click()
  await connecting.getByRole('button', { name: 'Paste it myself' }).click()
  await connecting.getByLabel('Paste it').fill('github_pat_e2e')
  await connecting.getByRole('button', { name: 'Check' }).click()
  await expect(connecting.getByRole('heading', { name: 'Connected as you' })).toBeVisible()
  await connecting.getByRole('button', { name: 'Done' }).click()
  await expect(connecting).toHaveCount(0)
  await backToWork(window)
}

/** A ready task opens on what it made: its conversation is the header's other face, not the project's view of that name. */
export const toConversation = async (window: Win) => {
  await window
    .getByRole('radiogroup', { name: 'Face' })
    .getByRole('radio', { name: /Conversation/ })
    .click()
}

/** Picks one of the Layout checks in the header's ⋯: a pane, to show or hide it, or which side the conversation is on. */
export const pickLayout = async (window: Win, name: LayoutItem) => {
  await openLayout(window)
  await layoutItem(window, name).click()
  await expect(moreMenu(window)).toHaveCount(0)
}
