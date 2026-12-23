import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { type App, expect, launch } from './driver/driver'
import {
  askAboutMore,
  backToWork,
  openFirstProject,
  openMadeProject,
  pastTheTour,
  projectSettings,
  say,
  shown,
  startTask,
  toConversation,
  expectPanes,
  showPanes,
} from './driver/flows'

/*
 * The app as someone uses it: open a folder as a project, tell its
 * coordinator what should change, which plans a task, and talk to the task's
 * lead; or follow a planned task through Implement and Review until it is
 * ready. Every agent here is the scripted fake (ALTHAR_FAKE_AGENTS): what is
 * said to it picks what it does, and markers like `[coordinator:plan]` pick
 * the role it plays. GitHub is a fake too, at https://github.test, connected
 * through its walk in with a pasted token; what is pushed to it lands in a
 * bare repository on disk.
 */

test('makes the first project of a repository it found, starts a task, and talks to its lead', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  // Where people keep code: the first screen finds it there, with another worked on longer ago.
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  repository(projects, 'halyard')
  repository(projects)
  const app = await launch(home)
  try {
    await expect(app.window.getByText('Fake')).toHaveCount(0)
    await pastTheTour(app.window)
    await expect(app.window.getByText('Claude Code').first()).toBeVisible()
    await app.window.getByRole('button', { name: /^Continue/ }).click()
    const found = app.window.getByRole('list', { name: 'Repositories for the project' })
    await expect(found.getByRole('listitem')).toHaveText([/kestrel.*~[\\/]Projects[\\/]kestrel/, /halyard/])
    await app.window.still()
    await app.window.screenshot({ path: 'test-results/start.png' })
    await found.getByRole('checkbox', { name: /kestrel/ }).click()
    await expect(app.window.getByRole('textbox', { name: 'Project name' })).toHaveValue('kestrel')
    await expect(found.getByRole('checkbox', { name: /kestrel/ })).toBeChecked()
    await app.window.still()
    await app.window.screenshot({ path: 'test-results/start-forming.png' })
    await app.window.getByRole('button', { name: /Make the project/ }).click()
    await openMadeProject(app.window)

    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await app.window.screenshot({ path: 'test-results/project.png' })
    // Asking about more than what can't be undone, as a person may: a deploy is kept for them, as the call below shows.
    // Allowing everything, which lets a deploy run unasked, is its own test.
    await askAboutMore(app.window)
    // Told what should change, the coordinator plans it. Its lead reports Implement done at once, with no review, so what follows is talking to it.
    await startTask(app.window, 'Add a retry to the checkout call')
    await expect(app.window.getByText('Ready', { exact: true })).toBeVisible()

    // Its card shows in the Talk room, and opens the task.
    await app.window.getByRole('button', { name: /Open task/ }).click()

    // Nothing built, as its card says: there is nothing to accept, and its Outputs say so, over Althar's light.
    await expect(app.window.getByRole('heading', { name: 'Add a retry to the checkout call', level: 1 })).toBeVisible()
    await expect(shown(app.window, 'Nothing built', { exact: true })).toBeVisible()
    await app.window.keyboard.press('o')
    await expect(app.window.getByRole('heading', { name: 'Nothing changed', level: 2 })).toBeVisible()
    await app.window.keyboard.press('c')
    // The lead is briefed first, and reports its step: what it built is its result, its work one line above it (ADR-042).
    await expect(app.window.getByText(/Checkout retries once when the payment call fails/).first()).toBeVisible()

    await say(app.window, 'hello')
    await expect(app.window.getByText('Hello', { exact: true })).toBeVisible()

    // The lead's model and how hard it thinks, from the composer: the agent offers them, and says when they change.
    await app.window.getByRole('button', { name: /^Lead:/ }).click()
    await expect(app.window.getByRole('radio', { name: /^Claude Small ?, via Claude Code/ })).toBeVisible()
    await app.window.screenshot({ path: 'test-results/model-picker.png', animations: 'disabled' })
    await app.window.getByRole('radio', { name: 'High' }).click()
    await app.window.keyboard.press('Escape')
    await expect(app.window.getByText('Changed the effort to high')).toBeVisible()

    // An edit inside the worktree: the project's rules allow it without asking.
    await say(app.window, 'tool')
    await expect(app.window.getByText('chosen=allow-once')).toBeVisible()
    // The round is over, so its work is one line, how long it took.
    await app.window
      .getByRole('button', { name: /[Ww]orked (for )?\d/ })
      .last()
      .click()
    await expect(app.window.getByText('hello.txt', { exact: true })).toBeVisible()

    // A deploy needs the network, so it asks to run outside the lead's sandbox; the project asks about it, and it waits in the
    // thread as a call until it is answered.
    await say(app.window, 'run env -i make deploy')
    await expect(shown(app.window, 'Needs you', { exact: true })).toBeVisible()
    await expect(shown(app.window, 'Needs your permission')).toBeVisible()
    await app.window.screenshot({ path: 'test-results/call.png' })
    await app.window.getByRole('button', { name: /^Allow(?! everything)/ }).click()
    await expect(app.window.getByText('chosen=allow_once')).toBeVisible()
    await expect(shown(app.window, 'Needs you', { exact: true })).toHaveCount(0)

    await say(app.window, 'think')
    await expect(app.window.getByRole('article').getByText('Done', { exact: true })).toBeVisible()
    // Its line says how long it worked once the round has ended; until then it is still working. Built nothing, the task offers
    // Done in its header once its lead is at rest.
    await expect(
      app.window.getByRole('banner', { name: 'Add a retry to the checkout call' }).getByRole('button', { name: 'Done' }),
    ).toBeVisible()
    await expect(app.window.getByRole('button', { name: /^Working for / })).toHaveCount(0)
    await app.window
      .getByRole('button', { name: /[Ww]orked (for )?\d/ })
      .last()
      .click()
    // A thought folds to its line once the turn has moved on.
    await expect(app.window.getByRole('button', { name: /^Thought/ })).toBeVisible()
    // A round with nothing to say is its line alone, with who worked.
    const folds = app.window.getByRole('button', { name: /[Ww]orked (for )?\d/ })
    const before = await folds.count()
    await say(app.window, 'updates')
    await expect(folds).toHaveCount(before + 1)
    // Its last live line folds as the turn ends; only then does this click open the completed work.
    await expect(folds.last()).toHaveAttribute('aria-expanded', 'false')
    await folds.last().click()
    await expect(folds.last()).toHaveAttribute('aria-expanded', 'true')
    await expect(app.window.getByText('Write the test')).toBeVisible()
    await app.window.screenshot({ path: 'test-results/thread.png' })

    // The runtime crashes: the app starts it again and the window reconnects, with nothing in the thread about it.
    await app.crashRuntime()
    // Its run passed, so the task still stands as it did, with no lead running and nothing in the thread about the restart.
    await expect(shown(app.window, 'Nothing built', { exact: true })).toBeVisible()
    await expect(app.window.getByText(/Althar restarted/)).toHaveCount(0)
    await expect(app.window.getByRole('button', { name: 'Start the lead' })).toHaveCount(0)
    // Nothing to press to start it, and nothing to stop: what the person says next reaches the new runtime and starts it.
    // The menu has the task's folder too, where an editor is found (none on Linux, as CI runs), so it may be there either way.
    const stop = async () => {
      const more = app.window.getByRole('button', { name: 'More for this task' })
      if ((await more.count()) === 0) return 0
      await more.click()
      await expect(app.window.getByRole('menu')).toBeVisible()
      const count = await app.window.getByRole('menuitem', { name: /Stop the task/ }).count()
      await app.window.keyboard.press('Escape')
      await expect(app.window.getByRole('menu')).toHaveCount(0)
      return count
    }
    // Once the window has read the task again from the new runtime, as it does on coming back.
    await expect.poll(stop).toBe(0)
    await say(app.window, 'hello')
    await expect.poll(stop).toBe(1)
    await app.window.screenshot({ path: 'test-results/restarted.png' })
  } finally {
    await app.close()
  }
})

test('asks the coordinator, which plans a task that is implemented, reviewed, settled and ready', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const app = await launch(home)
  try {
    await openFirstProject(app, repo)
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()

    const box = app.window.getByRole('textbox', { name: /^(Tell the coordinator something|Add to the queue)/ })
    await box.fill('Add a retry to the checkout call. [coordinator:plan] [lead:edit] [lead:finish] [review:findings]')
    await box.press('Enter')

    // The plan, with the time it starts on its own; held, it waits. Up next on the board beside says the same.
    const conversation = app.window.getByRole('region', { name: 'Conversation' })
    await expect(conversation.getByText(/^Starts in \d+s$/)).toBeVisible()
    await expect(app.window.getByText('It knows the code.')).toHaveCount(0)
    await app.window.screenshot({ path: 'test-results/plan.png' })
    await app.window.getByRole('button', { name: 'Hold' }).click()
    await expect(conversation.getByText('Held', { exact: true })).toBeVisible()
    await app.window.getByRole('button', { name: 'Start', exact: true }).click()

    // Implement, a review with a finding, settling it, and a review that passes: the card says it is ready.
    await expect(app.window.getByText('Ready', { exact: true })).toBeVisible()
    await expect(app.window.getByText('Fixed the heading.')).toBeVisible()
    await app.window.screenshot({ path: 'test-results/ready.png' })

    // In the task, the lead's work is folded under what each step reported.
    // Ready, it opens on what it made: its branch, merged here as the person says, and the review it passed.
    await app.window.getByRole('button', { name: /Open task/ }).click()
    await expect(app.window.getByRole('heading', { name: 'Add a retry', level: 1 })).toBeVisible()
    await expect(app.window.getByRole('article', { name: 'Add a retry' }).getByText(/^althar\/add-a-retry/)).toBeVisible()
    await expect(app.window.getByRole('button', { name: /^Merge into main on this (Mac|PC|computer)$/ })).toBeVisible()
    await app.window.screenshot({ path: 'test-results/outputs.png' })
    await toConversation(app.window)
    await expect(app.window.getByText(/Checkout retries once when the payment call fails/).first()).toBeVisible()
    // Each review is a line: what it found, then, after the lead settled it, that it holds; opened, the reviewer in its own voice.
    const reviews = app.window.marked('data-review')
    await expect(reviews.filter({ hasText: 'Passed' })).toBeVisible()
    await reviews
      .getByRole('button', { name: /finding/ })
      .first()
      .click()
    await expect(app.window.getByText('The heading needs fixing.')).toBeVisible()
    await app.window.screenshot({ path: 'test-results/steps.png' })
  } finally {
    await app.close()
  }
})

test('connects GitHub, and a planned task ends in a draft pull request', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  // The project's remote is on the fake GitHub; what is pushed there lands in a bare repository.
  const remote = join(home, 'api.git')
  execFileSync('git', ['init', '-q', '--bare', remote])
  execFileSync('git', ['remote', 'add', 'origin', 'https://github.test/kestrel/api.git'], { cwd: repo })
  const app = await launch(home, { ALTHAR_FAKE_REMOTE: remote })
  try {
    await openFirstProject(app, repo)
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()

    // Its remote is on GitHub, which isn't connected yet: nothing says so up front, and the project's settings connect it.
    await expect(app.window.getByText(/isn't connected to GitHub/)).toHaveCount(0)
    await app.window.getByRole('button', { name: 'More', exact: true }).click()
    await expect(app.window.getByRole('menu', { name: 'More' }).getByRole('menuitem')).toHaveText([/^kestrel/])
    await app.window.keyboard.press('Escape')
    await projectSettings(app.window, 'Code and issues')
    const github = app.window.getByRole('region', { name: 'GitHub' })
    await expect(github).toContainText('Not connected')
    await github.getByRole('button', { name: 'Connect GitHub' }).click()

    // GitHub's own walk opens over the project, at a sign-in card's width. GitHub has no sign-in of Althar's in this build: gh's,
    // which is signed in to it here, or a token.
    const connecting = app.window.getByRole('dialog', { name: 'GitHub' })
    const ways = connecting.getByRole('group', { name: 'Ways to connect GitHub' })
    await expect(ways.getByRole('button', { name: /Use gh’s sign-in/ })).toBeVisible()
    await expect(connecting.getByRole('button', { name: 'Done' })).toHaveCount(0)
    await app.window.screenshot({ path: 'test-results/connect-ways.png', animations: 'disabled' })
    await ways.getByRole('button', { name: /Make a token/ }).click()
    await expect(connecting.getByRole('heading', { name: 'Make a token on github.test' })).toBeVisible()
    // Its own way back steps it back a step.
    await connecting.getByRole('button', { name: 'Back', exact: true }).click()
    await ways.getByRole('button', { name: /Make a token/ }).click()
    await connecting.getByRole('button', { name: 'Paste it myself' }).click()
    await connecting.getByLabel('Paste it').fill('github_pat_e2e')
    await app.window.screenshot({ path: 'test-results/token.png', animations: 'disabled' })
    await connecting.getByRole('button', { name: 'Check' }).click()
    // What it can do there, as GitHub says; one Done, the walk's own, closes it.
    await expect(connecting.getByRole('heading', { name: 'Connected as you' })).toBeVisible()
    await expect(connecting.getByRole('list', { name: 'What GitHub lets Althar do' }).getByRole('listitem')).toHaveCount(6)
    await app.window.screenshot({ path: 'test-results/connected-check.png', animations: 'disabled' })
    await connecting.getByRole('button', { name: 'Done' }).click()
    await expect(connecting).toHaveCount(0)
    await expect(app.window.getByText(/isn't connected to/)).toHaveCount(0)
    // Where its work goes, in the project's settings, says who Althar is there.
    await expect(github).toContainText('Connected as you')
    await app.window.screenshot({ path: 'test-results/connected.png', animations: 'disabled' })
    await backToWork(app.window)
    await expect(github).toHaveCount(0)

    const box = app.window.getByRole('textbox', { name: /^(Tell the coordinator something|Add to the queue)/ })
    await box.fill('Add a retry to the checkout call. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
    await box.press('Enter')

    // The plan ends in a draft pull request, as the project's host allows.
    await expect(app.window.getByText(/^Starts in \d+s$/)).toBeVisible()
    await expect(app.window.getByText('Draft PR')).toBeVisible()
    await app.window.screenshot({ path: 'test-results/plan-end.png', animations: 'disabled' })
    await app.window.getByRole('button', { name: 'Start now' }).click()

    // The lead commits nothing itself; Althar commits, pushes and opens the pull request.
    await expect(app.window.getByText('PR #1')).toBeVisible()
    await expect(app.window.getByText('Ready', { exact: true })).toBeVisible()
    await app.window.screenshot({ path: 'test-results/pull-request.png', animations: 'disabled' })
    const pushed = execFileSync('git', ['--git-dir', remote, 'branch', '--list'], { encoding: 'utf8' })
    expect(pushed).toMatch(/althar\//)

    // Ready, it opens on its pull request: its files and checks, and marking it ready.
    await app.window.getByRole('button', { name: /Open task/ }).click()
    await expect(app.window.getByText('change.txt')).toBeVisible()
    await expect(app.window.getByText('No checks have run yet')).toBeVisible()
    await app.window.screenshot({ path: 'test-results/change.png', animations: 'disabled' })

    // Marked ready here, it is ready on GitHub, and accepting it is the person's.
    await app.window.getByRole('button', { name: 'Mark ready for review' }).click()
    await expect(app.window.getByRole('button', { name: 'Accept and merge' })).toBeVisible()
    await expect(app.window.getByRole('button', { name: 'Mark ready for review' })).toHaveCount(0)
    await toConversation(app.window)
    await expect(app.window.getByText('Opened draft pull request #1.')).toBeVisible()

    // What it changed, file by file, read from its worktree: ⌘D opens it.
    await app.window.keyboard.press('ControlOrMeta+d')
    const changes = app.window.getByRole('dialog', { name: 'Changes' })
    await expect(changes.getByText(/althar\/add-a-retry-to-the-checkout-call into main/)).toBeVisible()
    await expect(changes.getByRole('group', { name: 'change.txt' })).toContainText('change')
    await app.window.screenshot({ path: 'test-results/changes.png', animations: 'disabled' })
    await app.window.keyboard.press('Escape')
    await expect(changes).toHaveCount(0)

    // The task's bar goes back to the project: its board has it ready to accept, and so does the bar.
    await app.window.getByRole('button', { name: 'Back to kestrel' }).click()
    await showPanes(app.window, { conversation: false, board: true })
    const work = app.window.getByRole('region', { name: 'The project’s work' })
    await expect(work.getByText('Ready to accept')).toBeVisible()
    await app.window.getByRole('button', { name: '1 needs you' }).hover()
    await expect(app.window.getByRole('list', { name: 'What needs you' })).toContainText('Add a retry to the checkout call')
    await app.window.screenshot({ path: 'test-results/board.png', animations: 'disabled' })
    // Its card opens the task; accepted on what it made, it is merged, and settles.
    await work.getByRole('button', { name: 'Add a retry to the checkout call' }).click()
    await app.window
      .getByRole('radiogroup', { name: 'Face' })
      .getByRole('radio', { name: /Outputs/ })
      .click()
    await app.window.getByRole('button', { name: /Accept and merge/ }).click({ trial: true })
    await app.window.screenshot({ path: 'test-results/accept.png', animations: 'disabled' })
    await app.window.getByRole('button', { name: /Accept and merge/ }).click()
    // Back goes to the view it came from, the board.
    await app.window.getByRole('button', { name: 'Back to kestrel' }).click()
    await expectPanes(app.window, { conversation: false, board: true })
    await expect(work.getByText('PR #1 merged')).toBeVisible()
    await app.window.screenshot({ path: 'test-results/settled.png', animations: 'disabled' })
  } finally {
    await app.close()
  }
})

/*
 * What reaches the person outside the window: a notification when a task is
 * ready or something needs them, while they look elsewhere, which opens it
 * when they click it; and how many things wait, on the Dock. Notifications
 * are caught rather than shown, so the test can read and click them.
 */
/** Catches what reaches the person outside the window, with them in another app. */
const catchWhatReachesThem = async (app: App) => {
  await app.attention.catch()
  await app.attention.away(true)
}

/** Where the system carries an app's count, as Settings names it: the Dock, Linux's launcher. */
const COUNT = process.platform === 'darwin' ? 'Count them on the Dock icon' : 'Count them on the launcher icon'
/** Windows counts nothing on an icon, so Settings offers no count there. */
const COUNTS = process.platform !== 'win32'

test('notifies the person of a finished task in its card’s words, counts it on the Dock, and opens it on a click', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const app = await launch(home)
  try {
    await catchWhatReachesThem(app)
    await openFirstProject(app, repo)
    await startTask(app.window, 'Add a retry to the checkout call')
    await expect(app.window.getByText('Ready', { exact: true })).toBeVisible()

    await expect
      .poll(() => app.attention.notifications())
      .toEqual([{ title: 'Add a retry to the checkout call', body: 'Nothing built', silent: true }])
    await expect.poll(() => app.attention.count()).toBe(1)

    // Clicked, it opens the task.
    await app.attention.click()
    await expect(app.window.getByRole('heading', { name: 'Add a retry to the checkout call', level: 1 })).toBeVisible()
    await expect(shown(app.window, 'Nothing built', { exact: true })).toBeVisible()
  } finally {
    await app.close()
  }
})

test('tells only what the person keeps on, keeps the Mac awake while work runs, and keeps both across a restart', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const kept = () => readFileSync(join(home, 'profile', 'desktop.json'), 'utf8')
  const first = await launch(home)
  try {
    const app = first
    await catchWhatReachesThem(app)
    await openFirstProject(app, repo)
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()

    // While a task runs, the Mac is held awake, once; stopped, nothing runs and it is let go.
    await startTask(app.window, 'Keep the session alive', '[lead:wait]')
    await expect(app.window.getByText('Running', { exact: true }).first()).toBeVisible()
    const holds = () => app.attention.holds()
    await expect.poll(holds).toBe(1)
    // On battery it lets go, unless asked to hold then too; plugged in again, it holds again.
    await app.attention.power('battery')
    await expect.poll(holds).toBe(0)
    await app.attention.power('mains')
    await expect.poll(holds).toBe(1)
    await app.window.getByRole('button', { name: /Open task/ }).click()
    await app.window.getByRole('button', { name: 'More for this task' }).click()
    await app.window.getByRole('menuitem', { name: /Stop the task/ }).click()
    await expect.poll(holds).toBe(0)

    // From Althar's settings, on their tab: no notification for a ready task, and no count on the Dock.
    await app.window.keyboard.press('ControlOrMeta+Shift+Comma')
    const settings = app.window.getByRole('main')
    await app.window.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Notifications' }).click()
    await settings.getByRole('switch', { name: 'A task is ready for you' }).click()
    if (COUNTS) await settings.getByRole('switch', { name: COUNT }).click()
    else await expect(settings.getByRole('switch', { name: /^Count them/ })).toHaveCount(0)
    await expect.poll(kept).toContain('"notifyReady": false')
    if (COUNTS) await expect.poll(kept).toContain('"badge": false')
    await app.window.screenshot({ path: 'test-results/settings-notifications.png', animations: 'disabled' })
  } finally {
    await first.close()
  }

  // Opened again, Althar has them as they were left.
  const app = await launch(home)
  try {
    await catchWhatReachesThem(app)
    const tabs = app.window.getByRole('navigation', { name: 'Projects' })
    await tabs.getByRole('button', { name: /^Home/ }).click()
    await app.window.keyboard.press('ControlOrMeta+Comma')
    const quick = app.window.getByRole('dialog', { name: 'Quick settings' })
    await expect(quick.getByRole('switch', { name: 'Keep awake' })).toHaveAttribute('aria-checked', 'true')
    // A card's name opens the Settings tab at its section, which the tab kept between launches too.
    await quick.getByRole('button', { name: /^Notifications/ }).click()
    const settings = app.window.getByRole('main')
    await expect(settings.getByRole('switch', { name: 'A task is ready for you' })).toHaveAttribute('aria-checked', 'false')
    if (COUNTS) await expect(settings.getByRole('switch', { name: COUNT })).toHaveAttribute('aria-checked', 'false')
    await expect(settings.getByRole('switch', { name: 'A call waits on you' })).toHaveAttribute('aria-checked', 'true')
    await tabs.getByRole('button', { name: 'Close Settings' }).click()
    await expect(tabs.getByRole('button', { name: /^Settings/ })).toHaveCount(0)
    await tabs.getByRole('button', { name: /^Home/ }).click()

    // A task ready while the person is elsewhere: it waits, but nothing says so outside the window.
    await app.window
      .getByRole('complementary', { name: 'Projects' })
      .getByRole('button', { name: /^kestrel/ })
      .click()
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await startTask(app.window, 'Add a retry to the checkout call')
    await expect(app.window.getByText('Ready', { exact: true }).first()).toBeVisible()
    // Windows, which shows no count, has none to turn off.
    if (COUNTS) await expect.poll(() => app.attention.count()).toBe(0)
    // A call, which they keep on, does reach them; the ready task said before it, which they turned off, never did.
    await startTask(app.window, 'Cache the rates', '[lead:ask]')
    await expect
      .poll(async () => (await app.attention.notifications()).map((notification) => notification.title))
      .toEqual(['Cache the rates'])
  } finally {
    await app.close()
  }
})
