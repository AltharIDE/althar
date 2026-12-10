import type { ReactNode } from 'react'

import {
  CanvasDrawing,
  LoadDrawing,
  QueueDrawing,
  ServersDrawing,
  SkillsDrawing,
  StorageDrawing,
  VoiceDrawing,
} from '../../bodies/desktop/Drawings'
import { Fragment } from '../../bodies/desktop/Fragment'
import accounts from '../../bodies/desktop/styled/d-accounts.html?raw'
import automations from '../../bodies/desktop/styled/d-automations.html?raw'
import conflicts from '../../bodies/desktop/styled/d-conflicts.html?raw'
import workspaces from '../../bodies/desktop/styled/d-workspaces.html?raw'
import worktrees from '../../bodies/desktop/styled/d-worktrees.html?raw'
import k from './catalog.module.css'

/*
 * PROTOTYPE (heroLab): the features the takes draw on, each with its name,
 * the question a newcomer asks of it, its line and its picture: the earlier
 * page's drawings, every one in its light tone, so the page stays on paper.
 * The words are the earlier page's, as its tiles say them.
 */

export interface Feature {
  /** The quiet half, then the beat. */
  name: readonly [string, string]
  ask: string
  line: string
  picture: () => ReactNode
}

const drawn = (source: string) => () => <Fragment source={source} tone="light" className={k.stage} />

export const FEATURES = {
  worktrees: {
    name: ['Ten at once.', 'None in each other’s way.'],
    ask: 'Can I run more than one agent at a time?',
    line: 'Run as many tasks as you like side by side, each in a worktree of its own. No two agents ever work in the same files.',
    picture: drawn(worktrees),
  },
  accounts: {
    name: ['Every plan you have.', 'One agent.'],
    ask: 'What happens when my plan runs out?',
    line: 'Sign Claude Code, Codex or OpenCode in once for each plan you pay for. When one runs out, Althar goes on with the next, in the order you set.',
    picture: drawn(accounts),
  },
  conflicts: {
    name: ['Conflicts,', 'settled.'],
    ask: 'What if two of them change the same thing?',
    line: 'Agents work fast, and merging shouldn’t be what holds them up. Each lead settles its own conflicts; only the odd one needs you.',
    picture: drawn(conflicts),
  },
  canvas: {
    name: ['It draws it out.', 'You mark it up.'],
    ask: 'Can I see it before it’s built?',
    line: 'Leads draw pages and diagrams on the canvas; comment, and the next version answers.',
    picture: () => <CanvasDrawing light />,
  },
  automations: {
    name: ['Work that', 'starts itself.'],
    ask: 'Can it start work without me?',
    line: 'Ask once, for a time or for when something happens. It runs on your computer while Althar is open, and not until you turn it on.',
    picture: drawn(automations),
  },
  workspaces: {
    name: ['Every workspace,', 'side by side.'],
    ask: 'My issues live in Linear, Jira and GitHub.',
    line: 'Day job on Linear, a client on Jira, side projects on GitHub? Plug them all in, and every issue lands in the right project.',
    picture: drawn(workspaces),
  },
  skills: {
    name: ['One set of skills.', 'Every agent.'],
    ask: 'Do I set each agent up again?',
    line: 'Add a skill once; Claude Code, Codex and OpenCode all get it.',
    picture: () => <SkillsDrawing light />,
  },
  voice: {
    name: ['Say it.', 'Don’t type it.'],
    ask: 'Do I have to type it all out?',
    line: 'Dictate to the coordinator or any task, transcribed on your computer.',
    picture: () => <VoiceDrawing light />,
  },
  queue: {
    name: ['Merge queues,', 'in order.'],
    ask: 'How do stacked changes land?',
    line: 'Stacked changes merge bottom-up, through your host’s merge queue.',
    picture: () => <QueueDrawing light />,
  },
  servers: {
    name: ['MCP servers,', 'set up once.'],
    ask: 'And my MCP servers?',
    line: 'Add a server once, and it’s written into every agent’s own config.',
    picture: () => <ServersDrawing light />,
  },
  load: {
    name: ['Your machine,', 'at a glance.'],
    ask: 'How much of my computer do they take?',
    line: 'What each task takes of your CPU and memory, live.',
    picture: () => <LoadDrawing light />,
  },
  storage: {
    name: ['Disk space,', 'looked after.'],
    ask: 'Won’t all those worktrees fill my disk?',
    line: 'Finished tasks’ folders go when they’re done; anything unpushed stays.',
    picture: () => <StorageDrawing light />,
  },
} as const satisfies Record<string, Feature>

export type FeatureId = keyof typeof FEATURES
