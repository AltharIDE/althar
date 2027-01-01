import type { ActorId, DeviceId, ProjectId, RuntimeInstanceId, WorkspaceId } from '@althar/domain'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'

import { instructionsChanged, givesInstructions, instructionsFor, instructionsInBrief } from '../../src/policy/instructions'
import { newProjectDefaultsOf, plansAndReviewsOf } from '../../src/policy/plansAndReviews'
import {
  accountsOf,
  accountStrategyOf,
  afterMergeReviewOf,
  allowsEverything,
  linksIssues,
  modeOf,
  movesIssues,
  Policies,
  postsScreenshots,
  type ProjectRules,
  pushesCommits,
  type Remembered,
  repositoryFilesOf,
  resolvesConflicts,
  resolvesConflictsFor,
  ruleSetOf,
  type RulesChange,
  seedRules,
  startingRules,
  trustedBotsOf,
  usageLimitOf,
  worksInOf,
} from '../../src/policy/policies'
import { Instance } from '../../src/store/instance/instance'
import { at, BASE, DEVICE, idOf, overStore, PERSON, PROJECT, readRows, row, SYSTEM } from '../support/storeVectors'

/*
 * A project's rules, revision by revision, what new projects start with, how long work goes on alone, and the person's
 * instructions as a brief gives them, for the Rust that reads and writes each to do the same
 * (apps/runtime/crates/place/src/policy).
 */

const FILE = new URL('../../../../apps/runtime/crates/place/tests/vectors/policies.json', import.meta.url)

const instance = Layer.succeed(Instance, {
  workspaceId: idOf('ws', 1) as WorkspaceId,
  id: idOf('rti', 1) as RuntimeInstanceId,
  deviceId: DEVICE as DeviceId,
  personId: PERSON as ActorId,
  systemId: SYSTEM as ActorId,
  coordinatorId: PERSON as ActorId,
  afterCrash: false,
})

const revision = (n: number, rules: unknown, project = PROJECT) =>
  row('policies', {
    id: idOf('pol', n),
    project_id: project,
    revision: n,
    rules: JSON.stringify(rules),
    created_by_actor_id: SYSTEM,
    created_at: at(-30),
  })

const setting = (key: string, value: string) => row('settings', { key, value, updated_at: at(-30) })

const said = (scope: string, id: string, body: string) =>
  row('instructions', { scope, scope_id: id, body, changed_by_actor_id: PERSON, changed_at: at(-30), revision: 1 })

/** Rules as revisions have held them, from the MVP's on. */
const HELD: Readonly<Record<string, ProjectRules>> = {
  'the MVP’s words': { source: 'mvp', alwaysAsk: ['pushing to the default branch', 'deploy'] },
  'every list': {
    source: 'person',
    permissions: 'coordinator',
    allowEverything: false,
    alwaysAsk: ['default-branch', 'force-push'],
    never: ['deploy', 'no kind'],
    alwaysAllow: ['speak', 'outside', 'neither'],
    commands: [
      { pattern: 'npm publish', decision: 'never' },
      { pattern: 'git push "a  b"', decision: 'allow', match: 'exact' },
      { pattern: 'terraform *', decision: 'ask', match: 'prefix' },
    ],
    leadsReachWeb: false,
  },
  'an earlier allow mode': { source: 'person', permissions: 'allow', alwaysAsk: [] },
  'nothing said': { source: 'person', alwaysAsk: [] },
  asking: { source: 'person', permissions: 'ask', allowEverything: false, alwaysAsk: [] },
  'everything said': {
    source: 'person',
    permissions: 'rules',
    allowEverything: true,
    alwaysAsk: [],
    end: 'here',
    resolveConflicts: false,
    pushCommits: false,
    postScreenshots: true,
    trustedBots: ['a-bot'],
    branchPattern: '{key}-{slug}',
    titlePattern: '{title}',
    repositoryFiles: { writeSkills: true, writeOpenSpec: false, pushProtected: true },
    moveIssues: false,
    linkIssues: false,
    afterMergeReview: 'all',
    worksIn: 'checkout',
    usageLimit: 'ask',
    accounts: { rotate: true, strategy: 'random', only: { codex: ['two', 'one'], 'claude-code': [] } },
    sandbox: { commands: { added: ['docker'], removed: [] } },
  },
  'accounts that don’t rotate': { source: 'person', alwaysAsk: [], accounts: { rotate: false, strategy: 'random' } },
  'accounts by the first': { source: 'person', alwaysAsk: [], accounts: { rotate: true, strategy: 'first' } },
}

type Step =
  | { readonly do: 'current' | 'seed' | 'computer' }
  | { readonly do: 'set'; readonly change: RulesChange; readonly expected?: number }
  | { readonly do: 'remember'; readonly rule: Remembered }
  | { readonly do: 'usage'; readonly limit: 'move' | 'wait' | 'ask' }
  | { readonly do: 'accounts'; readonly accounts: NonNullable<ProjectRules['accounts']> }
  | { readonly do: 'rulesOf'; readonly policy: string }

const set = (change: RulesChange, expected?: number): Step => ({ do: 'set', change, ...(expected === undefined ? {} : { expected }) })
const remember = (rule: Remembered): Step => ({ do: 'remember', rule })

const STEPS: Readonly<
  Record<string, { readonly seed?: ReadonlyArray<string>; readonly project?: string; readonly steps: ReadonlyArray<Step> }>
> = {
  'the first, once': { steps: [{ do: 'current' }, { do: 'current' }] },
  'a project from before everything was allowed': {
    seed: [revision(1, HELD['nothing said']), revision(2, { source: 'person', alwaysAsk: ['deploy'], never: ['speak'] })],
    steps: [{ do: 'current' }, { do: 'current' }, { do: 'rulesOf', policy: idOf('pol', 1) }, { do: 'rulesOf', policy: idOf('pol', 9) }],
  },
  'an earlier allow mode stays, then is the switch': {
    seed: [revision(1, HELD['an earlier allow mode'])],
    steps: [{ do: 'current' }, set({ allowEverything: false }), { do: 'current' }],
  },
  'an earlier allow mode, with something else changed': {
    seed: [revision(1, HELD['an earlier allow mode'])],
    steps: [set({ pushCommits: false }), set({ permissions: 'ask', allowEverything: false })],
  },
  'everything at once, then what is taken back': {
    steps: [
      set({
        permissions: 'coordinator',
        allowEverything: false,
        alwaysAsk: ['deploy'],
        never: ['force-push'],
        alwaysAllow: ['speak'],
        commands: [
          { pattern: '  npm \t publish ', decision: 'never' },
          { pattern: ' git  push ', decision: 'allow', match: 'exact' },
          { pattern: ' \n ', decision: 'ask' },
          { pattern: 'make x', decision: 'ask', match: 'prefix' },
        ],
        end: 'ready',
        resolveConflicts: false,
        pushCommits: false,
        postScreenshots: true,
        trustedBots: ['bot'],
        leadsReachWeb: false,
        branchPattern: ' {key}/{slug} ',
        titlePattern: '{key}: {title}',
        repositoryFiles: { writeSkills: true, writeOpenSpec: true, pushProtected: false },
        moveIssues: false,
        linkIssues: false,
        afterMergeReview: 'none',
        worksIn: 'checkout',
        usageLimit: 'wait',
        accounts: { rotate: true, only: { codex: ['x'] } },
        sandbox: {
          commands: { added: ['docker  compose up', 'docker', 'docker', ''], removed: ['docker', 'gh'] },
          hosts: { added: ['https://API.example.test/x', 'not a host', 'localhost'], removed: ['api.example.test', '*.other.test'] },
        },
      }),
      set({ end: null, branchPattern: null, titlePattern: '  ' }),
      set({ end: null }),
      set({}),
      set({ sandbox: { hosts: { added: [], removed: [] } } }),
      set({ sandbox: {} }),
    ],
  },
  'a sandbox said empty': { steps: [set({ sandbox: {} }), set({ sandbox: {} })] },
  'against rules that moved on': { steps: [set({ moveIssues: false }, 1), set({ moveIssues: true }, 1), set({ moveIssues: true }, 2)] },
  'an allow for words on another list': {
    steps: [
      set({
        commands: [
          { pattern: 'npm publish', decision: 'never' },
          { pattern: 'make', decision: 'ask', match: 'exact' },
        ],
      }),
      set({ commands: [{ pattern: 'npm   publish', decision: 'allow' }] }),
      set({ commands: [{ pattern: 'make', decision: 'allow', match: 'exact' }] }),
      set({ commands: [{ pattern: 'make', decision: 'allow' }] }),
      set({
        commands: [
          { pattern: 'x', decision: 'allow' },
          { pattern: 'y', decision: 'allow' },
          { pattern: 'y', decision: 'ask' },
        ],
      }),
    ],
  },
  'what an always answer keeps': {
    steps: [
      remember({ kind: 'deploy', decision: 'allow' }),
      remember({ kind: 'deploy', decision: 'allow' }),
      remember({ kind: 'deploy', decision: 'never' }),
      remember({ kind: 'deploy', decision: 'never' }),
      remember({ kind: 'deploy', decision: 'allow' }),
      remember({ kind: 'speak', decision: 'never' }),
      remember({ pattern: 'npm test', match: 'prefix', decision: 'allow' }),
      remember({ pattern: 'npm test', match: 'prefix', decision: 'allow' }),
      remember({ pattern: 'npm test', match: 'exact', decision: 'allow' }),
      remember({ pattern: 'npm test', match: 'prefix', decision: 'never' }),
      remember({ pattern: 'npm test', match: 'prefix', decision: 'allow' }),
      { do: 'current' },
    ],
  },
  'a never where nothing was allowed': {
    seed: [revision(1, { source: 'person', allowEverything: true, alwaysAsk: [], never: ['deploy'] })],
    steps: [remember({ kind: 'deploy', decision: 'never' })],
  },
  'a usage limit and accounts': {
    steps: [
      { do: 'usage', limit: 'move' },
      { do: 'usage', limit: 'ask' },
      { do: 'usage', limit: 'ask' },
      { do: 'accounts', accounts: { rotate: true } },
      { do: 'accounts', accounts: { rotate: true, only: { codex: ['b', 'a'] } } },
      { do: 'accounts', accounts: { rotate: true, only: { codex: ['b', 'a'] } } },
      { do: 'accounts', accounts: { rotate: false } },
      { do: 'set', change: { accounts: { rotate: true, strategy: 'random' } } },
      { do: 'accounts', accounts: { rotate: true, only: { codex: ['b'] } } },
      { do: 'accounts', accounts: { rotate: true, only: { codex: ['b'] } } },
    ],
  },
  'no such project': {
    project: idOf('proj', 9),
    steps: [
      set({ moveIssues: false }),
      remember({ kind: 'deploy', decision: 'never' }),
      { do: 'usage', limit: 'ask' },
      { do: 'accounts', accounts: { rotate: true } },
    ],
  },
  'a new project’s, by the built-in': { steps: [{ do: 'seed' }] },
  'a new project’s, as the person chose': {
    seed: [setting('new_project_end', 'here'), setting('new_project_rotate_accounts', 'off')],
    steps: [{ do: 'seed' }],
  },
  'this computer’s place': { seed: [setting('new_project_move_issues', 'off')], steps: [{ do: 'computer' }] },
}

/** What the person's settings hold, each a case. */
const SETTINGS: Readonly<Record<string, Readonly<Record<string, string>>>> = {
  none: {},
  chosen: {
    plan_countdown_seconds: '60',
    review_rounds: '5',
    review_rounds_out: 'ask',
    new_project_usage_limit: 'wait',
    new_project_account_strategy: 'least_room',
    new_project_end: 'none',
    new_project_push_commits: 'off',
    new_project_post_screenshots: 'on',
    new_project_resolve_conflicts: 'off',
    new_project_move_issues: 'off',
    new_project_after_merge_review: 'all',
  },
  'no choice there is': {
    plan_countdown_seconds: '26',
    review_rounds: 'three',
    review_rounds_out: 'no',
    new_project_usage_limit: '',
    new_project_rotate_accounts: 'yes',
    new_project_account_strategy: 'x',
    new_project_end: 'x',
    new_project_push_commits: 'true',
    new_project_after_merge_review: 'x',
  },
  'a number said another way': { plan_countdown_seconds: ' 10.0 ', review_rounds: '1' },
  'accounts that don’t rotate, from before strategies': { new_project_rotate_accounts: 'off' },
  'accounts that rotate by the first': { new_project_account_strategy: 'first' },
}

const INSTRUCTIONS: Readonly<Record<string, ReadonlyArray<string>>> = {
  none: [],
  'for every project': [said('everywhere', '', 'Write plainly.\n\nNo jargon.')],
  'for this project': [said('project', PROJECT, 'Use bun.'), said('project', idOf('proj', 9), 'Another’s.')],
  'for both': [said('everywhere', '', 'Write plainly.'), said('project', PROJECT, '  Use bun.\n> quoted')],
  'taken away': [said('everywhere', '', ''), said('project', PROJECT, '')],
}

/** JSON a row keeps as text, as what it says: the order of a revision's fields says nothing. */
const parsed = (rows: Record<string, unknown>) =>
  JSON.parse(JSON.stringify(rows), (_, value: unknown) =>
    typeof value === 'string' && value.startsWith('{"') ? (JSON.parse(value) as unknown) : value,
  ) as Record<string, unknown>

const READS = {
  policies: 'SELECT id, project_id, revision, rules, created_by_actor_id, created_at FROM policies ORDER BY rowid',
  events:
    'SELECT project_id, aggregate_type, aggregate_id, aggregate_revision, type, payload, actor_id FROM record_events ORDER BY sequence',
  feed: 'SELECT aggregate_type, aggregate_id, aggregate_revision FROM change_log ORDER BY cursor',
}

describe.skipIf(process.platform === 'win32')('a project’s rules', () => {
  const { vector, kept } = vectors(FILE)
  afterAll(kept)

  for (const [name, rules] of Object.entries(HELD))
    it(`read as they hold: ${name}`, () => {
      vector(`read: ${name}`, rules, {
        set: ruleSetOf(rules),
        everything: allowsEverything(rules),
        mode: modeOf(rules),
        files: repositoryFilesOf(rules),
        usage: usageLimitOf(rules),
        moves: movesIssues(rules),
        links: linksIssues(rules),
        afterMerge: afterMergeReviewOf(rules),
        worksIn: worksInOf(rules),
        resolves: [resolvesConflicts(rules), ...[null, true, false].map((task) => resolvesConflictsFor(rules, task))],
        pushes: pushesCommits(rules),
        posts: postsScreenshots(rules),
        bots: trustedBotsOf(rules),
        accounts: accountsOf(rules),
        strategy: accountStrategyOf(rules),
      })
    })

  for (const [name, { seed = [], project = PROJECT, steps }] of Object.entries(STEPS))
    it.effect(`change by revisions: ${name}`, () =>
      Effect.gen(function* () {
        const input = { seed: [...BASE, ...seed], project, steps, reads: READS }
        const output = yield* overStore(input, () =>
          Effect.gen(function* () {
            const policies = yield* Policies
            const of = project as ProjectId
            const by = PERSON as ActorId
            const context = yield* Effect.context<Effect.Services<ReturnType<typeof seedRules>>>()
            const after: Array<unknown> = []
            for (const step of steps) {
              const done = (): Effect.Effect<unknown, unknown, never> => {
                switch (step.do) {
                  case 'current':
                    return policies.current(of)
                  case 'seed':
                  case 'computer':
                    return seedRules(of, step.do === 'computer' ? 'computer' : undefined).pipe(Effect.provideContext(context))
                  case 'set':
                    return policies.set(project, step.change, by, step.expected)
                  case 'remember':
                    return policies.remember(project, step.rule, by)
                  case 'usage':
                    return policies.setUsageLimit(project, step.limit, by)
                  case 'accounts':
                    return policies.setAccounts(project, step.accounts, by)
                  case 'rulesOf':
                    return policies.rulesOf(step.policy)
                }
              }
              after.push(
                yield* Effect.match(done(), {
                  onSuccess: (kept) => (kept === undefined ? 'done' : kept),
                  onFailure: (error) => ({ refused: (error as { readonly _tag: string })._tag, ...(error as object) }) as unknown,
                }),
              )
            }
            return parsed({ after, ...(yield* readRows(READS)) })
          }).pipe(Effect.provide(Policies.layer.pipe(Layer.provideMerge(instance)))),
        )
        vector(`revisions: ${name}`, input, output)
      }),
    )

  for (const [name, settings] of Object.entries(SETTINGS))
    it.effect(`start as the person's settings say: ${name}`, () =>
      Effect.gen(function* () {
        const input = { seed: Object.entries(settings).map(([key, value]) => setting(key, value)) }
        const output = yield* overStore(input, () =>
          Effect.gen(function* () {
            const defaults = yield* newProjectDefaultsOf
            return { plans: yield* plansAndReviewsOf, defaults, rules: startingRules(defaults) }
          }),
        )
        vector(`settings: ${name}`, input, output)
      }),
    )

  for (const [name, seed] of Object.entries(INSTRUCTIONS))
    it.effect(`come with the person's instructions: ${name}`, () =>
      Effect.gen(function* () {
        const input = { seed }
        const output = yield* overStore(input, () =>
          Effect.gen(function* () {
            const of = { projectId: PROJECT }
            const section = yield* instructionsInBrief(of)
            const brief = `Before.\n\n${section ?? ''}\n\nAfter.`
            return {
              sets: (yield* instructionsFor(of)).map((set) => set.body),
              section,
              changed: instructionsChanged(section),
              gives: [
                givesInstructions(brief, section),
                givesInstructions('Before.', section),
                givesInstructions(brief, null),
                givesInstructions(brief, 'x'),
              ],
            }
          }),
        )
        vector(`instructions: ${name}`, input, output)
      }),
    )
})
