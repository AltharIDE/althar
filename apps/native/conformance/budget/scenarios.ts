/*
 * The scenarios the memory budget is measured on (docs/plans/native.md, "C4. Budgets"): each a profile seeded as the
 * desktop's end-to-end specs seed theirs (seed.ts), the screen the app is brought to, and what the person then does
 * there, said as a person does it, so each app's driver takes the same steps its own way (electron.ts, native.ts).
 */

/** What a person does to reach a screen, or on it. */
export type Step =
  /** Opens a project, by its name. */
  | { readonly do: 'project'; readonly name: string }
  /** Shows these of the project's panes, from its header's ⋯: its conversation with its coordinator, and its board. */
  | { readonly do: 'panes'; readonly conversation: boolean; readonly board: boolean }
  /** Opens a task's conversation, by its title. */
  | { readonly do: 'task'; readonly title: string }
  /** Opens the diff of a file the task on show changed, from its outputs, rendered. */
  | { readonly do: 'changed file'; readonly path: string }
  /** Scrolls the thread on show back to its first item, each earlier page read as it nears the top, then down to its end. */
  | { readonly do: 'scroll through' }

export interface Scenario {
  readonly name: string
  /** What the profile holds and what is on show, in a sentence. */
  readonly what: string
  /** How the profile is seeded (seed.ts). */
  readonly seed: 'thread' | 'history' | 'startup' | 'tasks' | 'pictures' | 'busy' | 'full'
  /** From the window as it opens to the screen measured. */
  readonly screen: ReadonlyArray<Step>
  /** What is done on the screen before it is measured again, where the scenario has something; and the phase's name. */
  readonly interaction?: { readonly name: string; readonly steps: ReadonlyArray<Step> }
  /** At most this many MB, the window side's largest sample in any phase, beside the share of Electron's every scenario has. */
  readonly ceiling?: number
}

/** The native window side's median, at most this share of Electron's on the same scenario, in every phase. */
export const SHARE = 0.45

/** The project the specs make, from the repository `repository()` makes (apps/desktop/tests/repository.ts). */
export const KESTREL = 'kestrel'

/** The spike's task (docs/research/native-spike.md). */
export const SPIKE_TASK = 'Smaller Althar in memory'

/** earlierTurns.spec.ts's task. */
export const HISTORY_TASK = 'History scrolling'

/** markdown.spec.ts's task, whose change is to this repository's own README, with the pictures it shows. */
export const README_TASK = 'Say it is early'

/** The tasks of `full` with a conversation, the first two long and the others opened once each. */
export const TALKED_TASKS = [
  'Keep the checkout honest',
  'Answer a refused payment',
  ...Array.from({ length: 6 }, (_, i) => `Look into report ${i + 1}`),
]

/** The ten tasks of `ten-tasks`. */
export const TEN_TASKS = Array.from({ length: 10 }, (_, i) => `Budget task ${i + 1}`)

const scrollThrough = { name: 'scrolled', steps: [{ do: 'scroll through' }] } as const

export const SCENARIOS: ReadonlyArray<Scenario> = [
  {
    name: 'thread-282',
    what: 'One task whose thread is the spike’s 282 items, open on its conversation; then scrolled to its first item and back.',
    seed: 'thread',
    screen: [
      { do: 'project', name: KESTREL },
      { do: 'task', title: SPIKE_TASK },
    ],
    interaction: scrollThrough,
  },
  {
    name: 'board-1200',
    what: 'The startup profile: 24 projects, 1,200 tasks and their threads, 48 open; the first project’s board open, alone.',
    seed: 'startup',
    screen: [
      { do: 'project', name: 'Project 1' },
      { do: 'panes', conversation: false, board: true },
    ],
  },
  {
    name: 'earlier-400',
    what: 'A task whose thread has 400 more turns, as earlierTurns.spec.ts seeds it, open at its latest; then scrolled through all of it.',
    seed: 'history',
    screen: [
      { do: 'project', name: KESTREL },
      { do: 'task', title: HISTORY_TASK },
    ],
    interaction: scrollThrough,
  },
  {
    name: 'ten-tasks',
    what: 'Ten finished tasks, each one’s conversation opened in turn, the last one on show.',
    seed: 'tasks',
    screen: [{ do: 'project', name: KESTREL }, ...TEN_TASKS.map((title) => ({ do: 'task', title }) as const)],
    ceiling: 220,
  },
  {
    name: 'readme-pictures',
    what: 'A finished task’s change to this repository’s README, rendered: its ten moving pictures and its stills, the first on show.',
    seed: 'pictures',
    screen: [
      { do: 'project', name: KESTREL },
      { do: 'task', title: README_TASK },
      { do: 'changed file', path: 'README.md' },
    ],
  },
]

/** What presses.ts alone measures: held to nothing, and none of the budget's. */
const PRESSED: ReadonlyArray<Scenario> = [
  {
    name: 'board-200',
    what: 'A board of 200 cards, half of them settled, beside its coordinator’s conversation of 400 turns, both on show.',
    seed: 'busy',
    screen: [
      { do: 'project', name: KESTREL },
      { do: 'panes', conversation: true, board: true },
    ],
  },
  {
    name: 'full',
    what: 'What a person has after months: 2,000 tasks and chats in 25 projects, one with 60 plans up next, eight tasks talked with, its coordinator’s conversation of 280 items, and a change of 40 files.',
    seed: 'full',
    screen: [{ do: 'project', name: KESTREL }],
  },
]

export const scenarioNamed = (name: string): Scenario | undefined => [...SCENARIOS, ...PRESSED].find((one) => one.name === name)
