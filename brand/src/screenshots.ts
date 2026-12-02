/*
 * The app's screens as pictures, taken from the UI package's Storybook, where
 * every screen is drawn on the demo cast (Meridian, Halyard, Tessera): the
 * same data every time, so a new run changes only what the interface changed.
 * `bun run export:screenshots` takes them; they are not drawn from code, so
 * they are not part of `bun run export`.
 */

export interface Screenshot {
  file: string
  /** The story's id in Storybook. */
  story: string
  width: number
  height: number
  /** What it shows, for the README table. */
  shows: string
  /** Cut to what the story paints, with a margin of the ground round it, rather than the whole viewport: for a piece of a screen. */
  crop?: boolean
  /** In the framed copy, a window bar above it, for a screen that doesn't draw the window's own. */
  bar?: boolean
  /**
   * Cut to one card the screen stands on a light of its own (the first run's
   * card, on the window's Aurora), and framed as that card alone: on the
   * night wallpaper, the light isn't shown twice. The card's selector, and its
   * corners' radius, which the frame keeps.
   */
  card?: { selector: string; radius: number }
}

/** The wallpaper the framed copies stand on: Aurora at night, its light rising behind each window. */
export const FRAME_WALLPAPER = 'wallpaper/aurora-dark-display.jpg'

export const SCREENSHOTS: readonly Screenshot[] = [
  {
    file: 'project-home',
    story: 'screens-projecthome--busy',
    /* Wider than the others, so the conversation and the board each have room. */
    width: 1680,
    height: 1010,
    shows: "A project's home: the coordinator's conversation, with its plan, beside the board",
  },
  {
    file: 'home',
    story: 'screens-home--busy',
    width: 1440,
    height: 900,
    shows: 'The home: what needs you, what is running, and what happened since you looked',
  },
  {
    file: 'board',
    bar: true,
    story: 'board-board--default',
    width: 1440,
    height: 900,
    shows: "A project's board: up next, running, needs you, settled",
  },
  {
    file: 'project-rules',
    bar: true,
    story: 'screens-projectrules--at-rest',
    width: 1440,
    height: 900,
    shows: 'Project rules: when agents need a yes',
  },
  {
    file: 'first-run',
    story: 'screens-welcome--signed-in',
    card: { selector: 'section', radius: 18 },
    /* A smaller window, so the card holds its agents without room to spare. */
    width: 1040,
    height: 720,
    shows: "First run's card: the agents you already pay for, each signed in on its own plan",
  },
  {
    file: 'canvas',
    story: 'screens-windows--task-with-a-canvas',
    width: 1440,
    height: 900,
    shows: 'A task with its canvas beside it: the launch page its lead drew, at the version that answers a comment',
  },
  {
    file: 'browser',
    story: 'screens-windows--task-with-the-browser',
    width: 1440,
    height: 900,
    shows: 'A task with the browser beside it: the page its run serves, and the lead trying the fix on it',
  },
  {
    file: 'automations',
    story: 'screens-windows--project-automations',
    /* Small, so the cards fill it. */
    width: 1280,
    height: 860,
    shows: "A project's automations: work that starts itself, on a schedule, and how each has run",
  },
  {
    file: 'review-code',
    story: 'screens-windows--review-in-the-code',
    width: 1440,
    height: 900,
    shows: "A review's findings in the code, over the task: the files they name, worst first, each finding under its line",
  },
  {
    file: 'plan',
    story: 'coordinator-tasklaunch--in-the-conversation',
    width: 960,
    height: 900,
    shows: "What you asked, the coordinator's answer, and its plan: who does each step, starting on its own unless you change it",
    crop: true,
  },
  {
    file: 'graph',
    story: 'screens-windows--task-as-a-graph',
    /* Short, as the graph's lanes are: a window of it, without the empty ground below them. */
    width: 1440,
    height: 600,
    shows: 'A task as a graph: a lane for each agent, and a card for each step, round until the review passes',
  },
  {
    file: 'dictation',
    story: 'composer-composer--dictating-word-by-word',
    /* Narrow, as a composer beside a conversation, so its words read in a table cell; any narrower and the wallpaper's mark shows above it. */
    width: 760,
    height: 400,
    shows: 'Dictating to a lead: your voice as bars, and the words arriving in the field as you say them',
    crop: true,
  },
  {
    file: 'review',
    story: 'thread-review--settled-open',
    width: 960,
    height: 900,
    shows: 'A review settled: what the reviewers found, and what the lead fixed or set aside',
    crop: true,
  },
]

/** Where a story is shown, on a Storybook served at `origin`, in the app's light unless `theme` says dark. */
export const storyUrl = (origin: string, story: string, theme: 'light' | 'dark' = 'light'): string =>
  `${origin}/iframe.html?id=${story}&viewMode=story${theme === 'dark' ? '&globals=theme:dark' : ''}`
