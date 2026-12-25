import { SETTINGS_SECTIONS, settingsSectionOf } from '@althar/contracts'
import type { IconName } from '@althar/ui/foundations'
import { words } from '@althar/words'

import { device } from '../../../shared/words/device'

/*
 * Althar's settings, by what each is about, as the Settings tab lists them
 * down its side and its address names them: the person's Althar account, as
 * the card on top of the side opens it (in this computer's own window only,
 * since another workspace's would be that workspace's); the agents and the code hosts
 * Althar works with, the MCP servers and skills the agents are given, and
 * the person's own instructions they follow;
 * then how its work goes (tasks, pull requests), where it runs (the workspace's
 * computers), its own ways (work on this computer, notifications, how it
 * looks, the editor and the pages beside conversations); then which Althar
 * this is. A setting to come goes in the
 * section it is about, and a section to come between those it sits among.
 */

/** As contracts lists them, so the agents' read_settings names the same sections (ADR-097). */
export const SECTIONS = SETTINGS_SECTIONS

export type Section = (typeof SECTIONS)[number]

export const isSection = (value: unknown): value is Section =>
  typeof value === 'string' && (SECTIONS as ReadonlyArray<string>).includes(value)

/** The section an address names, an old one included: where its settings went (`MOVED_SETTINGS_SECTIONS`); undefined for anything else. */
export const sectionOf = (value: unknown): Section | undefined => settingsSectionOf(value)

/** A setting another section sends the person to, brought into view and lit for a moment: the task folders' row, from About's Free up space. */
export type SettingsFocus = 'task-folders'

/** The section the Settings tab opens on, before it has been on one. */
export const FIRST_SECTION: Section = 'agents'

/** The sections in their groups, a little apart down the side. */
export const GROUPS: ReadonlyArray<ReadonlyArray<Section>> = [
  ['agents', 'mcp-servers', 'skills', 'instructions', 'code-hosts'],
  ['tasks', 'pull-requests', 'computers', 'this-mac', 'notifications', 'appearance', 'editor-and-browser'],
  ['about'],
]

/** What a workspace keeps, in a window on it: its agents and what they're given, how its tasks go, where they run. */
export const HOME_SECTIONS: ReadonlyArray<Section> = [
  'agents',
  'mcp-servers',
  'skills',
  'instructions',
  'code-hosts',
  'tasks',
  'pull-requests',
  'computers',
]
/** What this computer keeps, whichever workspace its window is on: how Althar works and looks here. */
export const CLIENT_SECTIONS: ReadonlyArray<Section> = ['this-mac', 'notifications', 'appearance', 'editor-and-browser']

/** A group down the side: under a heading, in a window on another computer's workspace; else as GROUPS has it. */
export type SectionGroup =
  | ReadonlyArray<Section>
  | { readonly title: string; readonly note?: string; readonly sections: ReadonlyArray<Section> }

/**
 * The groups down the side. In a window on another computer's workspace, that workspace's sections under its name, then this
 * computer's under This Mac, About among them; in this computer's own window, as GROUPS has them.
 */
export const groupsFor = (workspace: { readonly remote: boolean; readonly name: string }): ReadonlyArray<SectionGroup> =>
  workspace.remote
    ? [
        { title: workspace.name, sections: HOME_SECTIONS },
        // Which Althar this is, its updates and what it reports are this computer's own too.
        { title: device.This, sections: [...CLIENT_SECTIONS, 'about'] },
      ]
    : GROUPS

const titles = words.app.settings.sections

export const sectionText: Readonly<Record<Section, { readonly title: string; readonly icon: IconName }>> = {
  account: { title: titles.account, icon: 'session' },
  agents: { title: titles.agents, icon: 'agents' },
  'mcp-servers': { title: titles['mcp-servers'], icon: 'plug' },
  skills: { title: titles.skills, icon: 'knowledge' },
  instructions: { title: titles.instructions, icon: 'pencil' },
  'code-hosts': { title: titles['code-hosts'], icon: 'branch' },
  tasks: { title: titles.tasks, icon: 'work' },
  'pull-requests': { title: titles['pull-requests'], icon: 'pr' },
  computers: { title: titles.computers, icon: 'worker' },
  'this-mac': { title: titles['this-mac'](device.this), icon: 'load' },
  notifications: { title: titles.notifications, icon: 'bell' },
  appearance: { title: titles.appearance, icon: 'image' },
  'editor-and-browser': { title: titles['editor-and-browser'], icon: 'file' },
  about: { title: titles.about, icon: 'down' },
}
