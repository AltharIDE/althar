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
import k from './Anim.module.css'
import { HomesDrawing, WorkersDrawing } from './Machines'

/*
 * PROTOTYPE (heroLab): the night site's twelve drawn features (bodies/desktop:
 * the bento's five drawn fragments and its seven drawings), each in its
 * light tone now, and the two newest, workers and homes (Machines.tsx), each
 * with a name of a few words and a line under ten, and a tag where it is
 * still new.
 */

export interface Drawn {
  name: string
  line: string
  draw: () => ReactNode
  /** A word by its name, for what is still new: its stage. */
  tag?: string
}

const drawn = (source: string) => () => <Fragment source={source} tone="light" className={k.stage} />

export const ANIMS = {
  worktrees: { name: 'Ten at once', line: 'Each task in a worktree of its own.', draw: drawn(worktrees) },
  accounts: { name: 'Every plan you pay for', line: 'When one runs out, the next takes over.', draw: drawn(accounts) },
  conflicts: { name: 'Conflicts, settled', line: 'Each lead resolves its own.', draw: drawn(conflicts) },
  automations: { name: 'Automations', line: 'Work that starts on a schedule.', draw: drawn(automations) },
  workspaces: { name: 'Every workspace', line: 'Linear, Jira and GitHub, side by side.', draw: drawn(workspaces) },
  canvas: { name: 'Canvases', line: 'Draw the page, then mark it up.', draw: () => <CanvasDrawing light /> },
  voice: { name: 'Voice', line: 'Dictate, transcribed on your computer.', draw: () => <VoiceDrawing light /> },
  queue: { name: 'Merge queues', line: 'Stacked changes land in order.', draw: () => <QueueDrawing light /> },
  skills: { name: 'Skills, set once', line: 'Every agent gets them.', draw: () => <SkillsDrawing light /> },
  servers: { name: 'MCP servers, set once', line: 'Written into each agent’s config.', draw: () => <ServersDrawing light /> },
  load: { name: 'Your machine', line: 'CPU and memory, task by task.', draw: () => <LoadDrawing light /> },
  storage: { name: 'Disk space', line: 'Finished folders go; unpushed work stays.', draw: () => <StorageDrawing light /> },
  workers: { name: 'Workers', line: 'Tasks run on Linux machines of yours.', draw: () => <WorkersDrawing />, tag: 'Experimental' },
  homes: { name: 'Homes', line: 'Work goes on while your laptop sleeps.', draw: () => <HomesDrawing />, tag: 'Experimental' },
} as const satisfies Record<string, Drawn>

export const tagOf = (id: AnimId): string | undefined => (ANIMS[id] as Drawn).tag

export type AnimId = keyof typeof ANIMS
export const ALL = Object.keys(ANIMS) as AnimId[]
