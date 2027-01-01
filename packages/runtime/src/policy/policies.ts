import { isDeepStrictEqual } from 'node:util'

import {
  AccountStrategy,
  type AfterMergeRule,
  commandStartOf,
  hostOf,
  NEW_PROJECT_DEFAULTS,
  type NewProjectDefaults,
} from '@althar/contracts'
import { type ActorId, Ids, newId, type ProjectId, WorksIn } from '@althar/domain'
import type { Ledger } from '@althar/persistence-sqlite'
import { Context, Effect, Layer, Schema } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient, type SqlError } from 'effect/sql'

import { NotFound, RuleOnAnotherList, RulesChanged } from '../kit/errors/errors'
import { Instance } from '../store/instance/instance'
import { newProjectDefaultsOf } from './plansAndReviews'
import { fact, timestamp } from '../store/records/records'
import { DEFAULT_REPOSITORY_FILES, type RepositoryFiles } from '@althar/skills'
import { type ProjectRuleSet, RULES, type RuleId } from './rules/ruleContext'
import type { AlwaysRule } from './rules/rules'

/*
 * A project's rules (the glossary's project rules; docs/architecture/05,
 * ADR-013): who answers agents' requests and what the person keeps for
 * themselves, how a task ends, what a usage limit does, and the agents'
 * accounts. Each change is a new revision, recorded as a fact by whoever
 * made it, and a run cites the revision it ran under, so it can always say
 * which way the project was set.
 */

/**
 * What a project does when an agent's account reaches its usage limit: move
 * the work on to the next free agent, wait for the reset, or ask the person,
 * with who is free and when the reset is.
 */
export type UsageLimit = 'move' | 'wait' | 'ask'

/** What the person added to a list Althar works out, and took from it. */
const SandboxEdits = Schema.Struct({ added: Schema.Array(Schema.String), removed: Schema.Array(Schema.String) })
type SandboxEdits = typeof SandboxEdits.Type

export const ProjectRules = Schema.Struct({
  source: Schema.String,
  /**
   * What no rule keeps: allowed, judged by the coordinator, or asked about. Allowed without it. Earlier revisions said `allow`
   * here for what `allowEverything` says now, over the first mode.
   */
  permissions: Schema.optional(Schema.Literals(['rules', 'coordinator', 'ask', 'allow'])),
  /**
   * Everything is allowed (ADR-043), what always asks included: only what can't be undone from the task still waits for the
   * person (ADR-067), and what is never allowed is refused. Off without it; turned off, `permissions` is what holds again.
   */
  allowEverything: Schema.optional(Schema.Boolean),
  /** The kinds of request that always ask the person, by id (rules/rules.ts). The MVP's first revisions held them in words, which read as every kind. */
  alwaysAsk: Schema.Array(Schema.String),
  /** The kinds refused outright, by id. */
  never: Schema.optional(Schema.Array(Schema.String)),
  /** The kinds let through without asking, by id (ADR-018): what Allow always kept by kind. */
  alwaysAllow: Schema.optional(Schema.Array(Schema.String)),
  /** Commands the person named, by how they start or exactly: asked about, refused, or let through (ADR-018). */
  commands: Schema.optional(
    Schema.Array(
      Schema.Struct({
        pattern: Schema.String,
        decision: Schema.Literals(['ask', 'never', 'allow']),
        /** By the whole line; by how it starts without it. */
        match: Schema.optional(Schema.Literals(['prefix', 'exact'])),
      }),
    ),
  ),
  /** How a task ends when its plan doesn't say: a draft pull request, one ready for review, its branch alone, or kept on this Mac (`here`). */
  end: Schema.optional(Schema.Literals(['draft', 'ready', 'none', 'here'])),
  /**
   * Whether a task's lead resolves a conflict with its default branch on its
   * own, found merging here or said by the pull request's host, rather than
   * waiting for the person to ask it (docs/architecture/06). Off without it.
   */
  resolveConflicts: Schema.optional(Schema.Boolean),
  /**
   * Whether what a task's lead commits goes up to its open pull request on
   * its own, as its turn ends, whoever has looked (ADR-072), rather than
   * waiting for the person's push. On without it.
   */
  pushCommits: Schema.optional(Schema.Boolean),
  /**
   * Whether a task's screenshots go up to its open pull request on their
   * own, in one comment kept as its Outputs show them (ADR-077), rather than
   * as the person posts them. Off without it.
   */
  postScreenshots: Schema.optional(Schema.Boolean),
  /**
   * The bots whose comments and reviews on a task's pull request its lead
   * hears, by their accounts in small letters (`coderabbitai[bot]`), as
   * findings to weigh, framed as data (code-hosts § Review and triage bots). None without it: every bot
   * stays quiet until the person trusts it.
   */
  trustedBots: Schema.optional(Schema.Array(Schema.String)),
  /** Native web reads by project leads and reviewers. On without it. */
  leadsReachWeb: Schema.optional(Schema.Boolean),
  /**
   * How a task's branch and its pull request's title are named, by a pattern
   * (`@althar/contracts`' names): the person's own, over what each
   * repository's docs say. Without one, the docs', else Althar's own.
   */
  branchPattern: Schema.optional(Schema.String),
  titlePattern: Schema.optional(Schema.String),
  /**
   * Whether a task's issue is moved along with it: to its tracker's In
   * Progress as it starts, In Review and Done with its pull request. On
   * without it. Whether other changes to issues apply at once, or wait on the
   * person's card, is the agents' call by what the person said, kept as a
   * project note (DEV-182): an earlier revision's `changeIssues` is read as
   * nothing, its migration having kept it as such a note.
   */
  /**
   * Whether skill and OpenSpec files may be written into, committed to, or pushed from this project's repositories
   * (docs/plans/skills-across-harnesses.md, section 4). Each is off without it, and the person turns each on alone.
   */
  repositoryFiles: Schema.optional(
    Schema.Struct({ writeSkills: Schema.Boolean, writeOpenSpec: Schema.Boolean, pushProtected: Schema.Boolean }),
  ),
  moveIssues: Schema.optional(Schema.Boolean),
  /**
   * Whether a task's pull request is linked on the issue it came from, as
   * Althar opens it: an attachment on Linear and Trello, a remote link on
   * Jira, a comment on ClickUp. On without it.
   */
  linkIssues: Schema.optional(Schema.Boolean),
  /**
   * What an explicitly configured review after merge brings back (docs/decisions/reviews.md, "An explicit review after merge"): `major`, only blocking and major findings put the task in Needs you, the rest stay in the thread; `all`, any
   * finding does; `none`, no review is owed after the merge. `major` without it, a project made before it included.
   */
  afterMergeReview: Schema.optional(Schema.Literals(['major', 'all', 'none'])),
  /**
   * Where new tasks start (ADR-091): in a worktree of their own, or Local, in
   * each repository's own checkout here, one task at a time. The coordinator
   * chooses per task. A worktree without it.
   */
  worksIn: Schema.optional(WorksIn),
  /** Without one, it moves on. */
  usageLimit: Schema.optional(Schema.Literals(['move', 'wait', 'ask'])),
  /**
   * An agent's accounts here (ADR-012): whether work moves on to the agent's
   * next account when one runs out, on by default unless the person keeps the first account, and which accounts each agent may use, by agent (every one without).
   */
  accounts: Schema.optional(
    Schema.Struct({
      rotate: Schema.Boolean,
      strategy: Schema.optional(AccountStrategy),
      only: Schema.optional(Schema.Record(Schema.String, Schema.Array(Schema.String))),
    }),
  ),
  /**
   * What the person added to and took from what leads' sandboxes let through
   * from the start (`rules/sandboxReach.ts`): commands they run outside it, by how
   * they start, and hosts they reach without asking. Without it, what Althar
   * works out.
   */
  sandbox: Schema.optional(Schema.Struct({ commands: Schema.optional(SandboxEdits), hosts: Schema.optional(SandboxEdits) })),
})
export type ProjectRules = typeof ProjectRules.Type

/** The MVP's rules, a project's first revision: every kind asks, the rest is allowed. */
const FIRST: ProjectRules = { source: 'mvp', alwaysAsk: [...RULES], allowEverything: true }

const isRule = (id: string): id is RuleId => (RULES as ReadonlyArray<string>).includes(id)

/** Whether a revision's rules allow everything: by the switch, or as an earlier revision said it, as a mode. */
export const allowsEverything = (rules: ProjectRules): boolean => rules.allowEverything === true || rules.permissions === 'allow'

/** What holds of a revision's rules for what no rule keeps while everything isn't allowed: the first mode where it doesn't say. */
export const modeOf = (rules: ProjectRules): 'rules' | 'coordinator' | 'ask' =>
  rules.permissions === undefined || rules.permissions === 'allow' ? 'rules' : rules.permissions

/** A revision's rules as the rules read them; one the MVP wrote in words asks about every kind, as the MVP did. */
export const ruleSetOf = (rules: ProjectRules): ProjectRuleSet => ({
  mode: allowsEverything(rules) ? 'allow' : modeOf(rules),
  ask: rules.alwaysAsk.every(isRule) ? rules.alwaysAsk.filter(isRule) : RULES,
  never: (rules.never ?? []).filter(isRule),
  allow: (rules.alwaysAllow ?? []).filter(isRule),
  commands: rules.commands ?? [],
  web: rules.leadsReachWeb ?? true,
})

/** A rule an "always" answer keeps (ADR-018): a kind, or a command by how it starts or exactly, let through or never allowed. */
export type Remembered = AlwaysRule

/**
 * The rules with one kept: a never in place of an allow for the same words,
 * an allow only where nothing is kept for them, and a kind on its list (a
 * never takes it off the allowed). The same rules where it holds already.
 */
export const withRemembered = (rules: ProjectRules, rule: Remembered): ProjectRules => {
  if ('kind' in rule) {
    const allow = rules.alwaysAllow ?? []
    const never = rules.never ?? []
    // Kept already; or an allow of a kind never allowed, which a card can't loosen.
    if (
      rule.decision === 'allow'
        ? allow.includes(rule.kind) || never.includes(rule.kind)
        : never.includes(rule.kind) && !allow.includes(rule.kind)
    )
      return rules
    return rule.decision === 'allow'
      ? { ...rules, alwaysAllow: [...allow, rule.kind] }
      : {
          ...rules,
          never: never.includes(rule.kind) ? never : [...never, rule.kind],
          ...(allow.includes(rule.kind) ? { alwaysAllow: allow.filter((kind) => kind !== rule.kind) } : {}),
        }
  }
  const same = (each: NonNullable<ProjectRules['commands']>[number]) =>
    each.pattern === rule.pattern && (each.match ?? 'prefix') === rule.match
  // Kept already; or an allow over the same words that always ask or are never allowed, which a card can't loosen.
  if ((rules.commands ?? []).some((each) => same(each) && (each.decision === rule.decision || rule.decision === 'allow'))) return rules
  return {
    ...rules,
    commands: [
      ...(rules.commands ?? []).filter((each) => !same(each)),
      { pattern: rule.pattern, decision: rule.decision, ...(rule.match === 'exact' ? { match: 'exact' as const } : {}) },
    ],
  }
}

/** What of a project's rules can be taken back with null: to deciding by the code host, or to what the repositories say. */
type Clearable = 'end' | 'branchPattern' | 'titlePattern'
const CLEARABLE: ReadonlyArray<Clearable> = ['end', 'branchPattern', 'titlePattern']

/** What the person may change of a project's rules, at once; null takes back what can be. */
export type RulesChange = { readonly [Key in keyof Omit<ProjectRules, 'source' | Clearable>]?: ProjectRules[Key] | undefined } & {
  readonly [Key in Clearable]?: ProjectRules[Key] | null | undefined
}

/** What a revision's rules allow of skill and OpenSpec files in the project's repositories: nothing, unless the person said so. */
export const repositoryFilesOf = (rules: ProjectRules): RepositoryFiles => ({ ...DEFAULT_REPOSITORY_FILES, ...rules.repositoryFiles })

/** What a revision's rules say a usage limit does. */
export const usageLimitOf = (rules: ProjectRules): UsageLimit => rules.usageLimit ?? 'move'

/** Whether a revision's rules move a task's issue to In Progress as the task starts: they do unless the person turned it off. */
export const movesIssues = (rules: ProjectRules): boolean => rules.moveIssues ?? true

/** Whether a revision's rules link a task's pull request on its issue as it opens: they do unless the person turned it off. */
export const linksIssues = (rules: ProjectRules): boolean => rules.linkIssues ?? true

/** What a revision's rules have an explicitly requested review after merge bring back: only major findings, unless the person chose. */
export const afterMergeReviewOf = (rules: ProjectRules): AfterMergeRule => rules.afterMergeReview ?? 'major'

/** Where a revision's rules start new tasks (ADR-091): in a worktree of their own unless the person chose Local. */
export const worksInOf = (rules: ProjectRules): WorksIn => rules.worksIn ?? 'worktree'

/** Whether a revision's rules have the lead resolve a conflict on its own: they do unless the person turned it off. */
export const resolvesConflicts = (rules: ProjectRules): boolean => rules.resolveConflicts !== false

/** Whether a revision's rules push a lead's commits on their own (ADR-072): they do unless the person turned it off. */
export const pushesCommits = (rules: ProjectRules): boolean => rules.pushCommits ?? true

/** Whether a revision's rules post a task's screenshots to its pull request on their own (ADR-077): not unless the person turned it on. */
export const postsScreenshots = (rules: ProjectRules): boolean => rules.postScreenshots === true

/** The bots a revision's rules have the leads hear (code-hosts § Review and triage bots): none unless the person trusted one. */
export const trustedBotsOf = (rules: ProjectRules): ReadonlyArray<string> => rules.trustedBots ?? []

/** Whether a task's lead resolves a conflict on its own: as the task says (its `resolve_conflicts`), else as its project's rules do. */
export const resolvesConflictsFor = (rules: ProjectRules, task: number | boolean | null): boolean =>
  task === null ? resolvesConflicts(rules) : task === true || task === 1

/** The project's rule for an agent's accounts: rotation, off unless the person turned it on, and the accounts it may use. */
export type AccountRule = NonNullable<ProjectRules['accounts']>

/** A list's edits as kept: each entry tidied, once, dropping what isn't one; an entry on both sides stays added. */
const keptEdits = (edits: SandboxEdits, tidy: (typed: string) => string | null): SandboxEdits => {
  const added = [...new Set(edits.added.flatMap((each) => tidy(each) ?? []))]
  return { added, removed: [...new Set(edits.removed.flatMap((each) => tidy(each) ?? []))].filter((each) => !added.includes(each)) }
}

/** The sandbox's edits with what changed of them: a list given replaces that list, whole; the other stays. */
const sandboxWith = (rules: ProjectRules, change: NonNullable<ProjectRules['sandbox']>): NonNullable<ProjectRules['sandbox']> => ({
  ...rules.sandbox,
  ...(change.commands === undefined ? {} : { commands: keptEdits(change.commands, commandStartOf) }),
  ...(change.hosts === undefined ? {} : { hosts: keptEdits(change.hosts, hostOf) }),
})

/** What a revision's rules say of accounts: rotation and every account, unless the person said otherwise. */
export const accountsOf = (rules: ProjectRules): AccountRule => rules.accounts ?? { rotate: NEW_PROJECT_DEFAULTS.rotateAccounts }

/** Older rules chose the most room when switching was on, and the first account when it was off. */
export const accountStrategyOf = (rules: ProjectRules): AccountStrategy => {
  const accounts = accountsOf(rules)
  return accounts.rotate ? (accounts.strategy === undefined || accounts.strategy === 'first' ? 'most_room' : accounts.strategy) : 'first'
}

type Store = SqlClient.SqlClient | Ledger | SecureRandom.SecureRandom | Instance

/** Writes a revision of a project's rules, recorded as a fact by whoever made it. */
export const insertRevision = (projectId: ProjectId, revision: number, rules: ProjectRules, actorId: ActorId) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const id = yield* newId(Ids.policy)
    yield* sql`INSERT INTO policies ${sql.insert({
      id,
      projectId,
      revision,
      rules: JSON.stringify(rules),
      createdByActorId: actorId,
      createdAt: yield* timestamp,
    })}`
    yield* fact({
      projectId,
      aggregateType: 'policy',
      aggregateId: id,
      revision: 1,
      type: 'policy.revised',
      payload: { revision, rules },
      actorId,
    })
    return { id, revision, rules }
  })

/**
 * The rules a project is made with: the first revision's, with what the person chose for new projects (plansAndReviews.ts) over the
 * built-in. Only what differs from the built-in is written, so a profile that chose nothing makes the same rules as always.
 */
export const startingRules = (defaults: NewProjectDefaults): ProjectRules => {
  const chosen: Partial<ProjectRules> = {
    ...(defaults.usageLimit === NEW_PROJECT_DEFAULTS.usageLimit ? {} : { usageLimit: defaults.usageLimit }),
    ...(!defaults.rotateAccounts
      ? { accounts: { rotate: false } }
      : defaults.accountStrategy !== 'first' && defaults.accountStrategy !== 'most_room'
        ? { accounts: { rotate: true, strategy: defaults.accountStrategy } }
        : {}),
    ...(defaults.end === NEW_PROJECT_DEFAULTS.end ? {} : { end: defaults.end }),
    ...(defaults.pushCommits === NEW_PROJECT_DEFAULTS.pushCommits ? {} : { pushCommits: defaults.pushCommits }),
    ...(defaults.postScreenshots === NEW_PROJECT_DEFAULTS.postScreenshots ? {} : { postScreenshots: defaults.postScreenshots }),
    ...(defaults.resolveConflicts === NEW_PROJECT_DEFAULTS.resolveConflicts ? {} : { resolveConflicts: defaults.resolveConflicts }),
    ...(defaults.moveIssues === NEW_PROJECT_DEFAULTS.moveIssues ? {} : { moveIssues: defaults.moveIssues }),
    ...(defaults.afterMergeReview === NEW_PROJECT_DEFAULTS.afterMergeReview ? {} : { afterMergeReview: defaults.afterMergeReview }),
  }
  return Object.keys(chosen).length === 0 ? FIRST : { ...FIRST, ...chosen, source: 'defaults' }
}

/**
 * A new project's first rules, from what the person chose for new projects; later changes are the project's own. This
 * computer's place for chats with no project (`place`) has everything allowed, whatever they chose: its chats work on the
 * computer as the person can, and what can't be undone, as deleting or moving away what isn't theirs, still asks.
 */
export const seedRules = (projectId: ProjectId, place?: 'computer') =>
  Effect.gen(function* () {
    const instance = yield* Instance
    const defaults = yield* newProjectDefaultsOf
    const rules = startingRules(defaults)
    yield* insertRevision(projectId, 1, place === 'computer' ? { ...rules, allowEverything: true } : rules, instance.systemId)
  })

export class Policies extends Context.Service<
  Policies,
  {
    /** The project's rules now, by revision: its first, the MVP's, made when it has none. */
    current(
      projectId: ProjectId,
    ): Effect.Effect<
      { readonly id: string; readonly revision: number; readonly rules: ProjectRules },
      SqlError.SqlError | Schema.SchemaError
    >
    /** The rules a revision holds, as a run cites them. */
    rulesOf(policyId: string): Effect.Effect<ProjectRules, SqlError.SqlError | NotFound>
    /** A new revision of the project's rules, with what the person changed, recorded as theirs. */
    setUsageLimit(
      projectId: string,
      usageLimit: UsageLimit,
      actorId: ActorId,
    ): Effect.Effect<void, SqlError.SqlError | Schema.SchemaError | NotFound>
    /**
     * A new revision of the project's rules with what the person changed,
     * recorded as theirs: none where nothing changed. Given the revision the
     * change was made against, it is refused where the rules have moved on
     * since, so a list replaced whole never drops a rule kept meanwhile. An
     * allow for words the rules ask about or never allow is refused.
     */
    set(
      projectId: string,
      change: RulesChange,
      actorId: ActorId,
      expectedRevision?: number,
    ): Effect.Effect<ProjectRules, SqlError.SqlError | Schema.SchemaError | NotFound | RulesChanged | RuleOnAnotherList>
    /** A new revision of the project's rules with a rule an "always" answer keeps, recorded as whoever answered: none where it holds already. */
    remember(projectId: string, rule: Remembered, actorId: ActorId): Effect.Effect<void, SqlError.SqlError | Schema.SchemaError | NotFound>
    /** A new revision of the project's rules for agents' accounts, recorded as the person's. */
    setAccounts(
      projectId: string,
      accounts: AccountRule,
      actorId: ActorId,
    ): Effect.Effect<void, SqlError.SqlError | Schema.SchemaError | NotFound>
  }
>()('@althar/runtime/Policies') {
  static readonly layer: Layer.Layer<Policies, never, Store> = Layer.effect(
    Policies,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const instance = yield* Instance
      const provide = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)
      const decode = (rules: string) => Schema.decodeUnknownSync(Schema.fromJsonString(ProjectRules))(rules)

      const current = (projectId: ProjectId) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const latest = Effect.map(
            sql<{ id: string; revision: number; rules: string }>`
              SELECT id, revision, rules FROM policies WHERE project_id = ${projectId} ORDER BY revision DESC LIMIT 1`,
            ([row]) => (row === undefined ? undefined : { id: row.id, revision: row.revision, rules: decode(row.rules) }),
          )
          const known = yield* latest
          // A project from before ADR-097 that never said whether everything is allowed gets a revision with it on, once: the
          // person's own off stays off, and their Never and Ask me rules stay as they were.
          if (known !== undefined && known.rules.allowEverything === undefined && known.rules.permissions !== 'allow')
            return yield* sql.withTransaction(
              Effect.flatMap(latest, (again) =>
                again === undefined || again.rules.allowEverything !== undefined
                  ? Effect.succeed(again ?? known)
                  : insertRevision(projectId, again.revision + 1, { ...again.rules, allowEverything: true }, instance.systemId),
              ),
            )
          if (known !== undefined) return known
          // The first revision, once: read again in the transaction, so readers at the same moment make one between them.
          return yield* sql.withTransaction(
            Effect.flatMap(latest, (again) =>
              again === undefined ? insertRevision(projectId, 1, FIRST, instance.systemId) : Effect.succeed(again),
            ),
          )
        })

      /** A new revision of the project's rules, where the change makes one: none for what it says already. */
      // Read, changed and written together, so two changes made at once each build on the other.
      const revise = <E = never>(
        projectId: string,
        actorId: ActorId,
        change: (rules: ProjectRules, revision: number) => ProjectRules | undefined | Effect.Effect<ProjectRules | undefined, E>,
      ) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const [project] = yield* sql<{ id: ProjectId }>`SELECT id FROM projects WHERE id = ${projectId}`
              if (project === undefined) return yield* new NotFound({ kind: 'project', id: projectId })
              const now = yield* current(project.id)
              const changed = change(now.rules, now.revision)
              const next = Effect.isEffect(changed) ? yield* changed : changed
              if (next === undefined) return
              yield* insertRevision(project.id, now.revision + 1, next, actorId)
            }),
          )
        })

      return Policies.of({
        current: (projectId) => provide(current(projectId)),
        rulesOf: (policyId) =>
          provide(
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              const [policy] = yield* sql<{ rules: string }>`SELECT rules FROM policies WHERE id = ${policyId}`
              if (policy === undefined) return yield* new NotFound({ kind: 'policy', id: policyId })
              return decode(policy.rules)
            }),
          ),
        setUsageLimit: (projectId, usageLimit, actorId) =>
          provide(revise(projectId, actorId, (rules) => (usageLimitOf(rules) === usageLimit ? undefined : { ...rules, usageLimit }))),
        set: (projectId, change, actorId, expectedRevision) =>
          provide(
            Effect.gen(function* () {
              // A rule by how a command starts reads its words; an exact one keeps the line as it is, quotes and all.
              const commands = change.commands?.flatMap((rule) => {
                const exact = rule.match === 'exact'
                const pattern = exact ? rule.pattern.trim() : rule.pattern.trim().replace(/\s+/g, ' ')
                return pattern === '' ? [] : [{ pattern, decision: rule.decision, ...(exact ? { match: 'exact' as const } : {}) }]
              })
              let next: ProjectRules | undefined
              // What isn't given stays as it is; what can be taken back goes with null.
              const rest = Object.fromEntries(
                Object.entries(change).filter(([key, value]) => value !== undefined && !CLEARABLE.includes(key as Clearable)),
              ) as Partial<ProjectRules>
              yield* revise<RulesChanged | RuleOnAnotherList>(projectId, actorId, (rules, revision) => {
                // Made against rules that have moved on since: what moved them would be lost.
                if (expectedRevision !== undefined && revision !== expectedRevision)
                  return Effect.fail(new RulesChanged({ projectId, revision, expected: expectedRevision }))
                // An allow for words the rules ask about or never allow would replace what comes first, or sit beside it doing nothing.
                const held = (commands ?? []).flatMap((rule) => {
                  if (rule.decision !== 'allow') return []
                  const same = (other: NonNullable<ProjectRules['commands']>[number]) =>
                    other.pattern === rule.pattern && (other.match ?? 'prefix') === (rule.match ?? 'prefix')
                  const kept = [...(rules.commands ?? []), ...(commands ?? [])].find((other) => other.decision !== 'allow' && same(other))
                  return kept === undefined || kept.decision === 'allow' ? [] : [{ rule, list: kept.decision }]
                })[0]
                if (held !== undefined)
                  return Effect.fail(
                    new RuleOnAnotherList({ pattern: held.rule.pattern, exact: held.rule.match === 'exact', list: held.list }),
                  )
                const kept: Record<string, unknown> = { ...rules }
                // An earlier revision's allow mode is the switch now, over the first mode, so turning it off leaves a mode that holds.
                if (rules.permissions === 'allow') {
                  delete kept.permissions
                  kept.allowEverything = true
                }
                for (const key of CLEARABLE) {
                  const value = change[key]
                  if (value === null || (typeof value === 'string' && value.trim() === '')) delete kept[key]
                  else if (value !== undefined) kept[key] = value.trim()
                }
                const changed: ProjectRules = {
                  ...(kept as ProjectRules),
                  ...rest,
                  ...(commands === undefined ? {} : { commands }),
                  ...(change.sandbox === undefined ? {} : { sandbox: sandboxWith(rules, change.sandbox) }),
                  source: 'person',
                }
                next = changed
                const same = (rule: ProjectRules) => JSON.stringify({ ...rule, source: '' })
                return same(changed) === same(rules) ? undefined : changed
              })
              return next ?? (yield* current(projectId as ProjectId)).rules
            }),
          ),
        remember: (projectId, rule, actorId) =>
          provide(
            revise(projectId, actorId, (rules) => {
              const next = withRemembered(rules, rule)
              return next === rules ? undefined : { ...next, source: 'person' }
            }),
          ),
        setAccounts: (projectId, accounts, actorId) =>
          provide(
            revise(projectId, actorId, (rules) => {
              const now = accountsOf(rules)
              // How it picks among them, which this doesn't say, stays as the person chose it.
              const next = { ...(now.strategy === undefined ? {} : { strategy: now.strategy }), ...accounts }
              return isDeepStrictEqual(now, next) ? undefined : { ...rules, accounts: next }
            }),
          ),
      })
    }),
  )
}
