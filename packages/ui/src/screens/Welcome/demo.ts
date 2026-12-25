import { words } from '@althar/words'

import type { IconName } from '../../foundations/Icon/icons'
import { Brand } from '../../foundations/brands/brands'
import { ProjectInk } from '../../foundations/ProjectMark/drawing'
import { FindingState, GraphNodeState, Severity } from '../../foundations/vocabulary'
import type { ModelInfo } from '../../primitives/Model/Model'
import type { SealFacts } from '../../seal/seal'
import type { ReviewFinding } from '../../thread/Review/Review'
import type { StepGraphLane, StepGraphRound, StepGraphStep } from '../../thread/StepGraph/StepGraph'

/*
 * What the welcome shows: one made-up project, Kestrel, its repositories
 * and its tasks, and one task in it, 418, followed from what was asked to
 * its review. Content, not fixtures: it ships with the welcome.
 */

const model = (id: string, name: string, short: string, mark: Brand, runtime: string): ModelInfo => ({
  id,
  name,
  short,
  mark,
  runtime,
  context: 1000,
  efforts: [],
})

export const OPUS = model('claude-opus-5', 'Claude Opus 5', 'Opus 5', Brand.Anthropic, 'claude-code')
export const GPT = model('gpt-5.2', 'GPT-5.2', 'GPT-5.2', Brand.OpenAI, 'codex')

const t = words.kit.screens.welcomeDemo

/* ---- the project ---- */

export const PROJECT = { name: 'Kestrel', seed: 'kestrel', ink: ProjectInk.Ochre }

export const REPOSITORIES = [
  { name: 'kestrel/api', where: '~/Projects/kestrel-api', role: t.roles.service },
  { name: 'kestrel/web', where: '~/Projects/kestrel-web', role: t.roles.frontend },
  { name: 'kestrel/infra', where: '~/Projects/kestrel-infra', role: t.roles.infrastructure },
] as const

/* What every project has of its own. */
export const HAS: readonly { icon: IconName; name: string }[] = [
  { icon: 'agents', name: t.has.coordinator },
  { icon: 'work', name: t.has.board },
  { icon: 'lock', name: t.has.rules },
  { icon: 'knowledge', name: t.has.notes },
]

export const TASKS = [
  { task: '418', title: t.tasks.token, branch: 'althar/repair-token-refresh' },
  { task: '421', title: t.tasks.refunds, branch: 'althar/rate-limit-refunds' },
  { task: '427', title: t.tasks.keys, branch: 'althar/backfill-keys' },
] as const

/* ---- task 418, asked of the coordinator ---- */

export const ASKED: StepGraphRound = {
  id: 'r1',
  by: t.asked,
  said: t.said,
}

export const REPLY = t.reply

export const STEPS = [t.steps.implement, t.steps.review, t.steps.securityReview, t.steps.verify] as const

export const TASK = {
  task: '418',
  title: t.task.title,
  kind: t.task.kind,
}

/* What the lead is doing, step by step. */
export const DOING = [t.doing.writing, t.doing.reading, t.doing.securityReview, t.doing.testing] as const

/* ---- its steps, a lane for each maker's agent ---- */

export const LANES: readonly StepGraphLane[] = [
  { id: 'lead', who: { kind: 'model', model: OPUS }, lead: true },
  { id: 'reviewer', who: { kind: 'model', model: GPT } },
]

const step = (id: string, lane: string, label: string, state: GraphNodeState, extra: Partial<StepGraphStep> = {}): StepGraphStep => ({
  id,
  lane,
  round: ASKED.id,
  label,
  state,
  ...extra,
})
const IMPLEMENTED = step('implement', 'lead', t.steps.implement, GraphNodeState.Done, { corner: t.minutes(24) })
const REVIEWED = step('review', 'reviewer', t.steps.review, GraphNodeState.Done, {
  corner: t.minutes(2),
  outcome: t.findings(2),
  warn: true,
})

/* The steps as they stand after each beat: implemented, reviewed by another maker's agent, settled by the lead. */
export const LOOP: readonly (readonly StepGraphStep[])[] = [
  [
    step('implement', 'lead', t.steps.implement, GraphNodeState.Now, { corner: t.minutes(4) }),
    step('review', 'reviewer', t.steps.review, GraphNodeState.Next, { corner: t.next }),
  ],
  [IMPLEMENTED, step('review', 'reviewer', t.steps.review, GraphNodeState.Now, { corner: t.minutes(1) })],
  [IMPLEMENTED, REVIEWED, step('settle', 'lead', t.steps.settle, GraphNodeState.Now, { corner: t.minutes(3) })],
  [IMPLEMENTED, REVIEWED, step('settle', 'lead', t.steps.settle, GraphNodeState.Done, { corner: t.minutes(6), outcome: t.settled(1, 1) })],
]

/* ---- its review: GPT-5.2 read what Opus 5 wrote; the lead fixes one finding and sets the other aside ---- */

export const REVIEWING = t.reviewing
export const FIX = 'r1'
export const FINDINGS: readonly ReviewFinding[] = [
  {
    id: FIX,
    severity: Severity.High,
    at: 'src/auth/refresh.ts:48',
    by: [GPT],
    state: FindingState.Open,
    claim: t.claims.cache,
  },
  {
    id: 'r2',
    severity: Severity.Medium,
    at: 'src/auth/principal.ts:21',
    by: [GPT],
    state: FindingState.Open,
    claim: t.claims.rotate,
  },
]
export const SET_ASIDE = t.setAside
export const SEALED = t.sealed
export const SEAL: SealFacts = { model: 'GPT-5.2', sha: '2f67c42', passes: 2, date: '2026-11-01' }
