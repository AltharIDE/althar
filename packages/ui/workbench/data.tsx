import type { ReactNode } from 'react'

import { PROJECT_LIST, RUNNING, SINCE, DECISION, PUBLISH, READY } from '../src/fixtures/home/home'
import { MARKED } from '../src/fixtures/world/marks'
import { ProjectInk } from '../src/foundations/ProjectMark/drawing'
import { TaskStatus } from '../src/foundations/vocabulary'
import type { ProjectRef } from '../src/home/ProjectWord/ProjectWord'
import type { HomeEvent, WorkspaceProject, HomeRun } from '../src/screens/Home/Home'

/*
 * The computers the window works with: this one, with the demo projects, and
 * the person's workspaces, each with projects of its own, what waits on them there
 * and what runs. The crowded case adds a third workspace that dropped its
 * connection, and many more projects on each.
 */

export type ComputerId = 'here' | 'runner-1' | 'studio' | 'build-box'

/** A call waiting on the person, as the workspace's NeedLine is given it. */
export interface Need {
  readonly id: string
  readonly kind: string
  readonly project: ProjectRef
  readonly task: string
  readonly title: string
  readonly command?: string
  readonly brief?: string
  /** Answered where it is, as a permission is; else it opens its task. */
  readonly answers?: true
}

export interface Project {
  readonly id: string
  readonly ref: ProjectRef
  readonly running: boolean
  readonly note?: string
}

export interface Computer {
  readonly id: ComputerId
  readonly name: string
  /** Where it is reached: an SSH target or an address; none for this computer. */
  readonly address?: string
  readonly kind: 'local' | 'ssh' | 'https'
  readonly down?: true
  readonly projects: ReadonlyArray<Project>
  readonly needs: ReadonlyArray<Need>
  readonly running: ReadonlyArray<HomeRun>
  readonly since: ReadonlyArray<HomeEvent>
  readonly looked: string
  /** The projects whose tabs are open, in their order. */
  readonly open: ReadonlyArray<string>
}

const ref = (seed: string, name: string, ink: ProjectInk): ProjectRef => ({ seed, name, ink })

/* ---- this computer: the demo projects ---- */

const hereProjects = (crowded: boolean): Project[] => [
  ...MARKED.map((p) => ({
    id: p.id,
    ref: { seed: p.id, name: p.name, ink: p.ink },
    running: p.running,
    ...(PROJECT_LIST.find((one) => one.id === p.id)?.note === undefined
      ? {}
      : { note: PROJECT_LIST.find((one) => one.id === p.id)?.note ?? '' }),
  })),
  ...(crowded
    ? [
        { id: 'billing-web', ref: ref('billing-web', 'Billing web', ProjectInk.Rose), running: true },
        { id: 'design-system', ref: ref('design-system', 'Design system', ProjectInk.Plum), running: false, note: 'Last task yesterday' },
        { id: 'notifications', ref: ref('notifications', 'Notifications', ProjectInk.Olive), running: true },
        { id: 'dotfiles', ref: ref('dotfiles', 'dotfiles', ProjectInk.Sand), running: false, note: 'Last task 3 weeks ago' },
      ]
    : []),
]

const here = (crowded: boolean): Computer => ({
  id: 'here',
  name: 'This computer',
  kind: 'local',
  projects: hereProjects(crowded),
  needs: [
    {
      id: 'publish',
      kind: PUBLISH.kind,
      project: PUBLISH.project,
      task: PUBLISH.task,
      title: PUBLISH.title,
      command: PUBLISH.command,
      answers: true,
    },
    {
      id: 'accept',
      kind: READY.kind,
      project: READY.project,
      task: READY.task,
      title: READY.title,
      brief: `${READY.change.repo} #${READY.change.number} · checks passed · +${READY.change.add} −${READY.change.del}`,
    },
    {
      id: 'decision',
      kind: DECISION.kind,
      project: DECISION.project,
      task: DECISION.task,
      title: DECISION.title,
      brief: DECISION.options.map((o) => o.label).join('  or  '),
    },
  ],
  running: RUNNING,
  since: SINCE,
  looked: '3 h ago',
  open: crowded
    ? ['kestrel', 'halyard', 'tessera', 'ferrous', 'billing-web', 'design-system', 'notifications']
    : ['kestrel', 'halyard', 'tessera'],
})

/* ---- runner-1: a Linux workspace over SSH, where the long work runs ---- */

const LEDGER = ref('ledger', 'Ledger', ProjectInk.Indigo)
const INGEST = ref('ingest', 'Ingest', ProjectInk.Slate)
const SEARCH = ref('search', 'Search', ProjectInk.Brick)
const AUTH = ref('auth', 'Auth', ProjectInk.Umber)
const ANALYTICS = ref('analytics', 'Analytics', ProjectInk.Moss)

const runner = (crowded: boolean): Computer => ({
  id: 'runner-1',
  name: 'runner-1',
  address: 'althar@runner-1',
  kind: 'ssh',
  projects: [
    { id: 'ledger', ref: LEDGER, running: true },
    { id: 'ingest', ref: INGEST, running: true },
    { id: 'search', ref: SEARCH, running: false, note: 'Last task 2 days ago' },
    ...(crowded
      ? [
          { id: 'auth', ref: AUTH, running: true },
          { id: 'analytics', ref: ANALYTICS, running: false, note: 'Last task last week' },
        ]
      : []),
  ],
  needs: [
    {
      id: 'migrate',
      kind: 'Permission',
      project: LEDGER,
      task: '57',
      title: 'Run the ledger migration against staging',
      command: 'bin/migrate --env staging',
      answers: true,
    },
    {
      id: 'ingest-ready',
      kind: 'Ready to accept',
      project: INGEST,
      task: '31',
      title: 'Batch the S3 listings instead of one call a key',
      brief: 'ingest #412 · checks passed · +88 −34',
    },
  ],
  running: [
    { id: 'l57', project: LEDGER, title: 'Move the ledger to double-entry rows' },
    { id: 'l58', project: LEDGER, title: 'Backfill the opening balances' },
    { id: 'i33', project: INGEST, title: 'Retry a listing that times out', status: TaskStatus.Queued },
  ],
  since: [
    { id: 'r1', icon: 'pr', project: INGEST, what: 'Pull request #412 opened', detail: 'after Codex’s review passed', at: '13:40' },
    { id: 'r2', icon: 'check', project: LEDGER, what: 'Implement finished on the backfill', detail: 'review running', at: '13:02' },
  ],
  looked: 'this morning',
  open: crowded ? ['ledger', 'ingest', 'auth'] : ['ledger', 'ingest'],
})

/* ---- studio and build-box: two more workspaces, in the crowded case ---- */

const MOBILE = ref('mobile', 'Mobile', ProjectInk.Teal)
const DOCS = ref('docs', 'Docs', ProjectInk.Ochre)

const studio: Computer = {
  id: 'studio',
  name: 'studio',
  address: 'https://studio.tail4e2.ts.net:6769',
  kind: 'https',
  projects: [
    { id: 'mobile', ref: MOBILE, running: true },
    { id: 'docs', ref: DOCS, running: false, note: 'Last task an hour ago' },
  ],
  needs: [],
  running: [{ id: 'mo9', project: MOBILE, title: 'Pair a phone from the QR in Settings' }],
  since: [{ id: 's1', icon: 'check', project: DOCS, what: 'The install guide merged', detail: 'into main', at: '11:15' }],
  looked: 'an hour ago',
  open: ['mobile'],
}

const INFRA = ref('infra', 'Infra', ProjectInk.Clay)

const buildBox: Computer = {
  id: 'build-box',
  name: 'build-box',
  address: 'althar@10.0.4.12',
  kind: 'ssh',
  down: true,
  projects: [{ id: 'infra', ref: INFRA, running: false, note: 'As last read, at 14:02' }],
  needs: [],
  running: [],
  since: [],
  looked: 'at 14:02',
  open: ['infra'],
}

export const computersFor = (crowded: boolean): ReadonlyArray<Computer> =>
  crowded ? [here(true), runner(true), studio, buildBox] : [here(false), runner(false)]

/** The Home screen's projects, as it lists them. */
export const workspaceProjects = (computer: Computer): WorkspaceProject[] =>
  computer.projects.map((p) => ({
    id: p.id,
    project: p.ref,
    yours: computer.needs.filter((n) => n.project.seed === p.id).length,
    ...(p.note === undefined ? {} : { note: p.note }),
  }))

/** Says a computer's state in a few words, for a menu's row: where it is, and how it stands. */
export const whereOf = (computer: Computer): ReactNode => computer.address ?? 'Where this window runs'
