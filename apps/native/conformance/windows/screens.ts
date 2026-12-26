/*
 * The screens both apps are brought to (windows.ts), each by the same steps, through the desktop's own driver: by role
 * and name, as a person finds them.
 */

import type { App, Win } from '../../../desktop/e2e/driver/app'
import { expect } from '../../../desktop/e2e/driver/driver'
import { pastTheTour, showPanes } from '../../../desktop/e2e/driver/flows'
import { ASKED, AUTOMATED, BROKEN, CHANGED, DRAWN, FAILING, PROJECT, REVIEWED, threadOf, UNUSED, WORKING } from './seed'
import { named, says, WORDS } from './words'

export interface Screen {
  /** Its case's name: `<area>--<screen>`, as a story's. */
  readonly name: string
  readonly what: string
  /** The home it is opened on: the seeded one, the one with what waits on the person, the one at work, or one no one has used. */
  readonly on: 'seeded' | 'waiting' | 'busy' | 'empty'
  readonly open: (app: App) => Promise<void>
  /** Opened anew at each size: where a scroll stands after a window's width changes is each engine's. */
  readonly anew?: true
  /** Puts away what it opened over the window. */
  readonly close?: (app: App) => Promise<void>
}

const escape =
  (times = 1) =>
  async ({ window }: App) => {
    for (let time = 0; time < times; time++) await window.keyboard.press('Escape')
    await expect(window.getByRole('dialog').or(window.getByRole('menu'))).toHaveCount(0)
  }

const project = async (window: Win, called = PROJECT) => {
  await window
    .getByRole('navigation', { name: 'Projects' })
    .getByRole('button', { name: named(called) })
    .first()
    .click()
  const back = window.getByRole('button', { name: named(`Back to ${called}`, 'is') })
  await expect(
    window
      .getByRole('heading', { name: named(called, 'is'), level: 1 })
      .or(back)
      .first(),
  ).toBeVisible()
  if (await back.isVisible()) await back.click()
  const tasks = window.getByRole('radiogroup', { name: 'View' }).getByRole('radio', { name: 'Tasks' })
  if ((await tasks.getAttribute('aria-checked')) !== 'true') await tasks.click()
}

const panes =
  (conversation: boolean, board: boolean, called = PROJECT) =>
  async ({ window }: App) => {
    await project(window, called)
    await showPanes(window, { conversation, board })
  }

const face =
  (title: string, name: RegExp) =>
  async ({ window }: App) => {
    // From its project, so its way back is the same whatever screen came before it.
    await project(window)
    await window.go(`#/threads/${threadOf(title)}`)
    // A task looked at before is kept, hidden, with a switch of its own.
    await expect(window.getByRole('heading', { name: named(title, 'has'), level: 1 }).filter({ visible: true })).toBeVisible()
    const radio = window.getByRole('radiogroup', { name: 'Face' }).filter({ visible: true }).getByRole('radio', { name })
    await radio.click()
    await expect(radio).toHaveAttribute('aria-checked', 'true')
  }

const settings = (section: string): Screen => ({
  name: `settings--${section}`,
  what: `Althar’s settings, ${section}`,
  on: 'seeded',
  open: async ({ window }) => {
    await window.go(`#/settings/${section}`)
    await expect(window.getByRole('navigation', { name: 'Settings', exact: true })).toBeVisible()
  },
})

const PROJECT_SECTIONS = ['General', 'Code and issues', 'Tasks', 'Rules', 'Running', 'Instructions', 'Notes']

const projectSettings = (section: string): Screen => ({
  name: `project-settings--${section.toLowerCase().replaceAll(' ', '-')}`,
  what: `The project’s settings, ${section}`,
  on: 'seeded',
  open: async ({ window }) => {
    await project(window)
    await window
      .getByRole('radiogroup', { name: 'View' })
      .getByRole('radio', { name: /^Settings/ })
      .click()
    await window
      .getByRole('navigation', { name: 'Project settings' })
      .getByRole('button', { name: new RegExp(`^${section}`) })
      .click()
  },
})

/** What a button of a project's rules opens in place of them, put away by its way back, the last button of their name. */
const inRules = (name: string, what: string, press: string): Screen => ({
  name,
  what,
  on: 'seeded',
  open: async (app) => {
    await projectSettings('Rules').open(app)
    await app.window.getByRole('button', { name: press, exact: true }).filter({ visible: true }).click()
    await expect(app.window.getByRole('button', { name: press, exact: true }).filter({ visible: true })).toHaveCount(0)
  },
  close: async ({ window }) => {
    await window.getByRole('button', { name: 'Rules', exact: true }).filter({ visible: true }).last().click()
  },
})

/**
 * What a press opens over a screen: a menu, a popover or a dialog, pressed by the name `press` has where it shows, and put
 * away by Escape.
 */
const over = (name: string, what: string, from: (app: App) => Promise<void>, press: string | RegExp, role: 'menu' | 'dialog'): Screen => ({
  name,
  what,
  on: 'seeded',
  open: async (app) => {
    await from(app)
    const button = app.window.getByRole('button', { name: press, exact: typeof press === 'string' }).filter({ visible: true })
    await button.first().click()
    await expect(app.window.getByRole(role).filter({ visible: true }).first()).toBeVisible()
  },
  close: escape(),
})

const view =
  (name: string) =>
  async ({ window }: App) => {
    await project(window)
    await window
      .getByRole('radiogroup', { name: 'View' })
      .getByRole('radio', { name: new RegExp(`^${name}`) })
      .click()
  }

/** A project's automations, and not the page of one left open there. */
const automations = async (app: App) => {
  await view('Automations')(app)
  const { window } = app
  const list = window.getByRole('button', { name: 'New automation' })
  const back = window.getByRole('button', { name: 'Automations', exact: true })
  await expect(list.or(back).first()).toBeVisible()
  if (await back.isVisible()) await back.click()
  await expect(list).toBeVisible()
}

const automation = async (app: App) => {
  await automations(app)
  await app.window.getByRole('button', { name: named(AUTOMATED, 'is') }).click()
  await expect(app.window.getByRole('heading', { name: 'Limits' })).toBeVisible()
}

const SETTINGS = [
  'agents',
  'mcp-servers',
  'skills',
  'instructions',
  'code-hosts',
  'tasks',
  'pull-requests',
  'computers',
  'this-mac',
  'notifications',
  'appearance',
  'editor-and-browser',
  'about',
]

export const SCREENS: ReadonlyArray<Screen> = [
  {
    name: 'home--home',
    what: 'Home',
    on: 'seeded',
    open: async ({ window }) => {
      await window.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ }).click()
      await expect(window.getByText('2 commits not shipped')).toBeVisible()
    },
  },
  { name: 'project--both', what: 'A project: its conversation and its board', on: 'seeded', open: panes(true, true) },
  { name: 'project--board', what: 'A project’s board alone', on: 'seeded', open: panes(false, true) },
  { name: 'project--conversation', what: 'A project’s conversation alone', on: 'seeded', open: panes(true, false) },
  {
    name: 'project--artifacts',
    what: 'A project’s artifacts',
    on: 'seeded',
    open: async ({ window }) => {
      await project(window)
      await window.getByRole('radiogroup', { name: 'View' }).getByRole('radio', { name: 'Artifacts' }).click()
    },
  },
  { name: 'project--automations', what: 'A project’s automations', on: 'seeded', open: automations },
  { name: 'project--automation', what: 'An automation’s page', on: 'seeded', open: automation },
  over('menus--automation-starts', 'What an automation starts on', automation, 'On a schedule', 'menu'),
  over('menus--automation-when', 'When an automation runs', automation, 'Every weekday at 9:00', 'menu'),
  {
    name: 'project--artifact',
    what: 'An artifact in its room',
    on: 'seeded',
    open: async (app) => {
      await view('Artifacts')(app)
      await app.window
        .getByRole('button', { name: named(says('artifact'), 'has') })
        .filter({ visible: true })
        .first()
        .click()
      await expect(app.window.getByRole('button', { name: 'Back to Artifacts' })).toBeVisible()
      // Native fetches the engine its pages run on, the first time (windows.ts).
      await expect.poll(async () => (await app.canvas.shown()) !== null, { timeout: 300_000 }).toBe(true)
      // What the thread shows of it is taken a moment after it is drawn, and once: here, light and wide, in both.
      await app.window.still()
      await Bun.sleep(3000)
    },
    close: async ({ window }) => {
      await window.getByRole('button', { name: 'Back to Artifacts' }).click()
    },
  },
  { name: 'task--thread', what: 'A task’s conversation', on: 'seeded', open: face(REVIEWED, /Conversation/) },
  {
    name: 'task--artifact-in-thread',
    what: 'A task’s conversation with an artifact in it',
    on: 'seeded',
    open: face(DRAWN, /Conversation/),
  },
  { name: 'task--graph', what: 'A task’s graph', on: 'seeded', open: face(REVIEWED, /Graph/) },
  { name: 'task--outputs', what: 'A task’s outputs', on: 'seeded', open: face(CHANGED, /Outputs/) },
  {
    name: 'task--file',
    what: 'A file a task changed, open',
    on: 'seeded',
    open: async (app) => {
      await face(CHANGED, /Outputs/)(app)
      await app.window
        .getByRole('button', { name: /^Open the diff of src\/refunds\.ts/ })
        .first()
        .click()
      await expect(app.window.getByRole('dialog', { name: 'Changes' })).toBeVisible()
    },
    close: escape(),
  },
  {
    name: 'menus--finder',
    what: 'The finder',
    on: 'seeded',
    open: async (app) => {
      await panes(true, true)(app)
      await app.window.keyboard.press('ControlOrMeta+k')
      await expect(app.window.getByRole('dialog', { name: 'Search' }).getByRole('combobox')).toBeVisible()
    },
    close: escape(),
  },
  {
    name: 'menus--finder-found',
    what: 'The finder, with what it found',
    on: 'seeded',
    open: async (app) => {
      await panes(true, true)(app)
      await app.window.keyboard.press('ControlOrMeta+k')
      const finder = app.window.getByRole('dialog', { name: 'Search' })
      await finder.getByRole('combobox').fill(WORDS?.finds ?? 'refund')
      await expect(finder.getByRole('option', { name: named(CHANGED, 'has') }).first()).toBeVisible()
    },
    close: escape(),
  },
  {
    name: 'menus--project-more',
    what: 'The menu of a project’s header',
    on: 'seeded',
    open: async (app) => {
      await panes(true, true)(app)
      await app.window.getByRole('button', { name: 'More', exact: true }).click()
      await expect(app.window.getByRole('menu', { name: 'More' })).toBeVisible()
    },
    close: escape(),
  },
  {
    name: 'menus--quick-settings',
    what: 'Althar’s settings from the foot of the window',
    on: 'seeded',
    open: async (app) => {
      await panes(true, true)(app)
      await app.window.getByRole('button', { name: /^Althar settings/ }).click()
      await expect(app.window.getByRole('button', { name: /^All settings/ })).toBeVisible()
    },
    close: async ({ window }) => {
      await window.keyboard.press('Escape')
      await expect(window.getByRole('button', { name: /^All settings/ })).toHaveCount(0)
    },
  },
  {
    name: 'menus--computers',
    what: 'The menu of computers',
    on: 'seeded',
    open: async (app) => {
      await panes(true, true)(app)
      await app.window.getByRole('button', { name: 'Computers', exact: true }).first().click()
      await expect(app.window.getByRole('menu').first()).toBeVisible()
    },
    close: escape(),
  },
  over('menus--coordinator-model', 'Who the coordinator runs on', panes(true, false), /^Coordinator: /, 'dialog'),
  over('menus--microphone', 'The microphones, from the composer', panes(true, false), 'Choose the microphone', 'menu'),
  over('menus--branch', 'The branch tasks work toward', panes(true, true), 'main', 'dialog'),
  over('menus--run', 'What the project runs', panes(true, true), 'Run', 'dialog'),
  over('menus--machine', 'How busy this computer is', panes(true, true), /^CPU /, 'dialog'),
  over('menus--task-more', 'The menu of a task’s header', face(REVIEWED, /Conversation/), 'More for this task', 'menu'),
  over('menus--task-parts', 'A task’s parts', face(REVIEWED, /Conversation/), /^Parts, /, 'dialog'),
  over('menus--task-lead', 'Who leads a task', face(REVIEWED, /Conversation/), /^Lead: /, 'dialog'),
  over('menus--ship-route', 'How far Ship goes', face(CHANGED, /Outputs/), 'How far it goes', 'menu'),
  {
    name: 'dialogs--connect-a-workspace',
    what: 'Connect a workspace',
    on: 'seeded',
    open: async (app) => {
      await panes(true, true)(app)
      await app.window.getByRole('button', { name: 'Computers', exact: true }).first().click()
      await app.window.getByRole('menuitem', { name: 'Connect a workspace…', exact: true }).click()
      await expect(app.window.getByRole('dialog')).toBeVisible()
    },
    close: escape(),
  },
  {
    name: 'dialogs--remove-a-project',
    what: 'Remove a project',
    on: 'seeded',
    open: async (app) => {
      await projectSettings('General').open(app)
      await app.window.getByRole('navigation', { name: 'Project settings' }).getByRole('button', { name: 'Remove from Althar…' }).click()
      await expect(app.window.getByRole('dialog')).toBeVisible()
    },
    close: escape(),
  },
  ...PROJECT_SECTIONS.map(projectSettings),
  inRules('project-settings--rules-command', 'A command being given a rule', 'Add a command'),
  inRules('project-settings--rules-full-access', 'The commands that run outside the sandbox', 'Show full access'),
  inRules('project-settings--rules-sites', 'The sites reached without asking', 'Show sites without asking'),
  ...SETTINGS.map(settings),
  {
    name: 'news--althar',
    what: 'What’s new in Althar',
    on: 'seeded',
    open: async ({ window }) => {
      await window.go('#/althar')
    },
  },
  // The last: its tab stays, with a mark of its own.
  {
    name: 'project--new',
    what: 'A new project',
    on: 'seeded',
    open: async ({ window }) => {
      await window.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: 'New project' }).click()
      // Its colour is one at random until one is picked.
      await window.getByRole('radio', { name: 'Moss' }).click()
      await window.blur()
    },
  },
  {
    name: 'waiting--home',
    what: 'Home, with a question and a failed step waiting',
    on: 'waiting',
    open: async ({ window }) => {
      await window.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ }).click()
      await expect(window.getByRole('region', { name: 'Needs you' }).getByText(named(BROKEN)).first()).toBeVisible()
    },
  },
  { name: 'waiting--project', what: 'A project with both waiting on its board', on: 'waiting', open: panes(true, true) },
  { name: 'waiting--question', what: 'A question waiting, in its task', on: 'waiting', open: face(ASKED, /Conversation/) },
  { name: 'waiting--failed-step', what: 'A step that failed, in its task', on: 'waiting', open: face(BROKEN, /Conversation/) },
  { name: 'waiting--failed-step-graph', what: 'A step that failed, in its graph', on: 'waiting', open: face(BROKEN, /Graph/) },
  { name: 'waiting--empty-project', what: 'A project nothing was asked of', on: 'waiting', open: panes(true, true, UNUSED) },
  { name: 'waiting--empty-board', what: 'The board of a project nothing was asked of', on: 'waiting', open: panes(false, true, UNUSED) },
  {
    name: 'busy--home',
    what: 'Home, with a task at work',
    on: 'busy',
    open: async ({ window }) => {
      await window.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ }).click()
      await expect(window.getByText('2 tasks in progress')).toBeVisible()
      // Who answers, once its agent has said its models, which a window opened a moment ago may still learn again.
      const answers = window.getByRole('button', { name: 'Chat: Claude Small Medium' })
      await expect(answers).toBeVisible()
      await Bun.sleep(2000)
      await expect(answers).toBeVisible()
    },
  },
  { name: 'busy--project', what: 'A project with a task at work and a failed check', on: 'busy', open: panes(true, true) },
  {
    name: 'busy--scrolled-up',
    what: 'A long conversation, scrolled up',
    on: 'busy',
    anew: true,
    open: async (app) => {
      await panes(true, false)(app)
      const { window } = app
      // From its end, wherever it was left.
      const latest = window.getByRole('button', { name: 'Latest', exact: true }).filter({ visible: true })
      if (await latest.isVisible()) await latest.click()
      await expect(latest).toHaveCount(0)
      await window.still()
      await window.mouse.move(400, 300)
      for (let time = 0; time < 5; time++) {
        await window.mouse.wheel(0, -410)
        await window.still()
      }
      await expect(latest).toBeVisible()
    },
  },
  { name: 'busy--working', what: 'A task at work', on: 'busy', open: face(WORKING, /Conversation/) },
  { name: 'busy--working-graph', what: 'A task at work, its graph', on: 'busy', open: face(WORKING, /Graph/) },
  { name: 'busy--failed-check', what: 'A task whose check failed', on: 'busy', open: face(FAILING, /Conversation/) },
  { name: 'busy--failed-check-outputs', what: 'What a task made, its check failed', on: 'busy', open: face(FAILING, /Outputs/) },
  {
    name: 'busy--computers',
    what: 'Althar’s settings, computers, a worker offline',
    on: 'busy',
    open: async ({ window }) => {
      await window.go('#/settings/computers')
      await expect(window.getByRole('button', { name: /^Linux worker/ })).toBeVisible()
    },
  },
  {
    name: 'busy--worker',
    what: 'A worker that is offline',
    on: 'busy',
    open: async ({ window }) => {
      await window.go('#/settings/computers')
      await window.getByRole('button', { name: /^Linux worker/ }).click()
      await expect(window.getByRole('region', { name: / is offline$/ })).toBeVisible()
    },
    close: async ({ window }) => {
      await window.getByRole('main').getByRole('button', { name: 'Computers' }).click()
    },
  },
  {
    name: 'welcome--tour',
    what: 'The welcome’s first step',
    on: 'empty',
    open: async ({ window }) => {
      await expect(
        window
          .getByRole('button', { name: 'Next', exact: true })
          .or(window.getByRole('button', { name: /^Use Althar on this / }))
          .first(),
      ).toBeVisible()
      // On the web its button takes the focus only where the launch has played over it by then.
      await window.blur()
    },
  },
  { name: 'welcome--agents', what: 'The welcome’s agents', on: 'empty', open: ({ window }) => pastTheTour(window) },
  {
    name: 'welcome--project',
    what: 'The welcome’s first project',
    on: 'empty',
    open: async ({ window }) => {
      const on = window.getByRole('button', { name: /^Continue/ })
      if (await on.isVisible()) await on.click()
      await expect(window.getByRole('button', { name: /Choose a folder/ })).toBeVisible()
    },
  },
]
