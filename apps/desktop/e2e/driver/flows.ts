import type { App, Win } from './app'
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
type LayoutItem = 'Conversation' | 'Board' | 'Conversation on the right'
const layoutItem = (window: Win, name: LayoutItem) => moreMenu(window).getByRole('menuitemcheckbox', { name, exact: true })

/** Opens the header's ⋯ at its Layout. */
const openLayout = async (window: Win) => {
  await window.getByRole('button', { name: 'More', exact: true }).click()
  await expect(moreMenu(window)).toBeVisible()
}

/** Closes the header's ⋯ unpicked. */
const closeLayout = async (window: Win) => {
  await window.keyboard.press('Escape')
  await expect(moreMenu(window)).toHaveCount(0)
}

/** The workspace's panes showing are these, as ⋯ says. */
const expectPanes = async (window: Win, shown: { conversation: boolean; board: boolean }) => {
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
