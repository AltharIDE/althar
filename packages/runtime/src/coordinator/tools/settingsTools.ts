import {
  AccountStrategy,
  ArtifactsHow,
  AtOnceCount,
  CommandRule,
  FolderWait,
  AfterMergeRule,
  NewProjectDefaults,
  PlansAndReviews,
  ProjectInk,
  ProjectTracker,
  RepositoryFilesSetting,
  RepositoryRole,
  RepositorySetup,
  RuleKind,
  SealStyle,
  ShipRoute,
  settingsSectionOf,
  type SettingChangeCard,
  type SettingChanged,
  type SettingChanger,
  UsageLimit,
  WorksIn,
  type WorkspaceWorker,
} from '@althar/contracts'
import { type ActorId, Ids, newId, type ProjectId } from '@althar/domain'
import type { Ledger } from '@althar/persistence-sqlite'
import { setEachActive } from '@althar/skills'
import { Context, Effect, Layer, Schema } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import { Automations } from '../../workflow/tasks/automations'
import { Busy } from '../../workflow/busy/busy'
import { ownOf, workerAtOnceKey } from '../../kit/machine/workerAtOnce'
import { CanvasSaves } from '../canvases/canvasSaves'
import type { Changes } from '../../workflow/changes/changes'
import { Agents, RuntimeConfig } from '../../store/instance/config'
import { CloudAccount } from '../../connections/cloudAccount'
import { Connections } from '../../connections/connections'
import { BranchNotFound, RulesChanged } from '../../kit/errors/errors'
import { coAuthorOn, setCoAuthor } from '../../connections/codeHosts/credit'
import { FolderCleanup } from '../../workflow/tasks/folderCleanup'
import { workspaceWorkers } from '../../workspace/workers/workspaceWorkers'
import { Instance } from '../../store/instance/instance'
import { Models } from '../../agents/models/models'
import { Accounts } from '../../agents/accounts/accounts'
import type { PlanUsage } from '../../agents/accounts/planUsage'
import type { Sessions } from '../../sessions/sessions'
import { turnAgentOff } from '../../sessions/turningOff'
import { notesOf } from '../../store/threads/notes'
import { instructionsOf } from '../../policy/instructions'
import type { Permissions } from '../../policy/permissions/permissions'
import { newProjectDefaultsOf, plansAndReviewsOf, setNewProjectDefaults, setPlansAndReviews } from '../../policy/plansAndReviews'
import {
  accountsOf,
  accountStrategyOf,
  allowsEverything,
  modeOf,
  movesIssues,
  linksIssues,
  Policies,
  postsScreenshots,
  pushesCommits,
  repositoryFilesOf,
  resolvesConflicts,
  ruleSetOf,
  usageLimitOf,
  afterMergeReviewOf,
  worksInOf,
} from '../../policy/policies'
import { Projects, towardIn, towardThere } from '../../workspace/projects/projects'
import { projectTracker } from '../../connections/issues/projectTracker'
import type { PullRequestScreenshots } from '../../workflow/pullRequests/pullRequestScreenshots'
import { reviewSeal, setReviewSeal, setReviewSealStyle } from '../../workflow/changes/pullRequestReview'
import { fact, timestamp } from '../../store/records/records'
import { postTeamReviews, sendMidTurn, setPostTeamReviews, setSendMidTurn } from '../../workflow/reviews/reviews'
import { setShipRoute, shipRouteSetting } from '../../workflow/runs/shipRoute'
import { applyRules, type RulesSent } from '../../workflow/changes/rulesChange'
import { workedOutReach } from '../../policy/rules/sandboxReach'
import { listSkills } from '../../agents/tools/skills'
import { addItem, updateItem } from '../../store/threads/threads'
import { defineTool, POOL } from '../../store/tools/toolDefinition'
import { ToolServer, type ToolAccess } from '../../agents/tools/toolServer'
import { ToolRefused } from '../../kit/errors/toolErrors'
import { agentTools } from '../../agents/tools/agentTools'
import {
  agentsTurnedOff,
  changesOf,
  defaultEfforts,
  inWords,
  letsInEveryAccount,
  modelsTurnedOff,
  onlyAccounts,
  plainNames,
  said,
  seen,
  type Names,
} from './settingWords'

/*
 * Settings, as the person changes them on the Settings screens, for the
 * coordinator and leads alike (ADR-097, docs/plans/capable-by-default.md
 * phase 2): `read_settings` reads a section, or every one, and
 * `change_settings` changes one through the call its screen makes, so the
 * screen shows it at once.
 *
 * Althar, not the agent, reads whether a change loosens what asks: each
 * setting says how it loosens (a mode's order, a list's taking out or adding,
 * a switch turned on), and a change that loosens anything is loosening as a
 * whole. That goes only on the person's own message in the turn (`byPerson`,
 * as ADR-081's asked-for tools); in any other turn it is a card they press.
 * Everything else goes at once. Each change is a line in the agent's thread,
 * before and after, with Undo; Settings says who changed a setting last while
 * it stays as they left it.
 */

type Values = Readonly<Record<string, unknown>>

/** One setting of a section: its words as the screen shows them, what it takes, and how a change to it loosens what asks. */
interface Field {
  readonly label: string
  readonly takes: string
  readonly schema: Schema.Codec<unknown, unknown>
  /** Whether going from one value to the other loosens what asks; plain where left out. */
  readonly loosens?: (before: unknown, after: unknown, names: Names) => boolean
  /** When it loosens, in words, for read_settings. */
  readonly loosening?: string
  /** What a change to it says, a line for each thing that moved, where the generic diff of its value doesn't say it well. */
  readonly say?: (before: unknown, after: unknown, names: Names) => ReadonlyArray<string>
  /** A map it takes replaces the whole of what was there, so a key left out is taken out; otherwise a map names only the keys it changes. */
  readonly whole?: boolean
  /** A key of its map a change adds was absent before, and Undo takes it away by writing none for it. */
  readonly forgets?: boolean
}

/** What of a change loosens what asks, in words, and the settings it may be of. */
interface Loosened {
  readonly words: string
  readonly keys: ReadonlyArray<string>
}

/** What was looked at as a change goes back: the revision of the project's rules, which their write is refused past. */
interface Stood {
  readonly revision: number
}

/** The settings moved since what a change left: it isn't put back over that. */
class SettingMoved extends Schema.TaggedError<SettingMoved>()('SettingMoved', {}) {}

/** The sections whose write is a few rows of Althar's own: looked at and put back in one transaction. */
const ROWS_ALONE: ReadonlySet<string> = new Set(['project/general', 'althar/this-mac', 'althar/tasks', 'althar/pull-requests'])

/** The sections kept as a revision of the project's rules. */
const RULES: ReadonlySet<string> = new Set(['project/tasks', 'project/rules'])

/** A section of the Settings screens, by its address, with what it holds and how a change to it is made. */
interface Section {
  readonly id: string
  readonly title: string
  readonly scope: 'project' | 'althar'
  /** What else the screen holds that isn't changed here, and why. */
  readonly note?: string
  readonly fields: Readonly<Record<string, Field>>
  readonly read: (projectId: string) => Effect.Effect<Values, unknown, Needs>
  /** Makes a change: only the fields given, each read already. */
  readonly write?: (projectId: string, change: Values, actorId: ActorId, stood?: Stood) => Effect.Effect<void, unknown, Needs>
  /** Refuses a change that can't be made as it stands, before the person is asked for it. */
  readonly looks?: (projectId: string, change: Values) => Effect.Effect<void, unknown, Needs>
  /** What of a change loosens what asks, read across its fields together, where a field alone can't say (a rule moved between lists). */
  readonly loosens?: (before: Values, after: Values) => ReadonlyArray<Loosened>
}

type Needs =
  | SqlClient.SqlClient
  | CloudAccount
  | Ledger
  | SecureRandom.SecureRandom
  | Instance
  | Policies
  | Permissions
  | Changes
  | PullRequestScreenshots
  | Projects
  | Busy
  | FolderCleanup
  | Automations
  | Models
  | Connections
  | Agents
  | Accounts
  | RuntimeConfig
  | CanvasSaves
  | Sessions
  | PlanUsage

const stable = (value: unknown): string =>
  JSON.stringify(value, (_key, inner: unknown) =>
    inner !== null && typeof inner === 'object' && !Array.isArray(inner)
      ? Object.fromEntries(Object.entries(inner).sort(([a], [b]) => a.localeCompare(b)))
      : inner,
  ) ?? 'null'

const same = (a: unknown, b: unknown) => stable(a) === stable(b)

const isMap = (value: unknown): value is Values => value !== null && typeof value === 'object' && !Array.isArray(value)

/**
 * Whether a setting still holds what a change left it: its value now is the one given. A map that names only the fields
 * it changes holds while those fields do, at any depth, whatever the others became (a repository's role, while its
 * change target moved on); one given whole, or any other value, holds only as it is. A key absent holds only as none, where the setting takes none to mean taking it away (`forgets`).
 */
const holdsAt = (now: unknown, given: unknown, whole: boolean, forgets: boolean): boolean =>
  !whole && isMap(now) && isMap(given)
    ? Object.entries(given).every(([key, value]) =>
        key in now ? holdsAt(now[key], value, whole, false) : forgets && (value === null || value === undefined),
      )
    : same(now, given)

const holds = (field: Field | undefined, now: unknown, given: unknown): boolean =>
  holdsAt(now, given, field?.whole === true, field?.forgets === true)

/**
 * A map's fields a change names, as they were, for Undo to put back: the rest of a map it changes only in part isn't its
 * to put back. A key that was absent is none, where the setting takes none to mean taking it away (`forgets`).
 */
const namedAt = (now: unknown, given: unknown, forgets: boolean, top: boolean): unknown => {
  if (!isMap(given) || !isMap(now)) return now
  const kept: Record<string, unknown> = {}
  for (const [key, value] of Object.entries(given)) {
    if (key in now) kept[key] = namedAt(now[key], value, forgets, false)
    else if (top && forgets) kept[key] = null
  }
  return kept
}

const named = (field: Field | undefined, now: unknown, given: unknown): unknown =>
  field?.whole === true ? now : namedAt(now, given, field?.forgets === true, true)

/* ---- How a setting loosens what asks ---- */

/** A switch that loosens turned on. */
const turnedOn = (before: unknown, after: unknown) => before !== true && after === true

/** A mode, from the most asks to the fewest: a move along it loosens. */
const toward = (order: ReadonlyArray<string>) => (before: unknown, after: unknown) =>
  order.indexOf(String(after)) > order.indexOf(String(before))

/** A list that lets more through as it grows: anything added loosens. */
const added = (before: unknown, after: unknown) => {
  const was = new Set((before as ReadonlyArray<string> | null) ?? [])
  return ((after as ReadonlyArray<string> | null) ?? []).some((one) => !was.has(one))
}

/** The mode under the switch, from the most asks to the fewest. */
const MODES = ['ask', 'coordinator', 'rules'] as const

/** How strictly a kind of the rules, or a command, is held: never, then asked about, then the mode's, then allowed. */
const strictness = (never: ReadonlyArray<string>, ask: ReadonlyArray<string>, allow: ReadonlyArray<string>, one: string) =>
  never.includes(one) ? 3 : ask.includes(one) ? 2 : allow.includes(one) ? 0 : 1

/** The kinds and commands a change to the rules holds less strictly than before, by their names. */
const rulesLoosened = (before: Values, after: Values): ReadonlyArray<Loosened> => {
  const list = (values: Values, key: string) => (values[key] as ReadonlyArray<string> | undefined) ?? []
  const kinds = new Set([
    ...list(before, 'never'),
    ...list(before, 'alwaysAsk'),
    ...list(before, 'alwaysAllow'),
    ...list(after, 'alwaysAllow'),
  ])
  const looser = [...kinds].filter(
    (kind) =>
      strictness(list(after, 'never'), list(after, 'alwaysAsk'), list(after, 'alwaysAllow'), kind) <
      strictness(list(before, 'never'), list(before, 'alwaysAsk'), list(before, 'alwaysAllow'), kind),
  )
  const commands = (values: Values) => {
    const rules = (values['commands'] as ReadonlyArray<typeof CommandRule.Type> | undefined) ?? []
    const named = (decision: string) =>
      rules.filter((rule) => rule.decision === decision).map((rule) => `${rule.match === 'exact' ? '=' : ''}${rule.pattern}`)
    return { never: named('never'), ask: named('ask'), allow: named('allow') }
  }
  const was = commands(before)
  const now = commands(after)
  const patterns = new Set([...was.never, ...was.ask, ...was.allow, ...now.allow])
  const looserCommands = [...patterns].filter(
    (pattern) => strictness(now.never, now.ask, now.allow, pattern) < strictness(was.never, was.ask, was.allow, pattern),
  )
  return [
    ...looser.map((kind) => ({ words: `the rule ${kind}`, keys: ['never', 'alwaysAsk', 'alwaysAllow'] })),
    ...looserCommands.map((pattern) => ({ words: `the command ${pattern.replace(/^=/, '')}`, keys: ['commands'] })),
  ]
}

/* ---- Reading the input ---- */

const read = <A>(schema: Schema.Codec<A, unknown>, input: unknown, what: string) =>
  Schema.decodeUnknownEffect(schema)(input).pipe(
    Effect.mapError((error) => new ToolRefused({ message: `Althar couldn't read ${what}: ${error.message}` })),
  )

const Reading = Schema.Struct({ section: Schema.optional(Schema.String) })
const Changing = Schema.Struct({
  section: Schema.optional(Schema.String),
  change: Schema.optional(Schema.Record(Schema.String, Schema.Unknown)),
  undo: Schema.optional(Schema.String),
  why: Schema.optional(Schema.String),
  message_id: Schema.optional(Schema.String),
})

const field = (
  label: string,
  takes: string,
  schema: Schema.Top,
  more: Pick<Field, 'loosens' | 'loosening' | 'say' | 'whole' | 'forgets'> = {},
): Field => ({
  label,
  takes,
  schema: schema as unknown as Schema.Codec<unknown, unknown>,
  ...more,
})

const SWITCH = 'true or false'

/** How far Ship goes, from the least. */
const SHIPS: ReadonlyArray<ShipRoute['far']> = ['push', 'ready', 'merge']

/**
 * Whether a default route for Ship asks less of the person than the one before: it goes further, or has no review where
 * there was one. None is each task's own: reviewed first, then only pushed, unless the task ends ready. So a route is
 * further than none where it does more than push, and none may be further than one that only pushes.
 */
const shipGoesFurther = (before: unknown, after: unknown) => {
  const was = (before ?? { review: true, far: 'push' }) as ShipRoute
  const now = (after ?? { review: true, far: 'ready' }) as ShipRoute
  return SHIPS.indexOf(now.far) > SHIPS.indexOf(was.far) || (was.review && !now.review)
}
const kinds = `a list of the rules' kinds: ${RuleKind.literals.join(', ')}`

/** What a row of setting_changes keeps. */
interface ChangeRow {
  readonly id: string
  readonly projectId: string | null
  readonly section: string
  readonly change: string
  readonly before: string
  readonly after: string
  readonly byKind: 'coordinator' | 'lead'
  readonly byTaskId: string | null
  readonly threadId: string
  readonly itemId: string | null
  readonly words: string | null
  readonly loosens: number
  readonly state: SettingChangeCard['state']
  readonly createdAt: string
  readonly updatedAt: string
}

export class SettingsTools extends Context.Service<
  SettingsTools,
  {
    /** The person answers an agent's card asking to change a setting that loosens what asks: yes makes it, as their press. */
    answer(itemId: string, yes: boolean): Effect.Effect<void, unknown>
    /** The person's Undo on an agent's line: what it changed goes back, at once, as their own change. */
    undo(itemId: string): Effect.Effect<void, unknown>
    /** The settings an agent changed that stay as it left them: a project's, or Althar's own with no project. */
    changed(projectId: string | null): Effect.Effect<ReadonlyArray<SettingChanged>, unknown>
  }
>()('@althar/runtime/SettingsTools') {
  static readonly layer: Layer.Layer<SettingsTools, never, Needs | ToolServer> = Layer.effect(
    SettingsTools,
    Effect.gen(function* () {
      const context = yield* Effect.context<Needs>()
      const instance = yield* Instance
      const provide = <A, E>(effect: Effect.Effect<A, E, Needs>) => Effect.provideContext(effect, context)

      /** The rules as the screen shows them, and a change to them through the call the screen makes. */
      const rulesOf = (projectId: string) =>
        Effect.gen(function* () {
          const policies = yield* Policies
          const { rules } = yield* policies.current(projectId as ProjectId)
          const set = ruleSetOf(rules)
          const accounts = accountsOf(rules)
          const reach = yield* workedOutReach(projectId, null)
          const edits = { commands: rules.sandbox?.commands, hosts: rules.sandbox?.hosts }
          const withEdits = (
            worked: ReadonlyArray<string>,
            edit: { added: ReadonlyArray<string>; removed: ReadonlyArray<string> } | undefined,
          ) => {
            const removed = new Set(edit?.removed ?? [])
            return [...new Set([...worked, ...(edit?.added ?? [])])].filter((one) => !removed.has(one))
          }
          return {
            rules,
            reach,
            view: {
              permissions: modeOf(rules),
              allowEverything: allowsEverything(rules),
              alwaysAsk: set.ask,
              never: set.never,
              alwaysAllow: set.allow,
              commands: set.commands,
              sandboxCommands: withEdits(reach.commands, edits.commands),
              sandboxHosts: withEdits(reach.hosts, edits.hosts),
              leadsReachWeb: rules.leadsReachWeb ?? true,
              usageLimit: usageLimitOf(rules),
              rotateAccounts: accounts.rotate,
              accountStrategy: accountStrategyOf(rules),
              onlyAccounts: accounts.only ?? null,
              end: rules.end ?? null,
              repositoryFiles: repositoryFilesOf(rules),
              worksIn: worksInOf(rules),
              resolveConflicts: resolvesConflicts(rules),
              pushCommits: pushesCommits(rules),
              postScreenshots: postsScreenshots(rules),
              moveIssues: movesIssues(rules),
              linkIssues: linksIssues(rules),
              afterMergeReview: afterMergeReviewOf(rules),
              branchPattern: rules.branchPattern ?? null,
              titlePattern: rules.titlePattern ?? null,
            } as Values,
          }
        })
      const RULE_KEYS = new Set([
        'permissions',
        'allowEverything',
        'alwaysAsk',
        'never',
        'alwaysAllow',
        'commands',
        'leadsReachWeb',
        'usageLimit',
        'rotateAccounts',
        'accountStrategy',
        'onlyAccounts',
        'end',
        'repositoryFiles',
        'worksIn',
        'resolveConflicts',
        'pushCommits',
        'postScreenshots',
        'moveIssues',
        'linkIssues',
        'afterMergeReview',
        'branchPattern',
        'titlePattern',
      ])
      /** A change to the rules' fields, the sandbox's lists as the edits the screen sends. */
      const writeRules = (projectId: string, change: Values, actorId: ActorId, stood?: Stood) =>
        Effect.gen(function* () {
          const { reach, rules } = yield* rulesOf(projectId)
          // What was taken out before stays out, though Althar doesn't work it out just now, unless it is wanted again.
          const edit = (worked: ReadonlyArray<string>, wanted: ReadonlyArray<string>, removed: ReadonlyArray<string> = []) => ({
            added: wanted.filter((one) => !worked.includes(one)),
            removed: [...new Set([...worked, ...removed])].filter((one) => !wanted.includes(one)),
          })
          const sandbox = {
            ...(change['sandboxCommands'] === undefined
              ? {}
              : {
                  commands: edit(reach.commands, change['sandboxCommands'] as ReadonlyArray<string>, rules.sandbox?.commands?.removed),
                }),
            ...(change['sandboxHosts'] === undefined
              ? {}
              : { hosts: edit(reach.hosts, change['sandboxHosts'] as ReadonlyArray<string>, rules.sandbox?.hosts?.removed) }),
          }
          const sent = Object.fromEntries(Object.entries(change).filter(([key]) => RULE_KEYS.has(key))) as RulesSent
          yield* applyRules(projectId, { ...sent, ...(Object.keys(sandbox).length === 0 ? {} : { sandbox }) }, actorId, stood?.revision)
        })
      const pick = (values: Values, keys: ReadonlyArray<string>) => Object.fromEntries(keys.map((key) => [key, values[key]]))

      /** The project's repositories by name. */
      const repositoriesOf = (projectId: string) =>
        Effect.gen(function* () {
          return yield* (yield* Projects).repositories(projectId)
        })
      /** Each repository named in a change, by its name, or refused with the names it has. */
      const byName = (projectId: string, named: Values) =>
        Effect.gen(function* () {
          const all = yield* repositoriesOf(projectId)
          return yield* Effect.forEach(Object.entries(named), ([name, value]) => {
            const found = all.find((one) => one.name === name)
            return found === undefined
              ? Effect.fail(
                  new ToolRefused({
                    message: `The project has no repository called ${name}. Its repositories: ${all.map((one) => one.name).join(', ')}.`,
                  }),
                )
              : Effect.succeed({ repository: found, value })
          })
        })

      /** As the screen says it: a branch new tasks work toward is one the repository has. */
      const aBranchOf = <E, R>(name: string, branch: unknown, looked: Effect.Effect<void, E, R>) =>
        Effect.catchIf(
          looked,
          (error) => error instanceof BranchNotFound,
          () => Effect.fail(new ToolRefused({ message: `${name} has no branch ${String(branch)}: new tasks work toward one it has.` })),
        )

      const SECTIONS: ReadonlyArray<Section> = [
        /* ---- A project's ---- */
        {
          id: 'project/general',
          title: 'General',
          scope: 'project',
          fields: {
            name: field('Name', 'a few words', Schema.String),
            ink: field('Colour', `the ink of the project's mark: ${ProjectInk.literals.join(', ')}`, ProjectInk),
          },
          read: (projectId) =>
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              const [project] = yield* sql<{ name: string; ink: string | null }>`SELECT name, ink FROM projects WHERE id = ${projectId}`
              return { name: project?.name ?? '', ink: project?.ink ?? null }
            }),
          write: (projectId, change) =>
            Effect.gen(function* () {
              const projects = yield* Projects
              if (typeof change['name'] === 'string') yield* projects.rename(projectId, change['name'])
              if (typeof change['ink'] === 'string') yield* projects.setInk(projectId, change['ink'] as ProjectInk)
            }),
        },
        {
          id: 'project/code',
          title: 'Code and issues',
          scope: 'project',
          note: "Adding a repository, connecting a code host or a tracker, and leaving a repository out are the person's: say so, and they do it here.",
          fields: {
            repositories: field(
              'Repositories',
              `by name, each one's role (${RepositoryRole.literals.join(', ')}) and, for a fork, where its work goes (upstream or fork): { "app": { "role": "frontend" } }`,
              Schema.Record(
                Schema.String,
                Schema.Struct({
                  role: Schema.optional(RepositoryRole),
                  changeTarget: Schema.optional(Schema.NullOr(Schema.Literals(['upstream', 'fork', 'upstream_branch']))),
                }),
              ),
            ),
            tracker: field(
              'Tracker',
              'the connection its issues are on, by its id as althar/code-hosts lists it, and where on it ({ id, name }), or null to learn it from its issues',
              Schema.NullOr(ProjectTracker),
            ),
            artifacts: field(
              'Artifacts',
              'where Save to repo puts an artifact unless someone picks somewhere else: { repository (by name), folder (in it, ending in /, or "" for its root), how (pr: a pull request of its own; main: straight to its default branch), follow (true: each new version committed as it is published) }, naming only what changes; null until the first save sets it',
              Schema.NullOr(
                Schema.Struct({
                  repository: Schema.optional(Schema.String),
                  folder: Schema.optional(Schema.String),
                  how: Schema.optional(ArtifactsHow),
                  follow: Schema.optional(Schema.Boolean),
                }),
              ),
            ),
          },
          read: (projectId) =>
            Effect.gen(function* () {
              const repositories = yield* repositoriesOf(projectId)
              const bound = yield* projectTracker(projectId)
              const home = yield* (yield* CanvasSaves).home(projectId)
              return {
                repositories: Object.fromEntries(
                  repositories.map((one) => [one.name, { role: one.role, changeTarget: one.fork?.target ?? null }]),
                ),
                tracker: bound === null ? null : { connectionId: bound.connectionId, container: bound.container },
                artifacts: home === null ? null : { repository: home.repository, folder: home.folder, how: home.how, follow: home.follow },
              }
            }),
          write: (projectId, change) =>
            Effect.gen(function* () {
              const projects = yield* Projects
              if (change['repositories'] !== undefined)
                for (const { repository, value } of yield* byName(projectId, change['repositories'] as Values)) {
                  const asked = value as { role?: string; changeTarget?: string | null }
                  // Pushing branches upstream needs the host to say the person can push there: chosen on the screen, which asks it.
                  if (asked.changeTarget === 'upstream_branch')
                    return yield* new ToolRefused({
                      message: `Branches upstream are the person's to choose for ${repository.name}, on the screen, where Althar checks they can push there.`,
                    })
                  yield* projects.setRepository({
                    projectId,
                    repositoryId: repository.id,
                    ...(asked.role === undefined ? {} : { role: asked.role }),
                    ...(asked.changeTarget == null || repository.fork === null ? {} : { changeTarget: asked.changeTarget }),
                  })
                }
              if (change['tracker'] !== undefined)
                yield* projects.setTracker(
                  projectId,
                  change['tracker'] as { connectionId: string; container: { id: string; name: string } | null } | null,
                )
              if (change['artifacts'] !== undefined) {
                const saves = yield* CanvasSaves
                const asked = change['artifacts'] as { repository?: string; folder?: string; how?: ArtifactsHow; follow?: boolean } | null
                if (asked === null) yield* saves.setHome(projectId, null)
                else {
                  // What the change leaves out stays as it is; with no place yet, it starts as the first save's would.
                  const kept = yield* saves.home(projectId)
                  const name = asked.repository ?? kept?.repository
                  if (name === undefined)
                    return yield* new ToolRefused({
                      message: 'The project has no place for artifacts yet: name the repository they go in.',
                    })
                  const [named] = yield* byName(projectId, { [name]: null })
                  yield* saves.setHome(projectId, {
                    repositoryId: named!.repository.id,
                    folder: asked.folder ?? kept?.folder ?? 'design/',
                    how: asked.how ?? kept?.how ?? 'pr',
                    follow: asked.follow ?? kept?.follow ?? true,
                  })
                }
              }
            }),
        },
        {
          id: 'project/tasks',
          title: 'Tasks',
          scope: 'project',
          note: 'Where its tasks start, how they go, and what a finished task makes: its pull request and its issue. What new projects start with is althar/tasks.',
          fields: {
            worksIn: field('New tasks start', 'worktree (a folder of their own) or checkout (Local, in the person’s checkout)', WorksIn),
            workToward: field(
              'Work toward',
              'by repository name, the branch new tasks work toward there, or null for its default branch: { "app": "release/0.8.0" }',
              Schema.Record(Schema.String, Schema.NullOr(Schema.String)),
              // It says where work goes, so any of them moved is asked.
              { loosens: () => true, loosening: 'new tasks work toward another branch' },
            ),
            usageLimit: field('At an agent’s usage limit', 'move (to another), wait, or ask', UsageLimit),
            rotateAccounts: field('Move to an agent’s next account', SWITCH, Schema.Boolean),
            accountStrategy: field('Account strategy', 'first, most_room, least_room, random, or in_order', AccountStrategy),
            onlyAccounts: field(
              'Accounts its work runs on',
              'by agent id, the account ids it may use, or null for every account',
              Schema.NullOr(Schema.Record(Schema.String, Schema.Array(Schema.String))),
              {
                whole: true,
                loosens: letsInEveryAccount,
                loosening: 'an agent is left with no account that is there, which lets in every one',
                say: onlyAccounts('Accounts its work runs on'),
              },
            ),
            branchPattern: field('Branch names', 'a pattern, or null for what each repository says', Schema.NullOr(Schema.String)),
            titlePattern: field('Pull request titles', 'a pattern, or null for what each repository says', Schema.NullOr(Schema.String)),
            end: field(
              'How a task ends',
              'draft, ready (a pull request), none (its branch pushed), here (kept on this computer, nothing pushed), or null for a draft where Althar is connected',
              Schema.NullOr(Schema.Literals(['draft', 'ready', 'none', 'here'])),
            ),
            pushCommits: field('Push the lead’s commits automatically', SWITCH, Schema.Boolean),
            postScreenshots: field('Post screenshots automatically', SWITCH, Schema.Boolean),
            resolveConflicts: field('Resolve conflicts automatically', SWITCH, Schema.Boolean),
            moveIssues: field('Move issues automatically', SWITCH, Schema.Boolean),
            linkIssues: field('Link pull requests on their issues (a comment on ClickUp)', SWITCH, Schema.Boolean),
            afterMergeReview: field(
              'After a small change merges',
              'major (reviewed; only blocking and major findings come back to the person), all (any finding comes back), or none (no review after the merge)',
              AfterMergeRule,
            ),
            repositoryFiles: field(
              'Skill and OpenSpec files',
              '{ "writeSkills", "writeOpenSpec", "pushProtected" }, each true or false',
              RepositoryFilesSetting,
              {
                loosens: (before, after) => {
                  const was = before as Record<string, boolean>
                  const now = after as Record<string, boolean>
                  return Object.keys(now).some((key) => now[key] === true && was[key] !== true)
                },
                loosening: 'any of them turned on',
              },
            ),
          },
          read: (projectId) =>
            Effect.gen(function* () {
              const { view } = yield* rulesOf(projectId)
              const repositories = yield* repositoriesOf(projectId)
              return {
                ...pick(view, [
                  'worksIn',
                  'usageLimit',
                  'rotateAccounts',
                  'accountStrategy',
                  'onlyAccounts',
                  'branchPattern',
                  'titlePattern',
                  'end',
                  'pushCommits',
                  'postScreenshots',
                  'resolveConflicts',
                  'moveIssues',
                  'linkIssues',
                  'afterMergeReview',
                  'repositoryFiles',
                ]),
                workToward: Object.fromEntries(repositories.map((one) => [one.name, one.workToward])),
              }
            }),
          looks: (projectId, change) =>
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              for (const { repository, value } of yield* byName(projectId, (change['workToward'] ?? {}) as Values)) {
                if (typeof value !== 'string') continue
                const [bound] = yield* sql<{ base: string | null; changeTarget: string | null }>`
                  SELECT default_base_ref AS base, change_target FROM repository_bindings WHERE id = ${repository.id}`
                const binding = { name: repository.name, path: repository.path, base: null, changeTarget: null, ...bound }
                // Its default is none of its own to look for.
                const toward = yield* towardIn({ ...binding, repository: repository.path ?? '', workToward: null }, value)
                if (toward !== null) yield* aBranchOf(repository.name, value, towardThere(binding, toward))
              }
            }),
          write: (projectId, change, actorId, stood) =>
            Effect.gen(function* () {
              const projects = yield* Projects
              if (change['workToward'] !== undefined)
                for (const { repository, value } of yield* byName(projectId, change['workToward'] as Values))
                  yield* aBranchOf(
                    repository.name,
                    value,
                    projects.setRepository({ projectId, repositoryId: repository.id, workToward: value as string | null }),
                  )
              const rules = pick(change, [
                'worksIn',
                'usageLimit',
                'rotateAccounts',
                'accountStrategy',
                'onlyAccounts',
                'branchPattern',
                'titlePattern',
                'end',
                'pushCommits',
                'postScreenshots',
                'resolveConflicts',
                'moveIssues',
                'linkIssues',
                'afterMergeReview',
                'repositoryFiles',
              ])
              const given = Object.fromEntries(Object.entries(rules).filter(([, value]) => value !== undefined))
              if (Object.keys(given).length > 0) yield* writeRules(projectId, given, actorId, stood)
            }),
        },
        {
          id: 'project/rules',
          title: 'Rules',
          scope: 'project',
          fields: {
            permissions: field('What no rule keeps', 'ask, coordinator (it decides) or rules (allowed)', Schema.Literals(MODES), {
              loosens: toward(MODES),
              loosening: 'toward fewer asks: ask, then coordinator, then rules',
            }),
            allowEverything: field('Allow everything', SWITCH, Schema.Boolean, { loosens: turnedOn, loosening: 'turned on' }),
            alwaysAsk: field('Ask me', kinds, Schema.Array(RuleKind), { loosening: 'a kind taken out, unless it moves to Never' }),
            never: field('Never', kinds, Schema.Array(RuleKind), { loosening: 'a kind taken out' }),
            alwaysAllow: field('Always allow', kinds, Schema.Array(RuleKind), { loosening: 'a kind added' }),
            commands: field(
              'Commands',
              'the whole list of commands named: { "pattern": "npm publish", "decision": "ask" | "never" | "allow", "match"?: "prefix" | "exact" }',
              Schema.Array(CommandRule),
              { loosening: 'a command taken out of never or ask, moved toward allow, or allowed' },
            ),
            sandboxCommands: field(
              'Commands that run outside the sandbox',
              'the whole list, by how each starts',
              Schema.Array(Schema.String),
              {
                loosens: added,
                loosening: 'a command added',
              },
            ),
            sandboxHosts: field('Hosts the sandbox reaches', 'the whole list, by name', Schema.Array(Schema.String), {
              loosens: added,
              loosening: 'a host added',
            }),
            leadsReachWeb: field('Leads can reach the web', SWITCH, Schema.Boolean, { loosens: turnedOn, loosening: 'turned on' }),
          },
          read: (projectId) =>
            Effect.map(rulesOf(projectId), ({ view }) =>
              pick(view, [
                'permissions',
                'allowEverything',
                'alwaysAsk',
                'never',
                'alwaysAllow',
                'commands',
                'sandboxCommands',
                'sandboxHosts',
                'leadsReachWeb',
              ]),
            ),
          write: writeRules,
          loosens: rulesLoosened,
        },
        {
          id: 'project/running',
          title: 'Running',
          scope: 'project',
          note: 'What the project runs is set_run_command and keep_run.',
          fields: {
            setup: field(
              'Setup before each task',
              'by repository name, { "copy": [files from its checkout], "commands": [lines run in each new worktree] }, or null for what Althar works out',
              Schema.Record(Schema.String, Schema.NullOr(RepositorySetup)),
            ),
          },
          read: (projectId) =>
            Effect.gen(function* () {
              const repositories = yield* repositoriesOf(projectId)
              return { setup: Object.fromEntries(repositories.map((one) => [one.name, one.setup])) }
            }),
          write: (projectId, change) =>
            Effect.gen(function* () {
              const projects = yield* Projects
              if (change['setup'] !== undefined)
                for (const { repository, value } of yield* byName(projectId, change['setup'] as Values))
                  yield* projects.setRepository({
                    projectId,
                    repositoryId: repository.id,
                    setup: value as { copy: ReadonlyArray<string>; commands: ReadonlyArray<string> } | null,
                  })
            }),
        },
        {
          id: 'project/instructions',
          title: 'Instructions',
          scope: 'project',
          note: "The person's own instructions for this project, in their words, which every brief gives after those for every project (althar/instructions). Only the person changes them, in the project's settings.",
          fields: {},
          read: (projectId) => Effect.map(instructionsOf(projectId), (set) => ({ instructions: set.body })),
        },
        {
          id: 'project/notes',
          title: 'Notes',
          scope: 'project',
          note: 'Keep one with keep_note, drop one with drop_note.',
          fields: {},
          read: (projectId) => Effect.map(notesOf(projectId), (notes) => ({ notes: notes.map((note) => note.body) })),
        },

        /* ---- Althar's own ---- */
        {
          id: 'althar/agents',
          title: 'Agents',
          scope: 'althar',
          note: "Signing an agent's accounts in or out is the person's.",
          fields: {
            efforts: field(
              'Default efforts',
              'by "agent/model" (as list_models names them), the effort a session on it starts at, or null for the agent\'s own: { "claude-code/opus": "high" }',
              Schema.Record(Schema.String, Schema.NullOr(Schema.String)),
              { say: defaultEfforts, forgets: true },
            ),
            turnedOff: field(
              'Models turned off',
              'by agent id, the whole list of its models turned off: { "codex": ["gpt-6.1-luna"] }',
              Schema.Record(Schema.String, Schema.Array(Schema.String)),
              { say: modelsTurnedOff },
            ),
            agentsOff: field(
              'Agents turned off',
              'the whole list of agent ids turned off as a whole: none of their models takes work, and their work goes to the next fallback: ["opencode"]',
              Schema.Array(Schema.String),
              { say: agentsTurnedOff },
            ),
          },
          read: () =>
            Effect.gen(function* () {
              const catalog = yield* (yield* Models).catalog
              return {
                agentsOff: catalog.filter((agent) => agent.off).map((agent) => agent.agentId),
                efforts: Object.fromEntries(
                  catalog.flatMap((agent) => agent.defaults.map((one) => [`${agent.agentId}/${one.model}`, one.effort])),
                ),
                turnedOff: Object.fromEntries(catalog.map((agent) => [agent.agentId, agent.blocked])),
              }
            }),
          write: (_projectId, change) =>
            Effect.gen(function* () {
              const models = yield* Models
              for (const [key, effort] of Object.entries((change['efforts'] as Record<string, string | null> | undefined) ?? {})) {
                const at = key.indexOf('/')
                if (at <= 0) return yield* new ToolRefused({ message: `Name each as "agent/model": ${key} isn't.` })
                yield* models.setDefaultEffort({ agentId: key.slice(0, at), model: key.slice(at + 1), effort })
              }
              const catalog = yield* models.catalog
              const agentsOff = change['agentsOff'] as ReadonlyArray<string> | undefined
              for (const agentId of agentsOff ?? [])
                if (!catalog.some((agent) => agent.agentId === agentId))
                  return yield* new ToolRefused({ message: `Althar has no agent ${agentId}.` })
              if (agentsOff !== undefined)
                for (const agent of catalog)
                  if (agent.off !== agentsOff.includes(agent.agentId)) yield* turnAgentOff(agent.agentId, !agent.off)
              for (const [agentId, off] of Object.entries(
                (change['turnedOff'] as Record<string, ReadonlyArray<string>> | undefined) ?? {},
              )) {
                const was = catalog.find((agent) => agent.agentId === agentId)?.blocked ?? []
                for (const model of off.filter((one) => !was.includes(one)))
                  yield* models.setModelBlocked({ agentId, model, blocked: true })
                for (const model of was.filter((one) => !off.includes(one)))
                  yield* models.setModelBlocked({ agentId, model, blocked: false })
              }
            }),
        },
        {
          id: 'althar/mcp-servers',
          title: 'MCP servers',
          scope: 'althar',
          note: "The person's own servers, from their agents' settings, and which roles get each. Which roles get one, and keeping their agents' servers the same, are the person's: sync writes into files that are theirs.",
          fields: {},
          read: () =>
            Effect.gen(function* () {
              const tools = yield* agentTools(null)
              return {
                servers: tools.servers.map((server) => `${server.name} (${server.about}), for ${server.roles.join(', ') || 'no role'}`),
                keepTheSame: tools.serverSync.on,
              }
            }),
        },
        {
          id: 'althar/skills',
          title: 'Skills',
          scope: 'althar',
          note: "Installing and removing a skill is the person's.",
          fields: {
            skills: field(
              'Skills on',
              'by skill id, true for on, false for off: { "frontend-design": false }',
              Schema.Record(Schema.String, Schema.Boolean),
            ),
          },
          read: () =>
            Effect.gen(function* () {
              const store = (yield* RuntimeConfig).skills
              if (store === undefined) return { skills: {} }
              const listed = yield* listSkills(store)
              return { skills: Object.fromEntries(listed.skills.map((skill) => [skill.id, skill.active === true])) }
            }),
          write: (_projectId, change, actorId) =>
            Effect.gen(function* () {
              const store = (yield* RuntimeConfig).skills
              if (store === undefined) return yield* new ToolRefused({ message: 'Skills are off in this Althar.' })
              const sql = yield* SqlClient.SqlClient
              const { skills } = yield* listSkills(store)
              const isSo = (id: string, active: boolean) => skills.some((one) => one.id === id && (one.active === true) === active)
              // One asked beside one that moves, and so already, is turned by nobody.
              const turns = Object.entries((change['skills'] as Record<string, boolean> | undefined) ?? {}).filter(
                ([id, active]) => !isSo(id, active),
              )
              // All of them or none, with the record of each.
              const installs = yield* setEachActive(store.root, Object.fromEntries(turns))
              // Recorded as the person's own acts on skills are, under the agent's name.
              const recorded = Effect.forEach(installs, ({ id, treeHash, active }) =>
                Effect.gen(function* () {
                  const [last] = yield* sql<{ revision: number | null }>`
                    SELECT max(aggregate_revision) AS revision FROM record_events WHERE aggregate_type = 'skill' AND aggregate_id = ${id}`
                  yield* fact({
                    aggregateType: 'skill',
                    aggregateId: id,
                    revision: (last?.revision ?? 0) + 1,
                    type: active ? 'skill.turned_on' : 'skill.turned_off',
                    payload: { id, treeHash },
                    actorId,
                  })
                }),
              )
              const back = Object.fromEntries(turns.map(([id, active]) => [id, !active]))
              yield* sql.withTransaction(recorded).pipe(Effect.tapCause(() => Effect.ignore(setEachActive(store.root, back))))
            }),
        },
        {
          id: 'althar/instructions',
          title: 'Instructions',
          scope: 'althar',
          note: "The person's own instructions for every project, in their words, which every brief gives before the project's (project/instructions). Only the person changes them, in Settings.",
          fields: {},
          read: () => Effect.map(instructionsOf(null), (set) => ({ instructions: set.body })),
        },
        {
          id: 'althar/code-hosts',
          title: 'Code hosts and trackers',
          scope: 'althar',
          note: "Connecting, signing in and removing a connection are the person's.",
          fields: {},
          read: () =>
            Effect.gen(function* () {
              const list = yield* (yield* Connections).list
              return {
                connections: list.map(
                  (one) => `${one.name} as ${one.account.login} (${one.id})${one.state === 'ready' ? '' : ', signed out'}`,
                ),
              }
            }),
        },
        {
          id: 'althar/computers',
          title: 'Computers',
          scope: 'althar',
          note: "Where the workspace's agents run: the workspace, and the workers it runs tasks on, as many side by side as each takes. Adding a worker and removing one are the person's.",
          fields: {
            workersAtOnce: field(
              'Agents at once, on each worker',
              'by worker id, a number from 1 to 16, or null for what Althar works out from its cores and memory; only those named change',
              Schema.Record(Schema.String, Schema.NullOr(AtOnceCount)),
            ),
          },
          read: () =>
            Effect.gen(function* () {
              const { enabled, workers } = yield* workspaceWorkers((yield* RuntimeConfig).workers, yield* (yield* Busy).workers)
              const projects = (worker: WorkspaceWorker) =>
                worker.projects.length === 0 ? 'no projects' : worker.projects.map(({ name }) => name).join(', ')
              const tasks = (worker: WorkspaceWorker) => {
                const all = worker.tasks ?? (worker.task === null ? [] : [worker.task])
                return all.length === 0 ? '' : `: ${all.map((task) => `${task.title} (${task.project})`).join(', ')}`
              }
              const where = (worker: WorkspaceWorker) => {
                if (!worker.connected) return 'offline'
                const running = (worker.tasks ?? (worker.task === null ? [] : [worker.task])).length
                // One that runs tasks side by side, against its own number; an older release, one at a time.
                const of = worker.atOnce === undefined ? 'one at a time' : `${running} of ${worker.atOnce.count} at once`
                return `${running === 0 ? 'free' : worker.busy ? 'full' : 'at work'}, ${of}${tasks(worker)}`
              }
              // Every worker the workspace enrolled, connected or not, with its own number as kept, or null at its default: what a
              // change takes, so its Undo puts back what it was, across a worker going offline and back too.
              const kept = yield* (yield* SqlClient.SqlClient)<{ key: string; value: string }>`
                SELECT key, value FROM settings WHERE key LIKE 'agents_at_once:%'`
              const own = new Map(kept.map((row) => [row.key, ownOf(row.value)]))
              return {
                workersAtOnce: Object.fromEntries(
                  ((yield* RuntimeConfig).workers?.enrolled?.() ?? []).map(
                    (worker) => [worker.workerId, own.get(workerAtOnceKey(worker.workerId)) ?? null] as const,
                  ),
                ),
                workers: enabled
                  ? workers.map((worker) => `${worker.workerId}: ${where(worker)}; may work on ${projects(worker)}`)
                  : 'This workspace takes no workers.',
              }
            }),
          write: (_projectId, change) =>
            Effect.gen(function* () {
              const asked = change['workersAtOnce'] as Readonly<Record<string, number | null>> | undefined
              if (asked === undefined) return
              const known = new Set(((yield* RuntimeConfig).workers?.enrolled?.() ?? []).map((one) => one.workerId))
              const unknown = Object.keys(asked).filter((workerId) => !known.has(workerId))
              if (unknown.length > 0) return yield* new ToolRefused({ message: `This workspace has no worker ${unknown.join(', ')}.` })
              const busy = yield* Busy
              for (const [workerId, count] of Object.entries(asked)) yield* busy.setWorker(workerId, count)
            }),
        },
        {
          id: 'althar/this-mac',
          title: 'Work on this computer',
          scope: 'althar',
          note: 'Keeping awake, CPU and memory in the bar, opening at login, and dictation (the microphone and the speech model) are kept in the window; the person sets them there.',
          fields: {
            agentsAtOnce: field('Agents at once', 'a number from 1 to 16, or null for what Althar works out', Schema.NullOr(AtOnceCount)),
            folderWait: field('When finished tasks’ folders go', FolderWait.literals.join(', '), FolderWait),
            automationsPaused: field('Pause all automations', SWITCH, Schema.Boolean, {
              loosens: (before, after) => before === true && after === false,
              loosening: 'un-paused',
            }),
          },
          read: () =>
            Effect.gen(function* () {
              const atOnce = yield* (yield* Busy).atOnce
              return {
                agentsAtOnce: atOnce.own ? atOnce.count : null,
                folderWait: yield* (yield* FolderCleanup).wait,
                automationsPaused: yield* (yield* Automations).allPaused,
              }
            }),
          write: (_projectId, change) =>
            Effect.gen(function* () {
              if (change['agentsAtOnce'] !== undefined) yield* (yield* Busy).set(change['agentsAtOnce'] as number | null)
              if (change['folderWait'] !== undefined) yield* (yield* FolderCleanup).setWait(change['folderWait'] as typeof FolderWait.Type)
              if (change['automationsPaused'] !== undefined)
                yield* (yield* Automations).setAllPaused(change['automationsPaused'] as boolean)
            }),
        },
        {
          id: 'althar/tasks',
          title: 'Tasks',
          scope: 'althar',
          note: 'How every task goes (the first four), and what the rules of a new project start with (the rest): changing one of those leaves the projects there already as they are; a project’s own is project/tasks. Allow everything is the default for every project.',
          fields: {
            countdown: field('Plan countdown', 'seconds: 0, 10, 25 or 60', PlansAndReviews.fields.countdown),
            rounds: field('Review rounds', '1, 2, 3 or 5', PlansAndReviews.fields.rounds),
            roundsOut: field('When rounds run out', 'settled (go on once findings are settled) or ask', PlansAndReviews.fields.roundsOut),
            sendMidTurn: field(
              'What sending does while an agent is mid-turn',
              'queue (it waits for the turn to end) or steer (it goes to the agent at once)',
              Schema.Literals(['queue', 'steer']),
            ),
            end: field('New projects: when a task is done', 'draft, ready or none', NewProjectDefaults.fields.end),
            pushCommits: field('New projects: push the lead’s commits automatically', SWITCH, NewProjectDefaults.fields.pushCommits),
            postScreenshots: field(
              'New projects: post screenshots to pull requests automatically',
              SWITCH,
              NewProjectDefaults.fields.postScreenshots,
            ),
            resolveConflicts: field(
              'New projects: resolve merge conflicts automatically',
              SWITCH,
              NewProjectDefaults.fields.resolveConflicts,
            ),
            moveIssues: field('New projects: move issues along with their tasks', SWITCH, NewProjectDefaults.fields.moveIssues),
            afterMergeReview: field(
              'New projects: after a small change merges',
              'major (only blocking and major findings come back), all, or none (no review after the merge)',
              NewProjectDefaults.fields.afterMergeReview,
            ),
            usageLimit: field('New projects: at an agent’s usage limit', 'move, wait or ask', NewProjectDefaults.fields.usageLimit),
            rotateAccounts: field('New projects: try an agent’s other accounts first', SWITCH, NewProjectDefaults.fields.rotateAccounts),
            accountStrategy: field('New projects: account strategy', 'first, most_room, least_room, random, or in_order', AccountStrategy),
          },
          read: () =>
            Effect.gen(function* () {
              return { ...(yield* plansAndReviewsOf), sendMidTurn: yield* sendMidTurn, ...(yield* newProjectDefaultsOf) }
            }),
          write: (_projectId, change) =>
            Effect.gen(function* () {
              const { countdown, rounds, roundsOut, sendMidTurn: sending, ...defaults } = change
              if (sending !== undefined) yield* setSendMidTurn(sending as 'queue' | 'steer')
              const plans = Object.fromEntries(Object.entries({ countdown, rounds, roundsOut }).filter(([, value]) => value !== undefined))
              if (Object.keys(plans).length > 0) yield* setPlansAndReviews(plans as Partial<typeof PlansAndReviews.Type>)
              if (Object.keys(defaults).length > 0) yield* setNewProjectDefaults(defaults as Partial<typeof NewProjectDefaults.Type>)
            }),
        },
        {
          id: 'althar/pull-requests',
          title: 'Pull requests',
          scope: 'althar',
          fields: {
            postTeamReviews: field('Post reviews of the team’s pull requests without asking', SWITCH, Schema.Boolean, {
              loosens: turnedOn,
              loosening: 'turned on',
            }),
            coAuthor: field('Althar as co-author', SWITCH, Schema.Boolean),
            reviewSeal: field('The review seal', SWITCH, Schema.Boolean),
            reviewSealStyle: field('The seal’s look', SealStyle.literals.join(', '), SealStyle),
            shipRoute: field(
              'Ship’s default route',
              '{ review: true or false, far: push, ready or merge }, or null for each task’s own (its review, then as far as its ending)',
              Schema.NullOr(ShipRoute),
              { loosens: shipGoesFurther, loosening: 'it goes further (push, then ready, then merge), or with no review first' },
            ),
          },
          read: () =>
            Effect.gen(function* () {
              const seal = yield* reviewSeal
              return {
                postTeamReviews: yield* postTeamReviews,
                coAuthor: yield* coAuthorOn,
                reviewSeal: seal.on,
                reviewSealStyle: seal.style,
                shipRoute: (yield* shipRouteSetting) ?? null,
              }
            }),
          write: (_projectId, change) =>
            Effect.gen(function* () {
              if (change['postTeamReviews'] !== undefined) yield* setPostTeamReviews(change['postTeamReviews'] as boolean)
              if (change['coAuthor'] !== undefined) yield* setCoAuthor(change['coAuthor'] as boolean)
              if (change['reviewSeal'] !== undefined) yield* setReviewSeal(change['reviewSeal'] as boolean)
              if (change['reviewSealStyle'] !== undefined) yield* setReviewSealStyle(change['reviewSealStyle'] as typeof SealStyle.Type)
              if (change['shipRoute'] !== undefined) yield* setShipRoute(change['shipRoute'] as ShipRoute | null)
            }),
        },
        ...(['notifications', 'appearance', 'editor-and-browser'] as const).map((id): Section => ({
          id: `althar/${id}`,
          title: { notifications: 'Notifications', appearance: 'Appearance', 'editor-and-browser': 'Editor and browser' }[id],
          scope: 'althar',
          note: 'Kept in the window on this computer: the person sets these there.',
          fields: {},
          read: () => Effect.succeed({}),
        })),
        {
          id: 'althar/account',
          title: 'Your account',
          scope: 'althar',
          note: 'The person’s Althar account: they sign in and out there, in their browser.',
          fields: {},
          read: () => Effect.succeed({}),
        },
        {
          id: 'althar/about',
          title: 'About Althar',
          scope: 'althar',
          note: 'Usage data and crash reports are kept in the window on this computer: the person sets them there.',
          fields: {},
          read: () => Effect.succeed({}),
        },
      ]

      // The person's Althar account is a section only while accounts are on (a feature flag, off until they ship).
      const cloud = Context.get(context, CloudAccount)
      const shownSections = Effect.map(cloud.on, (on) => (on ? SECTIONS : SECTIONS.filter((one) => one.id !== 'althar/account')))

      const sectionOf = (id: string | undefined, among: ReadonlyArray<Section> = SECTIONS) => {
        const wanted = (id ?? '').trim().toLowerCase().replace(/^\//, '')
        const found = among.find((one) => one.id === wanted || one.id.endsWith(`/${wanted}`))
        if (found !== undefined || wanted.startsWith('project/')) return found
        // An old address of Althar's own, from a change recorded before the sections moved: where its settings went.
        const moved = settingsSectionOf(wanted.replace(/^althar\//, ''))
        return moved === undefined ? undefined : among.find((one) => one.id === `althar/${moved}`)
      }
      const unknownSection = (id: string, among: ReadonlyArray<Section> = SECTIONS) =>
        new ToolRefused({ message: `There is no section ${id}. The sections: ${among.map((one) => one.id).join(', ')}.` })

      /** A section in words: each setting with its key, its words, its value, what it takes and how it loosens. */
      const described = (section: Section, values: Values) => {
        const keys = Object.keys(section.fields)
        const lines = [`${section.id} — ${section.title}${section.note === undefined ? '' : `. ${section.note}`}`]
        for (const key of keys) {
          const one = section.fields[key]!
          lines.push(
            `- ${key} (${one.label}): ${stable(values[key])}. Takes ${one.takes}.${one.loosening === undefined ? '' : ` Loosens what asks when ${one.loosening}: that needs the person's own message in the turn.`}`,
          )
        }
        for (const [key, value] of Object.entries(values))
          if (!(key in section.fields)) lines.push(`- ${key}: ${stable(value)} (read only here)`)
        if (keys.length === 0 && Object.keys(values).length === 0 && section.note === undefined) lines.push('- Nothing to set.')
        return lines.join('\n')
      }

      const readSettings = (access: ToolAccess, asked: typeof Reading.Type) =>
        Effect.gen(function* () {
          const shown = yield* shownSections
          if (asked.section !== undefined) {
            const section = sectionOf(asked.section, shown)
            if (section === undefined) return yield* unknownSection(asked.section, shown)
            return described(section, yield* section.read(access.projectId))
          }
          const all = yield* Effect.forEach(shown, (section) =>
            Effect.map(
              Effect.orElseSucceed(section.read(access.projectId), () => null),
              (values) => (values === null ? `${section.id} — ${section.title}: Althar couldn't read it now.` : described(section, values)),
            ),
          )
          return [
            'Settings, as the Settings screens show them: project/… are this project’s, althar/… Althar’s own. change_settings changes one section at a time, in the shape each takes.',
            ...all,
          ].join('\n\n')
        })

      /** Who an agent is, as a line names it. */
      const changerOf = (access: ToolAccess) =>
        Effect.gen(function* () {
          if (access.role === 'coordinator') return { kind: 'coordinator' as const, taskId: null, title: null }
          const sql = yield* SqlClient.SqlClient
          const [task] = yield* sql<{ title: string }>`SELECT title FROM tasks WHERE id = ${access.taskId ?? ''}`
          return { kind: 'lead' as const, taskId: access.taskId, title: task?.title ?? null }
        })
      const actorOf = (by: SettingChanger) => (by.kind === 'coordinator' ? instance.coordinatorId : instance.systemId)
      const projectNameOf = (projectId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<{ name: string }>`SELECT name FROM projects WHERE id = ${projectId}`
          return row === undefined ? null : seen(row.name)
        })

      /** The person's own message in this turn that a loosening acts on: the one named, or their latest. Undefined where there is none. */
      const wordsOf = (access: ToolAccess, messageId: string | undefined) =>
        Effect.gen(function* () {
          if (access.role === 'reviewer' || access.byPerson !== true || access.turnId == null) return undefined
          const ids = access.messages ?? []
          if (ids.length === 0) return undefined
          if (messageId !== undefined && !ids.includes(messageId)) return undefined
          const sql = yield* SqlClient.SqlClient
          const [message] = yield* sql<{ body: string }>`
            SELECT body FROM user_inputs WHERE id IN ${sql.in(messageId === undefined ? ids : [messageId])} ORDER BY sequence DESC LIMIT 1`
          return message?.body
        })

      /** What agents and their models are called on screen, and the accounts there are of those a change names, for its lines. */
      const namesOf = Effect.fn(function* (before: Values, after: Values) {
        const named = new Set([before, after].flatMap((side) => Object.keys((side['onlyAccounts'] as Values | null | undefined) ?? {})))
        const accounts = yield* Accounts
        const there = new Map<string, ReadonlyArray<string>>()
        const agents = yield* Agents
        for (const { definition } of agents.list)
          if (named.has(definition.id))
            there.set(
              definition.id,
              (yield* accounts.of(definition.id)).map((account) => account.id),
            )
        const catalog = yield* (yield* Models).catalog
        return {
          accounts: (agentId: string) => there.get(agentId) ?? [],
          agent: (agentId: string) => agents.list.find((entry) => entry.definition.id === agentId)?.definition.name ?? agentId,
          model: (agentId: string, model: string) =>
            catalog.find((one) => one.agentId === agentId)?.models.find((offered) => offered.id === model)?.name ?? model,
        } satisfies Names
      })

      /** What a change moved, in plain words: a line for each thing that changed, never a value's whole list or object. */
      const namesIn = (section: Section, before: Values, after: Values) =>
        Object.keys(after).some((key) => section.fields[key]?.say !== undefined) ? namesOf(before, after) : Effect.succeed(plainNames)
      const movesOf = (section: Section, before: Values, after: Values) =>
        Effect.gen(function* () {
          const names = yield* namesIn(section, before, after)
          return Object.keys(after).map((key) => {
            const one = section.fields[key]
            const label = one?.label ?? key
            const lines = one?.say?.(before[key], after[key], names) ?? changesOf(label, before[key], after[key], one?.whole === true)
            return {
              key,
              label,
              before: inWords(before[key]),
              after: inWords(after[key]),
              // A change that moved nothing a line can name (an agent Althar doesn't have) still says which setting it was.
              changes: lines.length === 0 ? [`${label} changed`] : lines,
            }
          })
        })

      /** What of a change loosens what asks; empty where nothing does. */
      const looseningOf = (section: Section, before: Values, after: Values, current: Values) =>
        Effect.gen(function* () {
          const names = yield* namesIn(section, before, after)
          const fields = Object.entries(after).flatMap(([key, value]): ReadonlyArray<Loosened> => {
            const one = section.fields[key]
            return one?.loosens?.(before[key], value, names) === true ? [{ words: one.label, keys: [key] }] : []
          })
          return [...fields, ...(section.loosens?.({ ...current, ...before }, { ...current, ...after }) ?? [])]
        })

      /** A card's moves: first those the person is asked for, which it never folds away, with nothing in any line unseen. */
      const askedMoves = (section: Section, before: Values, after: Values, loosened: ReadonlyArray<Loosened>) =>
        Effect.map(movesOf(section, before, after), (moves) => {
          const asked = new Set(loosened.flatMap((one) => one.keys))
          const shown = moves.map((move) => ({
            ...move,
            before: seen(move.before),
            after: seen(move.after),
            changes: move.changes.map(seen),
            ...(asked.has(move.key) ? { widens: true } : {}),
          }))
          return [...shown.filter((move) => asked.has(move.key)), ...shown.filter((move) => !asked.has(move.key))]
        })

      /**
       * A change with what the record says of it, in one write where the section is rows alone: what couldn't be kept of it
       * takes the setting back with it, so it can be pressed again. Where git, the agents or the skills' store are asked, the
       * setting goes first.
       */
      const whole = <A, E, R>(section: Section, change: Effect.Effect<A, E, R>) =>
        ROWS_ALONE.has(section.id) ? Effect.flatMap(SqlClient.SqlClient, (sql) => sql.withTransaction(change)) : change

      /**
       * Puts back what a change was, only where its settings are still as it left them, looked at as it is written: in the
       * write's own transaction where that is rows alone, by the revision looked at for the rules, and right before it where
       * git, the agents or the skills' store are asked too. `SettingMoved` where they moved.
       */
      const putBack = (section: Section, projectId: string, left: Values, change: Values, actorId: ActorId) => {
        const goes = Effect.gen(function* () {
          const stood = RULES.has(section.id)
            ? { revision: (yield* (yield* Policies).current(projectId as ProjectId)).revision }
            : undefined
          const current = yield* section.read(projectId)
          if (!Object.entries(left).every(([key, value]) => holds(section.fields[key], current[key], value)))
            return yield* new SettingMoved()
          yield* section.write!(projectId, change, actorId, stood)
        }).pipe(Effect.catch((error) => Effect.fail(error instanceof RulesChanged ? new SettingMoved() : error)))
        return whole(section, goes)
      }

      /** Makes a change, keeps it, and says it in the agent's thread with Undo. Its row's id. */
      const make = (input: {
        readonly access: ToolAccess
        readonly section: Section
        /** Undone, what the change left, which must hold still. */
        readonly left?: Values | undefined
        readonly change: Values
        readonly before: Values
        readonly after: Values
        readonly by: SettingChanger
        readonly loosens: boolean
        readonly words: string | null
        readonly actorId: ActorId
      }) =>
        whole(
          input.section,
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const { access, section } = input
            if (input.left === undefined) yield* section.write!(access.projectId, input.change, input.actorId)
            else yield* putBack(section, access.projectId, input.left, input.change, input.actorId)
            const id = yield* newId(Ids.threadItem)
            const at = yield* timestamp
            const card: SettingChangeCard = {
              changeId: id,
              section: section.id,
              title: section.title,
              project: section.scope === 'project' ? yield* projectNameOf(access.projectId) : null,
              moves: yield* movesOf(section, input.before, input.after),
              by: input.by,
              loosens: input.loosens,
              words: input.words,
              why: null,
              state: 'done',
              said: null,
            }
            const itemId = yield* addItem({ projectId: access.projectId as ProjectId, threadId: access.threadId }, 'setting', card)
            yield* sql`INSERT INTO setting_changes ${sql.insert({
              id,
              projectId: section.scope === 'project' ? access.projectId : null,
              section: section.id,
              change: stable(input.change),
              before: stable(input.before),
              after: stable(input.after),
              byKind: input.by.kind === 'person' ? 'coordinator' : input.by.kind,
              byTaskId: input.by.taskId,
              threadId: access.threadId,
              itemId,
              words: input.words,
              loosens: input.loosens ? 1 : 0,
              state: 'done',
              createdAt: at,
              updatedAt: at,
            })}`
            yield* fact({
              ...(section.scope === 'project' ? { projectId: access.projectId as ProjectId } : {}),
              aggregateType: 'setting',
              aggregateId: id,
              revision: 1,
              type: 'setting.changed',
              payload: { section: section.id, before: input.before, after: input.after, by: input.by, words: input.words },
              actorId: input.actorId,
            })
            return id
          }),
        )

      /** Sets a row's state, and its line's. */
      const settle = (row: ChangeRow, state: SettingChangeCard['state'], said: string | null, changeId?: string) =>
        Effect.flatMap(SqlClient.SqlClient, (sql) =>
          sql.withTransaction(
            Effect.gen(function* () {
              const at = yield* timestamp
              yield* sql`UPDATE setting_changes SET state = ${state}, updated_at = ${at}, revision = revision + 1 WHERE id = ${row.id}`
              if (row.itemId === null) return
              const [item] = yield* sql<{
                content: string
                projectId: ProjectId
              }>`SELECT content, project_id FROM thread_items WHERE id = ${row.itemId}`
              if (item === undefined) return
              const content = JSON.parse(item.content) as SettingChangeCard
              yield* updateItem(item.projectId, row.itemId, 'setting', {
                ...content,
                state,
                said,
                ...(changeId === undefined ? {} : { changeId }),
              })
              yield* fact({
                ...(row.projectId === null ? {} : { projectId: row.projectId as ProjectId }),
                aggregateType: 'setting',
                aggregateId: row.id,
                revision: 2,
                type: `setting.${state}`,
                payload: { said },
                actorId: instance.systemId,
              })
            }),
          ),
        )

      /** Refuses an agent's undo where the settings aren't as its change left them, saying what changed. */
      const stillAs = (section: Section, left: Values, current: Values) =>
        Effect.gen(function* () {
          const moved = Object.entries(left).filter(([key, value]) => !holds(section.fields[key], current[key], value))
          if (moved.length === 0) return
          const now = moved.map(([key, value]) => [key, named(section.fields[key], current[key], value)])
          const since = said((yield* movesOf(section, Object.fromEntries(moved), Object.fromEntries(now))).flatMap((move) => move.changes))
          return yield* new ToolRefused({
            message: `${section.title} changed again since (${since}), so that change isn't undone: read_settings shows how it is now.`,
          })
        })

      const change = (access: ToolAccess, asked: typeof Changing.Type) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          if (access.role === 'reviewer') return yield* new ToolRefused({ message: 'A reviewer only reads.' })
          let section: Section | undefined
          let given: Values
          let undoing: ChangeRow | undefined
          if (asked.undo !== undefined) {
            ;[undoing] = yield* sql<ChangeRow>`SELECT * FROM setting_changes WHERE (id = ${asked.undo} OR item_id = ${asked.undo})
              AND (project_id = ${access.projectId} OR project_id IS NULL)`
            if (undoing === undefined) return yield* new ToolRefused({ message: `There is no change ${asked.undo} to undo.` })
            if (undoing.state !== 'done')
              return yield* new ToolRefused({ message: `That change is ${undoing.state} already: there is nothing to undo.` })
            section = sectionOf(undoing.section)
            given = JSON.parse(undoing.before) as Values
          } else {
            if (asked.section === undefined || asked.change === undefined)
              return yield* new ToolRefused({
                message: 'Name the section and give what of it changes, as read_settings shows it; or undo a change by its id.',
              })
            section = sectionOf(asked.section)
            if (section === undefined) return yield* unknownSection(asked.section)
            given = asked.change
          }
          if (section === undefined) return yield* unknownSection(undoing?.section ?? '')
          if (section.write === undefined || Object.keys(section.fields).length === 0)
            return yield* new ToolRefused({
              message: `${section.title} has nothing to change here.${section.note === undefined ? '' : ` ${section.note}`}`,
            })
          // Each setting given, read as its screen takes it.
          const change: Record<string, unknown> = {}
          for (const [key, value] of Object.entries(given)) {
            const one = section.fields[key]
            if (one === undefined)
              return yield* new ToolRefused({
                message: `${section.id} has no setting ${key}. Its settings: ${Object.keys(section.fields).join(', ')}.`,
              })
            change[key] = yield* read(one.schema, value, `${key}`)
          }
          const current = yield* section.read(access.projectId)
          // Undone, a change takes back nothing changed after it, by the person or another.
          const left = undoing === undefined ? undefined : (JSON.parse(undoing.after) as Values)
          if (left !== undefined) yield* stillAs(section, left, current)
          const before = pick(current, Object.keys(change))
          const after = Object.fromEntries(Object.entries(change).filter(([key, value]) => !holds(section.fields[key], before[key], value)))
          if (Object.keys(after).length === 0) return `Nothing changed: ${section.title} is so already.`
          // What was there, for the keys of a map the change names alone: Undo puts those back, and no other key's.
          const moved = Object.fromEntries(
            Object.entries(pick(before, Object.keys(after))).map(([key, value]) => [key, named(section.fields[key], value, after[key])]),
          )
          const by = yield* changerOf(access)
          const loosened = yield* looseningOf(section, moved, after, current)
          const words = loosened.length === 0 ? undefined : yield* wordsOf(access, asked.message_id)
          if (loosened.length > 0 && words === undefined) {
            yield* section.looks?.(access.projectId, after) ?? Effect.void
            // A card the person presses: Althar keeps what it would change, and makes it as they press.
            const id = yield* newId(Ids.threadItem)
            const at = yield* timestamp
            const card: SettingChangeCard = {
              changeId: null,
              section: section.id,
              title: section.title,
              project: section.scope === 'project' ? yield* projectNameOf(access.projectId) : null,
              moves: yield* askedMoves(section, moved, after, loosened),
              by,
              loosens: true,
              words: null,
              why: seen(asked.why?.trim() ?? '') || null,
              state: 'asked',
              said: null,
            }
            const itemId = yield* addItem({ projectId: access.projectId as ProjectId, threadId: access.threadId }, 'setting', card)
            yield* sql`INSERT INTO setting_changes ${sql.insert({
              id,
              projectId: section.scope === 'project' ? access.projectId : null,
              section: section.id,
              change: stable(after),
              before: stable(moved),
              after: stable(after),
              byKind: by.kind,
              byTaskId: by.taskId,
              threadId: access.threadId,
              itemId,
              words: null,
              loosens: 1,
              state: 'asked',
              createdAt: at,
              updatedAt: at,
            })}`
            return `That loosens what asks (${loosened.map((one) => one.words).join(', ')}), and no message of the person's in this turn asked for it, so it waits for them on a card in your thread: it is made once they press it. Say so in a sentence.`
          }
          const id = yield* make({
            access,
            section,
            change: after,
            before: moved,
            after,
            by,
            loosens: loosened.length > 0,
            words: words ?? null,
            actorId: actorOf(by),
            left,
          }).pipe(
            Effect.catch((error) =>
              error instanceof SettingMoved && left !== undefined
                ? Effect.gen(function* () {
                    yield* stillAs(section, left, yield* section.read(access.projectId))
                    return yield* new ToolRefused({
                      message: `${section.title} changed just now, so that change isn't undone: undo it again.`,
                    })
                  })
                : Effect.fail(error),
            ),
          )
          if (undoing !== undefined) yield* settle(undoing, 'undone', null)
          const told = said((yield* movesOf(section, moved, after)).flatMap((move) => move.changes))
          return `${undoing === undefined ? 'Changed' : 'Undid'} ${section.title}: ${told}. A line in your thread says so, with Undo; Settings shows it at once. To put it back yourself, change_settings with undo: ${id}.`
        })

      /** The settings in a section now, for a row's keys, and whether they are still as one side of it left them. */
      const still = (row: ChangeRow, side: 'before' | 'after') =>
        Effect.gen(function* () {
          const section = sectionOf(row.section)
          if (section === undefined) return { section, matches: false }
          const values = JSON.parse(side === 'before' ? row.before : row.after) as Values
          const projectId = row.projectId ?? (yield* projectOfThread(row.threadId))
          const current = yield* section.read(projectId)
          return { section, projectId, matches: Object.keys(values).every((key) => holds(section.fields[key], current[key], values[key])) }
        })
      const projectOfThread = (threadId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<{ projectId: string }>`SELECT project_id FROM threads WHERE id = ${threadId}`
          return row?.projectId ?? ''
        })
      const rowOfItem = (itemId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<ChangeRow>`SELECT * FROM setting_changes WHERE item_id = ${itemId}`
          return row
        })
      /** What a change said of one setting, as its line in the thread did: the same words Settings reads. */
      const linesOfRow = (row: ChangeRow, key: string) =>
        Effect.gen(function* () {
          if (row.itemId === null) return []
          const sql = yield* SqlClient.SqlClient
          const [item] = yield* sql<{ content: string }>`SELECT content FROM thread_items WHERE id = ${row.itemId}`
          if (item === undefined) return []
          const card = JSON.parse(item.content) as SettingChangeCard
          return card.moves.find((move) => move.key === key)?.changes ?? []
        })
      const changerOfRow = (row: ChangeRow) =>
        Effect.gen(function* () {
          if (row.byKind === 'coordinator') return { kind: 'coordinator' as const, taskId: null, title: null }
          const sql = yield* SqlClient.SqlClient
          const [task] = yield* sql<{ title: string }>`SELECT title FROM tasks WHERE id = ${row.byTaskId ?? ''}`
          return { kind: 'lead' as const, taskId: row.byTaskId, title: task?.title ?? null }
        })

      /**
       * Whether the accounts work would run on are said now as the card said them: a list whose accounts are gone since lets in
       * every one, though it is the same list.
       */
      const accountsAsSaid = (row: ChangeRow, section: Section) =>
        Effect.gen(function* () {
          const after = JSON.parse(row.after) as Values
          if (!('onlyAccounts' in after)) return true
          const sql = yield* SqlClient.SqlClient
          const [item] = yield* sql<{ content: string }>`SELECT content FROM thread_items WHERE id = ${row.itemId}`
          if (item === undefined) return false
          const said = (JSON.parse(item.content) as SettingChangeCard).moves.find((move) => move.key === 'onlyAccounts')
          const now = yield* askedMoves(section, JSON.parse(row.before) as Values, after, [])
          return stable(now.find((move) => move.key === 'onlyAccounts')?.changes) === stable(said?.changes)
        })

      const answer = (itemId: string, yes: boolean) =>
        Effect.gen(function* () {
          const row = yield* rowOfItem(itemId)
          if (row === undefined || row.state !== 'asked') return
          if (!yes) return yield* settle(row, 'declined', null)
          const { section, projectId, matches } = yield* still(row, 'before')
          if (section === undefined || projectId === undefined || !matches || !(yield* accountsAsSaid(row, section)))
            return yield* settle(row, 'moot', 'It changed since it was asked, so nothing was done.')
          const sql = yield* SqlClient.SqlClient
          const after = JSON.parse(row.after) as Values
          // The person's press is their word: made as their own change, its line the card's. They wrote nothing, so no words
          // are kept: the card, pressed, is the record (`pressed` on the fact).
          const kept = sql.withTransaction(
            Effect.gen(function* () {
              const at = yield* timestamp
              yield* sql`UPDATE setting_changes SET state = 'done', updated_at = ${at}, revision = revision + 1 WHERE id = ${row.id}`
              const [item] = yield* sql<{
                content: string
                projectId: ProjectId
              }>`SELECT content, project_id FROM thread_items WHERE id = ${itemId}`
              if (item !== undefined) {
                const content = JSON.parse(item.content) as SettingChangeCard
                yield* updateItem(item.projectId, itemId, 'setting', { ...content, state: 'done', changeId: row.id, said: null })
              }
              yield* fact({
                ...(row.projectId === null ? {} : { projectId: row.projectId as ProjectId }),
                aggregateType: 'setting',
                aggregateId: row.id,
                revision: 2,
                type: 'setting.changed',
                payload: { section: row.section, before: JSON.parse(row.before), after, pressed: true },
                actorId: instance.personId,
              })
            }),
          )
          yield* whole(section, Effect.andThen(section.write!(projectId, JSON.parse(row.change) as Values, instance.personId), kept))
        })

      const undo = (itemId: string) =>
        Effect.gen(function* () {
          const row = yield* rowOfItem(itemId)
          if (row === undefined || row.state !== 'done') return
          const { section, projectId, matches } = yield* still(row, 'after')
          const moot = settle(row, 'moot', 'It changed again since, so Undo left it as it is.')
          if (section === undefined || projectId === undefined || !matches) return yield* moot
          // The person's press: what was there goes back at once, whatever it loosens.
          const back = putBack(section, projectId, JSON.parse(row.after) as Values, JSON.parse(row.before) as Values, instance.personId)
          yield* whole(section, Effect.andThen(back, settle(row, 'undone', null))).pipe(
            Effect.catch((error) => (error instanceof SettingMoved ? moot : Effect.fail(error))),
          )
        })

      const changed = (projectId: string | null) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const rows = yield* sql<ChangeRow>`
            SELECT * FROM setting_changes WHERE state = 'done' AND project_id IS ${projectId} ORDER BY updated_at DESC, rowid DESC`
          const seen = new Set<string>()
          const found: Array<SettingChanged> = []
          const currents = new Map<string, Values>()
          for (const row of rows) {
            const section = sectionOf(row.section)
            if (section === undefined) continue
            const after = JSON.parse(row.after) as Values
            for (const key of Object.keys(after)) {
              const at = `${row.section}#${key}`
              if (seen.has(at)) continue
              seen.add(at)
              if (!currents.has(row.section))
                currents.set(
                  row.section,
                  yield* section.read(projectId ?? (yield* projectOfThread(row.threadId))).pipe(Effect.orElseSucceed(() => ({}))),
                )
              // Shown only while it stays as the agent left it: changed since, by anyone, it is theirs now.
              if (!holds(section.fields[key], currents.get(row.section)?.[key], after[key])) continue
              found.push({
                // Where the setting is now, not where it was when the change was recorded (the sections moved on 8 Nov 2026).
                section: section.id,
                key,
                label: section.fields[key]?.label ?? key,
                by: yield* changerOfRow(row),
                at: row.updatedAt,
                threadId: row.threadId,
                changes: yield* linesOfRow(row, key),
              })
            }
          }
          return found
        })

      const toolServer = yield* ToolServer
      yield* provide(
        toolServer.serve([
          defineTool({
            name: 'read_settings',
            roles: POOL,
            description: `The settings the Settings screens show, as the person sees them: this project's (project/general, project/code, project/tasks, project/rules, project/running, project/instructions, project/notes) and Althar's own (althar/agents, althar/skills, althar/instructions, althar/tasks, althar/pull-requests, althar/this-mac and the rest). One section by its name, or every one: each setting with its key, its words on the screen, its value, what it takes, and whether a change to it loosens what asks. Read a section before you change it.`,
            input: {
              type: 'object',
              properties: {
                section: { type: 'string', description: 'A section, as project/rules or althar/tasks; every one without it.' },
              },
            },
            decode: Reading,
            call: (asked, access) => readSettings(access, asked),
          }),
          defineTool({
            name: 'change_settings',
            roles: POOL,
            description:
              "Changes settings in one section, as the person can on its screen, through the same call, so the screen shows it at once: give the section and, in change, each setting by its key in the shape read_settings says it takes (a list whole). Each change is a line in your thread, before and after, with Undo, and Settings says who changed it. Tightening (asking more, pausing, turning something off) and plain changes go at once. A change that loosens what asks (fewer asks, a rule taken out of Never or Ask me, Allow everything on, a host or command let through, the team's reviews posted unasked, automations un-paused) goes only where the person's own message in this turn asked for it, and the line quotes them (name it with message_id, as read_turn gives it, where they sent several); otherwise it waits for them on a card. Undo a change with undo and its id: undoing a tightening is a loosening. Secrets, sign-ins, connections and removing a repository or the project stay the person's.",
            input: {
              type: 'object',
              properties: {
                section: { type: 'string', description: 'The section, as read_settings names it: project/rules, althar/tasks.' },
                change: { type: 'object', description: 'Each setting that changes, by its key, in the shape read_settings says it takes.' },
                undo: { type: 'string', description: 'A change to put back, by the id its answer gave, instead of section and change.' },
                why: { type: 'string', description: 'Why, in a line, shown on the card where it waits for the person.' },
                message_id: {
                  type: 'string',
                  description: "The person's message in this turn the change acts on, where it loosens what asks.",
                },
              },
            },
            decode: Changing,
            unreadable: (why) => `Althar couldn't read that change: ${why}`,
            call: (asked, access) => change(access, asked),
          }),
        ]),
      )

      return SettingsTools.of({
        answer: (itemId, yes) => provide(answer(itemId, yes)),
        undo: (itemId) => provide(undo(itemId)),
        changed: (projectId) => provide(changed(projectId)),
      })
    }),
  )
}

/**
 * Every change a Settings screen makes, by the API call or the window's preference it makes it with, and how the
 * coordinator or a lead makes it too: a section's setting (`section.key`, through change_settings), another tool
 * (`tool:` its name), or the person's own (`person:` why) or the window's (`window:` why), which no agent makes. A test
 * walks the screens' calls against it, so a setting added to a screen without a way here fails it (ADR-097).
 */
export const SCREEN_CHANGES: Readonly<Record<string, string>> = {
  // althar/mcp-servers and althar/skills: the person's own agents' settings (ADR-097)
  setToolRoles: "person: which roles get the person's own servers and skills is theirs (althar/mcp-servers says so)",
  setToolInProject: "person: which projects get the person's own servers and skills is theirs (althar/mcp-servers says so)",
  addServer: "person: adding a server writes into the person's own agents' files",
  removeServer: "person: removing a server takes it out of the person's own agents' files",
  setToolSync: "person: keeping their agents the same writes into the person's own files",
  setToolKeptOut: "person: what sync keeps out of the person's own agents is theirs",
  pickToolWay: "person: how a server set up two ways runs everywhere is the person's",
  undoToolSync: "person: undoing what sync did in the person's own files is theirs",
  signInToolServer: "person: signing in to a server is the person's",
  // project/general
  renameProject: 'project/general.name',
  setProjectInk: 'project/general.ink',
  createBranch: 'person: makes a branch on the code host, for Work toward; workToward names one that is there',
  removeProject: 'person: removing the project stops its agents, and only adding its folder again brings it back',
  // project/code
  setProjectTracker: 'project/code.tracker',
  setRepository: 'project/code.repositories',
  setArtifactsHome: 'project/code.artifacts',
  addRepositories: 'person: adding a repository is the person’s (project/code says so)',
  cloneRepository: 'person: cloning a repository into the project is adding one, the person’s (project/code says so)',
  prepareFolder: 'person: gives a repository cloned into the project its first commit, as part of adding it, the person’s',
  leaveOutRepository: 'person: leaving a repository out is the person’s (project/code says so)',
  addParentRemote: 'person: adds a remote to the person’s clone, for the repository a fork came from; never done for them',
  // project/rules
  setProjectRules: 'project/rules.never',
  // project/instructions and althar/instructions
  setInstructions: "person: the person's own instructions are their words, which no agent changes (project/instructions says so)",
  // project/notes
  editProjectNote: 'tool:keep_note',
  dropProjectNote: 'tool:drop_note',
  // althar/agents
  setDefaultEffort: 'althar/agents.efforts',
  setModelBlocked: 'althar/agents.turnedOff',
  setAgentOff: 'althar/agents.agentsOff',
  installAgent: 'person: installing an agent on this computer',
  saveAcpConnection: 'person: choosing an executable and the agent account it runs on',
  checkAcpConnection: 'person: starting an agent and sending prompts on its own account',
  removeAcpConnection: 'person: removing an agent connection from this computer',
  addAccount: 'person: an agent’s accounts and their sign-ins',
  startAccountSignIn: 'person: an agent’s accounts and their sign-ins',
  signInAccount: 'person: an agent’s accounts and their sign-ins',
  pasteAccountSignInCode: 'person: an agent’s accounts and their sign-ins',
  cancelAccountSignIn: 'person: an agent’s accounts and their sign-ins',
  renameAccount: 'person: an agent’s accounts and their sign-ins',
  orderAccounts: 'person: an agent’s accounts and their sign-ins',
  removeAccount: 'person: an agent’s accounts and their sign-ins',
  signOutAccount: 'person: an agent’s accounts and their sign-ins',
  // althar/account
  startCloudSignIn: 'person: signing in to their Althar account is theirs, confirmed in their browser',
  cancelCloudSignIn: 'person: signing in to their Althar account is theirs, confirmed in their browser',
  signOutOfCloud: 'person: signing out of their Althar account is theirs',
  changeCloudProfile: 'person: their Althar account is theirs',
  setCloudPicture: 'person: their Althar account is theirs',
  removeCloudPicture: 'person: their Althar account is theirs',
  removeCloudPasskey: 'person: how they sign in to their Althar account is theirs, confirmed with their passkey',
  unlinkCloudProvider: 'person: how they sign in to their Althar account is theirs, confirmed with their passkey',
  endCloudPlace: 'person: where they’re signed in to their Althar account is theirs',
  confirmCloudIdentity: 'person: proving it is them to their Althar account is theirs, in their browser',
  scheduleCloudDeletion: 'person: deleting their Althar account is theirs, confirmed with their passkey',
  cancelCloudDeletion: 'person: their Althar account is theirs',
  // althar/skills
  stageSkill: 'person: installing a skill is the person’s',
  approveSkill: 'person: installing a skill is the person’s',
  rollBackSkill: 'person: installing a skill is the person’s',
  uninstallSkill: 'person: removing a skill is the person’s',
  // althar/code-hosts
  disconnect: 'person: connections and their sign-ins',
  // althar/computers
  removeWorker: "person: taking a worker out of the workspace revokes its certificate, the person's (althar/computers says so)",
  addWorker: "person: adding a worker installs a service on a machine of the person's own and lets it into the workspace",
  createWorkerCode: "person: a worker's one-time code lets a machine into the workspace, the person's to hand over",
  setWorkerProjects: "person: which projects a worker works on grants that machine their code, the person's to give",
  setWorkerAgentsAtOnce: 'althar/computers.workersAtOnce',
  updateWorker: "person: updating a worker restarts its service between its runs, the person's to time (althar/computers' updates)",
  cancelWorkerUpdate: 'person: takes back an update the person asked of a worker',
  // althar/computers: phones
  revokeConnectionDevice: 'person: removing a phone takes its key off this computer, the person’s',
  setPhoneAccess: 'person: letting phones reach this computer opens it on the network, the person’s',
  createPairingCode: 'person: pairing a phone takes the phone in the person’s hand',
  // althar/this-mac
  setAgentsAtOnce: 'althar/this-mac.agentsAtOnce',
  setFolderWait: 'althar/this-mac.folderWait',
  setAutomationsPaused: 'althar/this-mac.automationsPaused',
  removeTaskFolder: "person: deleting a finished task's folder can't be undone",
  cleanUpFolders: "person: deleting finished tasks' folders can't be undone",
  keepAwake: 'window: kept in the window on this computer',
  awakeOnBattery: 'window: kept in the window on this computer',
  openAtLogin: 'window: kept in the window on this computer',
  commandLine: 'window: kept in the window on this computer, and what reaches it over its socket is the person’s',
  showLoad: 'window: kept in the window on this computer',
  // althar/tasks, althar/pull-requests
  setPlansAndReviews: 'althar/tasks.countdown',
  setNewProjectDefaults: 'althar/tasks.end',
  setSendMidTurn: 'althar/tasks.sendMidTurn',
  setPostTeamReviews: 'althar/pull-requests.postTeamReviews',
  setCoAuthor: 'althar/pull-requests.coAuthor',
  setReviewSeal: 'althar/pull-requests.reviewSeal',
  setRunOutside: 'person: how far an outside author’s code is trusted without asking is the person’s word alone, as Run it is',
  setReviewSealStyle: 'althar/pull-requests.reviewSealStyle',
  setShipRoute: 'althar/pull-requests.shipRoute',
  // althar/tasks: presets (a task is a conversation plus parts)
  editPreset: 'person: a preset is the person’s own: the coordinator offers one to keep, and only they keep, change or remove it',
  removePreset: 'person: a preset is the person’s own: the coordinator offers one to keep, and only they keep, change or remove it',
  tunePreset: 'tool:tune_preset',
  resetPreset: 'tool:tune_preset',
  // althar/notifications, althar/appearance, althar/editor-and-browser, althar/about
  notifyCalls: 'window: kept in the window on this computer',
  notifyReady: 'window: kept in the window on this computer',
  notifyStopped: 'window: kept in the window on this computer',
  badge: 'window: kept in the window on this computer',
  sound: 'window: kept in the window on this computer',
  lastSound: 'window: kept in the window on this computer',
  appearance: 'window: kept in the window on this computer',
  accent: 'window: kept in the window on this computer',
  language: 'window: kept in the window on this computer',
  editor: 'window: kept in the window on this computer',
  browserLinks: 'window: kept in the window on this computer',
  browserCookies: 'window: kept in the window on this computer',
  usageData: 'window: kept in the window on this computer',
  crashReports: 'window: kept in the window on this computer',
  openInEditor: 'window: opens a file in the person’s editor; no setting',
  placeInTask: 'window: where a task’s file is on its workspace, for an editor here to open it; no setting',
}
