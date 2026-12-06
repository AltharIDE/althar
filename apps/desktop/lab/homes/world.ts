import { device } from '@althar/ui/device'
import { type IconName, ProjectInk } from '@althar/ui/foundations'

import { onPc } from './platform'

/*
 * The person's homes, made up: this computer, and as many others as the bar
 * says (1, 3, or many), each with its projects, what waits on the person
 * there and what runs. On a PC, as the WSL lab has it, a WSL distro is a home
 * on this PC beside it, and the others are elsewhere. Nothing here runs.
 */

/** This computer; a WSL distro on it; another computer; a server; Althar's cloud. */
export type HomeKind = 'here' | 'distro' | 'computer' | 'server' | 'cloud'

/** Connected; down (offline, or a distro stopped); asleep, which wakes when opened; waking. */
export type Standing = 'live' | 'down' | 'asleep' | 'waking'

export interface Need {
  readonly kind: string
  readonly title: string
  readonly command?: string
  readonly brief?: string
  /** What answers it from the home: the main one last. */
  readonly answers: readonly string[]
}

export interface LabProject {
  /** Unique across homes: the home's key, then the project's. */
  readonly id: string
  readonly name: string
  readonly ink: ProjectInk
  readonly running: readonly string[]
  readonly needs: readonly Need[]
  readonly note?: string
}

export interface LabHome {
  readonly key: string
  readonly name: string
  readonly kind: HomeKind
  /** Where it's reached, as code: ana@studio.local. */
  readonly where?: string
  readonly standing: Standing
  /** When it went down: 21:40. */
  readonly since?: string
  /** When it was last opened, for a quiet home. */
  readonly opened?: string
  readonly projects: readonly LabProject[]
}

export const iconOf = (home: Pick<LabHome, 'kind'>): IconName =>
  home.kind === 'here' ? 'computer' : home.kind === 'distro' ? 'terminal' : home.kind === 'cloud' ? 'cloud' : 'home'

export const yoursOf = (home: LabHome) => home.projects.reduce((sum, project) => sum + project.needs.length, 0)
export const runningOf = (home: LabHome) => home.projects.reduce((sum, project) => sum + project.running.length, 0)

/** On this computer: itself, and on a PC its WSL distros, under one heading, as the WSL lab groups them. */
export const isHere = (home: LabHome) => home.kind === 'here' || home.kind === 'distro'

/** What it says when it's down: a distro stops; a computer or a server goes offline. */
export const downWords = (home: LabHome) =>
  home.kind === 'distro' ? 'Stopped' : home.since === undefined ? 'Offline' : `Offline since ${home.since}`
/** What brings it back: starting a distro, or reconnecting. */
export const backWords = (home: LabHome) => (home.kind === 'distro' ? `Start ${home.name}` : 'Reconnect')

const project = (
  home: string,
  name: string,
  ink: ProjectInk,
  running: readonly string[] = [],
  needs: readonly Need[] = [],
  note?: string,
) => ({
  id: `${home}:${name.toLowerCase().replaceAll(' ', '-')}`,
  name,
  ink,
  running,
  needs,
  ...(note === undefined ? {} : { note }),
})

const permission = (title: string, command: string): Need => ({ kind: 'Permission', title, command, answers: ['Deny', 'Allow once'] })
const ready = (title: string, brief: string): Need => ({ kind: 'Ready to accept', title, brief, answers: ['Look at it', 'Accept'] })
const decision = (title: string, brief: string, a: string, b: string): Need => ({ kind: 'Decision', title, brief, answers: [a, b] })
const question = (title: string, brief: string): Need => ({ kind: 'Question', title, brief, answers: ['Answer'] })
const signIn = (title: string, brief: string, agent: string): Need => ({ kind: 'Sign-in', title, brief, answers: [`Sign in to ${agent}`] })

// ── This computer ──────────────────────────────────────────────────────────

const HERE: LabHome = {
  key: 'here',
  name: device.This,
  kind: 'here',
  standing: 'live',
  projects: [
    project(
      'here',
      'Meridian',
      ProjectInk.Clay,
      ['Settle the ledger export’s rounding', 'Retry webhooks that time out'],
      [permission('Run the export against staging', 'bun run export --env staging')],
    ),
    project('here', 'Atlas', ProjectInk.Indigo, [], [], 'Last task yesterday'),
  ],
}

// ── Three homes ────────────────────────────────────────────────────────────

/** Another computer: the Mac mini in the studio, over SSH. */
const STUDIO: LabHome = {
  key: 'studio',
  name: 'studio',
  kind: 'computer',
  where: 'ana@studio.local',
  standing: 'live',
  since: '21:40',
  projects: [
    project(
      'studio',
      'Ledger',
      ProjectInk.Moss,
      ['Monthly statements as PDF'],
      [
        ready('Round half-even in the monthly statement', 'ledger-api #482 · +88 −12 · 3 checks pass'),
        decision(
          'Keep cents or basis points in the export?',
          'Both are used downstream, and the export can only carry one.',
          'Basis points',
          'Cents, as now',
        ),
      ],
    ),
    project('studio', 'Tessera', ProjectInk.Teal, [], [], 'Last task Friday'),
  ],
}

/** Althar's cloud: it sleeps when nothing runs there, and wakes when it's opened. */
const CLOUD: LabHome = {
  key: 'cloud',
  name: 'Althar Cloud',
  kind: 'cloud',
  where: 'ana.althar.cloud',
  standing: 'live',
  projects: [
    project(
      'cloud',
      'Kestrel',
      ProjectInk.Ochre,
      ['Repair token refresh on privilege change', 'Rate-limit the admin routes per token', 'Find a shape for webhook sharding'],
      [
        decision(
          'Queue or fail when a refund retry hits the rate limit?',
          'Two defensible behaviours, and no convention in the project covers it.',
          'Fail fast',
          'Queue and retry',
        ),
      ],
    ),
    project('cloud', 'Halyard', ProjectInk.Plum, ['Retry failed upstream calls with backoff']),
  ],
}

/** On a PC: Ubuntu, a WSL distro, a home on this PC (the WSL lab's pick). */
const UBUNTU: LabHome = {
  key: 'ubuntu',
  name: 'Ubuntu',
  kind: 'distro',
  where: 'WSL 2 on this PC',
  standing: 'live',
  projects: STUDIO.projects.map((one) => ({ ...one, id: one.id.replace('studio:', 'ubuntu:') })),
}
const DEBIAN: LabHome = {
  key: 'debian',
  name: 'Debian',
  kind: 'distro',
  where: 'WSL 2 on this PC',
  standing: 'live',
  opened: '3 days ago',
  projects: [project('debian', 'Dotfiles', ProjectInk.Sand, [], [], 'Last task last week')],
}

// ── Many homes ─────────────────────────────────────────────────────────────

const MORE: readonly LabHome[] = [
  {
    key: 'vps',
    name: 'vps',
    kind: 'server',
    where: 'deploy@vps.example.com',
    standing: 'live',
    projects: [
      project(
        'vps',
        'Billing',
        ProjectInk.Brick,
        ['Invoice PDFs in the partner’s language', 'Move dunning emails to the queue'],
        [permission('Publish the invoice service', 'npm publish --access public')],
      ),
      project('vps', 'Payouts', ProjectInk.Slate, ['Batch payouts by currency']),
    ],
  },
  {
    key: 'build',
    name: 'build-01',
    kind: 'server',
    where: 'ci@build-01.internal',
    standing: 'live',
    opened: 'Yesterday',
    projects: [project('build', 'Infra', ProjectInk.Olive, [], [], 'Last task Monday')],
  },
  {
    key: 'gpu',
    name: 'gpu-box',
    kind: 'computer',
    where: 'ana@gpu-box.lan',
    standing: 'live',
    projects: [
      project(
        'gpu',
        'Search',
        ProjectInk.Indigo,
        ['Rerank with the new embeddings'],
        [signIn('Codex is signed out', 'The review on 61 waits for it.', 'Codex')],
      ),
    ],
  },
  {
    key: 'acme',
    name: 'acme-staging-eu-west-1',
    kind: 'server',
    where: 'ana@acme-staging-eu-west-1.example.com',
    standing: 'live',
    opened: '6 days ago',
    projects: [project('acme', 'Acme portal', ProjectInk.Rose, [], [], 'Last task 6 days ago')],
  },
  {
    key: 'pi',
    name: 'raspberrypi',
    kind: 'computer',
    where: 'pi@raspberrypi.local',
    standing: 'down',
    since: 'yesterday',
    projects: [project('pi', 'Garden', ProjectInk.Moss, [], [], 'Last task 2 weeks ago')],
  },
  {
    key: 'thinkpad',
    name: 'thinkpad',
    kind: 'computer',
    where: 'ana@thinkpad.lan',
    standing: 'live',
    opened: '2 days ago',
    projects: [project('thinkpad', 'Mobile', ProjectInk.Umber, [], [], 'Last task Tuesday')],
  },
  {
    key: 'imac',
    name: 'office-imac',
    kind: 'computer',
    where: 'ana@office-imac.local',
    standing: 'live',
    projects: [
      project(
        'imac',
        'Docs',
        ProjectInk.Teal,
        ['Rewrite the quickstart for 0.11'],
        [question('Keep the old CLI flags in the docs?', 'Some users still pass --tag.')],
      ),
    ],
  },
]

export type Count = '1' | '3' | 'many'

/** The person's homes, this computer first, then the others in the order they were connected. */
export const homesFor = (count: Count): readonly LabHome[] => {
  if (count === '1') return [HERE]
  if (onPc) return count === '3' ? [HERE, UBUNTU, CLOUD] : [HERE, UBUNTU, DEBIAN, CLOUD, STUDIO, ...MORE]
  return count === '3' ? [HERE, STUDIO, CLOUD] : [HERE, STUDIO, CLOUD, ...MORE]
}

/** The home that goes down in "Offline": the second, another computer or, on a PC, Ubuntu stopped. */
export const downKey = () => (onPc ? 'ubuntu' : 'studio')
/** The home that sleeps in "Asleep": the cloud. */
export const asleepKey = 'cloud'

/** A home connected in "Connect a home", and its one project, once it's found. */
export const CONNECTED: LabHome = {
  key: 'new',
  name: 'nas',
  kind: 'server',
  where: 'ana@nas.local',
  standing: 'live',
  projects: [project('new', 'Photos', ProjectInk.Ochre, [], [], 'No task yet')],
}
