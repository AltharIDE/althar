import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { Accounts } from '../../../src/agents/accounts/accounts'
import { Copilot } from '../../../src/agents/accounts/copilot'
import { Limits, type ModelChoice } from '../../../src/agents/accounts/limits'
import { freshRoute, routedWords } from '../../../src/agents/accounts/offRoute'
import { PlanUsage } from '../../../src/agents/accounts/planUsage'
import { SignIns } from '../../../src/agents/accounts/signIns'
import { Installs } from '../../../src/agents/installs/installs'
import { suggestedCoordinator } from '../../../src/agents/models/coordinatorChoice'
import { factFor, factsIn, ModelFacts } from '../../../src/agents/models/modelFacts'
import { missedReports } from '../../../src/agents/models/missedReports'
import { AutoModels } from '../../../src/agents/models/modelMoves'
import { modelRooms } from '../../../src/agents/models/modelRooms'
import { Models } from '../../../src/agents/models/models'
import { agentsOff } from '../../../src/agents/models/preferences'
import { presetModels } from '../../../src/agents/models/presetModels'
import {
  describe as presetWords,
  offerPreset,
  plainName,
  planFromPreset,
  presetNames,
  presetsIn,
  reviewerOfPreset,
} from '../../../src/agents/models/presets'
import { describeModels, routeTo, usableModels } from '../../../src/agents/models/usableModels'
import { Secrets } from '../../../src/connections/secrets'
import { Background } from '../../../src/kit/background/background'
import { codeOf } from '../../../src/kit/errors/errorCodes'
import { Policies, type ProjectRules } from '../../../src/policy/policies'
import { RuntimeConfig } from '../../../src/store/instance/config'
import { Live } from '../../../src/store/instance/live'
import { type Ground, overGround, PERSON } from '../../support/agentVectors'
import { type Says, saysModels } from '../../support/saysModels'

/*
 * What each agent's accounts offer, the room each has, and where work goes by them, step by step, for the Rust to do the same
 * (apps/runtime/crates/place/tests/agents/models.rs): the agents' own sign-in commands are scripts that say what a file of
 * the case holds, each agent asked its models says what the case has it offer, and what is known of models is the case's.
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/place/tests/vectors/models.json', import.meta.url))

/** What is done: its name, then what it is given. An account is named in it as `$codex0`: its agent, and its place there. */
type Step = readonly [does: string, ...given: ReadonlyArray<unknown>]

interface Case {
  readonly offers: Map<string, Says>
  rules: ProjectRules
  readonly facts: unknown
}

const services = (on: Case, folder: string) => {
  const config = Layer.effect(
    RuntimeConfig,
    Effect.map(RuntimeConfig, (own) => ({
      ...own,
      probeRoot: join(folder, 'probe'),
      usage: {
        readAgent: async () => ({ kind: 'none' }) as const,
        readEndpoint: async () => ({ kind: 'none' }) as const,
        readCredentials: async () => ({ kind: 'credentials', credentials: [] }) as const,
        readGoUsage: async () => ({ kind: 'none' }) as const,
        readVersion: async () => '2.0.29',
      },
    })),
  )
  const facts = factsIn(on.facts)
  return AutoModels.layer.pipe(
    Layer.provideMerge(PlanUsage.layer),
    Layer.provideMerge(Limits.layer),
    Layer.provideMerge(Models.layer),
    Layer.provideMerge(Layer.succeed(ModelFacts, ModelFacts.of({ of: (agent, model) => factFor(facts, agent, model) }))),
    Layer.provideMerge(Layer.succeed(Policies, { current: () => Effect.sync(() => ({ rules: on.rules, revision: 1 })) } as never)),
    Layer.provideMerge(SignIns.layer),
    Layer.provideMerge(Accounts.layer),
    Layer.provideMerge(Installs.layer({ search: { env: { PATH: join(folder, 'bin') }, dirs: [] } })),
    Layer.provide(Copilot.layer().pipe(Layer.provide(Secrets.memory()))),
    Layer.provideMerge(Live.layer),
    Layer.provide(config),
  )
}

const keyOf = (agentId: string, env: Readonly<Record<string, string>>) => `${agentId}@${Object.values(env).join(',')}`

const plain = (value: unknown): unknown => (Option.isOption(value) ? Option.getOrNull(value) : value)

const take = ([does, given, more]: Step, on: Case, folder: string) =>
  Effect.gen(function* () {
    const accounts = yield* Accounts
    const models = yield* Models
    const limits = yield* Limits
    const sql = yield* SqlClient.SqlClient
    // What is given is the case's JSON, read by what each step takes.
    const input = given as never
    const text = given as string
    switch (does) {
      case 'offers': {
        const account = yield* accounts.get(text)
        return void on.offers.set(keyOf(account.agentId, accounts.env(account)), more as Says)
      }
      case 'rules':
        return void (on.rules = input)
      case 'write':
        return writeFileSync(join(folder, text), more as string)
      case 'sql': {
        yield* sql.unsafe('PRAGMA foreign_keys = OFF')
        yield* sql.unsafe(text).pipe(Effect.orDie)
        return void (yield* sql.unsafe('PRAGMA foreign_keys = ON'))
      }
      case 'advance':
        return yield* TestClock.adjust(given as number)
      case 'add':
        return void (yield* accounts.add({ agentId: text, name: more as string }))
      case 'remove':
        return yield* accounts.remove(text, { anyway: true })
      case 'order':
        return yield* accounts.order(text, more as ReadonlyArray<string>)
      case 'recheck':
        return void (yield* (yield* SignIns).account(yield* accounts.get(text), true))
      case 'catalog':
        return (yield* models.catalog).filter((one) => (given as ReadonlyArray<string>).includes(one.agentId))
      case 'lacking':
        return yield* models.lacking(text, more as string)
      case 'forget':
        return yield* models.forget(text)
      case 'forgetAccount':
        return yield* models.forgetAccount(text)
      case 'signingIn':
        return yield* models.signingIn(text)
      case 'signInChecked':
        return yield* models.signInChecked(text)
      case 'refreshed':
        return yield* models.refresh(text)
      case 'gone':
        return yield* models.gone(text, more as string)
      case 'block':
        return yield* models.setModelBlocked(input)
      case 'off':
        return yield* models.setAgentOff(input)
      case 'effort':
        return yield* models.setDefaultEffort(input)
      case 'pick':
        return (yield* limits.pick(input)).id
      case 'out':
        return plain(yield* limits.out(text, more as string | undefined))
      case 'outAccount':
        return plain(yield* limits.outAccount(text))
      case 'room':
        return plain(yield* limits.room(text, more as string | undefined))
      case 'nearlyOut': {
        const [agentId, projectId, model] = given as [string, string | null, string | null]
        return plain(yield* limits.nearlyOut(agentId, projectId ?? undefined, model ?? undefined))
      }
      case 'spent':
        return plain(yield* limits.spent(input))
      case 'free':
        return (yield* limits.free(input)) ?? null
      case 'modelFor':
        return yield* limits.modelFor(input)
      case 'choices':
        return yield* limits.choices(input)
      case 'canTakeOver':
        return yield* limits.canTakeOver(input)
      case 'standing':
        return yield* limits.standing(input)
      case 'sameModel':
        return (yield* limits.sameModel)(given as ModelChoice, more as ModelChoice)
      case 'named': {
        const [agentId, model, accountId] = given as [string, string | null, string | undefined]
        return yield* limits.named(agentId, model, accountId)
      }
      case 'route': {
        const way = yield* limits.route(input)
        const from = given as { readonly agentId: string; readonly model: string | null }
        return { way, words: yield* routedWords(limits, yield* limits.named(from.agentId, from.model), way) }
      }
      case 'freshRoute': {
        const [agentId, model, projectId] = given as [string, string | null, string]
        return (yield* freshRoute(agentId, model ?? undefined, projectId)) ?? null
      }
      case 'usable': {
        const usable = yield* usableModels((given as string | null) ?? undefined)
        const asked = (more as ReadonlyArray<readonly [string, string | null]> | undefined) ?? []
        return {
          usable,
          said: describeModels(usable, Date.parse('2026-11-02T09:00:00.000Z')),
          routes: asked.map(([name, agentId]) => routeTo(usable, name, agentId ?? undefined)),
        }
      }
      case 'rooms':
        return yield* modelRooms((given as string | null) ?? undefined)
      case 'missed':
        return yield* missedReports
      case 'coordinator':
        return yield* suggestedCoordinator(text)
      case 'lighter': {
        // What its worker has of the agent's models, where it runs on one.
        const { there, ...asked } = input as Parameters<AutoModels['Service']['lighter']>[0] & { readonly there?: ReadonlyArray<string> }
        const accepts = (choice: { readonly model: string | null }) => there?.includes(choice.model ?? '') === true
        const moved = (yield* (yield* AutoModels).lighter({ ...asked, ...(there === undefined ? {} : { accepts }) })) ?? null
        const lines = yield* sql<{ content: string }>`SELECT content FROM thread_items WHERE kind = 'model_move' ORDER BY sequence`
        return { moved, said: lines.map((line) => JSON.parse(line.content) as unknown) }
      }
      case 'presets': {
        const known = presetModels(yield* usableModels(text ?? undefined), yield* agentsOff)
        return (yield* presetsIn(text)).map((one) => ({
          ...one,
          said: presetWords(one.parts, known),
          bare: presetWords(one.parts),
          names: presetNames(one.parts, known),
          plain: plainName(one.parts),
        }))
      }
      case 'reviewer': {
        const known = presetModels(yield* usableModels(), yield* agentsOff)
        return known.reviewerFor(input, (more as never) ?? undefined)
      }
      case 'pickNamed': {
        const known = presetModels(yield* usableModels(), yield* agentsOff)
        return { named: known.named(input), name: known.nameOf(input) }
      }
      case 'planFrom': {
        const known = presetModels(yield* usableModels(), yield* agentsOff)
        const { before, parts, end, bare } = given as Record<string, never>
        const models = bare === true ? undefined : known
        return {
          reviewer: reviewerOfPreset(before!, parts!, models),
          plan: JSON.stringify(planFromPreset(before!, parts!, models, end)),
        }
      }
      case 'offer': {
        yield* offerPreset(input)
        const said = yield* sql<{ payload: string; revision: number }>`
          SELECT payload, aggregate_revision AS revision FROM record_events WHERE type = 'project.preset_offered' ORDER BY sequence`
        return said.map((one) => [one.payload, one.revision])
      }
      default:
        throw new Error(`No step ${does}`)
    }
  }).pipe(
    Effect.map((gave) => ({ gave: gave ?? null })),
    Effect.catch((error) => Effect.succeed({ refused: codeOf(error) ?? String(error) })),
  )

const says = (file: string) => `#!/bin/sh\ncat "$HOME/${file}" 2>/dev/null\n`
/** The agents' commands, each saying its sign-in as a file of the person's home has it. */
const COMMANDS = {
  'bin/codex': says('codex-says'),
  'bin/claude': says('claude-says'),
  'bin/opencode': says('opencode-says'),
  'home/codex-says': 'Logged in using ChatGPT\n',
  'home/claude-says': '{"loggedIn":true,"authMethod":"claude.ai"}',
  'home/opencode-says': JSON.stringify([
    { id: 'opencode-go', name: 'OpenCode Go', connections: [{ type: 'key' }] },
    { id: 'opencode', name: 'OpenCode Zen', connections: [{ type: 'key' }] },
  ]),
}

const AT = '2026-11-02T09:00:00.000Z'
const one = (prefix: string, n = 1) => `${prefix}_${String(n).padStart(32, '0')}`
const PROJECT = one('proj')
const THREAD = one('thr')
const TASK = one('task')

const SEED = [
  `INSERT INTO projects (id, name, slug, created_by_actor_id, created_at) VALUES ('${PROJECT}', 'Shop', 'shop', '${PERSON}', '${AT}')`,
  `INSERT INTO threads (id, project_id, kind, owner_actor_id, created_at) VALUES ('${THREAD}', '${PROJECT}', 'coordinator', '${PERSON}', '${AT}')`,
]

const case_ = (
  name: string,
  steps: ReadonlyArray<Step>,
  more: { readonly files?: Readonly<Record<string, string>>; readonly facts?: unknown } = {},
) => {
  const ground: Ground = { seed: SEED, files: { ...COMMANDS, ...more.files } }
  const on: Case = { offers: new Map(), rules: {} as ProjectRules, facts: more.facts ?? { data: [] } }
  return it.effect(name, () =>
    Effect.gen(function* () {
      const output = yield* overGround(
        ground,
        (folder) =>
          Effect.gen(function* () {
            const background = yield* Background
            const accounts = yield* Accounts
            const each: Array<unknown> = []
            for (const step of steps) {
              // An account by its agent and place, as it stands now.
              let written = JSON.stringify(step)
              for (const agentId of ['codex', 'claude-code', 'opencode'])
                for (const [place, account] of (yield* accounts.of(agentId)).entries())
                  written = written.replaceAll(`$${agentId}${place}`, account.id)
              each.push(yield* take(JSON.parse(written) as Step, on, folder))
              yield* background.settled
            }
            return { steps: each }
          }).pipe(Effect.provide(services(on, folder))),
        (agentId) =>
          (_cwd, env = {}) =>
            saysModels(agentId, on.offers.get(keyOf(agentId, env))),
      )
      vector(name, { ground, facts: on.facts, steps }, output)
    }),
  )
}

const LUNA = { id: 'gpt-6-luna', name: 'GPT-6 Luna', efforts: ['low', 'high'], effort: 'low' }
const TERRA = { id: 'gpt-5.6-terra', name: 'GPT-5.6 Terra' }
const SOL = { id: 'gpt-6.2-sol', name: '6.2 Sol', efforts: ['medium', 'xhigh'] }
const OPUS = { id: 'opus', name: 'Opus 5.5', description: 'The strongest' }
const SONNET = { id: 'sonnet', name: 'Sonnet 5.5', efforts: ['low', 'high'], effort: 'high' }
const DEFAULT = { id: 'default', name: 'Default (recommended)', description: 'Opus 5.5' }
const GO_SOL = { id: 'opencode-go/gpt-6.2-sol', name: 'OpenCode Go/GPT-6.2 Sol' }
const GLM = { id: 'opencode-go/glm-5.3', name: 'OpenCode Go/GLM-5.3' }
const ZEN = { id: 'opencode/big-pickle', name: 'OpenCode Zen/Big Pickle' }

const fact = (
  id: string,
  intelligence: number | null,
  coding: number | null,
  agentic: number | null,
  price?: readonly [string, string],
) => ({
  id,
  context_length: 400_000,
  ...(price === undefined ? {} : { pricing: { prompt: price[0], completion: price[1] } }),
  benchmarks: { artificial_analysis: { intelligence_index: intelligence, coding_index: coding, agentic_index: agentic } },
})
const FACTS = {
  data: [
    fact('openai/gpt-6.2-sol', 62, 60, 58, ['0.00000125', '0.00001']),
    fact('openai/gpt-6-luna', 48, 45, 40, ['0.0000005', '0.000002']),
    fact('openai/gpt-5.6-terra', 55, 54, null),
    fact('anthropic/claude-opus-5.5', 63, 61, 60, ['0.000005', '0.000025']),
    fact('anthropic/claude-sonnet-5.5', 57, 58, 55),
    fact('z-ai/glm-5.3', 50, 49, 47),
  ],
}

const OFFERS: ReadonlyArray<Step> = [
  ['offers', '$codex0', { models: [SOL, LUNA, TERRA], images: true }],
  ['offers', '$claude-code0', { models: [DEFAULT, OPUS, SONNET], images: true }],
  ['offers', '$opencode0', { models: [GO_SOL, GLM, ZEN] }],
  ['catalog', []],
]

const window = (usedPercent: number, more: Readonly<Record<string, unknown>> = {}) => ({
  kind: 'five_hour',
  usedPercent,
  resetsAt: '2026-11-02T14:00:00.000Z',
  ...more,
})
/** An account's usage, as last read. */
const usage = (account: string, ...windows: ReadonlyArray<object>): Step => [
  'sql',
  `INSERT INTO plan_usage_readings (account_id, agent_id, source, plan, windows, observed_at)
   VALUES ('${account}', '${account.slice(1, -1)}', 'agent', 'plus', '${JSON.stringify(windows)}', '${AT}')
   ON CONFLICT (account_id) DO UPDATE SET windows = excluded.windows`,
]
/** An account said to be out of usage. */
const out = (account: string, n: number, resetsAt: string | null = '2026-11-02T14:00:00.000Z'): ReadonlyArray<Step> => [
  [
    'sql',
    `INSERT INTO principals (id, agent_id, device_id, subject_hint, auth_mode, observed_at, account_id)
     VALUES ('${one('prin', n)}', '${account.slice(1, -1)}', '${one('dev')}', '${n}', 'unknown', '${AT}', '${account}')`,
  ],
  [
    'sql',
    `INSERT INTO account_statuses (id, principal_id, state, source, observed_at, windows)
     VALUES ('${one('acct', n)}', '${one('prin', n)}', 'limited', 'error', '${AT}', '${JSON.stringify(resetsAt === null ? [] : [{ resetsAt }])}')`,
  ],
]
const session = (n: number, agentId: string, account: string, model: string | null, thread = THREAD): Step => [
  'sql',
  `INSERT INTO provider_sessions (id, project_id, thread_id, agent_id, account_id, model, config, state, started_at)
   VALUES ('${one('sess', n)}', '${PROJECT}', '${thread}', '${agentId}', '${account}', ${model === null ? 'NULL' : `'${model}'`}, '{"options":[]}', 'completed', '2026-11-02T08:0${n}:00.000Z')`,
]

const planned = (agentId: string, model: string | null) => ({ agentId, model })
/** What Limits says of the agents as they stand. */
const ASKED: ReadonlyArray<Step> = [
  ['out', 'codex', PROJECT],
  ['nearlyOut', ['codex', PROJECT, SOL.id]],
  ['standing', { ...planned('codex', SOL.id), projectId: PROJECT }],
  ['standing', { ...planned('claude-code', null), projectId: PROJECT, other: planned('codex', SOL.id), reviewing: true }],
  ['free', { besides: ['codex'], projectId: PROJECT, planned: planned('codex', SOL.id) }],
  ['free', { besides: [], projectId: PROJECT, other: planned('claude-code', OPUS.id), reviewing: true }],
  ['free', { besides: ['claude-code'], projectId: PROJECT, withRoom: true, other: planned('codex', null) }],
  ['modelFor', { agentId: 'codex', projectId: PROJECT }],
  ['modelFor', { agentId: 'claude-code', projectId: PROJECT, reviewing: planned('claude-code', OPUS.id) }],
  ['choices', { accountId: '$codex0', projectId: PROJECT, rather: ['claude-code'], planned: planned('codex', SOL.id) }],
  ['route', { ...planned('codex', SOL.id), projectId: PROJECT }],
  ['route', { ...planned('codex', SOL.id), projectId: PROJECT, gone: true }],
  ['route', { ...planned('claude-code', OPUS.id), projectId: PROJECT, gone: true, besides: ['codex'] }],
  ['freshRoute', ['codex', SOL.id, PROJECT]],
  [
    'usable',
    PROJECT,
    [
      ['GPT-6.2 Sol', null],
      ['gpt-6.2-sol', 'opencode'],
      ['openai/gpt-6-luna', 'claude-code'],
      ['nothing', null],
    ],
  ],
  ['rooms', PROJECT],
]

const parts = (more: object) => ({ folder: 'worktree', checked: 'before', shelf: 'board', lead: null, reviewer: null, brief: '', ...more })
/** A plan's parameters, with the reviewer picked on it. */
const plan = (lead: object, more: object = {}, review: object | null = { agentId: 'opencode', model: GLM.id }) => ({
  goal: 'Fix it',
  steps: [
    { key: 'implement', ...lead, effort: 'medium', skipped: false },
    ...(review === null ? [] : [{ key: 'review', ...review, effort: null, skipped: false }]),
  ],
  end: 'draft',
  ...more,
})
/** What a preset's plan takes of the models usable now. */
const PICKS: ReadonlyArray<Step> = [
  ['pickNamed', planned('claude-code', 'claude-opus-5-5')],
  ['pickNamed', planned('codex', 'GPT-6.2 Sol')],
  ['pickNamed', planned('codex', null)],
  ['reviewer', planned('claude-code', OPUS.id), null],
  ['reviewer', planned('codex', SOL.id), null],
  ['reviewer', planned('claude-code', OPUS.id), planned('codex', SOL.id)],
  ['reviewer', planned('codex', LUNA.id), planned('codex', SOL.id)],
  ['reviewer', planned('codex', SOL.id), planned('opencode', GO_SOL.id)],
  ['reviewer', planned('claude-code', OPUS.id), planned('opencode', GLM.id)],
  ['reviewer', planned('claude-code', OPUS.id), planned('codex', null)],
  ['reviewer', planned('claude-code', null), planned('codex', 'x/gone')],
  ['planFrom', { before: plan(planned('codex', SOL.id)), parts: parts({}) }],
  ['planFrom', { before: plan(planned('codex', SOL.id)), parts: parts({}), end: 'ready', bare: true }],
  ['planFrom', { before: plan(planned('codex', SOL.id)), parts: parts({}), end: 'here' }],
  ['planFrom', { before: plan(planned('codex', SOL.id)), parts: parts({}), end: null }],
  [
    'planFrom',
    {
      before: plan(planned('codex', SOL.id), {
        reviewAfterMerge: true,
        smallChange: true,
        here: true,
        worksIn: 'checkout',
        endChosen: true,
        reviewerNote: { agentId: 'codex', model: SOL.id, why: 'x' },
      }),
      parts: parts({
        lead: 'claude-code/claude-opus-5-5',
        reviewer: 'codex/gpt-6.2-sol',
        reviewerEffort: 'xhigh',
        checked: 'after',
        end: 'here',
      }),
    },
  ],
  [
    'planFrom',
    {
      before: plan(planned('codex', SOL.id), {}, null),
      parts: parts({ folder: 'copy', effort: 'low', lead: 'opencode/opencode-go/gpt-6.2-sol' }),
    },
  ],
  ['planFrom', { before: plan(planned('codex', SOL.id)), parts: parts({ folder: 'local', checked: 'none', end: 'none' }) }],
  ['planFrom', { before: plan(planned('codex', SOL.id)), parts: parts({ checked: 'none', reviews: true }) }],
]
const refusedTurn = (n: number, model: string, at: string): Step => [
  'sql',
  `INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, controller_generation, model, error_class, state, requested_at, ended_at)
   VALUES ('${one('turn', n)}', '${PROJECT}', '${THREAD}', '${one('sess', n)}', 1, '${model}', 'auth_required', 'failed', '${at}', '${at}')`,
]
/** A task started on a plan the person set up themselves. */
const own = (n: number, parameters: object): ReadonlyArray<Step> => [
  [
    'sql',
    `INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at)
     VALUES ('${one('task', n)}', '${PROJECT}', 'Task', 'task-${n}', 'working', '${PERSON}', '${AT}')`,
  ],
  [
    'sql',
    `INSERT INTO task_plans (id, project_id, task_id, workflow_version_id, parameters, proposed_by_actor_id, state, proposed_at)
     VALUES ('${one('plan', n)}', '${PROJECT}', '${one('task', n)}', 'x', '${JSON.stringify(parameters)}', '${PERSON}', 'accepted', '2026-11-02T08:0${n}:00.000Z')`,
  ],
  [
    'sql',
    `INSERT INTO record_events (id, project_id, sequence, aggregate_type, aggregate_id, aggregate_revision, type, payload, actor_id, occurred_at)
     VALUES ('${one('evt', n)}', '${PROJECT}', (SELECT COALESCE(MAX(sequence), 0) + 1 FROM record_events), 'task_plan', '${one('plan', n)}', 1, 'task_plan.proposed', '{}', '${PERSON}', '${AT}')`,
  ],
]
const offer = (n: number) => ({ projectId: PROJECT, taskId: one('task', n), personId: PERSON, actorId: PERSON })

const step = (agentId: string, model: string | null) => ({ taskId: TASK, projectId: PROJECT, threadId: THREAD, agentId, model })

// Its folders and scripts are as Linux and macOS have them.
describe.skipIf(process.platform === 'win32')('the agents’ models, as vectors', () => {
  afterAll(kept)

  case_('what each account offers, merged, asked again as it changes', [
    ['catalog', ['codex', 'claude-code']],
    ['catalog', ['codex', 'claude-code']],
    ['offers', '$codex0', { models: [LUNA, TERRA], images: true }],
    ['offers', '$claude-code0', { models: [DEFAULT, OPUS, SONNET], on: 'sonnet' }],
    ['catalog', ['codex']],
    ['advance', 60_000],
    ['catalog', ['codex', 'claude-code']],
    ['catalog', ['codex', 'claude-code']],
    ['add', 'codex', 'Plus'],
    ['offers', '$codex1', { models: [SOL, { ...LUNA, refused: true }] }],
    ['catalog', ['codex']],
    ['catalog', ['codex']],
    ['lacking', 'codex', SOL.id],
    ['lacking', 'codex', 'gpt-6.2-sol GPT-6.2 Sol'],
    ['lacking', 'codex', LUNA.id],
    ['lacking', 'codex', 'gpt-9'],
    ['pick', { agentId: 'codex', model: SOL.id }],
    ['pick', { agentId: 'codex', model: 'gpt-9' }],
    ['pick', { agentId: 'codex', model: TERRA.id, accountId: '$codex1' }],
    ['pick', { agentId: 'codex', accountId: '$claude-code0' }],
    ['pick', { agentId: 'codex', accountId: 'acc_gone' }],
    ['rules', { accounts: { rotate: true, only: { codex: ['$codex0'] } } }],
    ['pick', { agentId: 'codex', model: SOL.id, projectId: PROJECT }],
    ['order', 'codex', ['$codex1', '$codex0']],
    ['catalog', ['codex']],
    ['offers', '$codex0', { models: [SOL, TERRA] }],
    ['gone', '$codex0', LUNA.id],
    ['catalog', ['codex']],
    ['refreshed', 'codex'],
    ['catalog', ['codex']],
    ['catalog', ['codex']],
    ['forgetAccount', '$codex1'],
    ['offers', '$codex1', { models: [LUNA] }],
    ['catalog', ['codex']],
    ['catalog', ['codex']],
    ['signingIn', '$codex1'],
    ['catalog', ['codex']],
    ['offers', '$codex1', { models: [TERRA] }],
    ['signInChecked', '$codex1'],
    ['catalog', ['codex']],
    ['catalog', ['codex']],
    ['remove', '$codex1'],
    ['catalog', ['codex']],
    ['forget', 'codex'],
    ['catalog', ['codex']],
    ['offers', '$codex0', { models: [], fails: 'It fell over' }],
    ['forget', 'codex'],
    ['catalog', ['codex']],
    ['catalog', ['codex']],
  ])

  case_('what its sessions say it offers, before it is asked and after', [
    ['off', { agentId: 'codex', off: true }],
    session(1, 'codex', '$codex0', TERRA.id),
    ['catalog', ['codex']],
    [
      'sql',
      `UPDATE provider_sessions SET effort = 'high', config = '{"images":true,"options":[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"gpt-5.6-terra","values":["gpt-5.6-terra","gpt-6-luna"],"choices":[{"value":"gpt-5.6-terra","name":"GPT-5.6 Terra"},{"value":"gpt-6-luna","name":"GPT-6 Luna","description":"Quick"}]}]}'`,
    ],
    ['catalog', ['codex']],
    ['off', { agentId: 'codex', off: false }],
    ['effort', { agentId: 'codex', model: LUNA.id, effort: 'high' }],
    ['effort', { agentId: 'nobody', model: LUNA.id, effort: 'high' }],
    ['block', { agentId: 'codex', model: TERRA.id, blocked: true }],
    ['catalog', ['codex']],
    ['offers', '$codex0', { models: [SOL] }],
    ['advance', 60_000],
    ['catalog', ['codex']],
    ['catalog', ['codex']],
    [
      'sql',
      `INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, controller_generation, model, state, requested_at, ended_at)
       VALUES ('${one('turn')}', '${PROJECT}', '${THREAD}', '${one('sess')}', 1, '${TERRA.id}', 'completed', '${AT}', '${AT}')`,
    ],
    ['catalog', ['codex']],
    ['effort', { agentId: 'codex', model: LUNA.id, effort: null }],
    ['block', { agentId: 'codex', model: TERRA.id, blocked: false }],
    ['catalog', ['codex']],
  ])

  case_('where work goes, every agent with room', [...OFFERS, ...ASKED], { facts: FACTS })

  case_(
    'where work goes as plans run low, run out and come back',
    [
      ...OFFERS,
      ['add', 'codex', 'Plus'],
      ['offers', '$codex1', { models: [SOL, LUNA] }],
      ['catalog', []],
      usage('$codex0', window(97.5), window(20, { kind: 'weekly', resetsAt: '2026-11-06T09:00:00.000Z' })),
      usage('$codex1', window(40), window(99, { kind: 'weekly', model: 'Sol', label: 'Sol’s week', resetsAt: '2026-11-05T09:00:00.000Z' })),
      usage('$claude-code0', window(30), window(100, { kind: 'weekly', model: 'opus', resetsAt: '2026-11-04T09:00:00.000Z' })),
      ['room', '$codex0'],
      ['room', '$codex1', SOL.id],
      ['room', '$codex1', 'gpt-6.2-sol GPT-6.2 Sol'],
      ['room', '$codex1', LUNA.id],
      ['room', 'acc_gone'],
      ['pick', { agentId: 'codex', projectId: PROJECT, model: 'gpt-6.2-sol GPT-6.2 Sol' }],
      ['pick', { agentId: 'codex', projectId: PROJECT, model: LUNA.id }],
      ['pick', { agentId: 'codex', projectId: PROJECT, model: LUNA.id, reserve: 70 }],
      ['rules', { accounts: { rotate: true, strategy: 'least_room' } }],
      ['pick', { agentId: 'codex', projectId: PROJECT, model: LUNA.id }],
      ['rules', { accounts: { rotate: true, strategy: 'in_order' } }],
      ['pick', { agentId: 'codex', projectId: PROJECT, model: LUNA.id }],
      ['rules', { accounts: { rotate: false } }],
      ['pick', { agentId: 'codex', projectId: PROJECT, model: LUNA.id }],
      ['rules', {}],
      session(1, 'codex', '$codex0', LUNA.id),
      session(2, 'codex', '$codex1', LUNA.id),
      ['pick', { agentId: 'codex', projectId: PROJECT, threadId: THREAD, model: LUNA.id }],
      ['pick', { agentId: 'codex', projectId: PROJECT, preferAccountId: '$codex0' }],
      ...ASKED,
      ['spent', { agentId: 'claude-code', accountId: '$claude-code0', model: OPUS.id, projectId: PROJECT }],
      ['spent', { agentId: 'claude-code', accountId: null, model: OPUS.id, projectId: PROJECT }],
      ['spent', { agentId: 'claude-code', accountId: null, model: SONNET.id, projectId: PROJECT }],
      ...out('$codex0', 1),
      ['out', 'codex', PROJECT],
      ...out('$codex1', 2, null),
      ...ASKED,
      ['outAccount', '$codex1'],
      ['spent', { agentId: 'codex', accountId: null, model: SOL.id, projectId: PROJECT }],
      ['canTakeOver', [{ agentId: 'codex', accountId: '$codex0' }]],
      [
        'canTakeOver',
        [
          { agentId: 'codex', accountId: '$codex0' },
          { agentId: 'claude-code', accountId: '$claude-code0' },
        ],
      ],
      ['rules', { accounts: { rotate: false }, usageLimit: 'wait' }],
      ...ASKED,
      ['pick', { agentId: 'codex', projectId: PROJECT }],
      ['advance', 3_600_000],
      ['outAccount', '$codex1'],
      ['out', 'codex', PROJECT],
      ['advance', 4 * 3_600_000],
      ['outAccount', '$codex0'],
      ['room', '$codex0'],
    ],
    { facts: FACTS },
  )

  case_(
    'where work goes from agents turned off, signed out and with models switched off',
    [
      ...OFFERS,
      ['block', { agentId: 'codex', model: SOL.id, blocked: true }],
      ['route', { ...planned('codex', SOL.id), projectId: PROJECT }],
      ['route', { ...planned('codex', null), projectId: PROJECT }],
      ['off', { agentId: 'opencode', off: true }],
      ['route', { ...planned('codex', SOL.id), projectId: PROJECT }],
      ['off', { agentId: 'codex', off: true }],
      ...ASKED,
      ['off', { agentId: 'claude-code', off: true }],
      ...ASKED,
      ['off', { agentId: 'claude-code', off: false }],
      ['off', { agentId: 'codex', off: false }],
      ['write', 'home/claude-says', '{"loggedIn":false}'],
      ['recheck', '$claude-code0'],
      ...ASKED,
      ['write', 'home/claude-says', '{"loggedIn":true,"authMethod":"api_key"}'],
      ['recheck', '$claude-code0'],
      ...ASKED,
      ['remove', '$codex0'],
      ...ASKED.filter(([does]) => does !== 'choices'),
    ],
    { facts: FACTS },
  )

  case_(
    'how agents and models are named, and which are the same',
    [
      ...OFFERS,
      ['named', ['codex', SOL.id]],
      ['named', ['codex', null, '$codex0']],
      ['named', ['claude-code', 'default']],
      ['named', ['nobody', 'x/y-1']],
      ['add', 'codex', 'Plus'],
      ['named', ['codex', 'gone-model', '$codex1']],
      ['sameModel', planned('codex', SOL.id), planned('opencode', GO_SOL.id)],
      ['sameModel', planned('claude-code', 'default'), planned('claude-code', OPUS.id)],
      ['sameModel', planned('claude-code', null), planned('claude-code', OPUS.id)],
      ['sameModel', planned('codex', SOL.id), planned('codex', LUNA.id)],
      ['sameModel', planned('nobody', SOL.id), planned('codex', SOL.id)],
      ['coordinator', PROJECT],
      ['coordinator', one('proj', 2)],
      session(1, 'claude-code', '$claude-code0', OPUS.id),
      ['coordinator', PROJECT],
      session(2, 'codex', '$codex0', SOL.id, one('thr', 2)),
      ['coordinator', PROJECT],
      ['block', { agentId: 'claude-code', model: OPUS.id, blocked: true }],
      ['coordinator', PROJECT],
      ['off', { agentId: 'claude-code', off: true }],
      ['coordinator', PROJECT],
      [
        'sql',
        `INSERT INTO record_events (id, project_id, sequence, aggregate_type, aggregate_id, aggregate_revision, type, payload, actor_id, occurred_at)
         VALUES ('${one('evt', 1)}', '${PROJECT}', 101, 'node_attempt', 'x', 1, 'node_attempt.no_report', '{"agentId":"codex","model":"${SOL.id}"}', '${PERSON}', '${AT}'),
           ('${one('evt', 2)}', '${PROJECT}', 102, 'node_attempt', 'x', 2, 'node_attempt.no_report', '{"agentId":"codex","model":"${SOL.id}"}', '${PERSON}', '${AT}'),
           ('${one('evt', 3)}', '${PROJECT}', 103, 'node_attempt', 'x', 3, 'node_attempt.no_report', '{"agentId":"codex","model":null}', '${PERSON}', '${AT}'),
           ('${one('evt', 4)}', '${PROJECT}', 104, 'node_attempt', 'x', 4, 'node_attempt.no_report', '{"model":"x"}', '${PERSON}', '${AT}'),
           ('${one('evt', 5)}', '${PROJECT}', 105, 'node_attempt', 'x', 5, 'node_attempt.no_report', '{"agentId":"opencode"}', '${PERSON}', '2026-10-20T09:00:00.000Z')`,
      ],
      ['missed'],
      ['usable', null],
    ],
    { facts: FACTS },
  )

  case_(
    'Auto’s move to a lighter model as a plan runs out',
    [
      ...OFFERS,
      ['lighter', step('claude-code', OPUS.id)],
      usage('$claude-code0', window(92.4)),
      ['lighter', step('claude-code', OPUS.id)],
      ['lighter', step('claude-code', OPUS.id)],
      ['lighter', step('claude-code', SONNET.id)],
      ['lighter', step('claude-code', null)],
      ['lighter', step('claude-code', 'gone')],
      usage('$codex0', window(95, { kind: 'weekly' })),
      ['lighter', step('codex', SOL.id)],
      ['off', { agentId: 'opencode', off: true }],
      ['lighter', step('codex', SOL.id)],
      ['add', 'claude-code', 'Work'],
      ['offers', '$claude-code1', { models: [DEFAULT, OPUS, SONNET] }],
      ['catalog', []],
      ['lighter', step('claude-code', OPUS.id)],
      ['sql', `INSERT INTO task_model_keeps (task_id, agent_id, model, kept_at) VALUES ('${TASK}', 'claude-code', 'opus', '${AT}')`],
      ['lighter', step('claude-code', OPUS.id)],
      ['lighter', step('codex', SOL.id)],
    ],
    { facts: FACTS },
  )

  case_(
    'Auto moves a lead on a worker to a lighter model only where its worker has it, and says nothing otherwise',
    [
      ...OFFERS,
      usage('$claude-code0', window(92.4)),
      ['lighter', { ...step('claude-code', OPUS.id), there: [OPUS.id] }],
      ['lighter', { ...step('claude-code', OPUS.id), there: [OPUS.id, SONNET.id] }],
    ],
    { facts: FACTS },
  )

  case_(
    'what a preset takes: its lead, its reviewer and its plan',
    [
      ...OFFERS,
      ['presets', null],
      [
        'sql',
        `INSERT INTO preset_tunings (preset_id, parts, updated_at)
         VALUES ('builtin:change', '{"lead":"claude-code/opus-5-5","effort":"high","reviewer":"codex/gpt-6.2-sol","brief":"Say why."}', '${AT}'),
           ('builtin:chat', '{"reviewer":null,"reviewerEffort":"low"}', '${AT}'), ('builtin:prototype', '{"lead":7}', '${AT}')`,
      ],
      [
        'sql',
        `INSERT INTO presets (id, name, parts, project_id, from_task_id, created_at, updated_at)
         VALUES ('pst_1', 'Mine', '${JSON.stringify(parts({ folder: 'copy', checked: 'after', end: 'ready', reviewer: 'opencode/default' }))}', NULL, '${TASK}', '${AT}', '${AT}'),
           ('pst_2', 'Kept', '${JSON.stringify(parts({ folder: 'local', checked: 'none', end: 'none', lead: 'opencode/opencode-go/glm-5.3', reviewer: 'codex/x' }))}', '${PROJECT}', NULL, '${AT}', '${AT}'),
           ('pst_3', 'Elsewhere', '${JSON.stringify(parts({ end: 'draft', lead: 'nobody' }))}', '${one('proj', 2)}', NULL, '${AT}', '${AT}'),
           ('pst_4', 'Unreadable', '{}', NULL, NULL, '${AT}', '${AT}')`,
      ],
      ['presets', null],
      ['presets', PROJECT],
      ...PICKS,
      ['off', { agentId: 'codex', off: true }],
      ...PICKS,
      ['off', { agentId: 'codex', off: false }],
      // OpenCode Go refuses the sign-in: no way Althar takes by itself, and one kept says what it needs.
      session(1, 'opencode', '$opencode0', GLM.id),
      refusedTurn(1, GLM.id, '2026-11-02T08:30:00.000Z'),
      ...PICKS,
      ['standing', { ...planned('opencode', GLM.id), projectId: PROJECT }],
      ['usable', PROJECT, [['GLM-5.3', null]]],
      ['off', { agentId: 'claude-code', off: true }],
      ...PICKS,
    ],
    { facts: FACTS },
  )

  /** A fact of who the first session's lead is next, at its place in the record. */
  const chose = (n: number, said: unknown): Step => [
    'sql',
    `INSERT INTO record_events (id, project_id, sequence, aggregate_type, aggregate_id, aggregate_revision, type, payload, actor_id, occurred_at)
     VALUES ('${one('evt', n)}', '${PROJECT}', ${100 + n}, 'provider_session', '${one('sess', 1)}', ${100 + n}, 'provider_session.lead_choice_changed', '${JSON.stringify(said)}', '${PERSON}', '${AT}')`,
  ]
  const picked = (agentId: string, model: string | null, effort: string | null) => ({ agentId, model, effort })
  const PICKED = picked('codex', SOL.id, 'high')

  case_(
    'the coordinator, on what was picked of it that it never took',
    [
      session(1, 'claude-code', '$claude-code0', OPUS.id),
      chose(1, { nextLead: { agentId: 'claude-code', effort: 'high' }, choice: picked('claude-code', null, 'high') }),
      ['coordinator', PROJECT],
      chose(2, { nextLead: null, resolved: true }),
      ['coordinator', PROJECT],
      chose(3, { nextLead: PICKED, choice: PICKED }),
      ['coordinator', PROJECT],
      // Taken for its hand-over, which never came to be: picked still.
      chose(4, { nextLead: null }),
      ['coordinator', PROJECT],
      chose(5, { nextLead: { agentId: 'opencode' } }),
      ['coordinator', PROJECT],
      session(2, 'codex', '$codex0', SOL.id),
      ['coordinator', PROJECT],
    ],
    { facts: FACTS },
  )

  case_(
    'the coordinator, where none was used before or the last one is gone',
    [
      ['coordinator', PROJECT],
      session(1, 'one-gone', '$codex0', 'x'),
      ['coordinator', PROJECT],
      ['off', { agentId: 'codex', off: true }],
      ['off', { agentId: 'opencode', off: true }],
      ['coordinator', PROJECT],
    ],
    { files: { 'home/claude-says': '{"loggedIn":false}' } },
  )

  case_('an account with a window a newer Althar kept, of a kind this one doesn’t know', [
    ...OFFERS,
    usage('$codex0', window(40, { kind: 'weekly' }), window(10, { kind: 'quarterly' })),
    ['pick', { agentId: 'codex', model: SOL.id, projectId: PROJECT }],
    ['nearlyOut', ['codex', PROJECT, SOL.id]],
    ['rooms', PROJECT],
    ...out('$codex0', 1, null),
    ['out', 'codex', PROJECT],
  ])

  case_(
    'a model of no known maker, after every maker’s',
    [
      ['offers', '$codex0', { models: [SOL] }],
      ['offers', '$claude-code0', { models: [OPUS] }],
      ['offers', '$opencode0', { models: [ZEN, GLM] }],
      ['catalog', []],
      ['usable', null],
    ],
    { facts: FACTS },
  )

  case_('when a task’s parts are offered as a preset', [
    ['offer', offer(1)],
    ...own(1, plan({ agentId: 'codex', model: SOL.id })),
    ['offer', offer(1)],
    ...own(2, plan({ agentId: 'codex', model: SOL.id })),
    ...own(3, plan({ agentId: 'codex', model: SOL.id })),
    ['offer', offer(1)],
    ['offer', offer(3)],
    ['offer', offer(3)],
    ...[4, 5, 6].flatMap((n) =>
      own(n, plan({ agentId: 'codex', model: SOL.id }, { end: 'ready', endChosen: true, reviewAfterMerge: true })),
    ),
    ['offer', offer(6)],
    ...[7, 8, 9].flatMap((n) =>
      own(n, plan({ agentId: 'claude-code', model: null }, { worksIn: 'checkout', end: 'none', endChosen: true })),
    ),
    ['offer', offer(9)],
  ])

  case_('a preset offered for work that stays here', [
    ...[1, 2, 3].flatMap((n) => [
      ...own(n, plan({ agentId: 'codex', model: SOL.id }, { here: true, end: null, endChosen: true }, null)),
      ['sql', `UPDATE tasks SET shelf = 'scratch' WHERE id = '${one('task', n)}'`] as const,
    ]),
    ['offer', offer(3)],
  ])
})
