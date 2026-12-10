import type { IconName } from '@althar/ui/foundations'

import type { Region, ShotId } from './screens'

/*
 * PROTOTYPE (heroLab): the features the takes list, each said short enough to
 * read at a glance: a name of a few words, a line under ten, and the kit's
 * icon for it. The six with a picture name the part of a real screen it is.
 */

export interface Feature {
  name: string
  line: string
  icon: IconName
  /** For the cards: the part of a real screen that shows it, as wide as 16 to 10. */
  shows?: { shot: ShotId; region: Region }
}

export const FEATURES = {
  together: {
    name: 'Ten at once',
    line: 'Each task in a worktree of its own.',
    icon: 'branch',
    shows: { shot: 'project-home', region: { x: 56, y: 8, w: 41, h: 42.6 } },
  },
  any: { name: 'Any ACP agent', line: 'Claude Code, Codex, and the rest.', icon: 'agents' },
  plan: {
    name: 'A plan first',
    line: 'Who builds it, who reviews it.',
    icon: 'goal',
    shows: { shot: 'project-home', region: { x: 0.5, y: 52, w: 37, h: 38.5 } },
  },
  review: {
    name: 'Another lab reviews',
    line: 'Round after round, until it’s clean.',
    icon: 'check',
    shows: { shot: 'graph', region: { x: 20, y: 12, w: 56, h: 84 } },
  },
  findings: {
    name: 'Findings at the line',
    line: 'The worst first, each fixed or answered.',
    icon: 'comment',
    shows: { shot: 'review-code', region: { x: 22, y: 24, w: 42, h: 42 } },
  },
  conflicts: { name: 'Conflicts, settled', line: 'Each lead resolves its own.', icon: 'conflict' },
  queue: { name: 'Merge queues', line: 'Stacked changes land in order.', icon: 'pr' },
  plans: { name: 'Every plan you pay for', line: 'When one runs out, the next.', icon: 'key' },
  canvas: {
    name: 'Canvases',
    line: 'Draw the page before it’s built.',
    icon: 'canvas',
    shows: { shot: 'canvas', region: { x: 0, y: 0, w: 100, h: 100 } },
  },
  browser: {
    name: 'A browser, built in',
    line: 'Point at the page to change it.',
    icon: 'globe',
    shows: { shot: 'browser', region: { x: 55, y: 6, w: 45, h: 45 } },
  },
  automations: {
    name: 'Automations',
    line: 'Work that starts on a schedule.',
    icon: 'automation',
    shows: { shot: 'automations', region: { x: 17, y: 17, w: 66, h: 61.4 } },
  },
  home: {
    name: 'Only what needs you',
    line: 'Every project, on one page.',
    icon: 'house',
    shows: { shot: 'home', region: { x: 10, y: 6, w: 56, h: 56 } },
  },
  voice: { name: 'Voice', line: 'Dictate, transcribed on your computer.', icon: 'mic' },
  setup: { name: 'Skills and MCP, once', line: 'Every agent gets them.', icon: 'plug' },
  workers: { name: 'Your own workers', line: 'Run tasks on a Linux machine.', icon: 'worker' },
} as const satisfies Record<string, Feature>

export type FeatureId = keyof typeof FEATURES

/** The features in four groups, as the checklist, the tabs and the rows put them. */
export const GROUPS: readonly { name: string; items: readonly FeatureId[]; shows: NonNullable<Feature['shows']> }[] = [
  { name: 'Agents', items: ['any', 'together', 'plans', 'workers'], shows: FEATURES.together.shows },
  { name: 'Review', items: ['plan', 'review', 'findings', 'conflicts'], shows: FEATURES.review.shows },
  { name: 'See it', items: ['canvas', 'browser', 'voice', 'home'], shows: FEATURES.browser.shows },
  { name: 'Ship it', items: ['queue', 'automations', 'setup'], shows: FEATURES.automations.shows },
]
