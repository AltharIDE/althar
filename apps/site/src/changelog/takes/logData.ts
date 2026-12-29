/*
 * What the flight log adds to the changelog's content (src/content/changelog.ts),
 * kept here so that file stays the one the release notes are copied into:
 * when each release went out, to the second, from GitHub; and each
 * release's highlights, the changes it leads with, in the notes' own facts,
 * with the pictures that show them.
 */

/** When each release was published on GitHub: kept with the release notes, since every page that names a release goes by it. */
export { PUBLISHED } from '../../content/published'

/** The pictures the highlights are shown with (LogPictures.tsx). */
export type Picture =
  | 'eventAutomations'
  | 'steady'
  | 'design'
  | 'home'
  | 'undo'
  | 'browser'
  | 'canvas'
  | 'findings'
  | 'automations'
  | 'plans'
  | 'windows'
  | 'reviewer'
  | 'report'
  | 'run'
  | 'evidence'
  | 'plan'

export interface Highlight {
  /** The feature, named plainly. */
  title: string
  /** Why it matters, in a line or two. */
  why: string
  picture: Picture
  /** The release's changes it stands for, by their place in its list: its entry's lines leave them out. */
  covers: readonly number[]
}

/**
 * Each release's highlights, the first its lead. The newest release's lead
 * opens the page, so its entry shows the rest and keeps the lead's lines.
 */
export const HIGHLIGHTS: Record<string, readonly Highlight[]> = {
  '0.13.0': [
    {
      title: 'Automations, supercharged',
      why: 'An automation no longer waits for a time of day. A pull request opens, new commits land, main goes red, a bug is filed: sixteen events on your code host and tracker each start one, and it gets to work before you’ve looked.',
      picture: 'eventAutomations',
      covers: [0, 1, 6],
    },
  ],
  // A quieter release: its headline is the polish, and it stands for no one line.
  '0.12.0': [
    {
      title: 'Steadier and faster',
      why: 'A release for what you meet every day. Tasks open and switch sooner, Needs you shows only what needs you, and checks, reviews and the merge queue go on where they used to stall, or say why they stopped.',
      picture: 'steady',
      covers: [],
    },
  ],
  // A launch: the headline is the release's own title, said once, and it stands for no one line.
  '0.11.0': [
    {
      title: 'Introducing Althar Design',
      why: 'Ask for a screen, a page or a few directions, and an agent draws them in a room of their own. Point at what you’d change and the next version answers, then download the board you want.',
      picture: 'design',
      covers: [],
    },
  ],
  '0.10.0': [
    {
      title: 'Your own workers',
      why: 'Add a Linux machine of yours, and your tasks’ agents run there, with their setup, tests and dev servers. Your Mac stays free, and the commits come back to it.',
      picture: 'home',
      covers: [0],
    },
  ],
  '0.9.0': [
    {
      title: 'Undo, files and all',
      why: 'Take back a message you sent a task in its own worktree: it and every reply after it leave the conversation, the files those turns changed go back as they were, and your prompt returns to the draft, to ask again another way.',
      picture: 'undo',
      covers: [0],
    },
  ],
  '0.8.0': [
    {
      title: 'A browser, built in',
      why: 'Your task’s app opens beside the conversation. Point at anything on the page and comment on it, and the lead clicks, types and takes screenshots in that same page to check what it built.',
      picture: 'browser',
      covers: [0, 1, 2],
    },
    {
      title: 'Canvases',
      why: 'Leads draw pages, mockups, diagrams and charts beside the conversation. Comment on one, and the next version answers it. Every version stays in the project’s Artifacts.',
      picture: 'canvas',
      covers: [3, 4],
    },
  ],
  '0.7.0': [
    {
      title: 'Reviews, supercharged',
      why: 'Every finding sits at the line it’s about, with what the lead did: fixed, with its commit, or kept, with why. And the pull request says who reviewed it, in how many passes, with screenshots of what was built.',
      picture: 'findings',
      covers: [0, 1, 2],
    },
  ],
  '0.6.0': [
    {
      title: 'Automations',
      why: 'Work that starts by itself: a nightly dependency check, a Monday look at open pull requests, a morning triage. Each run is a task you can open, on your plans, while Althar is open.',
      picture: 'automations',
      covers: [0],
    },
    {
      title: 'Plan usage, and dark mode',
      why: 'A gauge in the window’s bar, each agent’s windows and when they reset, and new work starting on the account with the most room. And for the evenings, a warm dark made from Althar’s own paper.',
      picture: 'plans',
      covers: [1, 2],
    },
  ],
  '0.5.0': [
    {
      title: 'Windows, and seven more agents',
      why: 'An installer for x64 that installs for you alone and updates itself; it isn’t signed yet, so SmartScreen warns the first time: More info, then Run anyway. And seven more agents, each kept asking before it acts.',
      picture: 'windows',
      covers: [0, 1],
    },
  ],
  '0.4.1': [
    {
      title: 'Pull requests written for a reviewer',
      why: 'Each one Althar opens says why, what changed and how it was checked, in your repository’s template where it has one.',
      picture: 'reviewer',
      covers: [2],
    },
  ],
  '0.4.0': [
    {
      title: 'Report a problem',
      why: 'From the app’s menu, quick settings or a stuck step. What you write goes with a screenshot and Althar’s logs, with folders, names and keys taken out.',
      picture: 'report',
      covers: [0],
    },
  ],
  '0.3.0': [
    {
      title: 'Run many things',
      why: 'Run is split: a press starts the first thing, and its list starts or stops any of them, each with where it answers.',
      picture: 'run',
      covers: [0],
    },
  ],
  '0.2.0': [
    {
      title: 'Evidence',
      why: 'A finished task shows what it built, the screenshots and test runs its lead showed, and anything it couldn’t check. The reviewer reads the evidence too.',
      picture: 'evidence',
      covers: [0],
    },
  ],
  '0.1.0': [
    {
      title: 'The coordinator',
      why: 'Open a folder as a project and say what you want changed. Its coordinator plans tasks, each with a lead that implements it and a review.',
      picture: 'plan',
      covers: [0],
    },
  ],
}
