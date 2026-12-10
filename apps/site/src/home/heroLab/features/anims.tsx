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

/*
 * PROTOTYPE (heroLab): the night site's twelve drawn features (bodies/desktop:
 * the bento's five drawn fragments and its seven drawings), each in its
 * light tone now, with a name of a few words and a line under ten, for the
 * compositions to lay out. Areas group them for the tabs and the rows.
 */

export interface Drawn {
  name: string
  line: string
  draw: () => ReactNode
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
} as const satisfies Record<string, Drawn>

export type AnimId = keyof typeof ANIMS
export const ALL = Object.keys(ANIMS) as AnimId[]

export const AREAS: readonly { name: string; items: readonly AnimId[] }[] = [
  { name: 'Agents', items: ['worktrees', 'accounts', 'skills', 'servers'] },
  { name: 'Shipping', items: ['conflicts', 'queue', 'automations'] },
  { name: 'Around you', items: ['workspaces', 'canvas', 'voice'] },
  { name: 'Your machine', items: ['load', 'storage'] },
]
