import { readGoal } from './threadGoals'
import { standInOf } from './standIn'
import { Limits } from './Limits'
import { errandRecords } from './Errands'
import { whenGreenOf } from './whenGreen'
import { errandCardLines } from './errandWords'
import { externalWaitOf } from './externalWaits'
import { placingOf } from './taskPlaces'
import { taskWorker } from './workerExecution'
import { homeOnlyOf, workerRequirementFields } from './workerRequirements'
import { HOSTED, newPullRequestLink } from '@althar/connectors'
import { existsSync, realpathSync } from 'node:fs'
import { isAbsolute, join, sep } from 'node:path'

import {
  type AfterMergeRule,
  NEW_PROJECT_DEFAULTS,
  CheckoutAsk,
  AllowedBy,
  AttachedFile,
  AttentionRequest,
  AutomationCard,
  Irreversible,
  type BoardSnapshot,
  type ChangeSummary,
  CheckLogShown,
  checkFailuresOf,
  type CoordinatorSnapshot,
  type HomeEvent,
  type HomeSnapshot,
  IssueChangesCard,
  IssueDraftCard,
  ReviewDraftCard,
  SettingChangeCard,
  type IssueSummary,
  type HeldForConnection,
  type HeldForLimit,
  LimitCall,
  LimitChoice,
  PAGE,
  Unfurl,
  type TaskPhase,
  type ProjectList,
  StuckStep,
  type TaskCard,
  type BlockerStanding,
  type TaskList,
  type TaskSummary,
  type CodeFound,
  type CodePlace,
  type CodeText,
  type DocumentText,
  FieldAnswer,
  type OutputText,
  PushRequestItem,
  TaskAskItem,
  QuestionField,
  type ThreadItem,
  MergeLineItem,
  ModelMoveItem,
  NoticeItem,
  type ThreadSnapshot,
  type TurnTime,
  type ScreenshotsOnChange,
  type TaskFindings,
  type TaskLineComments,
  type LineComment,
  waitingIn,
  blockerAbandoned,
  plainTitle,
  shipsToOpen,
  toolPhrase,
  type Queued,
  type WorkPlaces,
  workerName,
} from '@althar/contracts'
import { Cause, Clock, Context, Deferred, Duration, Effect, Layer, Option, Schema, Semaphore } from 'effect'
import { SqlClient, type SqlError } from 'effect/sql'

import { Database, Ledger } from '@althar/persistence-sqlite'
import { type BoardRow, boardProjections, boardRows, committedAt, putProjection } from './boardProjections'
import { homeRows, readHomeCards } from './readHomeCards'
import { holds, noteAll, noteLook, noteUnsure, nowFor, type StandsOn, there, unnoted, workedOut } from './standsOn'
import { Busy, type Line } from './Busy'
import { taskOfChange } from './taskOf'
import { unstartedIn } from './waits'
import { markOf, openItem, viewOf } from './chatView'
import { ModelFacts } from './ModelFacts'
import { PlanUsage } from './PlanUsage'
import { placedOn } from './placedOn'
import { beforeFirstStep, checkoutWaitOf, PlanParameters, planWaits, reviewerChange } from './Runs'
import { localTakenFor } from './local'
import { planTowardChoices } from './towards'
import { Agents, RuntimeConfig } from './Config'
import { backgroundOf, questionTitle } from './Questions'
import { Changes, STUCK_AFTER } from './Changes'
import { checksAppearing } from './checksAppear'
import { Coordinator } from './Coordinator'
import { PullRequestScreenshots } from './PullRequestScreenshots'
import type { PullRequestFacts } from './pullRequestStanding'
import { baseOf, changedBetween, type ChangedFile, changedFiles, fileDiff, type FileDiff, unchangedFileDiff } from './diffs'
import { beforeShipReviewStep, changedWords, smallChangeOf, smallChangeSkips } from './smallChange'
import { afterMergeNow } from './afterMergeReview'
import { evidenceGallery, galleryUpdateIn } from './evidenceGallery'
import { builtIn, descriptionsIn, evidenceOf, evidencePaths, keptViewsIn, shownOf, unverifiedIn } from './evidence'
import { graphOf, type RunRows, type StepRow } from './graph'
import { taskFindingsOf } from './taskFindings'
import { type KeptLineComment, keepLineComments, keptIn, lineCommentsOf, sentOf } from './lineComments'
import { filesOf, outputOf, picturesOf } from './handed'
import { handedOf, issueCardsWaiting, issueChangesWaiting, issueDraftsWaiting, kindOf } from './kinds'
import { reviewOfferOf } from './reviewOffer'
import { shipUnderWayOf, taskShipRoute } from './shipRoute'
import { repliedAt } from './replied'
import { ASKED_MS, BETWEEN_AGENTS_MS, betweenAgents, byItself, DRAFTING_MS, isMergeable, stillAsked, stillDrafting } from './needsYou'
import { changeOf, field, number, parse, PRODUCTS, text } from './changeSnapshot'
import { withPushed } from './mergeNeeds'
import { documentKept, documentText, outputText } from './reading'
import { type CodeRoot, type CodeRoots, findCode, readCode, readCodeImage } from './code'
import type { Artifacts } from './Artifacts'
import { type DocumentRefused, GitFailed, NotFound } from './errors'
import { folderOf, KEPT } from './bringBack'
import { Instance } from './Instance'
import { Launches } from './Launches'
import type { ChangeTarget } from '@althar/domain'
import { commitOf, commitsAhead, commitsOf, git, gitOutcome, indexStamp, namedRemotes, PUSHED, branchRemoteIn } from './git'
import { reachedRemote } from './sshHosts'
import { commandIn, shortCommand } from './rules'
import { reviewBriefOf } from './Reviews'
import { partsOfPlan, presetOfferOn, presetOfPlan, presetsIn } from './presets'
import { Sessions } from './Sessions'
import { teamLeadsOf } from './teamLead'
import { spendingOf } from './Spending'
import { timingsFrom } from './turnTimes'
import { actionsOf, standingOf } from './Tasks'
import { toolCallMoves } from './toolMoves'
import { causeOf } from './startCause'
import { stopSaid, suspendedOf } from './stopSaid'

/*
 * What screens show, read from the store (docs/architecture/02: queries
 * return projections shaped for screens, not tables). Read-only: nothing here
 * writes or starts anything.
 *
 * Each read says the change-feed cursor it read at, taken before the rows: a
 * client that watches from there sees every change after, and at worst one
 * it already has.
 */

/** A card's offer of a preset, as its content takes it: none where there is none. */
const offering = <A>(presetOffer: A | undefined) => (presetOffer === undefined ? {} : { presetOffer })

/** Who a thread leads as from its next turn, as its summary says it: null where nothing waits. */
const nextLeadOf = (lead: { readonly agentId: string; readonly model?: string; readonly effort?: string } | undefined) =>
  lead === undefined ? null : { agentId: lead.agentId, model: lead.model ?? null, effort: lead.effort ?? null }

/** Session states in which a session is working on its thread. */
const LIVE = ['starting', 'active', 'waiting_approval', 'cancelling']

/** A task's branch as its screens show it, from its first worktree `w`: none for a plain task's that has no branch yet (DEV-96). */
const SHOWN_BRANCH = 'CASE WHEN w.branched_at IS NULL THEN NULL ELSE w.branch END AS branch'

/** Whether a project's rules allow everything now (ADR-043): by the switch, or as an earlier revision said it, as a mode. 1 or 0. */
const PROJECT_ALLOWS = (projectId: string) =>
  `(SELECT json_extract(r.rules, '$.allowEverything') IS 1 OR json_extract(r.rules, '$.permissions') IS 'allow'
    FROM policies r WHERE r.project_id = ${projectId} ORDER BY r.revision DESC LIMIT 1)`

/** How many tasks, or cards, a screen reads at once: each may start git. */
const AT_ONCE = 8

/** How long changes are gathered before the cards they moved are worked out again: a burst works each out once. */
const CARDS_GATHER = Duration.millis(50)

/** How many changes are read at once as the cards they moved are found. */
const CARD_CHANGES = 1000
/** How many changed tasks are looked up at once for the tasks they wait for, or that wait for them. */
const WAITS_BATCH = 500

/**
 * How a task another waits for stands, from its card (waits.ts): before its lead starts, under way (in review once its pull
 * request is open), stuck where it waits on the person or stopped, and in review once it is the person's to merge.
 */
export const blockerStands = (card: Pick<TaskCard, 'phase' | 'change'>): BlockerStanding => {
  switch (card.phase) {
    case 'drafting':
    case 'planned':
    case 'held':
      return 'planned'
    case 'running':
      return card.change?.state === 'open' ? 'review' : 'working'
    case 'waiting':
    case 'stopped':
      return 'stuck'
    case 'ready':
    case 'kept':
      return 'review'
    case 'settled':
      return 'merged'
  }
}

/** How many of its steps' reports a thread reads beside its page, newest first: far more than a task's rounds have. */
const REPORTS = 200

/** How many of a task's rounds of work its graph reads, newest: far more than a task has. */
const GRAPH_ROUNDS = 100

/** What a revision of a run's graph keeps of its steps, by key. */
const GraphSteps = Schema.fromJsonString(
  Schema.Struct({ steps: Schema.optional(Schema.Array(Schema.Struct({ key: Schema.String, skipped: Schema.optional(Schema.Boolean) }))) }),
)

/** A step of a run, as `nodes` names it. */
const NodeKey = Schema.Literals(['implement', 'review', 'settle', 'publish'])

/** What a follow-up's message or relayed notice says, from its stored content. */
const SaidContent = Schema.fromJsonString(
  Schema.Struct({
    text: Schema.optional(Schema.String),
    title: Schema.optional(Schema.String),
    description: Schema.optional(Schema.NullOr(Schema.String)),
  }),
)

/** What started a follow-up, in the words its thread shows: the person's message, or what the coordinator passed on. */
const saidOf = (item: { readonly id: string; readonly kind: string; readonly content: string }) =>
  Option.match(Schema.decodeUnknownOption(SaidContent)(item.content), {
    onNone: () => null,
    onSome: (content) => {
      const relayed = item.kind === 'notice'
      const text = relayed ? (content.description ?? content.title) : content.text
      return text === undefined ? null : { itemId: item.id, text, relayed }
    },
  })

/** How many open items, at most, a cleared view carries in from before its mark. */
const CARRIED = 200

/** How many items further back, at most, a page of a task's thread reaches for the start of its first round: one enormous round loads in pages. */
const ROUND_REACH = 2_000

/**
 * What starts a round of a task's thread, as SQL over its item `i` and that
 * item's input `u`: an ask the lead's work answers. What the person said,
 * once the lead has it; what Althar says that isn't its own housekeeping
 * (`aside`, or its folder going or coming back), such as what the coordinator passed on, a conflict or failed
 * checks; a review's verdict or what publishing found; and what arrived on
 * a pull request.
 */
const ROUND_ASK = `(i.kind = 'user_message' AND coalesce(u.state, 'delivered') = 'delivered')
  OR (i.kind = 'notice' AND json_extract(i.content, '$.source') = 'runtime' AND coalesce(json_extract(i.content, '$.role'), '') NOT IN ('aside', 'folder', 'skills')
    AND json_extract(i.content, '$.situation') IS NULL)
  OR (i.kind = 'step_result' AND json_extract(i.content, '$.step') IN ('review', 'publish'))
  OR i.kind = 'arrival'`

/** How many keepers there are: each one's facts are told apart by its number. */
let keepers = 0

/** A worktree on this device, and the task it is for: what is kept of it goes when its task leaves the screens. */
interface Owner {
  readonly path: string
  readonly taskId: string
  readonly projectId: string
}

/**
 * One kind of fact about worktrees, by path, kept with what it follows from
 * (its key): the same key, the same fact, without asking git; another, and it
 * is worked out again. A failure isn't kept.
 */
const keeper = <A>(owners: Map<string, Owner>) => {
  const kept = new Map<string, { readonly key: string; readonly value: A; readonly time: number }>()
  const which = (keepers += 1)
  let times = 0
  /*
   * Which time a path's fact was worked out: a card kept from it (standsOn.ts) holds while it is the same one, and not
   * once it is worked out again, as a person looking reads it afresh, or let go of. Its key is noted by what it follows from.
   */
  const timeOf = (path: string) => String(kept.get(path)?.time ?? '')
  const noted = (path: string, value: A) =>
    Effect.as(noteLook({ key: `kept ${which} ${path}`, again: () => Promise.resolve(timeOf(path)), said: timeOf(path) }), value)
  return {
    /** What is kept for `key`, else `work`, kept; `fresh` does the work whatever is kept, and keeps it. */
    of: <E>(owner: Owner, key: string, work: Effect.Effect<A, E>, fresh = false): Effect.Effect<A, E> =>
      Effect.suspend(() => {
        // A folder a later task reuses isn't taken for the earlier one's.
        const whole = `${owner.taskId} ${key}`
        const found = kept.get(owner.path)
        if (!fresh && found !== undefined && found.key === whole) return noted(owner.path, found.value)
        // Its answer stands on its key, whoever asks git for it; where git can't tell, what is made of that isn't kept.
        return unnoted(work).pipe(
          Effect.tapCause(() => noteUnsure('git failed')),
          Effect.tap((value) =>
            Effect.sync(() => {
              owners.set(owner.path, owner)
              times += 1
              kept.set(owner.path, { key: whole, value, time: times })
            }),
          ),
          Effect.flatMap((value) => noted(owner.path, value)),
        )
      }),
    drop: (path: string) => kept.delete(path),
  }
}

/** A tool call's skills, as `threads.ts` keeps them. */
/** What a call to one of the person's MCP servers did, as its item keeps it (ADR-097); nothing for any other call. */
const mcpOf = (kept: unknown) => {
  const server = text(kept, 'server')
  const tool = text(kept, 'tool')
  if (server === '' || tool === '') return {}
  const words = text(kept, 'words')
  const link = text(kept, 'link')
  return {
    mcp: {
      server,
      tool,
      acts: field(kept, 'acts') === true,
      // What it did, in words: a read kept only the tool's own name, which reads as a phrase here.
      did: text(kept, 'did') !== tool && text(kept, 'did') !== '' ? text(kept, 'did') : toolPhrase(server, tool),
      ...(words === '' ? {} : { words }),
      ...(link.startsWith('https://') ? { link } : {}),
    },
  }
}

/** A search on the web or a page read, as `threads.ts` keeps it; nothing for anything else. */
const webOf = (kept: unknown) => {
  const action = text(kept, 'action')
  if (action === 'search') return { web: { action: 'search' as const, query: text(kept, 'query') } }
  const url = text(kept, 'url')
  return action === 'fetch' && /^https?:\/\//.test(url) ? { web: { action: 'fetch' as const, url } } : {}
}

/** A sub-agent the agent started, as `threads.ts` keeps it, and the call that made a sub-agent's call. */
const subAgentOf = (kept: unknown, parent: unknown) => {
  const label = text(kept, 'label')
  const type = text(kept, 'type')
  const model = text(kept, 'model')
  const said = text(kept, 'said')
  return {
    ...(label === ''
      ? {}
      : {
          subAgent: {
            label,
            ...(type === '' ? {} : { type }),
            ...(model === '' ? {} : { model }),
            ...(said === '' ? {} : { said }),
          },
        }),
    ...(typeof parent === 'string' && parent !== '' ? { parent } : {}),
  }
}

const COMPACTION_STATUSES = ['in_progress', 'completed', 'failed', 'cancelled'] as const

/** How a compaction stood, as `threads.ts` keeps it on its notice. */
const compactionOf = (kept: unknown) => {
  const said = text(kept, 'status')
  const status = COMPACTION_STATUSES.find((one) => one === said)
  if (status === undefined) return {}
  const summary = text(kept, 'summary')
  const error = text(kept, 'error')
  return { compaction: { status, ...(summary === '' ? {} : { summary }), ...(error === '' ? {} : { error }) } }
}

const ROLES = new Set(['aside', 'relayed', 'folder', 'compacted', 'interrupted'] as const)
type Role = typeof ROLES extends Set<infer R> ? R : never
const isRole = (role: string): role is Role => ROLES.has(role as Role)

const skillOf = (skill: unknown) => {
  const names = field(skill, 'names')
  return Array.isArray(names) && names.length > 0
    ? { skill: { names: names.filter((name): name is string => typeof name === 'string'), reported: field(skill, 'reported') === true } }
    : {}
}

interface ItemRow {
  readonly id: string
  readonly sequence: number
  readonly kind: string
  readonly content: string
  readonly agentId: string | null
  /** The model its turn ran on, as the turn was given; null where no agent wrote it or it wasn't recorded. */
  readonly model?: string | null
  readonly inputState: 'queued' | 'delivered' | 'superseded' | 'withdrawn' | null
  readonly inputClaimed?: number
  /** A queued message no agent is on its way to read: its thread's last start since it was written failed, none since. */
  readonly inputUnsent?: number
  readonly disposition: string | null
  /** For a message the person said: some of it was dictated. */
  readonly dictated?: number | null
  /** For a tool call that asked: what was decided, last. */
  readonly decision: string | null
  /** For a tool call the project's allow rules let through: the rules, as the decision keeps them (ADR-018). */
  readonly rule?: string | null
  /** For a refused tool call: why it was, and who decided: Althar's rules, the lead or the person. */
  readonly reason?: string | null
  readonly decidedBy?: 'rules' | 'coordinator' | 'person' | null
  /** For a question: its call's state and payload, where its answer is. */
  readonly questionState?: string | null
  readonly questionPayload?: string | null
  /** For a tool call: the agent asking the person something, which its question stands for. */
  readonly asks?: number | null
  readonly createdAt: string
  /** The turn it came in, where an agent's turn wrote it. */
  readonly deliveryId?: string | null
}

const decodeFields = Schema.decodeUnknownOption(Schema.Array(QuestionField))
const decodeAnswers = Schema.decodeUnknownOption(Schema.Record(Schema.String, FieldAnswer))

/** An agent's question as its call keeps it: what it asks, and once answered, what was said. */
const questionOf = (payload: unknown) => ({
  message: text(payload, 'message'),
  fields: Option.getOrElse(decodeFields(field(payload, 'fields')), () => []),
})

/** An agent's question as a call shows it: what it asks, why, and who asks. */
const askedOf = (payload: unknown, asker: { readonly agentId?: string | null; readonly model?: string | null }) => {
  const asked = questionOf(payload)
  // What the agent said before, else what its question says past its headline.
  const why = text(payload, 'why') || backgroundOf(asked.fields[0]?.question ?? asked.message)
  return {
    ...asked,
    ...(why === '' ? {} : { why }),
    ...(asker.agentId == null ? {} : { askedBy: { agentId: asker.agentId, model: asker.model ?? null } }),
  }
}

const decodeAllowedBy = Schema.decodeUnknownOption(Schema.fromJsonString(Schema.Array(AllowedBy)))
const decodeLimit = Schema.decodeUnknownOption(LimitCall)
const decodeChoice = Schema.decodeUnknownOption(LimitChoice)
/** One who could take a held step over, as its hold kept it; one that doesn't read is left out. */
const choiceOf = (value: unknown) => Option.toArray(decodeChoice(value))
const decodeAlways = Schema.decodeUnknownOption(AttentionRequest.fields.always)

/** The first of the allow rules a decision keeps, or none where it keeps none. */
const allowedByOf = (rule: string | null | undefined) =>
  rule === null || rule === undefined ? undefined : Option.getOrUndefined(decodeAllowedBy(rule))?.[0]

const isStuckWhy = Schema.is(StuckStep.fields.why)

/** A step that needs the person, as its call's payload holds it. */
export const stuckOf = (payload: unknown): StuckStep => {
  const step = text(payload, 'step')
  const why = text(payload, 'why')
  const detail = field(payload, 'detail')
  const agentId = field(payload, 'agentId')
  const round = field(payload, 'round')
  const open = field(payload, 'open')
  const tried = field(payload, 'tried')
  const limit = Option.getOrUndefined(decodeLimit(field(payload, 'limit')))
  const service = field(payload, 'service')
  const model = field(payload, 'model')
  const provider = field(payload, 'provider')
  return {
    step: step === 'review' || step === 'settle' || step === 'publish' ? step : 'implement',
    why: isStuckWhy(why) ? why : 'failed_to_start',
    detail: typeof detail === 'string' ? detail : null,
    agentId: typeof agentId === 'string' ? agentId : null,
    round: typeof round === 'number' ? round : 0,
    open: typeof open === 'number' ? open : 0,
    ...(Array.isArray(tried)
      ? {
          tried: tried.filter(
            (each): each is 'carried_on' | 'restarted' | 'redirected' =>
              each === 'carried_on' || each === 'restarted' || each === 'redirected',
          ),
        }
      : {}),
    ...(limit === undefined ? {} : { limit }),
    ...(typeof service === 'string' ? { service } : {}),
    ...(typeof model === 'string' ? { model } : {}),
    ...(typeof provider === 'string' ? { provider } : {}),
    ...(why === 'local_cause' ? { cause: causeOf(field(payload, 'cause')) } : {}),
  }
}

/** Failed checks' logs as an arrival kept them; one not of that shape, or from before they were kept, is left out. */
const logsShown = (value: unknown): ReadonlyArray<CheckLogShown> =>
  Array.isArray(value) ? value.flatMap((one) => Option.toArray(Schema.decodeUnknownOption(CheckLogShown)(one))) : []

/** What a checkout's ask says at a glance, as a card's headline: on another branch, or with changes not committed (ADR-091). */
const checkoutTitle = (payload: unknown) =>
  text(payload, 'holdup') === 'branch'
    ? `${text(payload, 'repository') || 'Local'} is on another branch`
    : `${text(payload, 'repository') || 'Local'} has uncommitted changes`

/** Where a call that waited reached the person besides the window, and whether its lead was set aside to go on (docs/decisions/097). */
const reachedOf = (payload: unknown) => {
  const reached = field(payload, 'reached')
  const device = text(reached, 'device')
  const at = text(reached, 'at')
  return {
    ...(device === '' || at === '' ? {} : { reached: { device, at } }),
    ...(field(payload, 'setAside') === true ? { setAside: true } : {}),
  }
}

/** A call that waits on the person, as a screen shows it: what was asked, why it waits, and, for a step that needs them, which and why. */
const callOf = (request: {
  readonly id: string
  readonly kind: string
  readonly payload: string
  readonly createdAt: string
  /** For a question: the agent and model of the session that asked. */
  readonly askerAgentId?: string | null
  readonly askerModel?: string | null
}) => {
  const payload = parse(request.payload)
  const command = text(payload, 'command') || null
  return {
    id: request.id,
    kind:
      request.kind === 'stuck'
        ? ('stuck' as const)
        : request.kind === 'question'
          ? ('question' as const)
          : request.kind === 'checkout'
            ? ('checkout' as const)
            : ('permission' as const),
    title:
      request.kind === 'question'
        ? questionTitle(questionOf(payload))
        : request.kind === 'checkout'
          ? checkoutTitle(payload)
          : plainTitle(text(payload, 'title')),
    reason: text(payload, 'reason'),
    command,
    ...(command === null ? {} : { label: shortCommand(command) }),
    // A permission the rules keep for the person whatever they let through: no "always allow" can answer it.
    ...(request.kind === 'permission' && field(payload, 'held') === true ? { held: true } : {}),
    // What a permission that can't be undone says on its card (ADR-097).
    ...Option.match(
      request.kind === 'permission' ? Schema.decodeUnknownOption(Irreversible)(field(payload, 'irreversible')) : Option.none(),
      { onNone: () => ({}), onSome: (irreversible) => ({ irreversible }) },
    ),
    ...reachedOf(payload),
    stuck: request.kind === 'stuck' ? stuckOf(payload) : null,
    // What Althar asks before a Local task takes a checkout (ADR-091).
    ...Option.match(request.kind === 'checkout' ? Schema.decodeUnknownOption(CheckoutAsk)(payload) : Option.none(), {
      onNone: () => ({}),
      onSome: (checkout) => ({ checkout }),
    }),
    ...(request.kind === 'question'
      ? { question: askedOf(payload, { agentId: request.askerAgentId ?? null, model: request.askerModel ?? null }) }
      : {}),
    // What an "always" would keep, for a permission that says (ADR-018); earlier ones don't.
    ...Option.match(decodeAlways(field(payload, 'always')), {
      onNone: () => ({}),
      onSome: (always) => (always === undefined ? {} : { always }),
    }),
    createdAt: request.createdAt,
  }
}

const decodeLinks = Schema.decodeUnknownOption(Schema.Array(Unfurl))
const decodeAttached = Schema.decodeUnknownOption(Schema.Array(AttachedFile))
const decodeDraft = Schema.decodeUnknownOption(IssueDraftCard)
const decodeIssueChanges = Schema.decodeUnknownOption(IssueChangesCard)
const decodeReviewDraft = Schema.decodeUnknownOption(ReviewDraftCard)
const decodeAutomation = Schema.decodeUnknownOption(AutomationCard)
const decodePushRequest = Schema.decodeUnknownOption(PushRequestItem.fields.content)
const decodeTaskAsk = Schema.decodeUnknownOption(TaskAskItem.fields.content)
const decodeSettingChange = Schema.decodeUnknownOption(SettingChangeCard)
const decodeModelMove = Schema.decodeUnknownOption(ModelMoveItem.fields.content)
const decodeMergeLine = Schema.decodeUnknownOption(MergeLineItem.fields.content)
/** The task a notice is about, which the thread links to: one its lead started (ADR-097), in one line. */
const decodeNoticeTask = Schema.decodeUnknownOption(
  Schema.Struct({ taskId: Schema.String, slug: Schema.String, title: Schema.String, threadId: Schema.String }),
)
/** What a notice offers: parts kept as a preset, or a review a lead or the coordinator offered a task, which its buttons answer. */
const decodeNoticeOffer = Schema.decodeUnknownOption(NoticeItem.fields.content.fields.offer)

/**
 * A stored item as the contract has it: each kind with its own content. A
 * tool call keeps what a screen shows (the command it runs and the files it
 * touches), not its raw input and output. Kinds the contract doesn't have yet,
 * such as a step's result, are left out.
 */
export const itemOf = (row: ItemRow): ThreadItem | undefined => {
  const content = parse(row.content)
  const base = {
    id: row.id,
    sequence: row.sequence,
    agentId: row.agentId,
    ...(row.model == null ? {} : { model: row.model }),
    createdAt: row.createdAt,
    ...(row.deliveryId == null ? {} : { turn: row.deliveryId }),
  }
  switch (row.kind) {
    case 'user_message': {
      const comments = keptIn(field(content, 'comments'))
      return {
        ...base,
        kind: 'user_message',
        content: {
          text: text(content, 'text'),
          links: Option.getOrElse(decodeLinks(field(content, 'links') ?? []), () => []),
          pictures: picturesOf(field(content, 'pictures')),
          files: Option.getOrElse(decodeAttached(field(content, 'files') ?? []), () => []),
          ...(comments.length === 0 ? {} : { comments: sentOf(row.id, comments) }),
        },
        input:
          row.inputState === null
            ? null
            : {
                state: row.inputState,
                interrupting: row.disposition === 'interrupt_and_continue',
                ...(row.inputClaimed === 1 ? { claimed: true } : {}),
                ...(row.inputUnsent === 1 ? { unsent: true } : {}),
                ...(row.dictated === 1 ? { dictated: true } : {}),
              },
      }
    }
    case 'agent_message':
    case 'agent_thought': {
      const answer = field(content, 'answer')
      return {
        ...base,
        kind: row.kind,
        content: {
          text: text(content, 'text'),
          pictures: picturesOf(field(content, 'pictures')),
          files: filesOf(field(content, 'files')),
          ...(typeof answer === 'boolean' ? { answer } : {}),
        },
      }
    }
    case 'tool_call': {
      const locations = field(content, 'locations')
      const exit = field(content, 'exit')
      const command = commandIn(field(content, 'rawInput')) ?? null
      const label = command === null ? command : shortCommand(command)
      const allowedBy = row.decision === 'allow' ? allowedByOf(row.rule) : undefined
      return {
        ...base,
        kind: 'tool_call',
        content: {
          title: text(content, 'title'),
          toolKind: text(content, 'kind') || 'other',
          status: text(content, 'status') || 'pending',
          command,
          ...(label !== null && label !== command ? { label } : {}),
          locations: (Array.isArray(locations) ? locations : []).flatMap((location) => {
            const path = text(location, 'path')
            const line = field(location, 'line')
            return path === '' ? [] : [{ path, ...(typeof line === 'number' ? { line } : {}) }]
          }),
          declined: row.decision === 'reject',
          ...(row.decision === 'reject' && row.decidedBy ? { declinedBy: row.decidedBy } : {}),
          ...(row.decision === 'reject' && row.reason ? { declinedWhy: row.reason } : {}),
          ...(row.asks === 1 ? { asks: true } : {}),
          ...(allowedBy === undefined ? {} : { allowedBy }),
          ...skillOf(field(content, 'skill')),
          ...mcpOf(field(content, 'mcp')),
          ...webOf(field(content, 'web')),
          ...subAgentOf(field(content, 'subAgent'), field(content, 'parent')),
          pictures: picturesOf(field(content, 'pictures')),
          files: filesOf(field(content, 'files')),
          output: outputOf(field(content, 'output')),
          exit: typeof exit === 'number' ? exit : null,
        },
      }
    }
    case 'plan': {
      const entries = field(content, 'entries')
      return {
        ...base,
        kind: 'plan',
        content: {
          entries: (Array.isArray(entries) ? entries : []).map((entry) => ({
            content: text(entry, 'content'),
            status: text(entry, 'status'),
          })),
        },
      }
    }
    case 'notice': {
      // Quota belongs in Plan usage, and blocking work keeps its actionable task state; but a handover to another model is
      // always said, where it happens: who ran out, who took over, until when (never a silent switch).
      if (text(content, 'source') === 'runtime' && text(content, 'about') === 'limit' && field(content, 'handover') !== true)
        return undefined
      const severity = text(content, 'severity')
      const description = text(content, 'description')
      const role = text(content, 'role')
      // Why an agent's turn failed, so the thread offers the way out that fits.
      const failure = text(content, 'failure')
      // Older threads kept the agent's explanation of a refusal as a notice; the refused call's own row says it now.
      const title = text(content, 'title')
      if (title === 'Resumed after a rejection.') return undefined
      // The coordinator's offer of a preset, as a line of its own, from before its task's card offered it: the card says it now.
      if (field(field(content, 'offer'), 'kind') === 'preset') return undefined
      // What a lead's agent could see is kept for `skillsRead`, not for a chat: a line for it never reaches the window.
      if (role === 'skills') return undefined
      // What older threads said of another task (one that ended, or one changing the same files): news for the lead, not for the chat.
      if (field(content, 'situation') !== undefined) return undefined
      // Likewise the coordinator's receipt of a denial, kept by older threads.
      if (title?.startsWith('Denied ') && description?.startsWith('By the coordinator:') && text(content, 'about') === 'permission')
        return undefined
      return {
        ...base,
        kind: 'notice',
        content: {
          source: text(content, 'source') === 'runtime' ? 'runtime' : 'agent',
          severity: severity === 'error' || severity === 'warning' ? severity : 'info',
          title: text(content, 'title'),
          description: description === '' ? null : description,
          ...(isRole(role) ? { role } : {}),
          ...(role === 'compacted' ? compactionOf(field(content, 'compaction')) : {}),
          ...(failure === undefined || failure === '' ? {} : { failure }),
          ...Option.match(decodeNoticeTask(field(content, 'task')), { onNone: () => ({}), onSome: (task) => ({ task }) }),
          ...Option.match(decodeNoticeOffer(field(content, 'offer')), {
            onNone: () => ({}),
            onSome: (offer) => (offer === undefined ? {} : { offer }),
          }),
        },
      }
    }
    case 'step_result': {
      const step = text(content, 'step')
      const verdict = text(content, 'verdict')
      const findings = field(content, 'findings')
      const round = field(content, 'round')
      const agentId = text(content, 'agentId')
      const model = text(content, 'model')
      return {
        ...base,
        kind: 'step_result',
        content: {
          step: step === 'review' || step === 'settle' || step === 'publish' ? step : 'implement',
          round: typeof round === 'number' ? round : 0,
          summary: text(content, 'summary'),
          change: changeOf(field(content, 'change'), text(field(content, 'change'), 'product'), false),
          verdict: verdict === 'pass' || verdict === 'changes_requested' ? verdict : null,
          findings: (Array.isArray(findings) ? findings : []).map((finding) => {
            const severity = text(finding, 'severity')
            const line = field(finding, 'line')
            const title = text(finding, 'title')
            return {
              severity: severity === 'blocking' || severity === 'major' || severity === 'nit' ? severity : 'minor',
              file: text(finding, 'file') || null,
              line: typeof line === 'number' ? line : null,
              claim: text(finding, 'claim'),
              ...(title === '' ? {} : { title }),
            }
          }),
          built: builtIn(field(content, 'built')),
          evidence: evidenceOf(field(content, 'evidence')),
          unverified: unverifiedIn(field(content, 'unverified')),
          ...descriptionsIn(field(content, 'descriptions')),
          ...keptViewsIn(field(content, 'keptViews')),
          ...(galleryUpdateIn(field(content, 'gallery')) === undefined ? {} : { gallery: galleryUpdateIn(field(content, 'gallery')) }),
          // A review after a merge says which pull request it read.
          ...(text(field(content, 'afterMerge'), 'url') === ''
            ? {}
            : {
                afterMerge: {
                  url: text(field(content, 'afterMerge'), 'url'),
                  words: text(field(content, 'afterMerge'), 'words'),
                  ...(field(field(content, 'afterMerge'), 'kept') === true ? { kept: true } : {}),
                },
              }),
          agentId: agentId === '' ? null : agentId,
          ...(model === '' ? {} : { model }),
        },
      }
    }
    case 'pictures':
      return { ...base, kind: 'pictures', content: { pictures: shownOf(field(content, 'pictures')) } }
    case 'canvas': {
      const canvasKind = text(content, 'canvasKind')
      const version = field(content, 'version')
      const note = text(content, 'note')
      return {
        ...base,
        kind: 'canvas',
        content: {
          canvasId: text(content, 'canvasId'),
          name: text(content, 'name'),
          title: text(content, 'title'),
          canvasKind:
            canvasKind === 'markdown' ||
            canvasKind === 'mermaid' ||
            canvasKind === 'svg' ||
            canvasKind === 'picture' ||
            canvasKind === 'boards'
              ? canvasKind
              : 'html',
          version: typeof version === 'number' ? version : 1,
          note: note === '' ? null : note,
          action: text(content, 'action') === 'opened' ? 'opened' : 'published',
          open: field(content, 'open') === true,
        },
      }
    }
    case 'artifact': {
      const version = field(content, 'version')
      return {
        ...base,
        kind: 'artifact',
        content: {
          taskId: text(content, 'taskId'),
          threadId: text(content, 'threadId'),
          projectId: text(content, 'projectId'),
          title: text(content, 'title'),
          version: typeof version === 'number' ? version : null,
        },
      }
    }
    case 'question': {
      const payload = parse(row.questionPayload ?? '{}')
      const state = row.questionState === 'answered' ? 'answered' : row.questionState === 'open' ? 'open' : 'withdrawn'
      const toolCallId = text(content, 'toolCallId')
      return {
        ...base,
        kind: 'question',
        content: {
          attentionId: text(content, 'attentionId'),
          ...questionOf(content),
          toolCallId: toolCallId === '' ? null : toolCallId,
          state,
          answers: state === 'answered' ? Option.getOrNull(decodeAnswers(field(payload, 'answers'))) : null,
          withdrawn: state === 'withdrawn' ? (text(payload, 'withdrawn') === 'turn' ? 'turn' : 'task') : null,
        },
      }
    }
    case 'arrival': {
      const source = text(content, 'source')
      const kind = text(content, 'kind')
      const verdict = text(content, 'verdict')
      const failing = field(content, 'failing')
      const product = PRODUCTS.find((candidate) => candidate === source)
      const kinds = ['comment', 'review', 'checks', 'merged', 'closed', 'ready'] as const
      const what = kinds.find((candidate) => candidate === kind)
      if (product === undefined || what === undefined) return undefined
      return {
        ...base,
        kind: 'arrival',
        content: {
          source: product,
          kind: what,
          from: text(content, 'from') || null,
          where: text(content, 'where'),
          text: text(content, 'text') || null,
          verdict: verdict === 'approved' || verdict === 'changes_requested' || verdict === 'commented' ? verdict : null,
          path: text(content, 'path') || null,
          line: number(content, 'line'),
          passed: number(content, 'passed'),
          failed: number(content, 'failed'),
          failing: Array.isArray(failing) ? failing.filter((name) => typeof name === 'string') : [],
          logs: logsShown(field(content, 'logs')),
          url: text(content, 'url') || null,
          outsider: field(content, 'outsider') === true,
        },
      }
    }
    case 'run': {
      const ended = field(content, 'ended')
      const code = field(ended, 'code')
      const ref = field(content, 'ref')
      const kind = field(ref, 'kind')
      return {
        ...base,
        kind: 'run',
        content: {
          launchId: text(content, 'launchId'),
          taskId: text(content, 'taskId') || null,
          runnableId: text(content, 'runnableId') || null,
          name: text(content, 'name') || null,
          where: text(content, 'where'),
          // A branch's or a pull request's run (ADR-066): what it is at a glance, and what was asked for, to run it again.
          branch: text(content, 'branch') || null,
          ref: kind === 'branch' || kind === 'pull_request' ? { kind, which: text(ref, 'which') } : null,
          command: text(content, 'command'),
          url: text(content, 'url') || null,
          startedAt: text(content, 'startedAt'),
          ended:
            typeof ended === 'object' && ended !== null
              ? {
                  at: text(ended, 'at'),
                  code: typeof code === 'number' ? code : null,
                  stopped: field(ended, 'stopped') === true,
                  last: text(ended, 'last') || null,
                }
              : null,
        },
      }
    }
    // An issue draft's card: Althar writes it whole with each change to the draft.
    case 'issue_draft':
      return Option.match(decodeDraft(content), {
        onNone: () => undefined,
        onSome: (card) => ({ ...base, kind: 'issue_draft' as const, content: card }),
      })
    // An automation's card, written whole as the coordinator proposes or changes it, and kept current with where it stands.
    case 'automation':
      return Option.match(decodeAutomation(content), {
        onNone: () => undefined,
        onSome: (card): ThreadItem => ({ ...base, kind: 'automation', content: card }),
      })
    // Changes to issues, written whole with each change, as an issue draft's card is.
    case 'issue_changes':
      return Option.match(decodeIssueChanges(content), {
        onNone: () => undefined,
        onSome: (card): ThreadItem => ({ ...base, kind: 'issue_changes', content: card }),
      })
    // A review draft's card, written whole with each change to the draft, as an issue draft's is.
    case 'review_draft':
      return Option.match(decodeReviewDraft(content), {
        onNone: () => undefined,
        onSome: (card): ThreadItem => ({ ...base, kind: 'review_draft', content: card }),
      })
    case 'push_request':
      // Althar writes it whole, as the contract has it; one that doesn't read so is left out.
      return Option.match(decodePushRequest(content), {
        onNone: () => undefined,
        onSome: (asked): ThreadItem => ({ ...base, kind: 'push_request', content: asked }),
      })
    // The coordinator asking the person to move a task on, written whole as it is asked and answered.
    case 'task_ask':
      return Option.match(decodeTaskAsk(content), {
        onNone: () => undefined,
        onSome: (asked): ThreadItem => ({ ...base, kind: 'task_ask', content: asked }),
      })
    // A setting changed, or a change that loosens what asks waiting on the person's card (SettingsTools.ts).
    case 'setting':
      return Option.match(decodeSettingChange(content), {
        onNone: () => undefined,
        onSome: (card): ThreadItem => ({ ...base, kind: 'setting', content: card }),
      })
    // Auto's line on moving the lead to a lighter model (modelMoves.ts), written whole, and kept current with the person's keep.
    case 'model_move':
      return Option.match(decodeModelMove(content), {
        onNone: () => undefined,
        onSome: (move): ThreadItem => ({ ...base, kind: 'model_move', content: move }),
      })
    // The merge line for a branch (MergeLine.ts), kept current in place.
    case 'merge_line':
      return Option.match(decodeMergeLine(content), {
        onNone: () => undefined,
        onSome: (card): ThreadItem => ({ ...base, kind: 'merge_line', content: card }),
      })
    case 'setup': {
      const ended = field(content, 'ended')
      const code = field(ended, 'code')
      // The files a recorded setup names that it couldn't copy, which fail it as they fail the lead's (Setups.ts).
      const missing = field(ended, 'missing')
      return {
        ...base,
        kind: 'setup',
        content: {
          repository: text(content, 'repository'),
          command: text(content, 'command'),
          kept: field(content, 'kept') === true,
          startedAt: text(content, 'startedAt'),
          ended:
            typeof ended === 'object' && ended !== null
              ? {
                  at: text(ended, 'at'),
                  code: typeof code === 'number' ? code : null,
                  timedOut: field(ended, 'timedOut') === true,
                  stopped: field(ended, 'stopped') === true,
                  last: text(ended, 'last') || null,
                  ...(Array.isArray(missing) && missing.length > 0
                    ? { missing: missing.filter((one): one is string => typeof one === 'string') }
                    : {}),
                }
              : null,
        },
      }
    }
    default:
      return undefined
  }
}

/** A change from the store's feed, with the thread it belongs to, when it belongs to one. */
export interface ThreadChange {
  readonly cursor: number
  readonly checkpoint: string
  readonly aggregateType: string
  readonly aggregateId: string
  readonly projectId: string | null
  readonly threadId: string | null
  /** A task's rename this change is, by its recorded event: the title, and whether an agent gave it (1) or the person (0). */
  readonly renamedTo: string | null
  readonly renamedByAgent: number | null
}

type Store =
  | SqlClient.SqlClient
  | Database.ReadLane
  | Ledger
  | Instance
  | Agents
  | ModelFacts
  | Limits
  | PlanUsage
  | Sessions
  | Coordinator
  | Changes
  | PullRequestScreenshots
  | RuntimeConfig
  | Artifacts
  | Launches
  | Busy

/** A call that waits on the person, as what counts and says what waits reads it. */
export interface WaitingCall {
  readonly id: string
  readonly kind: string
  readonly payload: unknown
  readonly createdAt: string
  readonly projectId: string
  readonly taskId: string | null
  readonly threadId: string
  /** Its task's title; a coordinator's question, its project's name. */
  readonly title: string
}

/** What waits on the person: each task the home shows, as its card stands, and the calls. */
export interface Waiting {
  readonly tasks: HomeSnapshot['tasks']
  readonly calls: ReadonlyArray<WaitingCall>
}

/** The lines of what waits one read has read, by project: a board of queued cards reads its line once, not once a card. */
const LinesRead = Context.Reference<Map<string, Deferred.Deferred<Line>> | null>('@althar/runtime/Queries/LinesRead', {
  defaultValue: () => null,
})

const WorktreeDetails = Context.Reference<boolean>('@althar/runtime/Queries/WorktreeDetails', { defaultValue: () => true })

/** A task as its board shows it, and as JSON: what the watcher compares with what it last said. */
interface Shown {
  readonly read: ReadonlyArray<BoardSnapshot['tasks'][number]>
  readonly json: string
}

/** The places as cards read them, with the home's worker each holder runs on, by its place in `holders`; none for here. */
type PlacesRead = WorkPlaces & { readonly away: ReadonlyArray<string | undefined> }

/**
 * Where the read under way stands in the change feed, as it first asked: the cards it gives out are as of then, at least.
 * And what its kept cards' looks said (standsOn.ts), each looked at once however many cards stood on it.
 */
const ReadAt = Context.Reference<{
  at?: number
  places?: Deferred.Deferred<PlacesRead, SqlError.SqlError>
  readonly looked: Map<string, Promise<string>>
} | null>('@althar/runtime/Queries/ReadAt', {
  defaultValue: () => null,
})

/**
 * How long a kept card is given out at most before it is worked out again whatever else holds: what moves it with nothing
 * that says so (Althar's own state no change followed, a write that told no one) shows within this, unless a test says.
 */
export { changeOf, field, parse, text } from './changeSnapshot'

export const KEPT_FOR = Duration.seconds(10)

/** How many tasks' cards are kept: more than any screen shows. */
const KEPT_CARDS = 2_000

export class Queries extends Context.Service<
  Queries,
  {
    projects: Effect.Effect<ProjectList, SqlError.SqlError>
    tasks(projectId: string): Effect.Effect<TaskList, SqlError.SqlError>
    task(taskId: string): Effect.Effect<TaskSummary, SqlError.SqlError | NotFound>
    /** The thread, with the newest `limit` items before `before`; `fresh` reads the files its task changed from git, whatever is kept. */
    thread(
      threadId: string,
      page?: { readonly before?: number; readonly limit?: number; readonly fresh?: boolean },
    ): Effect.Effect<ThreadSnapshot, SqlError.SqlError | NotFound>
    item(threadId: string, itemId: string): Effect.Effect<ThreadItem, SqlError.SqlError | NotFound>
    /** One item as a window reads it, by id: null for one the thread keeps for Althar and never shows. */
    shown(threadId: string, itemId: string): Effect.Effect<ThreadItem | null, SqlError.SqlError | NotFound>
    /** What a command in a thread printed, as kept when it ended. */
    output(threadId: string, itemId: string): Effect.Effect<OutputText, SqlError.SqlError | NotFound>
    /** A markdown document an agent in a thread wrote, as it is now in the task's worktrees. */
    document(threadId: string, path: string): Effect.Effect<DocumentText, SqlError.SqlError | NotFound | DocumentRefused>
    /** One file a task changed, as a diff from its base to its worktree; with `untouched`, one it left as it was, as a finding may name. */
    fileDiff(taskId: string, path: string, untouched?: boolean): Effect.Effect<FileDiff, unknown>
    /** What the reviews of a task's latest run found, each where it is in the change now and what became of it. */
    findings(taskId: string, review?: string): Effect.Effect<TaskFindings, unknown>
    /** The comments the person sent on a task's diff, each where its lines are now and whether a commit since changed them (decisions: desktop-app § Comments on the diff). */
    lineComments(taskId: string): Effect.Effect<TaskLineComments, unknown>
    /** Comments on a task's diff about to be sent in a thread, each with the tree of its worktree's files as they are now; none for a thread with no task. */
    keepLineComments(threadId: string, comments: ReadonlyArray<LineComment>): Effect.Effect<ReadonlyArray<KeptLineComment>, unknown>
    /** Where a thread's agent works, for the code it names: its task's worktrees here, or the project's repositories at their default branches. */
    codeRoots(threadId: string): Effect.Effect<CodeRoots, SqlError.SqlError | NotFound>
    /** What the names in a thread's messages name there, each message as it was when said where it is an item of the thread. */
    findCode(
      threadId: string,
      messages: ReadonlyArray<{ readonly itemId?: string | undefined; readonly names: ReadonlyArray<string> }>,
    ): Effect.Effect<
      { readonly place: CodePlace; readonly messages: ReadonlyArray<{ readonly found: ReadonlyArray<CodeFound> }> },
      SqlError.SqlError | NotFound
    >
    /** A file there, as findCode named it: as it is now, or at a commit its default branch was at when a message was said. */
    readCode(threadId: string, path: string, commit?: string, line?: number): Effect.Effect<CodeText, SqlError.SqlError | NotFound>
    readCodeImage(threadId: string, path: string): Effect.Effect<CodeText, SqlError.SqlError | NotFound>
    /** A task's card, as its board shows it: where it stands and what it makes. */
    card(taskId: string): Effect.Effect<TaskCard, unknown>
    /** A project's board: its tasks, by card, and the calls that wait on the person. */
    board(projectId: string, cached?: boolean): Effect.Effect<BoardSnapshot, unknown>
    /** The next page of a project's settled tasks, as cards: the ones settled before `before` (`taskId` breaking a tie), most recent first. */
    olderSettled(projectId: string, before: string, taskId: string): Effect.Effect<ReadonlyArray<BoardSnapshot['tasks'][number]>, unknown>
    /** The home: every project, and across them what waits on the person, what runs, and what the loop did since `since` or they last left it. */
    home(since?: string, deviceId?: string, cached?: boolean): Effect.Effect<HomeSnapshot, unknown>
    /**
     * What waits on the person, across every project not archived: each task the home shows, as the card watcher last worked
     * its card out, and the calls that wait. What the Dock's badge and the notifications go by; it works no card out.
     */
    readonly waiting: Effect.Effect<Waiting, unknown>
    /** The project's coordinator thread, with the newest `limit` items before `before`. */
    coordinator(
      projectId: string,
      page?: { readonly before?: number; readonly limit?: number },
    ): Effect.Effect<CoordinatorSnapshot, unknown>
    /** Changes after `cursor`, oldest first, each with its thread. */
    changesSince(cursor: number, limit: number): Effect.Effect<ReadonlyArray<ThreadChange>, SqlError.SqlError>
    /** The newest cursor in the feed. */
    readonly cursor: Effect.Effect<number, SqlError.SqlError>
  }
>()('@althar/runtime/Queries') {
  static readonly layer: Layer.Layer<Queries, never, Store> = Layer.effect(
    Queries,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const instance = yield* Instance
      const config = yield* RuntimeConfig
      const reader = yield* Database.ReadLane
      // How long a draft waits for its plan before it is the person's (DRAFTING_MS unless a test says otherwise).
      const draftingMs = Duration.toMillis(config.drafting ?? Duration.millis(DRAFTING_MS))
      const launches = yield* Launches
      // Each read reads a project's line once, however many of its cards wait in it, and where the feed stands once.
      const run = <A, E>(effect: Effect.Effect<A, E, Store>) =>
        Effect.provideContext(
          Effect.suspend(() =>
            effect.pipe(Effect.provideService(LinesRead, new Map()), Effect.provideService(ReadAt, { looked: new Map() })),
          ),
          context,
        )
      const live = LIVE.map((state) => `'${state}'`).join(', ')

      const cursor = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [latest] = yield* sql<{ cursor: number }>`SELECT coalesce(max(cursor), 0) AS cursor FROM change_log`
        return latest?.cursor ?? 0
      })

      /*
       * The latest change of each task, of each project where it was of no task, and of no project at all: what tells a kept
       * card (below) that its task moved since it was worked out. Read from the feed as far as a read has seen, once, by
       * whichever read gets there first: the card watcher's, or a window's read ahead of it. What the watcher says of a card
       * it worked out is no change of anything, and is left out.
       */
      const movedAt = new Map<string, { readonly cursor: number; readonly projectId: string }>()
      const projectMovedAt = new Map<string, number>()
      let anyMovedAt = 0
      let readTo = 0
      const reading = yield* Semaphore.make(1)
      const readUpTo = (to: number) =>
        to <= readTo
          ? Effect.void
          : reading.withPermit(
              Effect.gen(function* () {
                const sql = yield* SqlClient.SqlClient
                while (readTo < to) {
                  // A change of no project is of no task: its task isn't looked for, as a store's history is mostly such.
                  const rows = yield* sql<{ cursor: number; projectId: string | null; taskId: string | null }>`
                    SELECT c.cursor, c.project_id, CASE WHEN c.project_id IS NULL THEN NULL ELSE ${sql.unsafe(taskOfChange)} END AS task_id
                    FROM change_log c
                    WHERE c.cursor > ${readTo} AND c.cursor <= ${to} AND c.aggregate_type <> 'card' ORDER BY c.cursor LIMIT ${CARD_CHANGES}`
                  const moved = new Map<string, number>()
                  for (const row of rows)
                    if (row.projectId === null) anyMovedAt = row.cursor
                    else if (row.taskId !== null) {
                      movedAt.set(row.taskId, { cursor: row.cursor, projectId: row.projectId })
                      moved.set(row.taskId, row.cursor)
                    } else projectMovedAt.set(row.projectId, row.cursor)
                  // A task's card says how the tasks it waits for stand, and which wait for it (waits.ts): as one moves, so do
                  // the cards of those it is linked with, kept or not.
                  const changed = [...moved.keys()]
                  for (let from = 0; from < changed.length; from += WAITS_BATCH) {
                    const some = changed.slice(from, from + WAITS_BATCH)
                    const linked = yield* sql<{ id: string; projectId: string; by: string }>`
                      SELECT w.task_id AS id, k.project_id, w.on_task_id AS by FROM task_waits w JOIN tasks k ON k.id = w.task_id
                        WHERE ${sql.in('w.on_task_id', some)}
                      UNION SELECT w.on_task_id AS id, k.project_id, w.task_id AS by FROM task_waits w JOIN tasks k ON k.id = w.on_task_id
                        WHERE ${sql.in('w.task_id', some)}`
                    for (const one of linked) {
                      const at = moved.get(one.by) ?? 0
                      if ((movedAt.get(one.id)?.cursor ?? 0) < at) movedAt.set(one.id, { cursor: at, projectId: one.projectId })
                    }
                  }
                  readTo = rows.length < CARD_CHANGES ? to : (rows.at(-1)?.cursor ?? to)
                }
              }),
            )

      /**
       * Where the read under way stands in the feed, read once, with every change up to there read for what it moved. Far
       * behind, as the watcher works through a burst or a store's first launch reads its history, a read doesn't wait to
       * read it all: it gives out no kept card (`stillHolds`).
       */
      const readAt = Effect.gen(function* () {
        const held = yield* ReadAt
        if (held?.at !== undefined) return held.at
        const at = yield* cursor
        if (at - readTo <= CARD_CHANGES) yield* readUpTo(at)
        if (held !== null) held.at ??= at
        return held?.at ?? at
      })

      const projects = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const at = yield* cursor
        const rows = yield* sql<
          Omit<ProjectList['projects'][number], 'rotateAccounts' | 'onlyAccounts' | 'repositories' | 'worktrees' | 'yours'> & {
            readonly rotateAccounts: number
            readonly onlyAccounts: string | null
            readonly repositories: string
          }
        >`
          SELECT p.id, p.name, p.slug, p.ink,
            (SELECT max(at) FROM (SELECT created_at AS at FROM tasks WHERE project_id = p.id
              UNION ALL SELECT settled_at FROM tasks WHERE project_id = p.id AND settled_at IS NOT NULL)) AS last_work_at,
            coalesce(
              (SELECT f.path FROM project_folders f WHERE f.project_id = p.id AND f.device_id = ${instance.deviceId}),
              (SELECT l.path FROM repository_bindings b JOIN repository_locations l ON l.binding_id = b.id
                WHERE b.project_id = p.id AND l.device_id = ${instance.deviceId} ORDER BY b.created_at, b.rowid LIMIT 1)
            ) AS repository,
            (SELECT json_group_array(name) FROM (SELECT b.display_name AS name FROM repository_bindings b
              WHERE b.project_id = p.id AND b.detached_at IS NULL ORDER BY b.created_at, b.rowid)) AS repositories,
            (SELECT count(*) FROM tasks t WHERE t.project_id = p.id) AS tasks,
            (SELECT count(*) FROM provider_sessions s WHERE s.project_id = p.id AND s.state IN (${sql.unsafe(live)})) AS running,
            -- Its tasks under way, worked out from the store alone.
            (SELECT count(*) FROM tasks k JOIN runs r ON r.id = (SELECT id FROM runs WHERE task_id = k.id ORDER BY created_at DESC LIMIT 1)
              WHERE k.project_id = p.id AND k.state NOT IN ('done', 'abandoned') AND r.state = 'running'
                AND EXISTS (SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
                  WHERE e.run_id = r.id AND a.state IN ('admitted', 'running', 'held'))) AS working,
            coalesce((SELECT json_extract(r.rules, '$.usageLimit') FROM policies r WHERE r.project_id = p.id ORDER BY r.revision DESC LIMIT 1), 'move') AS usage_limit,
            coalesce((SELECT json_extract(r.rules, '$.accounts.rotate') FROM policies r WHERE r.project_id = p.id ORDER BY r.revision DESC LIMIT 1), ${NEW_PROJECT_DEFAULTS.rotateAccounts ? 1 : 0}) AS rotate_accounts,
            (SELECT json_extract(r.rules, '$.accounts.only') FROM policies r WHERE r.project_id = p.id ORDER BY r.revision DESC LIMIT 1) AS only_accounts,
            (SELECT t.id FROM threads t WHERE t.project_id = p.id AND t.kind = 'coordinator' AND t.owner_actor_id = ${instance.personId}) AS coordinator_thread_id
          FROM projects p WHERE p.archived_at IS NULL ORDER BY p.created_at DESC, p.id DESC`
        // What waits on the person in each, as its board counts it, from the cards the watcher keeps: none is worked out here.
        const { tasks, calls } = yield* waiting
        const yours = waitingIn(tasks, calls)
        return {
          cursor: at,
          projects: rows.map((row) => ({
            ...row,
            yours: yours.get(row.id) ?? 0,
            rotateAccounts: row.rotateAccounts === 1,
            onlyAccounts:
              row.onlyAccounts === null ? null : (JSON.parse(row.onlyAccounts) as Readonly<Record<string, ReadonlyArray<string>>>),
            repositories: JSON.parse(row.repositories) as ReadonlyArray<string>,
            // Where its tasks' worktrees are, once it has had a task (ADR-006).
            worktrees: row.tasks > 0 ? join(config.worktreeRoot, row.slug) : null,
          })),
        }
      })

      const taskRows = (where: { readonly projectId?: string; readonly taskId?: string }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          return yield* sql<TaskSummary>`
            SELECT k.id, k.project_id, k.title, k.slug, t.id AS thread_id, k.state, ${sql.unsafe(SHOWN_BRANCH)},
              (SELECT s.agent_id FROM provider_sessions s WHERE s.thread_id = t.id AND s.state IN (${sql.unsafe(live)})
                ORDER BY s.started_at DESC LIMIT 1) AS agent_id,
              (SELECT count(*) FROM attention_requests a WHERE a.task_id = k.id AND a.state = 'open') + ${sql.unsafe(issueCardsWaiting('k'))} AS waiting,
              k.created_at
            FROM tasks k
            JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            LEFT JOIN workspaces w ON w.id = (SELECT f.id FROM workspaces f JOIN repository_bindings fb ON fb.id = f.binding_id WHERE f.task_id = k.id AND f.device_id = ${instance.deviceId} ORDER BY fb.created_at, fb.rowid LIMIT 1)
            WHERE ${where.taskId === undefined ? sql`k.project_id = ${where.projectId ?? ''}` : sql`k.id = ${where.taskId}`}
            ORDER BY k.created_at DESC, k.id DESC`
        })

      const itemRows = (
        threadId: string,
        where: {
          readonly before?: number
          /** The first sequence read, where the page starts at a given item. */
          readonly from?: number
          /** Only items that are still open: what a cleared view carries into the thread (`openItem`). */
          readonly open?: boolean
          readonly itemId?: string
          readonly limit: number
          readonly reports?: boolean
        },
      ) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const rows = yield* sql<ItemRow>`
            SELECT i.id, i.sequence, i.kind, i.content, s.agent_id, i.delivery_id,
              -- The model the item's turn ran on, as its delivery recorded it; a session's own is what it is on now,
              -- so an earlier round would take the name of the model it moved to. Else the session's, as before.
              COALESCE(d.model, s.model) AS model,
              u.state AS input_state, u.disposition, u.dictated, i.created_at,
              EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN turn_deliveries td ON td.id = di.delivery_id
                WHERE di.user_input_id = u.id AND td.state IN ('pending', 'delivered')) AS input_claimed,
              -- Queued, and the thread's last start since it was written failed, with no session since, live or not, and
              -- no wait for its worker said since: nothing reads it now.
              CASE WHEN u.state = 'queued' THEN EXISTS (SELECT 1 FROM thread_items f
                WHERE f.thread_id = i.thread_id AND f.kind = 'notice' AND json_extract(f.content, '$.startFailed') IS NOT NULL
                  AND f.created_at >= u.accepted_at
                  AND NOT EXISTS (SELECT 1 FROM thread_items w WHERE w.thread_id = f.thread_id AND w.kind = 'notice'
                    AND w.sequence > f.sequence AND json_extract(w.content, '$.waitsForWorker') IS NOT NULL)
                  AND NOT EXISTS (SELECT 1 FROM provider_sessions ps WHERE ps.thread_id = f.thread_id
                    AND (ps.started_at > f.created_at OR ps.state IN ('starting', 'active', 'waiting_approval', 'cancelling'))))
                -- Or, as before starts that failed said so: the thread's last session failed to start after it was written. Not one
                -- whose worker was taken, which waits for it again; nor one a wait for its worker was said after.
                OR EXISTS (SELECT 1 FROM provider_sessions ps WHERE ps.id = (SELECT id FROM provider_sessions
                    WHERE thread_id = i.thread_id ORDER BY started_at DESC, rowid DESC LIMIT 1)
                  AND ps.state = 'failed' AND ps.ended_at >= u.accepted_at
                  AND NOT EXISTS (SELECT 1 FROM record_events e WHERE e.aggregate_type = 'provider_session' AND e.aggregate_id = ps.id
                    AND e.type = 'provider_session.failed' AND json_extract(e.payload, '$.workerTaken') = 1)
                  AND NOT EXISTS (SELECT 1 FROM thread_items w WHERE w.thread_id = i.thread_id AND w.kind = 'notice'
                    AND w.created_at >= ps.ended_at AND json_extract(w.content, '$.waitsForWorker') IS NOT NULL)) END
                AS input_unsent,
              (SELECT d.outcome FROM permission_requests r JOIN decisions d ON d.permission_request_id = r.id
                WHERE r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
                ORDER BY d.decided_at DESC, d.id DESC LIMIT 1) AS decision,
              (SELECT d.rule FROM permission_requests r JOIN decisions d ON d.permission_request_id = r.id
                WHERE r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
                ORDER BY d.decided_at DESC, d.id DESC LIMIT 1) AS rule,
              (SELECT d.reason FROM permission_requests r JOIN decisions d ON d.permission_request_id = r.id
                WHERE r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
                ORDER BY d.decided_at DESC, d.id DESC LIMIT 1) AS reason,
              (SELECT CASE d.decided_by_actor_id WHEN ${instance.systemId} THEN 'rules' WHEN ${instance.coordinatorId} THEN 'coordinator' ELSE 'person' END
                FROM permission_requests r JOIN decisions d ON d.permission_request_id = r.id
                WHERE r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
                ORDER BY d.decided_at DESC, d.id DESC LIMIT 1) AS decided_by,
              q.state AS question_state, q.payload AS question_payload,
              -- An agent's tool call that asks the person is the question it asks, which stands in its place.
              (x.tool_call_id IS NOT NULL) AS asks
            FROM thread_items i
            LEFT JOIN (SELECT provider_session_id, json_extract(content, '$.toolCallId') AS tool_call_id FROM thread_items
              WHERE thread_id = ${threadId} AND kind = 'question') x
              ON i.kind = 'tool_call' AND x.provider_session_id = i.provider_session_id AND x.tool_call_id = i.tool_call_id
            LEFT JOIN attention_requests q ON i.kind = 'question' AND q.id = json_extract(i.content, '$.attentionId')
            LEFT JOIN turn_deliveries d ON d.id = i.delivery_id
            LEFT JOIN provider_sessions s ON s.id = i.provider_session_id
            LEFT JOIN user_inputs u ON u.id = i.user_input_id
            WHERE i.thread_id = ${threadId}
              AND i.undone_at IS NULL
              -- A message taken back takes no place on a page; read by id, it says it was taken back.
              AND ${where.itemId === undefined ? sql`(u.state IS NULL OR u.state <> 'withdrawn')` : sql`i.id = ${where.itemId}`}
              AND ${where.before === undefined ? sql`1 = 1` : sql`i.sequence < ${where.before}`}
              AND ${where.from === undefined ? sql`1 = 1` : sql`i.sequence >= ${where.from}`}
              AND ${where.open === true ? sql.unsafe(openItem) : sql`1 = 1`}
              AND ${where.reports === true ? sql`i.kind = 'step_result'` : sql`1 = 1`}
            ORDER BY i.sequence DESC LIMIT ${where.limit + 1}`
          // One more than asked for says whether there are earlier ones.
          return { items: rows.slice(0, where.limit).toReversed(), earlier: rows.length > where.limit }
        })

      /** The session working on a thread now, as a screen shows it. */
      const sessionOf = (threadId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const sessions = yield* Sessions
          const agents = yield* Agents
          const rows = yield* sql<{
            id: string
            agentId: string
            state: string
            model: string | null
            effort: string | null
            config: string
            account: string | null
          }>`
            SELECT s.id, s.agent_id, s.state, s.model, s.effort, s.config, a.name AS account FROM provider_sessions s
            LEFT JOIN agent_accounts a ON a.id = s.account_id
            WHERE s.thread_id = ${threadId} AND s.state IN (${sql.unsafe(live)}) ORDER BY s.started_at DESC`
          const running = yield* sessions.running(threadId)
          const handing = Option.getOrUndefined(yield* sessions.handingOver(threadId))
          // The runtime's own session when it holds one, which a switch's newer, still-starting row is not; else the newest recorded one.
          const session = Option.isSome(running) ? (rows.find((row) => row.id === running.value.sessionId) ?? rows[0]) : rows[0]
          if (session === undefined) return null
          const definition = Option.getOrUndefined(yield* Effect.option(agents.get(session.agentId)))
          const options = field(parse(session.config), 'options')
          const modelOption = Array.isArray(options)
            ? options.find((option) => field(option, 'id') === definition?.definition.options.model)
            : undefined
          const values = field(modelOption, 'values')
          // Handed the thread by a usage limit, it stands in for the lead the task was given, which takes over again at its reset.
          const standsIn = Option.getOrUndefined(yield* standInOf(session.id, (yield* Limits).sameModel))
          return {
            id: session.id,
            agentId: session.agentId,
            agentName: definition?.definition.name ?? session.agentId,
            state: session.state,
            model: session.model,
            account: session.account,
            effort: session.effort,
            models: Array.isArray(values) ? values.filter((value): value is string => typeof value === 'string') : [],
            turnRunning: Option.isSome(running) && running.value.sessionId === session.id && running.value.turnRunning,
            turnStartedAt:
              Option.isSome(running) && running.value.sessionId === session.id && running.value.turnStartedAt !== null
                ? new Date(running.value.turnStartedAt).toISOString()
                : null,
            turnEndedAt:
              Option.isSome(running) && running.value.sessionId === session.id && running.value.turnEndedAt !== null
                ? new Date(running.value.turnEndedAt).toISOString()
                : null,
            // Whether the runtime holds a session on this thread, which takes a note and makes a start refuse. The summary describes that held
            // session, not a newer row a switch is still starting, so a model or effort pick is compared with what the runtime runs.
            held: Option.isSome(running),
            ...(handing === undefined ? {} : { handover: true }),
            // Let go by the one going out, the thread leads as the session taking it over will.
            nextLead: nextLeadOf(Option.isSome(running) ? running.value.nextLead : handing),
            standsIn:
              standsIn === undefined
                ? null
                : {
                    agentId: standsIn.agentId,
                    model: standsIn.model,
                    effort: standsIn.effort,
                    until: standsIn.until,
                    ...(standsIn.why === undefined ? {} : { why: standsIn.why }),
                  },
            context: Option.isSome(running) && running.value.sessionId === session.id ? running.value.context : null,
            background: Option.isSome(running) && running.value.sessionId === session.id ? running.value.background : [],
          }
        })

      /*
       * What git said of each worktree on this device, kept while it looks the
       * same, so a screen read again starts one git process a worktree rather
       * than a dozen. A look is the commits of its head and of the refs it is
       * read against, from one `cat-file`, and its index file's stamp. What
       * follows from commits alone is kept by those commits, so it is never
       * stale: where the branch meets its default branch and how many commits
       * it has since, whether it is in its default branch, how many commits
       * its pull request doesn't have. The files a task changed also hold what
       * isn't committed: they are kept while the head, the index and the
       * lead's tool calls are as they were. A file changed by hand, or by
       * something left running, and not staged shows at the next commit,
       * stage or tool call of the lead's, or when the person looks at the
       * task's changes: its screen reads them fresh as it opens, and as its
       * outputs or changes are shown (`fresh`). Nothing that acts goes
       * by what is kept: merging and pushing check again, in git, that the
       * head the person saw is still the branch's.
       */
      const owners = new Map<string, Owner>()
      /** Where a worktree's branch meets its default branch, and how many commits it has since: by its start, its head and the default branch's. */
      const forksKept = keeper<{ readonly base: string; readonly commits: number }>(owners)
      /** The files a task changed in a worktree: by where they are counted from, its head, its index and the lead's tool calls. */
      const filesKept = keeper<ReadonlyArray<ChangedFile>>(owners)
      /** Whether a worktree's head is in its default branch here: by both commits. */
      const mergedKept = keeper<boolean>(owners)
      /** How a worktree's head stands against its pull request's (`againstPullRequest`): by the commits it follows from. */
      const unpushedKept = keeper<{
        readonly localHead: string
        readonly unpushed: number
        readonly diverged: ChangeSummary['diverged']
      }>(owners)

      /** Lets go of what is kept of the worktrees of tasks `gone` says the screens no longer show. */
      const forget = (gone: (owner: Owner) => boolean) => {
        for (const owner of owners.values())
          if (gone(owner)) {
            owners.delete(owner.path)
            for (const facts of [forksKept, filesKept, mergedKept, unpushedKept]) facts.drop(owner.path)
          }
      }

      /** A task's worktrees on this device, one per repository it changes, the project's first first: each with its repository's root here, and whether it has a pull request. */
      const worktreesOf = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          return yield* sql<{
            slug: string
            name: string
            defaultBranch: string
            path: string
            branch: string
            baseRef: string | null
            baseCommit: string | null
            branched: number
            root: string | null
            opened: number
            taskId: string
            projectId: string
            workspaceId: string
            state: string
            changeTarget: ChangeTarget | null
          }>`
            SELECT b.slug, b.display_name AS name, coalesce(w.toward, b.default_base_ref, w.base_ref) AS default_branch, b.change_target, w.path, w.branch, w.base_ref, w.base_commit,
              w.branched_at IS NOT NULL AS branched, l.path AS root, w.task_id, w.project_id, w.id AS workspace_id, w.state,
              EXISTS (SELECT 1 FROM repository_changes c WHERE c.workspace_id = w.id AND c.pull_request_url IS NOT NULL) AS opened
            FROM workspaces w JOIN repository_bindings b ON b.id = w.binding_id
            LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
            WHERE w.task_id = ${taskId} AND w.device_id = ${instance.deviceId} AND w.access = 'write' ORDER BY b.created_at, b.rowid`
        })

      const nothingChanged = { files: [], commits: 0 } as const satisfies {
        readonly files: ReadonlyArray<ChangedFile>
        readonly commits: number
      }

      /** A failure of git's that says nothing, so what failed isn't kept. */
      const unclear = (cwd: string, args: ReadonlyArray<string>, code: number) =>
        Effect.fail(new GitFailed({ args: [...args], cwd, stderr: `exit ${code}` }))

      /**
       * Where a task's change starts, as `baseOf` has it: where its head meets
       * its default branch, or where its worktree started when they never
       * meet, or the default branch isn't known here. Where it started after
       * they meet, as a branch for its next pull request starts from the
       * default branch as its host has it, newer than here (ADR-034), from
       * there.
       */
      const forkOf = (cwd: string, head: string, base: string | null, started: string) => {
        if (base === null) return Effect.succeed(started)
        const args = ['merge-base', base, head]
        return Effect.flatMap(gitOutcome(cwd, ...args), ({ code, stdout }) => {
          if (code === 1) return Effect.succeed(started)
          if (code !== 0) return unclear(cwd, args, code)
          if (stdout === started) return Effect.succeed(stdout)
          return Effect.map(
            Effect.all([
              gitOutcome(cwd, 'merge-base', '--is-ancestor', stdout, started),
              gitOutcome(cwd, 'merge-base', '--is-ancestor', started, head),
            ]),
            ([before, on]) => (before.code === 0 && on.code === 0 ? started : stdout),
          )
        })
      }

      /** What a task changed in one worktree, committed or not, and in how many commits, from where its change starts; nothing, where git can't tell. */
      const changedIn = (
        owner: Owner,
        look: { readonly head: string; readonly base: string | null; readonly index: string },
        started: string,
        calls: string,
        fresh: boolean,
      ) =>
        Effect.gen(function* () {
          const fork = yield* forksKept.of(
            owner,
            `${started} ${look.base} ${look.head}`,
            Effect.gen(function* () {
              const base = yield* forkOf(owner.path, look.head, look.base, started)
              return { base, commits: yield* commitsAhead(owner.path, base, look.head) }
            }),
          )
          const files = yield* filesKept.of(
            owner,
            `${fork.base} ${look.head} ${look.index} ${calls}`,
            changedFiles(owner.path, fork.base),
            fresh,
          )
          return { files, commits: fork.commits }
        }).pipe(Effect.orElseSucceed(() => nothingChanged))

      /** Whether a commit is in a branch's history; failing, so it isn't kept, where git can't tell. */
      const inHistory = (cwd: string, commit: string, tip: string) => {
        const args = ['merge-base', '--is-ancestor', commit, tip]
        return Effect.flatMap(gitOutcome(cwd, ...args), ({ code }) =>
          code === 0 || code === 1 ? Effect.succeed(code === 0) : unclear(cwd, args, code),
        )
      }

      /** The branch a default branch follows on its remote (origin/main), and how many commits the remote doesn't have; none without one. */
      const aheadOf = (root: string, branch: string) =>
        Effect.gen(function* () {
          const followed = yield* gitOutcome(root, 'for-each-ref', '--format=%(upstream:short)', `refs/heads/${branch}`)
          const remote = followed.code === 0 && followed.stdout !== '' ? followed.stdout : null
          if (remote === null) return { remote, ahead: 0 }
          const counted = yield* gitOutcome(root, 'rev-list', '--count', `${remote}..refs/heads/${branch}`)
          return { remote, ahead: counted.code === 0 ? Number(counted.stdout) || 0 : 0 }
        })

      /**
       * Where a task's branch stands on its repository's remote, for pushing
       * it without a connection: the remote it goes to, whether that has the
       * branch, how many commits of it it doesn't have, and the host's page
       * for a new pull request from it. None without a remote. What it has
       * is what it said when last asked at this commit (`askRemotes`); not
       * asked, only what git or Althar's own push noted here, which can miss
       * a push made elsewhere: so then a count above none isn't known.
       */
      const branchRemoteOf = (
        root: string,
        worktree: string,
        branch: string,
        base: string,
        head: string,
        baseCommit: string | null,
        target: ChangeTarget | null,
      ) =>
        Effect.gen(function* () {
          const remote = yield* branchRemoteIn(root, base, target)
          if (remote === null) return null
          const asked = (yield* (yield* Changes).askedAt(worktree, branch)) === head
          const [there = null, pushed = null] = yield* commitsOf(root, [
            `refs/remotes/${remote}/${branch}`,
            ...(asked ? [] : [`${PUSHED}${branch}`]),
          ])
          // Its own commits, since it started, on nothing the remote is known to have: what a default branch merged in
          // brought, the remote has already, and the branch where it pushed it, Althar noted.
          const counted =
            head === there || head === pushed
              ? 0
              : yield* gitOutcome(
                  worktree,
                  'rev-list',
                  '--count',
                  head,
                  '--not',
                  ...(baseCommit === null ? [] : [baseCommit]),
                  `--remotes=${remote}`,
                  ...(pushed === null ? [] : [pushed]),
                ).pipe(Effect.map(({ code, stdout }) => (code === 0 ? Number(stdout) || 0 : null)))
          const ahead = asked || counted === 0 ? counted : null
          // Where the branch goes: the remote's push URL, which can be a fork of the one it fetches from.
          const url = (yield* namedRemotes(root, 'push').pipe(Effect.orElseSucceed(() => []))).find((one) => one.name === remote)?.url
          return {
            name: remote,
            branch,
            pushed: there !== null || pushed !== null,
            ahead,
            // An SSH alias of a known host (github.com-work) opens its page on that host.
            newPullRequest:
              url === undefined ? null : newPullRequestLink(yield* reachedRemote(url, (host) => HOSTED.has(host)), branch, base, HOSTED),
          }
        }).pipe(Effect.orElseSucceed(() => null))

      /**
       * What git says of a task's worktrees, as its screens show it: what it
       * changed, committed or not, and in how many commits, from where it
       * meets its default branch; and its repositories that merge here, for
       * its Merge button: those with no pull request whose branch isn't in
       * their default branch here yet, each with its default branch and its
       * branch's head as it stands. In several repositories, each file is
       * named under its repository's, and the commits are all of theirs.
       * Every worktree is read at the same time, and looked at once. A plain
       * task's worktree with no branch yet has nothing of its own: what its
       * lead writes there is a change once Althar makes its branch.
       */
      const gitOf = (taskId: string, wants: { readonly changed: boolean; readonly here: boolean; readonly fresh?: boolean }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const worktrees = yield* worktreesOf(taskId)
          // The lead's tool calls, how many and how often one started or changed status (toolMoves.ts): how its edits that
          // nobody staged show, once any call starts or ends, however old. Not as a call goes on, which moves its item with every
          // word of its progress and would read git again each time; nor by reading every call's status, thousands in a long one.
          const [counted] = wants.changed
            ? yield* sql<{ threadId: string; count: number }>`
                SELECT t.id AS thread_id, (SELECT count(*) FROM thread_items i WHERE i.thread_id = t.id AND i.kind = 'tool_call') AS count
                FROM threads t WHERE t.task_id = ${taskId} AND t.kind = 'task'`
            : []
          const lead = counted === undefined ? undefined : { calls: `${counted.count}:${toolCallMoves(counted.threadId)}` }
          // A screenshot the lead handed as evidence, left uncommitted, isn't part of what it changed.
          const pictures = wants.changed ? yield* evidencePaths(taskId) : () => false
          const shown = (worktree: string) => (file: ChangedFile) =>
            !(file.uncommitted && file.status === 'added' && pictures(worktree, file.path))
          const each = yield* Effect.forEach(
            worktrees.filter((worktree) => worktree.branched === 1),
            (worktree) =>
              Effect.gen(function* () {
                const owner = { path: worktree.path, taskId: worktree.taskId, projectId: worktree.projectId }
                const inPlace = yield* there(worktree.path)
                // Its folder removed once it finished, what it changed is read in its repository, from the commit kept as it went (ADR-056).
                if (!inPlace && worktree.state === 'cleaned')
                  return { worktree, changed: wants.changed ? yield* removedChanges(worktree) : nothingChanged, here: [], merged: [] }
                const branch = `refs/heads/${worktree.defaultBranch}`
                const [[head = null, base = null, tip = null, started = null], index] = inPlace
                  ? yield* Effect.all(
                      [
                        commitsOf(worktree.path, ['HEAD', worktree.baseRef ?? '', branch, worktree.baseCommit ?? '']),
                        indexStamp(worktree.path),
                      ],
                      { concurrency: 'unbounded' },
                    )
                  : [[], '']
                const merges = wants.here && worktree.opened === 0
                const [changed, merged] = yield* Effect.all(
                  [
                    wants.changed && head !== null && worktree.baseCommit !== null
                      ? changedIn(owner, { head, base, index }, worktree.baseCommit, lead?.calls ?? '', wants.fresh === true)
                      : Effect.succeed(nothingChanged),
                    merges && head !== null && tip !== null && worktree.root !== null
                      ? mergedKept.of(owner, `${head} ${tip}`, inHistory(worktree.root, head, tip)).pipe(Effect.orElseSucceed(() => false))
                      : Effect.succeed(false),
                  ],
                  { concurrency: 'unbounded' },
                )
                // Merged here, once it holds work of its own: whether its default branch is on its remote yet. Past a base still
                // here: one a history rewrite pruned says nothing of what is its own, and an empty branch moved onto the new
                // history would read as merged (DEV-312) until Ship or publishing finds its base again.
                const mergedHere =
                  merges && merged && (worktree.baseCommit === null || (started !== null && head !== started)) && worktree.root !== null
                const remote = mergedHere && worktree.root !== null ? yield* aheadOf(worktree.root, worktree.defaultBranch) : null
                return {
                  worktree,
                  changed,
                  here:
                    merges && !merged
                      ? [
                          {
                            repository: worktree.slug,
                            name: worktree.name,
                            branch: worktree.defaultBranch,
                            head,
                            remote:
                              head === null || worktree.root === null
                                ? null
                                : yield* branchRemoteOf(
                                    worktree.root,
                                    worktree.path,
                                    worktree.branch,
                                    worktree.defaultBranch,
                                    head,
                                    worktree.baseCommit,
                                    worktree.changeTarget,
                                  ),
                          },
                        ]
                      : [],
                  merged:
                    remote === null ? [] : [{ repository: worktree.slug, name: worktree.name, branch: worktree.defaultBranch, ...remote }],
                }
              }),
            { concurrency: 'unbounded' },
          )
          return {
            files: each.flatMap(({ worktree, changed }) =>
              worktrees.length > 1
                ? changed.files.filter(shown(worktree.path)).map((file) => ({
                    ...file,
                    path: `${worktree.slug}/${file.path}`,
                    from: file.from === null ? null : `${worktree.slug}/${file.from}`,
                  }))
                : changed.files.filter(shown(worktree.path)),
            ),
            commits: each.reduce((sum, { changed }) => sum + changed.commits, 0),
            here: each.flatMap(({ here }) => here),
            merged: each.flatMap(({ merged }) => merged),
          }
        })

      /**
       * What a task whose folder was removed changed, read in its repository:
       * from where it met its default branch to the commit kept as its folder
       * went, or its branch; nothing where git can't tell.
       */
      const removedChanges = (worktree: {
        readonly root: string | null
        readonly workspaceId: string
        readonly branch: string
        readonly baseRef: string | null
        readonly baseCommit: string | null
      }) =>
        Effect.gen(function* () {
          if (worktree.root === null || worktree.baseCommit === null) return nothingChanged
          const root = worktree.root
          const [kept = null, branch = null, base = null] = yield* commitsOf(root, [
            `${KEPT}${worktree.workspaceId}`,
            `refs/heads/${worktree.branch}`,
            worktree.baseRef ?? '',
          ])
          const head = kept ?? branch
          if (head === null) return nothingChanged
          const fork = yield* forkOf(root, head, base, worktree.baseCommit)
          return { files: yield* changedBetween(root, fork, head), commits: yield* commitsAhead(root, fork, head) }
        }).pipe(Effect.orElseSucceed(() => nothingChanged))

      /** One file's diff for a task whose folder was removed, read in its repository as `removedChanges` reads its files (ADR-056). */
      const removedDiff = (
        worktree: {
          readonly root: string | null
          readonly workspaceId: string
          readonly branch: string
          readonly baseRef: string | null
          readonly baseCommit: string | null
          readonly state: string
        },
        path: string,
      ) =>
        Effect.gen(function* () {
          if (worktree.state !== 'cleaned' || worktree.root === null || worktree.baseCommit === null)
            return yield* new NotFound({ kind: 'task’s worktree', id: worktree.workspaceId })
          const root = worktree.root
          const [kept = null, branch = null, base = null] = yield* commitsOf(root, [
            `${KEPT}${worktree.workspaceId}`,
            `refs/heads/${worktree.branch}`,
            worktree.baseRef ?? '',
          ])
          const head = kept ?? branch
          if (head === null) return yield* new NotFound({ kind: 'task’s worktree', id: worktree.workspaceId })
          return yield* fileDiff(root, yield* forkOf(root, head, base, worktree.baseCommit), path, head)
        })

      /** How many commits `from` has that none of `not` has; failing, so it isn't kept, where git can't tell. */
      const countOnly = (cwd: string, from: string, not: ReadonlyArray<string>) =>
        Effect.map(git(cwd, 'rev-list', '--count', from, '--not', ...not), Number)

      /**
       * A worktree's head against its pull request: how many commits on it the
       * pull request doesn't have, what is still the person's to push; or,
       * where the branch no longer adds to it, how they parted. The pull
       * request's head is what it was pushed from, else the commit Althar last
       * pushed (`sent`). Where its head isn't under the branch's, but what
       * crediting made it from is, the branch is still on its commits as the
       * lead made them, and counts from there. Otherwise either Althar pushed
       * it and the branch was rewritten since (counted without the default
       * branch's commits, which a rebase brings in), or it came from
       * elsewhere, counted where it is here. A plain push of either would be
       * refused, so neither has anything to push. One look at the commits;
       * what follows from them is kept by them.
       */
      const againstPullRequest = (owner: Owner, pullRequestHead: string | null, sent: string | null, base: string | null) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          // One not known, as an empty revision, is null.
          const [localHead = null, there = null, ours = null, tip = null] = yield* commitsOf(owner.path, [
            'HEAD',
            ...[pullRequestHead, sent, base].map((commit) => commit ?? ''),
          ])
          const none = { localHead, unpushed: 0, diverged: null }
          if (localHead === null) return none
          const from = there ?? ours
          // Its head a commit unknown here, and not what Althar pushed: someone else pushed to it.
          if (pullRequestHead !== null && /^[0-9a-f]{40,64}$/.test(pullRequestHead) && there === null && pullRequestHead !== sent)
            return { localHead, unpushed: 0, diverged: { kind: 'moved' as const, local: 0, onPullRequest: null } }
          if (from === null) return none
          // What crediting made the head from (credit.ts): a push sends the branch's commits made again, and the branch stays on
          // them as the lead made them where it couldn't be moved onto what went, such as mid-merge. A push credits them again.
          const madeFrom = yield* sql<{ original: string }>`
            SELECT original FROM credited_commits WHERE credited = ${from} AND original != credited`.pipe(Effect.orElseSucceed(() => []))
          // Counted up to the head looked at, not HEAD again: the lead may commit in between.
          return yield* unpushedKept
            .of(
              owner,
              `${from} ${ours} ${tip} ${localHead}`,
              Effect.gen(function* () {
                for (const counted of [from, ...madeFrom.map((row) => row.original)])
                  if (yield* inHistory(owner.path, counted, localHead))
                    return { localHead, unpushed: yield* commitsAhead(owner.path, counted, localHead), diverged: null }
                const others = [tip].filter((commit): commit is string => commit !== null)
                return {
                  localHead,
                  unpushed: 0,
                  diverged: {
                    kind: from === ours ? ('rewritten' as const) : ('moved' as const),
                    local: yield* countOnly(owner.path, localHead, [from, ...others]),
                    onPullRequest: yield* countOnly(owner.path, from, [localHead, ...others]),
                  },
                }
              }),
            )
            .pipe(Effect.orElseSucceed(() => none))
        })

      /** One file a task changed, as a diff from its base to its worktree on this device; in several repositories, named under its repository's. */
      const diffOf = (taskId: string, path: string, untouched = false) =>
        Effect.gen(function* () {
          const worktrees = yield* worktreesOf(taskId)
          const slash = path.indexOf('/')
          const named = worktrees.length > 1 ? worktrees.find((worktree) => worktree.slug === path.slice(0, slash)) : worktrees[0]
          const inside = worktrees.length > 1 ? path.slice(slash + 1) : path
          if (named === undefined || named.baseCommit === null) return yield* new NotFound({ kind: 'task’s worktree', id: taskId })
          const diff = !existsSync(named.path)
            ? yield* removedDiff(named, inside)
            : untouched
              ? yield* unchangedFileDiff(named.path, inside)
              : yield* fileDiff(named.path, yield* baseOf(named.path, named.baseRef, named.baseCommit), inside)
          return worktrees.length > 1
            ? {
                ...diff,
                file: {
                  ...diff.file,
                  path: `${named.slug}/${diff.file.path}`,
                  from: diff.file.from === null ? null : `${named.slug}/${diff.file.from}`,
                },
              }
            : diff
        })

      /** What a task's reviews found, placed in its worktrees here as they are now. */
      const findingsOf = (taskId: string, review?: string) =>
        Effect.gen(function* () {
          const worktrees = (yield* worktreesOf(taskId)).filter((worktree) => worktree.baseCommit !== null && existsSync(worktree.path))
          const placed = yield* Effect.forEach(
            worktrees,
            (worktree) =>
              Effect.gen(function* () {
                const base = yield* baseOf(worktree.path, worktree.baseRef, worktree.baseCommit ?? '')
                const changed = yield* changedFiles(worktree.path, base).pipe(Effect.orElseSucceed(() => []))
                return {
                  slug: worktree.slug,
                  path: worktree.path,
                  workspaceId: worktree.workspaceId,
                  changed: new Set(changed.map((file) => file.path)),
                }
              }),
            { concurrency: 'unbounded' },
          )
          return yield* taskFindingsOf(taskId, placed, review)
        })

      /** A task's worktrees here, by their slugs, as its comments name their files. */
      const commentedWorktrees = (taskId: string) =>
        Effect.map(worktreesOf(taskId), (worktrees) =>
          worktrees.filter((worktree) => existsSync(worktree.path)).map((worktree) => ({ slug: worktree.slug, path: worktree.path })),
        )

      const keptComments = (threadId: string, comments: ReadonlyArray<LineComment>) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [thread] = yield* sql<{ taskId: string | null }>`SELECT task_id FROM threads WHERE id = ${threadId}`
          const worktrees = thread?.taskId == null ? [] : yield* commentedWorktrees(thread.taskId)
          return yield* keepLineComments(worktrees, comments)
        })

      /** Where a folder really is, as an agent may write it: its links followed. */
      const realOrNot = (path: string) => {
        try {
          return [realpathSync(path)].filter((real) => real !== path)
        } catch {
          return []
        }
      }

      /**
       * Where a thread's agent works, for the code it names (code.ts): its
       * task's worktrees on this device, as they are; or for the coordinator,
       * each of the project's repositories here at its default branch, as this
       * device last fetched it (the coordinator's own copy is made from it), or
       * as the branch is here when it never was.
       */
      const codeRoots = (threadId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [thread] = yield* sql<{ taskId: string | null; projectId: string; project: string }>`
            SELECT t.task_id, t.project_id, p.slug AS project FROM threads t JOIN projects p ON p.id = t.project_id WHERE t.id = ${threadId}`
          if (thread === undefined) return yield* new NotFound({ kind: 'thread', id: threadId })
          if (thread.taskId !== null) {
            const worktrees = (yield* worktreesOf(thread.taskId)).filter((worktree) => existsSync(worktree.path))
            const roots = yield* Effect.forEach(worktrees, (worktree) =>
              Effect.map(
                worktree.baseCommit === null ? Effect.succeed(null) : baseOf(worktree.path, worktree.baseRef, worktree.baseCommit),
                (base): CodeRoot => ({
                  slug: worktree.slug,
                  name: worktree.name,
                  branch: worktree.branch,
                  path: worktree.path,
                  commit: null,
                  base,
                  within: null,
                  seen: realOrNot(worktree.path),
                  editor: worktree.path,
                }),
              ),
            )
            return { kind: 'task', roots } satisfies CodeRoots
          }
          const bindings = yield* sql<{ slug: string; name: string; base: string | null; within: string | null; repository: string }>`
            SELECT b.slug, b.display_name AS name, b.default_base_ref AS base, b.folder AS within, l.path AS repository
            FROM repository_bindings b
            JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
            WHERE b.project_id = ${thread.projectId} AND b.detached_at IS NULL
            ORDER BY b.created_at, b.rowid`
          const roots = yield* Effect.forEach(bindings, (binding) =>
            Effect.gen(function* () {
              const branch = binding.base ?? 'main'
              const commit = yield* commitOf(binding.repository, `origin/${branch}`).pipe(
                Effect.catch(() => commitOf(binding.repository, branch)),
                Effect.option,
              )
              if (Option.isNone(commit)) return []
              const copy = join(config.worktreeRoot, thread.project, '.coordinator', binding.slug)
              const root: CodeRoot = {
                slug: binding.slug,
                name: binding.name,
                branch,
                path: binding.repository,
                commit: commit.value,
                base: null,
                within: binding.within,
                seen: [copy, ...realOrNot(copy), ...realOrNot(binding.repository)],
                editor: binding.repository,
              }
              return [root]
            }),
          )
          return { kind: 'default', roots: roots.flat() } satisfies CodeRoots
        })

      /** What the names in a thread's messages name, where its agent works; a coordinator's message, from its default branch as it was when said. */
      const codeFound = (
        threadId: string,
        messages: ReadonlyArray<{ readonly itemId?: string | undefined; readonly names: ReadonlyArray<string> }>,
      ) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const place = yield* codeRoots(threadId)
          const ids = [...new Set(messages.flatMap((message) => (message.itemId === undefined ? [] : [message.itemId])))]
          const said =
            place.kind === 'default' && ids.length > 0
              ? new Map(
                  (yield* sql<{ id: string; createdAt: string }>`
                    SELECT id, created_at FROM thread_items WHERE thread_id = ${threadId} AND id IN ${sql.in(ids)}`).map((row) => [
                    row.id,
                    row.createdAt,
                  ]),
                )
              : new Map<string, string>()
          const found = yield* findCode(
            place,
            messages.map((message) => ({
              at: message.itemId === undefined ? null : (said.get(message.itemId) ?? null),
              names: message.names,
            })),
          )
          return {
            place: { kind: place.kind, repositories: place.roots.map(({ slug, name, branch }) => ({ slug, name, branch })) },
            messages: found.map((one) => ({ found: one })),
          }
        })

      /** A task's issue and pull requests, as their external links last saw them, and the connection its issue is read through. */
      const linksOf = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const links = yield* sql<{
            id: string
            kind: string
            product: string
            ref: string
            key: string
            url: string
            snapshot: string
            listening: number
            connectionId: string | null
            partOf: number
          }>`
            SELECT id, kind, product, ref, key, url, snapshot, listening, connection_id, part_of FROM external_links WHERE task_id = ${taskId}
            ORDER BY created_at`
          const issueRows = links.filter((link) => link.kind === 'issue')
          const issueRow = issueRows[0]
          const summaryOf = (issueRow: (typeof links)[number]): IssueSummary | null => {
            const kept = parse(issueRow.snapshot)
            const product = PRODUCTS.find((candidate) => candidate === issueRow.product)
            if (product === undefined) return null
            const status = field(kept, 'status')
            const category = text(status, 'category')
            const priority = field(kept, 'priority')
            return {
              product,
              ref: issueRow.ref,
              key: issueRow.key,
              title: text(kept, 'title') || issueRow.key,
              url: issueRow.url,
              status: {
                name: text(status, 'name') || 'Todo',
                category:
                  category === 'triage' ||
                  category === 'backlog' ||
                  category === 'started' ||
                  category === 'done' ||
                  category === 'cancelled'
                    ? category
                    : 'todo',
              },
              priority:
                priority === null || priority === undefined ? null : { level: text(priority, 'level'), name: text(priority, 'name') },
              container: text(kept, 'container') || null,
            }
          }
          // Each issue it came from, on any trackers, in the order they were tied to it: the first is the one a task always had.
          const issues = issueRows.flatMap((row) => {
            const summary = summaryOf(row)
            return summary === null
              ? []
              : [{ ...summary, ...(row.partOf === 1 ? { partOf: true } : {}), link: row.id, connectionId: row.connectionId }]
          })
          const issue = issueRow === undefined ? null : summaryOf(issueRow)
          // Where the project's rules push its leads' commits on their own, whether those here wait for the person, and why (ADR-072).
          const pushing = links.some((link) => link.kind === 'change') ? yield* Effect.flatMap(Changes, (all) => all.pushing(taskId)) : null
          // How its screenshots stand on each open pull request whose host takes them (ADR-077).
          const screenshots = links.some((link) => link.kind === 'change')
            ? yield* Effect.flatMap(PullRequestScreenshots, (all) => all.onChanges(taskId))
            : new Map<string, ScreenshotsOnChange>()
          const changes = yield* Effect.forEach(
            links.flatMap((link) => {
              const found = link.kind === 'change' ? changeOf(parse(link.snapshot), link.product, link.listening === 1) : null
              return found === null ? [] : [found]
            }),
            // Each knows its repository's folder here, as the record of its push says; an open one, how far that branch is ahead
            // of it: commits the person hasn't pushed yet.
            (found) =>
              Effect.gen(function* () {
                const [binding] = yield* sql<{
                  slug: string
                  workspaceId: string | null
                  name: string | null
                  below: string | null
                  waitsFor: string | null
                }>`
                  SELECT b.slug, c.workspace_id, w.name,
                    (SELECT coalesce(o.name, o.branch) FROM workspaces o WHERE o.id = w.waits_for) AS waits_for,
                    (SELECT json_extract(l.snapshot, '$.words.short') || ' ' || json_extract(l.snapshot, '$.words.prefix') ||
                        json_extract(l.snapshot, '$.number')
                      FROM workspaces o JOIN repository_changes oc ON oc.workspace_id = o.id
                      JOIN external_links l ON l.url = oc.pull_request_url AND l.kind = 'change' AND l.task_id = w.task_id
                      -- Its change below in the same repository, as Merge finds it: a branch of that name elsewhere isn't.
                      WHERE o.task_id = w.task_id AND o.binding_id = w.binding_id AND o.branch = w.toward AND o.id <> w.id
                        AND json_extract(l.snapshot, '$.state') = 'open'
                      ORDER BY l.created_at DESC LIMIT 1) AS below
                  FROM repository_changes c JOIN repository_bindings b ON b.id = c.binding_id
                  LEFT JOIN workspaces w ON w.id = c.workspace_id
                  WHERE c.pull_request_url = ${found.url} ORDER BY c.updated_at DESC LIMIT 1`
                return {
                  ...found,
                  slug: binding?.slug ?? null,
                  // The change it belongs to: everything hangs on the change, never on a folder.
                  ...(binding?.workspaceId == null
                    ? {}
                    : {
                        change: {
                          id: binding.workspaceId,
                          name: binding.name,
                          ...(binding.below === null || found.state !== 'open' ? {} : { below: binding.below }),
                          ...(binding.waitsFor === null || found.state !== 'open' ? {} : { waitsFor: binding.waitsFor }),
                        },
                      }),
                }
              }).pipe(
                Effect.flatMap((change) =>
                  change.state !== 'open'
                    ? Effect.succeed(change)
                    : Effect.gen(function* () {
                        // Its repository's worktree, as the record of the push says; the task's first, where it doesn't.
                        const [here] = yield* sql<{
                          path: string
                          taskId: string
                          projectId: string
                          headCommit: string | null
                          base: string | null
                        }>`
                      SELECT w.path, w.task_id, w.project_id, (SELECT c.head_commit FROM repository_changes c WHERE c.pull_request_url = ${change.url}
                          ORDER BY c.updated_at DESC LIMIT 1) AS head_commit, coalesce(w.toward, b.default_base_ref, w.base_ref) AS base
                      FROM workspaces w JOIN repository_bindings b ON b.id = w.binding_id
                      WHERE w.task_id = ${taskId} AND w.device_id = ${instance.deviceId} AND w.state = 'ready'
                      ORDER BY w.id = (SELECT c.workspace_id FROM repository_changes c WHERE c.pull_request_url = ${change.url} LIMIT 1) DESC,
                        b.created_at, b.rowid
                      LIMIT 1`
                        const held = pushing?.get(change.url)
                        const pictures = screenshots.get(change.url)
                        const green = yield* whenGreenOf(change.url)
                        const shown = {
                          ...change,
                          ...(held === undefined ? {} : { pushing: held }),
                          ...(pictures === undefined ? {} : { screenshots: pictures }),
                          ...(green === undefined ? {} : { whenGreen: green }),
                        }
                        if (here === undefined || !(yield* there(here.path))) return withPushed(shown)
                        return withPushed({ ...shown, ...(yield* againstPullRequest(here, change.head, here.headCommit, here.base)) })
                      }),
                ),
              ),
            { concurrency: 'unbounded' },
          )
          return {
            issue,
            issueConnection: issueRow?.connectionId ?? null,
            // It does only part of its issue: its merge comments rather than closing it.
            ...(issueRow?.partOf === 1 ? { issuePartOf: true } : {}),
            fromIssues: issues,
            changes,
          }
        })

      /** A task's pull requests as its card reads them, and the repositories it merged here: what the coordinator is told of them. */
      const pullRequestsOf = (taskId: string): Effect.Effect<PullRequestFacts, SqlError.SqlError, Store> =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [task] = yield* sql<{ projectId: string }>`SELECT project_id FROM tasks WHERE id = ${taskId}`
          if (task === undefined) return { changes: [], merged: [], unmerged: 0 }
          const [links, said, host, seen] = yield* Effect.all(
            [
              linksOf(taskId),
              gitOf(taskId, { changed: false, here: true }),
              Effect.flatMap(Changes, (changes) => changes.hostsFor(task.projectId, taskId)),
              sql<{
                url: string
                updatedAt: string
              }>`SELECT url, updated_at FROM external_links WHERE task_id = ${taskId} AND kind = 'change'`,
            ],
            { concurrency: 'unbounded' },
          )
          const known = host.flatMap((one) => (one === null ? [] : [one]))
          // Each pull request's own host: the one whose address it is at, else the only one of its product; none where that can't be told.
          const hostOfChange = (change: ChangeSummary) => {
            const there = known.find((one) => change.url.startsWith(one.webUrl.replace(/\/$/, '') + '/'))
            if (there !== undefined) return there
            const same = known.filter((one) => one.product === change.product)
            return same.length === 1 ? same[0] : undefined
          }
          return {
            changes: links.changes.map((change) => {
              const one = hostOfChange(change)
              return {
                change,
                seenAt: seen.find((link) => link.url === change.url)?.updatedAt ?? null,
                host: one === undefined ? null : { name: one.name, connected: one.connected },
              }
            }),
            merged: said.merged.map(({ name, branch, remote, ahead }) => ({ name, branch, remote, ahead })),
            unmerged: said.here.length,
            // Commits after its last pull request merged or closed, in none yet (ADR-034).
            unshipped:
              links.changes.length === 0
                ? 0
                : (yield* Effect.flatMap(Changes, (changes) => changes.unshipped(taskId, { kept: true })).pipe(
                    Effect.orElseSucceed(() => []),
                  )).reduce((sum, one) => sum + one.commits.length, 0),
            // A Ship under way: what waits for it goes up as it ends.
            shipping:
              (yield* sql<{ one: number }>`
                SELECT 1 AS one FROM runs WHERE task_id = ${taskId} AND state IN ('running', 'suspended')
                  AND json_extract(parameters, '$.ships') IS NOT NULL LIMIT 1`).length > 0,
          }
        })

      /**
       * A task's card in the coordinator's thread: where it stands, worked out
       * from its plan, its run, the calls waiting and the agents working.
       */
      /** A task's card, as its item in the coordinator's thread shows it. */
      /**
       * What waits on a task's branch for Ship (a task is a conversation plus parts, "A tweak waits for Ship"): since its first
       * hold, and how many commits, those ahead of its open pull requests and those in none yet. The latter are already known
       * when it has a pull request history. Read them for a branch with no pull request only if it has a hold.
       */
      // What waits for Ship (`held`, commits counted from git), and whether it is held at all (`waits`, its phase): a read
      // without worktree details counts no commits, but a hold still has it wait, kept or ready, never read stopped.
      const heldOf = (taskId: string, after: number | undefined) =>
        Effect.gen(function* () {
          const changes = yield* Changes
          const [first] = yield* changes.holds(taskId).pipe(Effect.orElseSucceed(() => []))
          if (first === undefined) return { held: undefined, waits: false }
          if (!(yield* WorktreeDetails)) return { held: undefined, waits: true }
          const open = yield* changes.aheadOfOpen(taskId).pipe(Effect.orElseSucceed(() => []))
          const unpublished =
            after ??
            (yield* changes.unshipped(taskId, { kept: true }).pipe(Effect.orElseSucceed(() => []))).reduce(
              (sum, one) => sum + one.commits.length,
              0,
            )
          const commits = open.reduce((sum, one) => sum + one.count, unpublished)
          // Held with nothing left to send, as where the person pushed it by hand, it waits on nothing: Ship lets go of it.
          return commits === 0 ? { held: undefined, waits: false } : { held: { since: first.heldAt, commits }, waits: true }
        })

      const cardOf = (row: ItemRow) =>
        Effect.map(keptCard(text(parse(row.content), 'taskId')), (content): ThreadItem | undefined =>
          content === undefined
            ? undefined
            : { id: row.id, sequence: row.sequence, agentId: null, createdAt: row.createdAt, kind: 'task', content },
        )

      /** The machine-wide places from the same count that admits work. */
      const readWorkPlaces = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const sessions = yield* Sessions
        const now = yield* (yield* Busy).now
        const ids = new Set(now.holders.map((holder) => holder.taskId))
        const tasks =
          ids.size === 0 ? [] : yield* sql<{ id: string; title: string }>`SELECT id, title FROM tasks WHERE id IN ${sql.in([...ids])}`
        const titles = new Map(tasks.map((task) => [task.id, task.title]))
        return {
          ...now,
          away: now.holders.map((holder) => holder.workerId),
          holders: yield* Effect.forEach(now.holders, (holder) =>
            Effect.gen(function* () {
              const live = holder.threadId !== null ? yield* sessions.running(holder.threadId) : Option.none()
              return {
                taskId: holder.taskId,
                title: titles.get(holder.taskId) ?? '',
                threadId: holder.threadId,
                kept: holder.kept,
                role:
                  holder.helper !== undefined ? ('helper' as const) : holder.review === true ? ('reviewer' as const) : ('lead' as const),
                reason: holder.reason,
                ...(Option.isSome(live) ? { agentId: live.value.agentId } : {}),
                running: holder.kept && Option.isSome(live) ? live.value.background.filter((left) => left.ended === null) : [],
              }
            }),
          ),
        }
      })

      // Cards on the same read see the same holders even if an agent starts while the board is being assembled.
      const workPlaces = Effect.gen(function* () {
        const read = yield* ReadAt
        if (read === null) return yield* readWorkPlaces
        if (read.places !== undefined) return yield* Deferred.await(read.places)
        const places = Deferred.makeUnsafe<PlacesRead, SqlError.SqlError>()
        read.places = places
        return yield* readWorkPlaces.pipe(Effect.onExit((exit) => Deferred.done(places, exit)))
      })

      /** A worker as the window names it: as the person added it, else by its system and the end of its id. */
      const workerNamed = (workerId: string) => {
        const worker = config.workers?.enrolled?.()?.find((one) => one.workerId === workerId)
        return workerName({
          workerId,
          ...(worker?.name === undefined ? {} : { name: worker.name }),
          ...(worker?.capacity === undefined ? {} : { capacity: worker.capacity }),
        })
      }

      /**
       * What a task with work waiting says it waits for. None while one of its own agents is starting or in a turn: the task is at
       * work, and what else of it waits (a helper, say) goes on beside that. Else the count and holders are every agent at
       * work here, those on workers left out, as the load peek counts them. Held back for now, it says why. Waiting for the
       * home's worker its plan placed it on, what holds it is the tasks at work there, against that worker's own number, by
       * the worker's name.
       */
      const queuedNow = (taskId: string) =>
        Effect.gen(function* () {
          const busy = yield* Busy
          const { away, ...now } = yield* workPlaces
          if (now.holders.some((holder) => holder.taskId === taskId && holder.reason !== 'background')) return null
          const held = (yield* busy.held).get(taskId)
          const worker = (yield* busy.waitsForWorker).get(taskId)
          const holders = now.holders.filter((_, i) => away[i] === worker)
          // Waiting for its worker, it waits for as many tasks at work there as the worker's own number.
          if (worker !== undefined) {
            const load = (yield* busy.workers).get(worker)
            return {
              ...now,
              busy: load?.running.length ?? new Set(holders.map((holder) => holder.taskId)).size,
              atOnce: load?.atOnce.count ?? 1,
              holders,
              worker: workerNamed(worker),
            } satisfies Queued
          }
          return { ...now, busy: holders.length, holders, ...(held === undefined ? {} : { held }) } satisfies Queued
        })

      /** A project's line, read once in a read: the cards that read it at once share it. */
      const lineIn = (projectId: string) =>
        Effect.gen(function* () {
          const busy = yield* Busy
          const read = yield* LinesRead
          if (read === null) return yield* busy.line(projectId)
          const known = read.get(projectId)
          if (known !== undefined) return yield* Deferred.await(known)
          const line = Deferred.makeUnsafe<Line>()
          read.set(projectId, line)
          return yield* busy.line(projectId).pipe(Effect.onExit((exit) => Deferred.done(line, exit)))
        })

      /**
       * A waiting task's place in its project's Up next (ADR-065), in the order it gets one (1 first): its tasks under way,
       * none of whose agents is at work, which continue, and its line, the tasks no agent has worked on yet, in one order;
       * whether it continues, whether it stands behind another, and whether the person put them in an order of their own.
       * Null where it is in neither: an agent of its is at work.
       */
      const placeOf = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [task] = yield* sql<{ projectId: string }>`SELECT project_id FROM tasks WHERE id = ${taskId}`
          if (task === undefined) return null
          const line = yield* lineIn(task.projectId)
          const at = line.order.indexOf(taskId)
          if (at < 0) return null
          return { place: at + 1, continues: !line.tasks.includes(taskId), behind: at > 0, reordered: line.reordered }
        })

      /*
       * A settled task's kind, by the task, with when it settled: it is read
       * from git once, not each time its card is. One entry a task, for the
       * tasks whose cards were read last: settling again replaces it, and
       * one long unread is read from git again.
       */
      const settledKinds = new Map<string, { readonly as: string; readonly kind: TaskCard['kind'] }>()

      /** How long a task is between agents, or its lead's commits on their way up, before it is the person's (`betweenAgents`). */
      const betweenMs = config.betweenAgents === undefined ? BETWEEN_AGENTS_MS : Duration.toMillis(config.betweenAgents)

      /**
       * Whether Althar no longer sees the checks on a task's pull request's head through: they have run longer than it waits for
       * them, or it gave up on them so, or its host won't show them (ADR-041), when what it last read of them never changes.
       */
      const ranTooLong = (taskId: string, head: string | null) =>
        Effect.gen(function* () {
          if (head === null) return false
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<{ since: string | null; stuck: number }>`
            SELECT
              (SELECT min(o.observed_at) FROM observations o JOIN external_links l ON l.id = o.subject_id
                WHERE o.subject_type = 'external_link' AND l.task_id = ${taskId} AND l.kind = 'change' AND o.kind = 'checks_running'
                AND json_extract(o.payload, '$.id') = ${`running:${head}`}) AS since,
              EXISTS (SELECT 1 FROM observations o JOIN external_links l ON l.id = o.subject_id
                WHERE o.subject_type = 'external_link' AND l.task_id = ${taskId} AND l.kind = 'change'
                AND json_extract(o.payload, '$.id') IN (${`stuck:${head}`}, ${`unreadable:${head}`})
                AND o.kind IN ('checks_stuck', 'checks_unreadable')) AS stuck`
          if (row === undefined) return false
          const limit = Duration.toMillis(config.checksStuck ?? STUCK_AFTER)
          return row.stuck === 1 || (row.since !== null && (yield* nowFor(row.since, limit)) - Date.parse(row.since) >= limit)
        })
      const SETTLED_KEPT = 1_000

      /** Whether a task has made something on its branch: commits, or changes not committed yet, its evidence aside. */
      const madeOf = (taskId: string) =>
        Effect.map(gitOf(taskId, { changed: true, here: false }), (said) => said.commits > 0 || said.files.length > 0).pipe(
          Effect.orElseSucceed(() => false),
        )

      /**
       * What a plain task's lead handed back: the pictures in its latest
       * report's evidence, and the files it named in what it said since its
       * latest run began (since it began, without one).
       */
      const handedFor = (threadId: string, report: string | null, since: string | null) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const said = yield* sql<{ content: string }>`
            SELECT content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'agent_message'
              AND created_at >= ${since ?? ''} AND json_array_length(json_extract(content, '$.files')) > 0
            ORDER BY sequence`
          return handedOf(
            parse(report),
            said.map((message) => parse(message.content)),
          )
        })

      /** A task's card as one waiting for it reads it, or none where it can't be read: how it stands, nothing of what it waits for. */
      const shallowCard = (taskId: string): Effect.Effect<TaskCard | undefined, never, Store> =>
        standingFor(taskId, undefined, true).pipe(
          Effect.map((standing) => standing?.card),
          Effect.orElseSucceed(() => undefined),
        )
      /** The tasks it waits for, in the order named, each with how it stands: its card's `waitsFor`, absent where none. */
      const blockersFor = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const rows = yield* sql<{ taskId: string; slug: string; title: string; threadId: string; state: string }>`
            SELECT b.id AS task_id, b.slug, b.title, t.id AS thread_id,
              CASE WHEN w.cleared_at IS NULL THEN b.state ELSE 'done' END AS state FROM task_waits w
            JOIN tasks b ON b.id = w.on_task_id JOIN threads t ON t.task_id = b.id AND t.kind = 'task'
            WHERE w.task_id = ${taskId} ORDER BY w.created_at, w.rowid`
          if (rows.length === 0) return {}
          const waitsFor = yield* Effect.forEach(rows, ({ state, ...blocker }) =>
            Effect.gen(function* () {
              if (state === 'done') return { ...blocker, stands: 'merged' as const }
              if (state === 'abandoned') return { ...blocker, stands: 'abandoned' as const }
              const card = yield* shallowCard(blocker.taskId)
              return { ...blocker, stands: card === undefined ? ('planned' as const) : blockerStands(card) }
            }),
          )
          return { waitsFor }
        })
      /** The open tasks that wait for it, before they start: its card's `waitedBy`, absent where none. */
      const waitersOf = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const waitedBy = yield* sql<{ taskId: string; slug: string; title: string; threadId: string }>`
            SELECT k.id AS task_id, k.slug, k.title, t.id AS thread_id FROM task_waits w
            JOIN tasks k ON k.id = w.task_id JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            WHERE w.on_task_id = ${taskId} AND w.cleared_at IS NULL AND k.state IN ('draft', 'open') AND ${sql.unsafe(unstartedIn('k'))}
            ORDER BY w.created_at, w.rowid`
          return waitedBy.length === 0 ? {} : { waitedBy }
        })
      /**
       * Where a task stands, read from it, its plan, its run and its sessions: what its card and its header show, with its
       * project. Its links, where they are read already.
       */
      const standingFor = (
        taskId: string,
        links?: {
          readonly issue: IssueSummary | null
          readonly issueConnection: string | null
          readonly fromIssues: ReadonlyArray<IssueSummary & { readonly link: string; readonly connectionId: string | null }>
          readonly changes: ReadonlyArray<ChangeSummary>
        },
        /** Read only for how it stands, as a task waiting for it says: without what it waits for in turn. */
        shallow = false,
      ) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const sessions = yield* Sessions
          const worktreeDetails = yield* WorktreeDetails
          // Commits after its last pull request merged or closed, in none yet: something for the person to ship (ADR-034). Read
          // from git before the store, so a round of work that opens meanwhile shows as it is, not a settled task with its commit.
          // By repository: one whose pull request is still open takes pushes instead.
          const [shipping] = yield* sql<{ state: string; changes: number }>`
            SELECT k.state, (SELECT count(*) FROM external_links l WHERE l.task_id = k.id AND l.kind = 'change') AS changes
            FROM tasks k WHERE k.id = ${taskId}`
          const after =
            worktreeDetails && shipping !== undefined && shipping.changes > 0 && shipping.state !== 'abandoned'
              ? yield* (yield* Changes).unshipped(taskId, { kept: true }).pipe(Effect.orElseSucceed(() => []))
              : []
          const [task] = yield* sql<{
            projectId: string
            threadId: string
            title: string
            slug: string
            state: string
            settledAt: string | null
            keptAt: string | null
            createdAt: string
            branch: string | null
            planId: string | null
            planState: string | null
            parameters: string | null
            startsAt: string | null
            proposedAt: string | null
            runState: string | null
            runAt: string | null
            attemptAt: string | null
            step: string | null
            shipAt: string | null
            waiting: number
            issueDrafts: number
            issueChanges: number
            review: string | null
            lead: string | null
            leadModel: string | null
            leadEffort: string | null
            firstSession: string | null
            lastEnded: string | null
            turns: number
            settingUp: number | null
            starting: number
            held: string | null
            heldFor: string | null
            roundWaits: number
            answersWait: number
            turnWaits: number
            runPlan: string | null
            local: number
            shelf: string | null
            artifactChat: number
            artifactCanvasId: string | null
            toward: string | null
            parentId: string | null
            parentSlug: string | null
            parentTitle: string | null
            parentThread: string | null
          }>`
            SELECT k.project_id, t.id AS thread_id, k.title, k.slug, k.state, k.settled_at, k.kept_at, k.created_at,
              ${sql.unsafe(SHOWN_BRANCH)},
              p.id AS plan_id, p.state AS plan_state, p.parameters, p.starts_at, p.proposed_at,
              r.state AS run_state, r.created_at AS run_at, r.plan_id AS run_plan,
              -- Its latest attempt: carried on after a stop, the run is timed from there, not across the time it stood still.
              (SELECT max(started_at) FROM run_attempts WHERE run_id = r.id) AS attempt_at,
              (SELECT n.node_key FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
                WHERE e.run_id = r.id AND a.state IN ('admitted', 'running', 'held') ORDER BY a.admitted_at DESC LIMIT 1) AS step,
              -- Its Ship's stop past its push, kept on its run as it gets there.
              CASE WHEN r.state = 'running' THEN json_extract(r.parameters, '$.ships.at') END AS ship_at,
              -- A step held until an agent's usage limit resets, or until a place among the agents at work here frees.
              (SELECT a.output FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
                WHERE e.run_id = r.id AND a.state = 'held' ORDER BY a.admitted_at DESC LIMIT 1) AS held,
              (SELECT a.hold_reason FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
                WHERE e.run_id = r.id AND a.state = 'held' ORDER BY a.admitted_at DESC LIMIT 1) AS held_for,
              -- A conflict, or the checks on one, its lead is to be asked about once it has a place.
              (SELECT count(*) FROM conflict_resolutions c WHERE c.task_id = k.id AND c.state = 'resolving' AND c.waiting IS NOT NULL)
                AS round_waits,
              -- An answer kept until its agent has a place to carry on.
              (SELECT count(*) FROM attention_requests x WHERE x.task_id = k.id AND x.kind = 'question' AND x.state = 'answered'
                AND json_extract(x.payload, '$.waitsForPlace') IS NOT NULL) AS answers_wait,
              -- A turn of its lead or reviewer that waits for a place.
              (SELECT count(*) FROM threads h WHERE h.task_id = k.id AND h.waits_for_place IS NOT NULL) AS turn_waits,
              -- Whether it works Local, in its repositories' own checkouts here (ADR-091).
              (SELECT count(*) FROM workspaces lw WHERE lw.task_id = k.id AND lw.device_id = ${instance.deviceId} AND lw.kind = 'checkout')
                AS local,
              k.shelf, k.artifact_chat, k.artifact_canvas_id,
              -- The branch its work goes into, where it isn't the default (ADR-093): its first repository's that says one.
              (SELECT tw.toward FROM workspaces tw JOIN repository_bindings tb ON tb.id = tw.binding_id
                WHERE tw.task_id = k.id AND tw.device_id = ${instance.deviceId} AND tw.toward IS NOT NULL
                ORDER BY tb.created_at, tb.rowid LIMIT 1) AS toward,
              -- The task a lead started it from, where one did (ADR-097): its card says "started by" it.
              k.parent_task_id AS parent_id,
              (SELECT pk.slug FROM tasks pk WHERE pk.id = k.parent_task_id) AS parent_slug,
              (SELECT pk.title FROM tasks pk WHERE pk.id = k.parent_task_id) AS parent_title,
              (SELECT pt.id FROM threads pt WHERE pt.task_id = k.parent_task_id AND pt.kind = 'task') AS parent_thread,
              (SELECT count(*) FROM attention_requests x WHERE x.task_id = k.id AND x.state = 'open') + ${sql.unsafe(issueCardsWaiting('k'))} AS waiting,
              ${sql.unsafe(issueDraftsWaiting('k'))} AS issue_drafts,
              ${sql.unsafe(issueChangesWaiting('k'))} AS issue_changes,
              (SELECT s.id FROM threads s WHERE s.task_id = k.id AND s.kind = 'step' AND s.node_key = 'review' LIMIT 1) AS review,
              (SELECT agent_id FROM provider_sessions WHERE thread_id = t.id ORDER BY started_at DESC LIMIT 1) AS lead,
              (SELECT model FROM provider_sessions WHERE thread_id = t.id ORDER BY started_at DESC LIMIT 1) AS lead_model,
              (SELECT effort FROM provider_sessions WHERE thread_id = t.id ORDER BY started_at DESC LIMIT 1) AS lead_effort,
              (SELECT min(started_at) FROM provider_sessions WHERE thread_id = t.id) AS first_session,
              -- When its last agent went: for a moment after, with nothing that says why, the next is on its way (DEV-173).
              (SELECT max(s.ended_at) FROM provider_sessions s JOIN threads h ON h.id = s.thread_id WHERE h.task_id = k.id)
                AS last_ended,
              -- Whether its lead has had a turn yet: before its first, no agent has worked on it.
              (SELECT count(*) FROM turn_deliveries d WHERE d.thread_id = t.id) AS turns,
              -- Its folder being set up (Setups.ts): whether by the setup kept for its repository (1), else the install its
              -- lockfile names (0); null for none under way.
              (SELECT json_extract(i.content, '$.kept') FROM thread_items i WHERE i.thread_id = t.id AND i.kind = 'setup'
                AND json_extract(i.content, '$.ended') IS NULL ORDER BY i.sequence DESC LIMIT 1) AS setting_up,
              -- A step admitted and not yet running, or a session still starting: its agent is on its way.
              (SELECT count(*) FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
                WHERE e.run_id = r.id AND a.state = 'admitted')
              + (SELECT count(*) FROM provider_sessions s JOIN threads h ON h.id = s.thread_id
                WHERE h.task_id = k.id AND s.state = 'starting') AS starting
            FROM tasks k
            JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            LEFT JOIN workspaces w ON w.id = (SELECT f.id FROM workspaces f JOIN repository_bindings fb ON fb.id = f.binding_id WHERE f.task_id = k.id AND f.device_id = ${instance.deviceId} ORDER BY fb.created_at, fb.rowid LIMIT 1)
            -- Its plan; discarded before it began, the one it was discarded with, which discarding declined: its card keeps it.
            LEFT JOIN task_plans p ON p.id = (
              SELECT id FROM task_plans
              WHERE task_id = k.id AND (state IN ('proposed', 'accepted') OR (k.state = 'abandoned' AND state = 'declined'))
              ORDER BY state IN ('proposed', 'accepted') DESC, proposed_at DESC LIMIT 1)
            LEFT JOIN runs r ON r.id = (SELECT id FROM runs WHERE task_id = k.id ORDER BY created_at DESC LIMIT 1)
            WHERE k.id = ${taskId}`
          if (task === undefined) return undefined
          // The coordinator's turn that made it, where one covers its making: still open, or over. A draft's plan comes in
          // that turn, and once it is over without one the draft is the person's. Only the coordinator drafts: a lead's turn
          // on another task, open or over, says nothing of this draft's plan. Read by thread and time, so each uses an index.
          const [madeIn] = yield* sql<{ madeInTurn: number; madeInOpenTurn: number }>`
            SELECT
              EXISTS (SELECT 1 FROM turn_deliveries d
                WHERE d.thread_id = h.id AND d.requested_at <= ${task.createdAt}
                  AND coalesce(d.ended_at, '9999') >= ${task.createdAt}) AS madeInTurn,
              EXISTS (SELECT 1 FROM turn_deliveries d
                WHERE d.thread_id = h.id AND d.requested_at <= ${task.createdAt} AND d.ended_at IS NULL) AS madeInOpenTurn
            FROM threads h WHERE h.project_id = ${task.projectId} AND h.kind = 'coordinator' LIMIT 1`
          const madeInTurn = madeIn?.madeInTurn ?? 0
          const madeInOpenTurn = madeIn?.madeInOpenTurn ?? 0
          const [latest] = yield* sql<{ content: string; sequence: number }>`
            SELECT content, sequence FROM thread_items WHERE thread_id = ${task.threadId} AND kind = 'step_result'
              AND json_extract(content, '$.step') IN ('implement', 'settle') ORDER BY sequence DESC LIMIT 1`
          // A conflict round: its lead is at work on it, though between turns, or it is the person's now.
          const round = yield* (yield* Changes).conflictStanding(taskId)
          // A change in Althar's hands is under way while its checks run, and while its lead fixes them (ADR-040).
          const hands =
            task.runState === 'succeeded' ? yield* (yield* Changes).inHands(taskId).pipe(Effect.orElseSucceed(() => null)) : null
          const seeing = hands !== null && !hands.given
          // Checks that failed, whoever has looked, are its lead's to see through: under way while the checks on its fix run, and
          // why they are the person's where they are (ADR-070).
          const fixing = task.state === 'open' ? yield* (yield* Changes).fixing(taskId).pipe(Effect.orElseSucceed(() => null)) : null
          const checksRun = (seeing && hands.running) || fixing?.running === true
          const resolving = round?.state === 'resolving' ? round : undefined
          // Waiting on the checks of the merge a round pushed: under way, the lead asked again should they fail.
          const roundChecks = round?.state === 'checking'
          // Conflicting, and about to go to its lead as Althar next looks at it: on its way back to work, not the person's.
          const due = round?.state === 'due'
          const lead = yield* sessions.running(task.threadId)
          const reviewer = task.review === null ? Option.none() : yield* sessions.running(task.review)
          const working = task.starting > 0 || Option.isSome(lead) || Option.isSome(reviewer)
          // An agent mid-turn: work under way, whatever the run that came before it said.
          const busy =
            task.starting > 0 ||
            Option.exists(lead, (session) => session.turnRunning) ||
            Option.exists(reviewer, (session) => session.turnRunning)
          // What the person asked of its lead, its turn not begun yet: Fix it on a review after a merge, which says so from the
          // moment it is answered until the turn that takes it is over (its folder coming back, its lead starting, are on the
          // way meanwhile); or a message waiting for a lead that holds a session. Under way, as the turn is, so a merged task
          // is never settled, nor stopped, in the moment between the asking and the turn. Words whose latest turn failed, as on a
          // lost connection outside any step, wait for Try again or the person's next message, not for a turn: the turn is over,
          // failed, and says so with its Try again. Unless that failure goes again by itself.
          const [askedOf] = yield* sql<{ fixSince: string | null; told: number; takenSince: string | null }>`
            SELECT
              (SELECT r.updated_at FROM merge_reviews r WHERE r.task_id = ${taskId} AND r.state = 'fixing'
                AND NOT EXISTS (SELECT 1 FROM turn_deliveries d WHERE d.thread_id = ${task.threadId}
                  AND d.ended_at IS NOT NULL AND d.ended_at >= r.updated_at)
                ORDER BY r.updated_at DESC LIMIT 1) AS fix_since,
              EXISTS (SELECT 1 FROM user_inputs i WHERE i.thread_id = ${task.threadId} AND i.state = 'queued'
                AND i.sender_kind IN ('window', 'paired_device')
                AND NOT EXISTS (SELECT 1 FROM turn_deliveries d
                  WHERE d.id = (SELECT di.delivery_id FROM turn_delivery_inputs di JOIN turn_deliveries l ON l.id = di.delivery_id
                    WHERE di.user_input_id = i.id ORDER BY l.requested_at DESC, l.rowid DESC LIMIT 1)
                    AND d.state = 'failed'
                    -- What goes again by itself: a usage limit's reset, a fresh session for a lost one, a refused prompt shortly,
                    -- and a step held for its connection, which carries on once it is back (ADR-060).
                    AND coalesce(d.error_class, '') NOT IN ('usage_limit', 'session_lost', 'turn_in_progress')
                    AND NOT (d.error_class = 'transient' AND EXISTS (SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id
                      JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
                      WHERE a.provider_session_id = d.provider_session_id AND r.state = 'running'
                        AND (a.state IN ('admitted', 'running') OR (a.state = 'held' AND a.hold_reason = 'agent_unavailable')))))) AS told,
              (SELECT d.requested_at FROM turn_deliveries d WHERE d.thread_id = ${task.threadId} AND d.origin = 'person'
                AND d.state IN ('pending', 'delivered') AND d.ended_at IS NULL
                ORDER BY d.requested_at DESC LIMIT 1) AS taken_since
            FROM tasks t WHERE t.id = ${taskId}`
          const asked =
            !busy &&
            task.state !== 'abandoned' &&
            ((askedOf?.fixSince != null && stillAsked(askedOf.fixSince, yield* nowFor(askedOf.fixSince, ASKED_MS), ASKED_MS)) ||
              // The turn taking it is claimed, then its input delivered, and only after that is the session busy: none of those
              // moments leaves the task settled.
              ((askedOf?.told === 1 ||
                (askedOf?.takenSince != null && stillAsked(askedOf.takenSince, yield* nowFor(askedOf.takenSince, ASKED_MS), ASKED_MS))) &&
                Option.isSome(lead)))
          // A turn of its lead or reviewer, outside any step, waits for its account's usage limit to reset (Sessions.ts): held for
          // the limit, as a step would be, never waiting for a place, however many agents are at work.
          const usageOut = busy
            ? undefined
            : [lead, reviewer].flatMap((session) =>
                Option.isSome(session) && session.value.usageOut !== undefined ? [session.value.usageOut] : [],
              )[0]
          const usageWaits: HeldForLimit | null =
            usageOut === undefined ? null : { agentId: usageOut.agentId, accountId: usageOut.accountId, until: usageOut.until }
          // Waiting for a place among the agents at work on this machine: under way, and it starts on its own.
          const queued = task.heldFor === 'machine_busy' || task.roundWaits > 0 || task.answersWait > 0 || task.turnWaits > 0
          // Waiting so with none of its agents at work, it is up next (ADR-065): under way, it continues first; before any agent
          // has worked on it, whatever its kind, it is in its project's line. Where it stands there, and who holds the places,
          // move with the other tasks and the agents at work, which no change of its says: a card that waits so isn't kept.
          if (queued && task.state !== 'abandoned') yield* noteUnsure('its turn')
          const line = queued && task.state !== 'abandoned' ? yield* placeOf(taskId) : null
          // Local, its first step held for its checkout: what it waits for, where it isn't the person's answer (ADR-091).
          const waitsForCheckout = task.heldFor === 'checkout' ? checkoutWaitOf(task.held) : null
          const externalWait = task.heldFor === 'external' ? externalWaitOf(task.held) : undefined
          // Held for a usage limit or the connection, or for its checkout, none of its agents in a turn, it goes on by itself:
          // up next too.
          const paused =
            !queued &&
            !busy &&
            (task.heldFor === 'usage_limit' || task.heldFor === 'agent_unavailable' || waitsForCheckout !== null || usageWaits !== null)
          const unshipped =
            after.length === 0
              ? null
              : {
                  commits: after.reduce((sum, one) => sum + one.commits.length, 0),
                  add: after.reduce((sum, one) => sum + one.add, 0),
                  del: after.reduce((sum, one) => sum + one.del, 0),
                }
          // Held for Ship (a task is a conversation plus parts, "A tweak waits for Ship"): what the person's turns with its lead
          // committed after its plan waits on its branch, on its open pull requests or after the last, and only Ship sends it up.
          const { held, waits: heldWaits } = yield* heldOf(taskId, shipping?.changes === 0 ? undefined : (unshipped?.commits ?? 0))
          // A reply the person hasn't seen (a task is a conversation plus parts): its lead answered a turn their words began after
          // its plan, since they last had the task open. It waits in Needs you until they open it, settled or not.
          const replied = yield* repliedAt(taskId)
          // Its review after a merge (a task is a conversation plus parts): under way beside its other work, or what it found,
          // which brings it back to Needs you, settled or not, until the person says Fix it or Leave it.
          const afterMerge = yield* afterMergeOf(taskId)
          // How many changes it holds: its own worktrees, each a change's, those whose folder went included.
          const [counted] = yield* sql<{ n: number }>`
            SELECT count(*) AS n FROM workspaces WHERE task_id = ${taskId} AND access = 'write' AND reviewing IS NULL
              AND state NOT IN ('failed', 'preparing')`
          const changeCount = counted?.n ?? 0
          // Someone else's pull request it reviews (DEV-96); and whether a draft of its review waits for the person.
          const reviewing = yield* reviewBriefOf(taskId)
          const [draftWaits] =
            reviewing === null
              ? []
              : yield* sql<{ id: string }>`
                  SELECT id FROM review_drafts WHERE task_id = ${taskId} AND state IN ('pending', 'failed', 'uncertain') LIMIT 1`
          // Its lead's last turn was cut short (the person interrupted it, or declined a call) and nothing took it up again: the
          // session stays attached, but no agent is on it, so it is stopped, not under way.
          const [lastTurn] =
            busy || queued || Option.isNone(lead)
              ? []
              : yield* sql<{ state: string }>`
                  SELECT state FROM turn_deliveries WHERE thread_id = ${task.threadId} ORDER BY requested_at DESC, rowid DESC LIMIT 1`
          const cutShort = lastTurn?.state === 'interrupted' && task.held === null
          // Before its lead's first turn no agent has worked on it: its folder still being set up, or its plan started, it is
          // under way, its lead on its way, never stopped. Its first turn waits for the setup.
          const settingUp = task.turns === 0 && task.settingUp !== null
          const unstarted = task.turns === 0 && (task.planState === 'accepted' || task.runState === 'running')
          const { issue, issueConnection, fromIssues: issues, changes } = links ?? (yield* linksOf(taskId))
          // The first still open, for the person to act on: one merged while another isn't leaves the other. Else its latest.
          const shown = changes.find((candidate) => candidate.state === 'open') ?? changes.at(-1) ?? null
          // A chat's latest exchange, as Scratch lists it: who said it, when, and its first line.
          const [lastSaid] =
            task.shelf === 'scratch'
              ? yield* sql<{ kind: string; text: string | null; createdAt: string }>`
                  SELECT kind, json_extract(content, '$.text') AS text, created_at FROM thread_items
                  WHERE thread_id = ${task.threadId} AND kind IN ('agent_message', 'user_message') ORDER BY sequence DESC LIMIT 1`
              : []
          const exchange =
            lastSaid === undefined
              ? undefined
              : {
                  at: lastSaid.createdAt,
                  by: lastSaid.kind === 'user_message' ? ('person' as const) : ('lead' as const),
                  said: (lastSaid.text ?? '').trim().split('\n')[0]?.slice(0, 200) ?? '',
                }
          // An aside's answer: its lead's latest report, unless the person asked it more since, when it is what its lead said
          // after they last did. Words its lead adds after reporting, with nothing asked between, only acknowledge the report.
          const [since] =
            task.shelf === 'scratch'
              ? yield* sql<{ askedAt: number | null; text: string | null }>`
                  SELECT u.sequence AS askedAt, (SELECT json_extract(a.content, '$.text') FROM thread_items a
                    WHERE a.thread_id = ${task.threadId} AND a.kind = 'agent_message' AND a.sequence > u.sequence
                      AND trim(coalesce(json_extract(a.content, '$.text'), '')) != ''
                    ORDER BY a.sequence DESC LIMIT 1) AS text
                  FROM (SELECT max(sequence) AS sequence FROM thread_items
                    WHERE thread_id = ${task.threadId} AND kind = 'user_message') u`
              : []
          const reported = latest === undefined ? '' : text(parse(latest.content), 'summary').trim()
          const askedSince = since?.askedAt != null && (latest === undefined || since.askedAt > latest.sequence)
          const answer =
            task.shelf !== 'scratch'
              ? undefined
              : askedSince || reported === ''
                ? (since?.text ?? '').trim().split('\n')[0]?.slice(0, 400) || (reported === '' ? undefined : reported)
                : reported
          // An aside opened with + whose person hasn't said anything in it yet: its lead waits for their first words.
          const [unsaid] =
            task.shelf === 'scratch' && exchange === undefined
              ? yield* sql<{ unsaid: number }>`
                  SELECT (k.request IS NULL OR trim(k.request) = '')
                    AND NOT EXISTS (SELECT 1 FROM user_inputs u WHERE u.thread_id = ${task.threadId})
                    AND EXISTS (SELECT 1 FROM task_plans p WHERE p.task_id = k.id AND p.state != 'replaced'
                      AND json_extract(p.parameters, '$.aside') = 1) AS unsaid
                  FROM tasks k WHERE k.id = ${taskId}`
              : []
          // Where each stands, by its latest pull request, for the card's one sentence and its marks: none yet, not shipped.
          const named = yield* sql<{ id: string; name: string | null; branch: string }>`
            SELECT id, name, branch FROM workspaces WHERE task_id = ${taskId} AND access = 'write' AND reviewing IS NULL
              AND state NOT IN ('failed', 'preparing') ORDER BY created_at, rowid`
          const marks =
            new Set(named.map((one) => one.name ?? '')).size < 2
              ? []
              : named.map((one) => {
                  const pull = changes.findLast((candidate) => candidate.change?.id === one.id)
                  const stands =
                    pull === undefined
                      ? ('unshipped' as const)
                      : pull.state === 'merged'
                        ? ('merged' as const)
                        : pull.state === 'closed'
                          ? ('closed' as const)
                          : checkFailuresOf(pull).outcome === 'failed'
                            ? ('failing' as const)
                            : pull.draft
                              ? ('draft' as const)
                              : pull.checks?.outcome === 'running'
                                ? ('checking' as const)
                                : ('ready' as const)
                  return { name: one.name ?? one.branch, stands }
                })
          // Its commits going up on their own, or its checks running with nothing of the person's before them: under way (DEV-173).
          // Some failed while the rest still run, they go to its lead once they end, unless its tries are spent, the lead brought
          // them to the person, or the person stopped it since (ADR-070).
          const appearing =
            shown !== null &&
            shown.head !== null &&
            (shown.checks === null || shown.checks.outcome === 'none') &&
            (yield* checksAppearing(taskId, shown.url, shown.head))
          const going =
            task.runState === 'succeeded' ? byItself(shown, { failuresGo: fixing?.failuresGo === true, checksAppearing: appearing }) : null
          // Not checks that ran too long, that Althar gave up on as so, or that it can't read (ADR-041): those are the person's. Commits made outside
          // a turn, which nothing pushes, aren't going up (`Changes.pushing`): those are the person's too.
          const goes = going === 'checks_running' && (yield* ranTooLong(taskId, shown?.head ?? null)) ? null : going
          // Its last agent gone a moment ago, no turn of its cut short and nothing that says why: the next is on its way, as a step
          // is started again or the call that says why comes, not stopped. Sessions reads its card again once the moment is over.
          const between =
            !busy &&
            !queued &&
            Option.isNone(lead) &&
            (task.runState === null || task.runState === 'running') &&
            betweenAgents(task.lastEnded, yield* nowFor(task.lastEnded, betweenMs), betweenMs) &&
            (yield* sql<{ state: string }>`
              SELECT state FROM turn_deliveries WHERE thread_id = ${task.threadId} ORDER BY requested_at DESC, rowid DESC LIMIT 1`)[0]
              ?.state !== 'interrupted'
          // Its round over, Althar opening its next pull request by itself: under way until it opens or can't (ADR-034).
          const opening = yield* (yield* Changes).openingNext(taskId)
          // A task only drafted, before its plan: no plan proposed or accepted, no run, no turn, never an agent. It is off the
          // board until its plan is proposed, as its card in the coordinator's thread is. While the turn that made it runs its
          // plan is on its way; once that turn is over without one, or after a time, it is the person's, as stopped.
          const drafting =
            task.state === 'draft' &&
            task.planState === null &&
            task.runState === null &&
            task.turns === 0 &&
            task.firstSession === null &&
            stillDrafting(task.createdAt, yield* nowFor(task.createdAt, draftingMs), draftingMs) &&
            (madeInOpenTurn === 1 || madeInTurn === 0)
          const ready = ((): TaskPhase => {
            if (task.state === 'abandoned') return 'settled'
            if (task.planState === 'proposed') return task.startsAt === null ? 'held' : 'planned'
            // A call waiting on the person, and work under way, come before anything else (ADR-034): work sent back isn't ready
            // again until its lead is done with the note, and a merged task whose lead works on it again is running.
            if (task.waiting > 0) return 'waiting'
            if (busy || queued || resolving !== undefined || opening || asked) return 'running'
            // Drafted, its plan not yet proposed: nowhere on the board yet.
            if (drafting) return 'drafting'
            // A review has no run: drafted, it is the person's to post, as a change is to accept. Posted, and written to again, it
            // is open once more: its lead answered, it is finished as a quick task is, the person's to settle (ADR-051).
            if (task.state === 'open' && (draftWaits !== undefined || reviewing?.posted != null)) return 'ready'
            // Its lead finished with nothing drafted to post, as where its draft couldn't be saved (DEV-315): nothing will post, so it
            // is the person's, to settle with Done or to tell its lead more, not stopped.
            if (task.state === 'open' && reviewing !== null && reviewing.drafted === false && task.turns > 0) return 'ready'
            // A review after one of its merges found something: the person's, Fix it or Leave it, whatever else of it stands.
            if (afterMerge?.state === 'found') return 'ready'
            // Held for Ship, it waits on the person's word, whatever its pushed head's checks say: Ship replaces that head. Not while
            // a run is under way, as Ship's own is as it reviews and sends what waited.
            if (heldWaits && task.runState !== 'running') return 'ready'
            // Merged, it is settled, unless commits after its pull requests are in none yet, or its lead answered the person since
            // they last had it open.
            if (task.state === 'done') return unshipped === null && replied === undefined ? 'settled' : 'ready'
            // Failing checks its lead is told or at are its lead's, not the person's, while they are (ADR-070, DEV-173): not once a
            // conflict round whose merge they fail on handed them back, its lead not told again.
            const withLead = fixing?.withLead === true && round?.state !== 'handed_back'
            if (task.runState === 'succeeded') return checksRun || withLead || roundChecks || due || goes !== null ? 'running' : 'ready'
            if (task.runState !== null && task.runState !== 'running') return 'stopped'
            // Held for a reset, it carries on on its own: under way, not stopped.
            return (working && !cutShort) || task.held !== null || settingUp || unstarted || between ? 'running' : 'stopped'
          })()
          // Finished and kept for later by the person: out of Needs you as it is, until they write to it or settle it, commits
          // held for Ship included (Ship is there when it is opened). Not while a pull request of its own is open, however that
          // came after it was kept: that waits on the person on its host, which a kept row doesn't show.
          const keptStands = !changes.some((one) => one.state === 'open')
          const phase: TaskPhase = ready === 'ready' && task.keptAt !== null && keptStands ? 'kept' : ready
          // Stopped with no agent on it: what stopped its lead (the person declining a call, or interrupting; else Althar, or
          // nothing says), and when, so the board puts it among what waits on the person and says so.
          const stopped =
            phase !== 'stopped'
              ? undefined
              : yield* Effect.gen(function* () {
                  // Suspended, its run stopped when its latest attempt ended: what stopped it is the turn that attempt ended in, not
                  // one its lead was sent after without the run carried on, so a later turn doesn't make it stopped "just now".
                  // Who suspended it is on record: Althar, as an automation's run out of time, or the coordinator, is no one's call.
                  const suspended = task.runState === 'suspended' ? yield* suspendedOf(taskId) : undefined
                  const until = suspended?.endedAt ?? null
                  // Who stopped it, as stop_task recorded it: the coordinator or a lead, with why and where its work went on.
                  const said = yield* stopSaid(taskId, suspended?.sequence ?? null, task.parentId)
                  if (suspended?.actorId === instance.systemId || suspended?.actorId === instance.coordinatorId)
                    return { by: 'althar' as const, at: until ?? task.runAt, ...said }
                  const [turn] = yield* sql<{ state: string; startedAt: string; endedAt: string | null }>`
                    SELECT state, requested_at AS startedAt, ended_at AS endedAt FROM turn_deliveries
                    WHERE thread_id = ${task.threadId} AND (${until} IS NULL OR requested_at <= ${until})
                    ORDER BY requested_at DESC, rowid DESC LIMIT 1`
                  const [run] = yield* sql<{ endedAt: string | null }>`
                    SELECT ended_at AS endedAt FROM runs WHERE task_id = ${taskId} ORDER BY created_at DESC LIMIT 1`
                  // Null where nothing says when: the card then shows no time.
                  const at = until ?? turn?.endedAt ?? run?.endedAt ?? task.runAt ?? task.firstSession ?? task.createdAt
                  // The person's own Stop, on its card or in its menu; a reason or a fold said after it, by whoever said it.
                  const theirs = { ...(suspended?.kind === 'person' ? { who: 'person' as const } : {}), ...said }
                  if (turn === undefined || turn.state !== 'interrupted')
                    return { by: run?.endedAt == null ? null : ('althar' as const), at, ...theirs }
                  // Interrupted in a turn in which the person refused a call: they declined it; else they interrupted.
                  const [refused] = yield* sql<{ id: string }>`
                    SELECT d.id FROM decisions d JOIN permission_requests r ON r.id = d.permission_request_id
                      JOIN provider_sessions s ON s.id = r.provider_session_id
                    WHERE s.thread_id = ${task.threadId} AND d.outcome = 'reject'
                      AND d.decided_by_actor_id NOT IN (${instance.systemId}, ${instance.coordinatorId})
                      AND d.decided_at >= ${turn.startedAt} AND d.decided_at <= ${turn.endedAt ?? at}
                    LIMIT 1`
                  return { by: refused === undefined ? ('interrupted' as const) : ('declined' as const), at, ...theirs }
                })
          const parameters = parse(task.parameters)
          const steps = field(parameters, 'steps')
          const planned = (Array.isArray(steps) ? steps : []).map((step) => {
            const model = field(step, 'model')
            // Its effort, whoever chose it, so the card shows it and a change made there keeps it.
            const effort = field(step, 'effort')
            return {
              key: text(step, 'key') === 'review' ? ('review' as const) : ('implement' as const),
              agentId: text(step, 'agentId'),
              model: typeof model === 'string' ? model : null,
              ...(typeof effort === 'string' ? { effort } : {}),
              skipped: field(step, 'skipped') === true,
            }
          })
          const end = text(parameters, 'end')
          // How hard its lead thinks: what its session is on, which it says once started; until then the plan's, while its lead is the plan's.
          const implement = planned.find((step) => step.key === 'implement')
          // A begun task's team is who leads from here, which may have changed through the composer without rewriting its plan.
          const team =
            task.planState === 'accepted' && implement !== undefined
              ? yield* teamLeadsOf(
                  task.threadId,
                  implement,
                  text(parameters, 'leadChanged') || task.proposedAt,
                  Option.getOrUndefined(yield* (yield* Sessions).running(task.threadId)),
                )
              : null
          const teamSteps = planned.map((step) => (step.key === 'implement' && team !== null ? team.next : step))
          const onPlan = task.lead === null || (task.lead === implement?.agentId && task.leadModel === implement.model)
          const leadEffort = task.leadEffort ?? (onPlan ? (implement?.effort ?? null) : null)
          // What it makes: its plan and its pull requests say so, whatever it wrote (a quick task stays plain until it is made a
          // change); for a review, git does too, by what is on its branch; for a task that settled, once, as nothing changes it
          // until it opens again.
          const quick = field(parameters, 'here') === true
          const reads = reviewing !== null && changes.length === 0
          // By its plan too: a quick task made a change in a round that was given up settles again at the same time, a change now.
          const settledAs = task.state === 'done' || task.state === 'abandoned' ? `${taskId}:${task.settledAt}:${quick}` : null
          const known = settledKinds.get(taskId)
          const kept = settledAs !== null && known?.as === settledAs ? known.kind : undefined
          const kind =
            kept ??
            kindOf({ reviewing, end, changes: changes.length, quick, made: reads && worktreeDetails ? yield* madeOf(taskId) : false })
          settledKinds.delete(taskId)
          if (settledAs !== null && worktreeDetails) settledKinds.set(taskId, { as: settledAs, kind })
          for (const oldest of settledKinds.keys()) if (settledKinds.size > SETTLED_KEPT) settledKinds.delete(oldest)
          const card = {
            taskId,
            // In plain words from what Althar knows, and nothing the card's word, chip or checks say already: a ready task's queued
            // pull request is "In the merge queue" by its word.
            errands: errandCardLines(yield* errandRecords(task.projectId, { taskId }), shown, { queueShown: phase === 'ready' }),
            threadId: task.threadId,
            title: task.title,
            slug: task.slug,
            phase,
            ...(stopped === undefined ? {} : { stopped }),
            // Stopped, with its pull request ready to merge as it is: still the person's to accept, next to Carry on.
            ...(phase === 'stopped' && isMergeable(shown) ? { mergeable: true } : {}),
            // Its folder being set up before its lead's first turn: the install its lockfile names, or the setup kept for it.
            ...(settingUp ? { settingUp: task.settingUp === 1 ? ('kept' as const) : ('install' as const) } : {}),
            kind,
            // Started by another task's lead: that task, which the card names.
            ...(task.parentId === null || task.parentSlug === null || task.parentTitle === null || task.parentThread === null
              ? {}
              : { startedBy: { taskId: task.parentId, slug: task.parentSlug, title: task.parentTitle, threadId: task.parentThread } }),
            // The worker it runs on now, as its plan places it once started: the board names it on the card.
            ...((one) => (task.planState === 'accepted' && typeof one === 'string' && one !== '' ? { workerId: one } : {}))(
              field(parameters, 'workerId'),
            ),
            // What a plain task handed back, small on its card while it waits for the person.
            handed: kind === 'plain' ? yield* handedFor(task.threadId, latest?.content ?? null, task.runAt) : null,
            reviewing,
            // Once its plan has begun, when a change of its reviewer would take effect: the person's dialog reads it.
            ...(task.planState === 'accepted' && task.state === 'open' ? { reviewerChange: yield* reviewerChange(taskId) } : {}),
            // The review its lead or the coordinator offered it, while the offer stands: its line in the thread reads it.
            ...(yield* Effect.map(
              reviewOfferOf({
                taskId,
                open: task.planState === 'accepted' && task.state === 'open',
                steps: planned,
                reviewsAfterMerge: field(parameters, 'reviewAfterMerge') === true,
                reads: field(parameters, 'reads') === true,
                pulls: changes,
              }),
              (offer) => (offer === undefined ? {} : { reviewOffer: offer }),
            )),
            plan:
              task.planId === null
                ? null
                : {
                    id: task.planId,
                    steps: teamSteps,
                    ...(task.planState === 'proposed' && config.workers !== undefined
                      ? yield* workerRequirementFields(
                          taskId,
                          homeOnlyOf({
                            here: field(parameters, 'here') === true,
                            homeOnly: ((one) => (typeof one === 'boolean' ? one : undefined))(field(parameters, 'homeOnly')),
                          }),
                          field(parameters, 'reads') === true,
                        )
                      : {}),
                    ...(task.planState === 'proposed' ? placedOn(parameters) : {}),
                    startsAt: task.planState === 'proposed' ? task.startsAt : null,
                    ...(task.planState === 'proposed' && task.startsAt !== null && task.proposedAt !== null
                      ? { startsAfter: Math.max(0, Math.round((Date.parse(task.startsAt) - Date.parse(task.proposedAt)) / 1000)) }
                      : {}),
                    reason: text(parameters, 'reason') || null,
                    end: end === 'draft' || end === 'ready' || end === 'none' ? end : null,
                    ...(field(parameters, 'reviewAfterMerge') === true ? { reviewAfterMerge: true } : {}),
                    // The preset its parts are, which the card's kicker names first (a task is a conversation plus parts).
                    // The one it was planned from, while its parts keep that preset's shape; else the one they are.
                    preset: yield* Effect.gen(function* () {
                      const shape = {
                        steps: planned,
                        end: end ?? null,
                        here: field(parameters, 'here') === true,
                        reads: field(parameters, 'reads') === true,
                        reviewAfterMerge: field(parameters, 'reviewAfterMerge') === true,
                        worksIn: text(parameters, 'worksIn'),
                      }
                      const recorded = text(parameters, 'preset')
                      return presetOfPlan(yield* presetsIn(task.projectId), {
                        small: field(parameters, 'smallChange') === true,
                        ...(recorded === '' ? {} : { recorded }),
                        // Its ending counts where it was chosen: a prototype pointed at a pull request is no prototype.
                        parts: partsOfPlan({ ...shape, endChosen: field(parameters, 'endChosen') === true }, task.shelf, ''),
                      })
                    }),
                    // Any agent may lead a review: the card offers them all.
                    ...(field(parameters, 'reads') === true
                      ? {}
                      : {
                          // Where it works (ADR-091), why where the coordinator said, and who works Local now, while it can change.
                          worksIn: text(parameters, 'worksIn') === 'checkout' ? ('checkout' as const) : ('worktree' as const),
                          worksInWhy: text(parameters, 'worksInWhy') || null,
                          // Who works Local now, in any project, moves with no change of this task: a card that says it isn't kept.
                          ...(task.planState === 'proposed' || (yield* planWaits(taskId))
                            ? {
                                localTaken: yield* Effect.andThen(noteUnsure('who works Local'), localTakenFor(taskId)),
                                ...(yield* planTowardChoices(taskId, task.planState === 'proposed')),
                              }
                            : { toward: task.toward }),
                        }),
                  },
            issue:
              issue === null
                ? null
                : {
                    product: issue.product,
                    key: issue.key,
                    title: issue.title,
                    url: issue.url,
                    ...(issueConnection === null ? {} : { connectionId: issueConnection }),
                  },
            // Several, each shown: one alone is `issue`'s.
            ...(issues.length > 1
              ? {
                  fromIssues: issues.map((one) => ({
                    product: one.product,
                    key: one.key,
                    title: one.title,
                    url: one.url,
                    ...(one.connectionId === null ? {} : { connectionId: one.connectionId }),
                  })),
                }
              : {}),
            // The first still open, for the person to act on: one merged while another isn't leaves the other. Else its latest.
            change: shown,
            earlier: changes.filter((candidate) => candidate !== shown).toReversed(),
            unshipped,
            ...(held === undefined ? {} : { held }),
            ...(replied === undefined ? {} : { replied }),
            ...(afterMerge === undefined ? {} : { afterMerge }),
            ...(changeCount > 1 ? { changeCount, changeMarks: marks } : {}),
            ...(task.shelf === 'scratch' ? { scratch: true } : {}),
            // An artifact's own chat, on the board while it draws or asks (ADR-104): the canvas it is about, none while it draws the first.
            ...(task.artifactChat === 1 ? { artifact: { canvasId: task.artifactCanvasId } } : {}),
            ...(task.issueDrafts + task.issueChanges > 0 ? { issues: { drafts: task.issueDrafts, changes: task.issueChanges } } : {}),
            ...(exchange === undefined ? {} : { latest: exchange }),
            ...(unsaid?.unsaid === 1 ? { unsaid: true } : {}),
            ...(answer === undefined ? {} : { answer }),
            // Resolving a conflict, or fixing the checks on the merge, is a step of its own while it lasts.
            step:
              task.step ??
              (phase !== 'running'
                ? null
                : resolving !== undefined
                  ? resolving.checks
                    ? 'checks'
                    : 'conflict'
                  : due
                    ? 'conflict'
                    : roundChecks && !busy
                      ? 'checks_running'
                      : // Only while its lead is on them: failing checks it was never told are nobody's yet (`untold`).
                        (seeing && fixing?.untold !== true) || fixing?.onIt === true
                        ? busy || !checksRun
                          ? 'checks'
                          : 'checks_running'
                        : asked
                          ? 'implement'
                          : goes),
            ...(task.step === 'publish' && (task.shipAt === 'ready' || task.shipAt === 'merge') ? { shipAt: task.shipAt } : {}),
            followUp: (task.runState === 'running' && task.runPlan === null) || asked,
            summary: latest === undefined ? null : text(parse(latest.content), 'summary') || null,
            lead: team?.current?.agentId ?? task.lead ?? (implement?.agentId || null),
            // Its session's model once one started; the plan's until then.
            leadModel:
              team?.current === undefined || team.current === null
                ? task.lead === null
                  ? (implement?.model ?? null)
                  : task.leadModel
                : team.current.model,
            leadEffort: team?.current == null ? leadEffort : (team.current.effort ?? null),
            branch: task.branch,
            startedAt: task.attemptAt ?? task.runAt ?? task.firstSession,
            ...(task.local > 0 ? { local: true } : {}),
            ...(waitsForCheckout === null ? {} : { waitsForCheckout }),
            ...(task.toward === null ? {} : { toward: task.toward }),
            waits: task.heldFor === 'usage_limit' ? waitsOf(task.held) : usageWaits,
            ...(task.heldFor === 'agent_unavailable' ? { reconnects: reconnectsOf(task.held) } : {}),
            ...(externalWait === undefined
              ? {}
              : {
                  externalWait: {
                    reason: externalWait.reason,
                    deadline: externalWait.deadline,
                    lastCheck: externalWait.lastCheck,
                    nextCheck: externalWait.nextCheck,
                    error: externalWait.error,
                  },
                }),
            // What it waits for, before it starts (waits.ts), and what waits for it.
            ...(shallow || task.runState !== null || task.state === 'done' || task.state === 'abandoned' ? {} : yield* blockersFor(taskId)),
            ...(shallow ? {} : yield* waitersOf(taskId)),
            // A merged task whose lead goes back to work waits its turn too (ADR-034).
            queued: queued && task.state !== 'abandoned' ? yield* queuedNow(taskId) : null,
            // Its plan's first step waits for a place, or Local for its checkout, nothing of it begun: its plan can still change.
            ...((queued || waitsForCheckout !== null) && (yield* planWaits(taskId)) ? { planWaits: true } : {}),
            // And it can be held, out of the line, until the person starts it: nothing of it begun.
            ...((queued || waitsForCheckout !== null) && (yield* beforeFirstStep(taskId)) ? { holdable: true } : {}),
            // A turn Althar asked of its lead or reviewer waits for a place, none of its agents at work: it can be let go.
            ...(task.turnWaits > 0 && !busy && task.state !== 'abandoned' ? { turnWaits: true } : {}),
            ...(line === null
              ? paused
                ? { continues: true }
                : {}
              : line.continues
                ? { continues: true, place: line.place }
                : { inLine: true, place: line.place, ...(line.reordered ? { reordered: true } : {}) }),
            ...(round?.state === 'handed_back' && phase === 'ready' ? { handedBack: round.why } : {}),
            // Its checks fail, and its lead brought them to the person, or spent its tries: why, on its card.
            ...(fixing?.why != null && phase === 'ready' ? { checksBack: fixing.why } : {}),
            // Conflicting, and not asked of its lead: why, beside Resolve now (ADR-030).
            ...(round?.state === 'unsent' ? { conflictUnsent: round.why } : {}),
            // Not looked at for a conflict, whatever its host says: why, beside Look again.
            ...(round?.state === 'unchecked' ? { conflictUnchecked: round.why } : {}),
            // When the person kept it, whatever it reads as: its kept row says when, and a saved card is checked by it.
            ...(task.keptAt === null ? {} : { keptAt: task.keptAt }),
            ...(task.state === 'abandoned' ? { discarded: true as const } : {}),
            // Drafted, and its plan didn't come: the person's, to plan or discard, not to resume. Its card is in the thread from
            // its drafting on: while the coordinator's turn that made it is open, its plan is still on its way, and its card says
            // it is being drafted (a window opened then has no live draft yet); a draft no turn made says so once its moment is.
            ...((phase === 'stopped' || (phase === 'drafting' && madeInOpenTurn === 0)) &&
            task.state === 'draft' &&
            task.planState === null &&
            task.runState === null
              ? { unplanned: true as const }
              : {}),
            automation: yield* fromAutomation(taskId),
            // Its parts, offered to keep as a preset, while they are.
            ...offering(yield* presetOfferOn(task.projectId, taskId)),
          } satisfies Extract<ThreadItem, { kind: 'task' }>['content']
          // Its row as the board reads it beside the card: one the board reads otherwise moved since.
          return { projectId: task.projectId, card, row: `${task.state} ${task.createdAt} ${task.settledAt} ${task.keptAt}` }
        })

      /** The automation whose run a task is, by its name now; null where none started it. */
      const fromAutomation = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<{ id: string; name: string }>`
            SELECT a.id, d.name FROM automation_occurrences o JOIN automations a ON a.id = o.automation_id
            JOIN automation_definitions d ON d.automation_id = a.id AND d.number = a.definition
            WHERE o.task_id = ${taskId} LIMIT 1`
          return row === undefined ? null : { id: row.id, name: row.name }
        })

      /** What a held step waits for: the agent and account out of usage, when it is back, why it waits, and who could take it over now. */
      const waitsOf = (held: string | null): HeldForLimit | null => {
        const output = held === null ? undefined : parse(held)
        const agentId = text(output, 'heldFor')
        const until = text(output, 'until')
        if (agentId === '' || until === '') return null
        const account = field(output, 'account')
        const why = field(output, 'why')
        const choices = field(output, 'choices')
        const left = field(output, 'left')
        return {
          agentId,
          until,
          ...(typeof account === 'string' ? { accountId: account } : {}),
          ...(why === 'waits' || why === 'nothing_free' || why === 'asked' ? { why } : {}),
          ...(Array.isArray(choices) ? { choices: choices.flatMap(choiceOf) } : {}),
          ...(typeof left === 'number' ? { left } : {}),
        }
      }

      /** What a step held for the connection waits for: its agent and service, and whether it waits for the connection or a try again. */
      const reconnectsOf = (held: string | null): HeldForConnection | null => {
        const output = held === null ? undefined : parse(held)
        const agentId = text(output, 'heldFor')
        if (agentId === '') return null
        const offline = field(output, 'offline') === true
        const [failure, local] = [field(output, 'failure'), field(field(output, 'local'), 'words')]
        return {
          agentId,
          service: text(output, 'service') || agentId,
          offline,
          next: offline ? null : text(output, 'until') || null,
          failure: typeof failure === 'string' ? failure : null,
          ...(typeof local === 'string' ? { local } : {}),
        }
      }

      /** How many settled tasks the board shows: the most recent. */
      const SETTLED_SHOWN = 30
      /** How far back the home reads what the loop did, before the person has ever left it here. */
      const FIRST_LOOK = 24 * 60 * 60 * 1000
      /** The most of what the loop did the home reads. */
      const EVENTS = 50
      /*
       * Settled work doesn't change, so its card is worked out once, by when it settled: but for its pull requests, which its host
       * may close or merge after (an abandoned task's left open), and its worktrees, where the person may commit after it merged
       * with no agent on it (LeftBehind.ts), so it is worked out again once what was seen of them moves on.
       */
      const settledCards = new Map<string, { readonly seen: string; readonly shown: Shown }>()

      /*
       * What the card watcher last worked out of each task's card (below), its card and its calls, and of its card alone. A read
       * can give out a card the watcher never saw: from what moves with no change recorded, as a commit made in a task's
       * worktree by hand, or the time. Where one does, the watcher's is dropped, so the task's next change is said whatever
       * its card comes to: back to what the watcher saw, a window holding the other would otherwise never hear of it.
       */
      const shownCards = new Map<string, { readonly whole: string; readonly card: string }>()
      const projections = yield* boardProjections
      const getProjected = (row: BoardRow) =>
        projections.read(
          row,
          Effect.provideService(
            Effect.gen(function* () {
              const found = yield* standingFor(row.id)
              return found === undefined ? [] : [yield* boardOf(row, found.card)]
            }),
            WorktreeDetails,
            false,
          ),
        )

      /** A task as the board shows it: its card, and, ready, what it changed and what of it merges here. None where it has no card. */
      const onBoard = (row: BoardRow) =>
        Effect.map(cardOnBoard(row), (shown) => {
          const watched = shownCards.get(row.id)
          if (watched !== undefined && watched.card !== shown.json) shownCards.delete(row.id)
          return shown.read
        })

      const cardOnBoard = (row: BoardRow) =>
        Effect.gen(function* () {
          // A settled task whose lead works on it again isn't as it settled (ADR-034).
          const settling = row.settledAt !== null && !(yield* (yield* Sessions).onTasks).some((session) => session.taskId === row.id)
          // What was seen of its pull requests and worktrees, read only for a settled task, which is kept by it.
          const [links] = settling
            ? yield* (yield* SqlClient.SqlClient)<{ seen: string | null; paths: string | null }>`
                SELECT (SELECT max(updated_at) FROM external_links WHERE task_id = ${row.id} AND kind = 'change') AS seen,
                  (SELECT group_concat(path, char(10)) FROM workspaces
                    WHERE task_id = ${row.id} AND device_id = ${instance.deviceId} AND state = 'ready') AS paths`
            : []
          const seen = `${links?.seen ?? ''} ${(yield* Effect.forEach((links?.paths ?? '').split('\n'), committedAt)).join(' ')}`
          const settled = settling ? settledCards.get(`${row.id}:${row.settledAt}`) : undefined
          if (settled !== undefined && settled.seen === seen) return settled.shown
          const shown = yield* keptBoard(row)
          if (settling && shown.read[0]?.phase === 'settled') settledCards.set(`${row.id}:${row.settledAt}`, { seen, shown })
          // Back at work, what was kept of it as it settled goes: settled again, at the same time, it may say more.
          else for (const key of settledCards.keys()) if (key.startsWith(`${row.id}:`)) settledCards.delete(key)
          return shown
        })

      /** A task as its board shows it, from its card: ready, what it changed and what of it merges here, from git. */
      const boardOf = (row: BoardRow, card: TaskCard) =>
        Effect.gen(function* () {
          const details = yield* WorktreeDetails
          // Ready, what merges here is read from git; without a pull request, so is its size: its branch's. A change at work
          // without one shows its branch's size so far.
          const atWork = (card.phase === 'running' || card.phase === 'stopped') && card.kind === 'change' && card.change === null
          // A plain task with no branch yet has nothing of its own in git to size.
          const said =
            details && (card.phase === 'ready' || atWork) && card.branch !== null
              ? yield* gitOf(row.id, { changed: card.change === null || card.change.state === 'closed', here: card.phase === 'ready' })
              : null
          const changed =
            said !== null && card.change === null
              ? {
                  files: said.files.length,
                  add: said.files.reduce((sum, file) => sum + file.add, 0),
                  del: said.files.reduce((sum, file) => sum + file.del, 0),
                }
              : null
          // A change ready with nothing on its branch and no pull request open or merged: nothing to accept.
          const nothingBuilt =
            details &&
            card.phase === 'ready' &&
            card.kind === 'change' &&
            card.unshipped == null &&
            (card.change === null || card.change.state === 'closed') &&
            (said === null || (said.commits === 0 && said.files.length === 0)) &&
            // What Done would settle: the same reading, from git, so the card never offers what Done refuses.
            (yield* Effect.flatMap(Changes, (changes) => changes.nothingBuilt(row.id)).pipe(Effect.orElseSucceed(() => false)))
          return {
            ...card,
            ...(nothingBuilt ? { nothingBuilt } : {}),
            state: row.state,
            createdAt: row.createdAt,
            settledAt: row.settledAt,
            changed,
            here: said?.here ?? [],
          }
        })

      /*
       * Each task's card, as it was last worked out, kept until its task moves: a board, the home and the coordinator's
       * thread read every card on each change, and most are as they were. It is kept with where the feed stood as it was
       * worked out, so a change of its task, of its project's of no task, or of no project, after that works it out again;
       * with when, as it is worked out again `KEPT_FOR` after at the latest; with what it stands on besides the store (git,
       * the disk and the time it read: standsOn.ts), which must all say the same; and with Althar's own state of its
       * agents, which moves with no change. The watcher works out each card whose task moved as it hears so, which keeps
       * them current; a read ahead of it reads the changes up to where it stands first. What can't be told so isn't kept:
       * a card that waits its turn, or offers to work Local, as other tasks move it.
       */
      interface Kept {
        readonly projectId: string
        readonly cursor: number
        readonly at: number
        readonly on: StandsOn
        readonly memory: string
        readonly card: TaskCard
        /** Its task's row as its card read it, by state and times: the board's row read otherwise, it moved with nothing recorded. */
        readonly row: string
        /** It as its board shows it, once worked out. */
        readonly board?: Shown
      }
      const keptCards = new Map<string, Kept>()
      /** The cards being worked out now, by task: a read that wants one meanwhile waits for it, and reads it as kept. */
      const workingOut = new Map<string, Deferred.Deferred<void>>()
      /**
       * How many cards have been worked out to their end. A read that found its card no longer held, and finds one worked
       * out since, as the watcher's while its look at git was under way, reads what that kept rather than work it out again.
       */
      let workedOutCount = 0
      const timeNow = Clock.clockWith((clock) => Effect.sync(() => clock.currentTimeMillisUnsafe()))
      const keptForMs = Duration.toMillis(config.keptFor ?? KEPT_FOR)

      /** Althar's own state of a task's agents, which a card reads and no change follows each move of: as one string. */
      const agentsOf = (taskId: string) =>
        Effect.gen(function* () {
          const sessions = yield* Sessions
          const on = (yield* sessions.onTasks).filter((one) => one.taskId === taskId)
          const each = yield* Effect.forEach(on, (one) =>
            Effect.map(sessions.running(one.threadId), (running) => {
              const live = Option.getOrUndefined(running)
              return [
                one.threadId,
                one.turnRunning,
                one.acceptingTurns ?? null,
                one.background,
                live?.sessionId ?? null,
                live?.agentId ?? null,
                live?.accountId ?? null,
                live?.stopping ?? null,
                live?.nextLead ?? null,
              ]
            }),
          )
          return JSON.stringify([each, yield* (yield* Changes).openingNext(taskId)])
        })

      /** A task's card worked out, with what it stands on: a span of its own, which says whether it is kept, and why not. */
      const cardWorkedOut = <A, E, R>(taskId: string, effect: Effect.Effect<A, E, R>) =>
        workedOut(effect).pipe(
          Effect.tap(([, on]) => Effect.annotateCurrentSpan(on.unsure === null ? { kept: true } : { kept: false, unsure: on.unsure })),
          Effect.withSpan('Queries.card', { attributes: { taskId } }),
        )

      /** Whether a kept card would come out the same now. */
      const stillHolds = (taskId: string, kept: Kept) =>
        Effect.gen(function* () {
          if (readTo < (yield* readAt)) return false
          if ((movedAt.get(taskId)?.cursor ?? 0) > kept.cursor) return false
          if ((projectMovedAt.get(kept.projectId) ?? 0) > kept.cursor || anyMovedAt > kept.cursor) return false
          const now = yield* timeNow
          if (now >= kept.on.until || now - kept.at >= keptForMs) return false
          if ((yield* agentsOf(taskId)) !== kept.memory) return false
          return yield* holds(kept.on.looks, (yield* ReadAt)?.looked)
        })

      const keepCard = (taskId: string, kept: Kept) => {
        keptCards.delete(taskId)
        if (keptForMs <= 0 || kept.on.unsure !== null) return
        keptCards.set(taskId, kept)
        const oldest = keptCards.keys().next().value
        if (keptCards.size > KEPT_CARDS && oldest !== undefined) keptCards.delete(oldest)
      }

      /** A task's card as kept, where it still holds; what it stood on is noted in what is worked out from it. */
      const keptOf = (taskId: string) =>
        Effect.gen(function* () {
          const kept = keptCards.get(taskId)
          if (kept === undefined || !(yield* stillHolds(taskId, kept))) return undefined
          yield* noteAll(kept.on)
          return kept
        })

      /**
       * `effect`, its looks taken afresh rather than as this read first took them, and kept so for the rest of the read. For
       * a card another read worked out meanwhile: what that one read (a worktree's facts worked out again among it) says
       * now, which what this read took before it would refuse.
       */
      const lookingAgain = <A, E, R>(effect: Effect.Effect<A, E, R>) =>
        Effect.gen(function* () {
          const read = yield* ReadAt
          if (read === null) return yield* effect
          const again: { at?: number; readonly looked: Map<string, Promise<string>> } = {
            ...(read.at === undefined ? {} : { at: read.at }),
            looked: new Map(),
          }
          const value = yield* Effect.provideService(effect, ReadAt, again)
          if (read.at === undefined && again.at !== undefined) read.at = again.at
          for (const [key, look] of again.looked) read.looked.set(key, look)
          return value
        })

      /**
       * A task's card as kept, where it still holds, else worked out once, whoever asks meanwhile: they wait for it, and
       * read it as kept. One worked out to its end while this looked whether its own still held is read as kept too.
       */
      const keptOrOnce = <A, E, R>(taskId: string, kept: Effect.Effect<A | undefined, E, R>, work: Effect.Effect<A, E, R>) =>
        Effect.gen(function* () {
          const since = workedOutCount
          const held = yield* kept
          if (held !== undefined) return held
          const under = workingOut.get(taskId)
          if (under !== undefined) yield* Deferred.await(under)
          if (under !== undefined || workedOutCount !== since) {
            const found = yield* lookingAgain(kept)
            if (found !== undefined) return found
          }
          const done = Deferred.makeUnsafe<void>()
          workingOut.set(taskId, done)
          return yield* work.pipe(
            Effect.ensuring(
              Effect.andThen(
                Effect.sync(() => {
                  workedOutCount += 1
                  if (workingOut.get(taskId) === done) workingOut.delete(taskId)
                }),
                Deferred.succeed(done, undefined),
              ),
            ),
          )
        })

      /**
       * A task's card, as kept where it still holds, else worked out and kept; with its links, where its caller read them
       * already, after where its read stands (`readAt`).
       */
      const keptCard = (taskId: string, links?: Parameters<typeof standingFor>[1]) => {
        const served = Effect.map(keptOf(taskId), (kept): TaskCard | undefined => kept?.card)
        return keptOrOnce(
          taskId,
          served,
          Effect.gen(function* () {
            const cursor = yield* readAt
            const memory = yield* agentsOf(taskId)
            const at = yield* timeNow
            const [found, on] = yield* cardWorkedOut(taskId, standingFor(taskId, links))
            if (found === undefined) keptCards.delete(taskId)
            else keepCard(taskId, { projectId: found.projectId, cursor, at, on, memory, card: found.card, row: found.row })
            const made: TaskCard | undefined = found?.card
            return made
          }),
        )
      }

      /** A task as its board shows it, as kept where it still holds, else worked out and kept. */
      const keptBoard = (row: BoardRow) => {
        const served = Effect.gen(function* () {
          const kept = yield* keptOf(row.id)
          // Its row moved with nothing recorded: worked out afresh, as the store says it now.
          if (kept === undefined || kept.row !== `${row.state} ${row.createdAt} ${row.settledAt} ${row.keptAt ?? null}`) return undefined
          if (kept.board !== undefined) return kept.board
          // Its card kept as the coordinator's thread read it, what its board adds is worked out on it.
          const [read, on] = yield* cardWorkedOut(row.id, boardOf(row, kept.card))
          const board = { read: [read], json: JSON.stringify([read]) }
          keepCard(row.id, {
            ...kept,
            on: { looks: [...kept.on.looks, ...on.looks], unsure: kept.on.unsure ?? on.unsure, until: Math.min(kept.on.until, on.until) },
            board,
          })
          const shown: Shown | undefined = board
          return shown
        })
        return keptOrOnce(
          row.id,
          served,
          Effect.gen(function* () {
            const cursor = yield* readAt
            const memory = yield* agentsOf(row.id)
            const at = yield* timeNow
            const [found, on] = yield* cardWorkedOut(
              row.id,
              Effect.gen(function* () {
                const standing = yield* standingFor(row.id)
                return standing === undefined ? undefined : { ...standing, read: yield* boardOf(row, standing.card) }
              }),
            )
            if (found === undefined) {
              keptCards.delete(row.id)
              const none: Shown = { read: [], json: '[]' }
              return none
            }
            const board = { read: [found.read], json: JSON.stringify([found.read]) }
            keepCard(row.id, { projectId: found.projectId, cursor, at, on, memory, card: found.card, row: found.row, board })
            const shown: Shown = board
            return shown
          }),
        )
      }

      /** The calls that wait on the person, in one project or every one, oldest first, each with its task. */
      /** The calls that wait on the person, in a project or, with none, in every one not archived, as the store has them. */
      const callRows = (projectId: string | null) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const where = projectId === null ? sql`p.archived_at IS NULL` : sql`a.project_id = ${projectId}`
          // A task's calls, and the questions a project's coordinator asks in its conversation.
          return yield* sql<{
            id: string
            kind: string
            payload: string
            createdAt: string
            projectId: string
            taskId: string | null
            threadId: string
            taskTitle: string | null
            taskSlug: string | null
            projectName: string
            askerAgentId: string | null
            askerModel: string | null
          }>`
            SELECT id, kind, payload, created_at, project_id, task_id, thread_id, task_title, task_slug, project_name,
              (SELECT agent_id FROM provider_sessions WHERE id = json_extract(payload, '$.sessionId')) AS asker_agent_id,
              (SELECT model FROM provider_sessions WHERE id = json_extract(payload, '$.sessionId')) AS asker_model
            FROM (
              SELECT a.id, a.kind, a.payload, a.created_at, a.project_id, k.id AS task_id, t.id AS thread_id, k.title AS task_title, k.slug AS task_slug,
                p.name AS project_name
              FROM attention_requests a JOIN tasks k ON k.id = a.task_id JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
              JOIN projects p ON p.id = a.project_id
              WHERE ${where} AND a.state = 'open'
              UNION ALL
              SELECT a.id, a.kind, a.payload, a.created_at, a.project_id, NULL, t.id, NULL, NULL, p.name
              FROM attention_requests a JOIN threads t ON t.id = json_extract(a.payload, '$.threadId') AND t.kind = 'coordinator'
              JOIN projects p ON p.id = a.project_id
              WHERE ${where} AND a.state = 'open' AND a.task_id IS NULL AND a.kind = 'question')
            ORDER BY created_at, id`
        })

      const callsIn = (projectId: string | null) =>
        Effect.gen(function* () {
          const calls = yield* callRows(projectId)
          return calls.map((call) => ({
            projectId: call.projectId,
            call: {
              ...callOf(call),
              taskId: call.taskId,
              threadId: call.threadId,
              taskTitle: call.taskTitle,
              taskSlug: call.taskSlug,
            },
          }))
        })

      /** A project's board: its tasks, each as its card, and every call that waits on the person. */
      const board = (projectId: string, cached = false) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const at = yield* cached ? cursor : readAt
          const rows = yield* boardRows(projectId, instance.deviceId, SETTLED_SHOWN, cached)
          const [counted] = yield* sql<{
            total: number
          }>`SELECT COUNT(*) AS total FROM tasks WHERE project_id = ${projectId} AND state IN ('done', 'abandoned')`
          const tasks = yield* Effect.forEach(rows, cached ? getProjected : onBoard, { concurrency: AT_ONCE })
          // Only what the board still shows is kept.
          const shown = new Set(rows.map((row) => `${row.id}:${row.settledAt}`))
          for (const key of settledCards.keys()) if (!shown.has(key)) settledCards.delete(key)
          const onIt = new Set(rows.map((row) => row.id))
          forget((owner) => owner.projectId === projectId && !onIt.has(owner.taskId))
          const calls = yield* callsIn(projectId)
          const cards = tasks.flat()
          return {
            cursor: at,
            tasks: cards,
            calls: calls.map((one) => one.call),
            settledTotal: counted?.total ?? 0,
          } satisfies BoardSnapshot
        })

      /** The next page of a project's settled tasks, older than the one settled at `before` (`taskId` breaking a tie), most recent first. */
      const olderSettled = (projectId: string, before: string, taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const rows = yield* sql<{
            id: string
            state: string
            createdAt: string
            settledAt: string | null
          }>`
            SELECT id, state, created_at, settled_at FROM tasks
            WHERE project_id = ${projectId} AND state IN ('done', 'abandoned')
              AND (settled_at < ${before} OR (settled_at = ${before} AND id < ${taskId}))
            ORDER BY settled_at DESC, id DESC LIMIT ${SETTLED_SHOWN}`
          const tasks = yield* Effect.forEach(rows, onBoard, { concurrency: AT_ONCE })
          return tasks.flat()
        })

      /** The phases the home shows a task in: running, stopped or waiting on a call, and ready to accept. */
      const ON_HOME: ReadonlyArray<TaskPhase> = ['running', 'waiting', 'stopped', 'ready']
      /** Whether the home shows a task: in a phase `ON_HOME` has, or a plan waiting for a task that was abandoned, the person's. */
      const onHome = (task: Pick<BoardSnapshot['tasks'][number], 'phase' | 'waitsFor'>) =>
        ON_HOME.includes(task.phase) || blockerAbandoned(task)

      /**
       * The tasks the home shows, across every project, as their cards on
       * the board say them: open ones, and the merged ones a board still
       * shows, which can be ready again; each the home shows (`onHome`). What
       * the home, the edge, the Dock's badge and the notifications count is
       * read from these, so none can say a task waits where its card doesn't.
       */
      const homeTasks = (cached = false) =>
        Effect.gen(function* () {
          const sessions = yield* Sessions
          const changes = yield* Changes
          const rows = yield* homeRows(instance.deviceId, SETTLED_SHOWN, cached, AT_ONCE)
          const active = new Set((yield* sessions.onTasks).map((one) => one.taskId))
          // Give other calls a turn between cards. Keep the original history window for pruning worktree facts.
          const tasks = yield* readHomeCards(rows, AT_ONCE, (row) =>
            Effect.gen(function* () {
              if (!row.candidate && !active.has(row.id) && !(yield* changes.openingNext(row.id))) return []
              const read = yield* cached ? getProjected(row) : onBoard(row)
              return read.flatMap((task) => (onHome(task) ? [{ ...task, projectId: row.projectId }] : []))
            }),
          )
          return { open: new Set(rows.map((row) => row.id)), tasks: tasks.flat() }
        })

      /**
       * The home: every project, and across them what waits on the person,
       * what runs, and what the loop did since `since`, or since they last left
       * the home here, or, before they ever did, over the last day.
       */
      const home = (since?: string, deviceId: string = instance.deviceId, cached = false) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const at = yield* cached ? cursor : readAt
          const [device] = yield* sql<{
            looked: string | null
          }>`SELECT home_looked_at AS looked FROM devices WHERE id = ${deviceId}`
          const looked = device?.looked ?? null
          const from = since ?? looked ?? new Date((yield* Clock.currentTimeMillis) - FIRST_LOOK).toISOString()
          const [{ open, tasks }, calls, events, projectList] = yield* Effect.all(
            [homeTasks(cached), callsIn(null), eventsSince(from, cached), projects],
            { concurrency: cached ? 'unbounded' : 1 },
          )
          // What is kept of a task's worktrees goes once it is settled: the home reads every open one.
          forget((owner) => !open.has(owner.taskId))
          return {
            cursor: at,
            looked,
            since: from,
            tasks,
            calls: calls.map((one) => ({ ...one.call, projectId: one.projectId })),
            events,
            projects: projectList.projects,
          } satisfies HomeSnapshot
        })

      /**
       * What the loop did since `from`, newest first, never what the person
       * did: each step's result, each usage limit and quiet step it dealt with,
       * and the permission asks the projects' rules answered, counted.
       */
      const eventsSince = (from: string, cached: boolean) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const readEvents = sql<{
            id: string
            sequence: number
            kind: string
            content: string
            createdAt: string
            projectId: string
            taskId: string
            threadId: string
            slug: string
            title: string
          }>`
            SELECT i.id, i.sequence, i.kind, i.content, i.created_at, i.project_id, k.id AS task_id, t.id AS thread_id, k.slug, k.title
            FROM thread_items i JOIN threads t ON t.id = i.thread_id AND t.kind = 'task' JOIN tasks k ON k.id = t.task_id
            JOIN projects p ON p.id = i.project_id
            WHERE p.archived_at IS NULL AND i.created_at > ${from}
              AND (i.kind = 'step_result' OR (i.kind = 'notice' AND json_extract(i.content, '$.about') = 'stall'))
            ORDER BY i.created_at DESC, i.sequence DESC LIMIT ${EVENTS}`
          const items = yield* cached ? reader.read(readEvents) : readEvents
          const events: Array<HomeEvent> = items.flatMap((row): ReadonlyArray<HomeEvent> => {
            const base = {
              id: row.id,
              at: row.createdAt,
              projectId: row.projectId,
              task: { id: row.taskId, threadId: row.threadId, slug: row.slug, title: row.title },
            }
            const item = itemOf({ ...row, agentId: null, inputState: null, disposition: null, decision: null })
            if (item?.kind === 'step_result') return [{ ...base, kind: 'step', result: item.content }]
            if (item?.kind !== 'notice') return []
            const about = text(JSON.parse(row.content), 'about') === 'stall' ? 'stall' : 'limit'
            return [{ ...base, kind: 'dealt', about, title: item.content.title, description: item.content.description }]
          })
          // Each automatic answer counted under whoever made it, never the person's own answers.
          const answered = yield* sql<{ actorId: string; count: number; first: string }>`
            SELECT d.decided_by_actor_id AS actor_id, count(*) AS count, min(d.decided_at) AS first
            FROM decisions d JOIN projects p ON p.id = d.project_id
            WHERE p.archived_at IS NULL AND d.permission_request_id IS NOT NULL
              AND d.decided_by_actor_id IN (${instance.systemId}, ${instance.coordinatorId}) AND d.decided_at > ${from}
            GROUP BY d.decided_by_actor_id`
          for (const group of answered) {
            const by = group.actorId === instance.coordinatorId ? 'coordinator' : 'rules'
            events.push({ kind: 'answered', id: `answered:${by}:${from}`, by, at: group.first, count: group.count })
          }
          return events
        })

      /**
       * A page of a task's thread reaches back to the start of the round its
       * first item is in, so it never opens partway through the lead's work
       * on one ask: to the latest ask at or before that item, or to the
       * thread's start where there is none, at most ROUND_REACH items further.
       * `earlier` then says whether anything comes before its new first item.
       */
      const fromRound = (threadId: string, page: { readonly items: ReadonlyArray<ItemRow>; readonly earlier: boolean }) =>
        Effect.gen(function* () {
          const [first] = page.items
          if (first === undefined || !page.earlier) return page
          const sql = yield* SqlClient.SqlClient
          const [ask] = yield* sql<{ sequence: number }>`
            SELECT i.sequence FROM thread_items i LEFT JOIN user_inputs u ON u.id = i.user_input_id
            WHERE i.thread_id = ${threadId} AND i.sequence <= ${first.sequence} AND (${sql.unsafe(ROUND_ASK)})
            ORDER BY i.sequence DESC LIMIT 1`
          if (ask?.sequence === first.sequence) return page
          const back = yield* itemRows(threadId, {
            before: first.sequence,
            ...(ask === undefined ? {} : { from: ask.sequence }),
            limit: ROUND_REACH,
          })
          const items = [...back.items, ...page.items]
          const { earlier } = yield* itemRows(threadId, { before: items[0]?.sequence ?? first.sequence, limit: 0 })
          return { items, earlier }
        })

      /**
       * A small change's card, read from the task as it stands (the fast lane,
       * README section 6): its plan's start, the lead's report, the pull
       * request's checks and merge, and the review its merge started. Nothing
       * is stored for it, so it never goes stale; null where the thread isn't
       * a task's, or the task is no small change.
       */
      const smallChangeOfThread = (threadId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [task] = yield* sql<{
            id: string
            title: string
            slug: string
            projectId: string
            createdAt: string
            startedAt: string | null
          }>`
            SELECT k.id, k.title, k.slug, k.project_id AS projectId, k.created_at AS createdAt,
              (SELECT min(r.created_at) FROM runs r WHERE r.task_id = k.id) AS startedAt
            FROM threads t JOIN tasks k ON k.id = t.task_id WHERE t.id = ${threadId} AND t.kind = 'task'`
          if (task === undefined) return undefined
          const [plan] = yield* sql<{ parameters: string; proposedAt: string }>`
            SELECT parameters, proposed_at AS proposedAt FROM task_plans WHERE task_id = ${task.id}
            ORDER BY proposed_at DESC, rowid DESC LIMIT 1`
          const small = smallChangeOf(plan?.parameters ?? null)
          if (small === undefined) return undefined
          const [changeRow] = yield* sql<{ product: string; snapshot: string; listening: number }>`
            SELECT product, snapshot, listening FROM external_links WHERE task_id = ${task.id} AND kind = 'change'
            ORDER BY created_at DESC, rowid DESC LIMIT 1`
          const change = changeRow === undefined ? null : changeOf(parse(changeRow.snapshot), changeRow.product, changeRow.listening === 1)
          const [reviewed] = yield* sql<{ taskId: string; slug: string; title: string; threadId: string }>`
            SELECT k.id AS taskId, k.slug, k.title, t.id AS threadId
            FROM external_links x JOIN tasks k ON k.id = x.task_id JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            WHERE x.kind = 'review' AND x.url = ${change?.url ?? ''}
            ORDER BY k.created_at DESC, k.rowid DESC LIMIT 1`
          const [review] = yield* sql<{
            state: string
            findings: number
            verdict: string | null
            bringsBack: string | null
            updatedAt: string
          }>`
            SELECT state, json_array_length(findings) AS findings, verdict, json_extract(reviewer, '$.bringsBack') AS bringsBack,
              updated_at AS updatedAt FROM merge_reviews
            WHERE url = ${change?.url ?? ''}`
          const [beforeReview] =
            small.afterMerge || small.review == null || small.review.skipped
              ? []
              : yield* sql<{
                  state: string
                  endedAt: string | null
                  verdict: string | null
                  skipped: number | null
                  findings: number | null
                }>`
            SELECT a.state, a.ended_at, json_extract(a.output, '$.verdict') AS verdict, json_extract(a.output, '$.skipped') AS skipped,
              json_array_length(a.output, '$.findings') AS findings FROM node_attempts a JOIN nodes n ON n.id = a.node_id
            JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
            WHERE r.task_id = ${task.id} AND n.node_key = 'review' ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1`
          // Where the full task's review stands: its draft, where it drafted one, else whether its run is still going.
          const [draft] =
            reviewed === undefined
              ? []
              : yield* sql<{ suggested: string; comments: number; at: string }>`
            SELECT json_extract(content, '$.suggested') AS suggested, json_array_length(content, '$.comments') AS comments,
              created_at AS at
            FROM thread_items WHERE thread_id = ${reviewed.threadId} AND kind = 'review_draft' ORDER BY sequence DESC LIMIT 1`
          const [reviewRun] =
            reviewed === undefined || draft !== undefined
              ? []
              : yield* sql<{ state: string }>`
            SELECT state FROM runs WHERE task_id = ${reviewed.taskId} ORDER BY created_at DESC LIMIT 1`
          const externalReviewBefore =
            reviewed === undefined
              ? undefined
              : draft !== undefined
                ? draft.suggested !== 'approved' && draft.comments > 0
                  ? { state: 'found' as const, findings: draft.comments, at: draft.at }
                  : { state: 'clear' as const, findings: 0, at: draft.at }
                : reviewRun === undefined || reviewRun.state === 'running'
                  ? { state: 'running' as const, findings: 0, at: null }
                  : { state: 'stopped' as const, findings: 0, at: null }

          // Ordinary Small changes use their own before-Ship pass, without creating a separate full-task review. Held/asked
          // attempts keep the truthful step text; the card's adapter renders them waiting rather than claiming it is reading.
          const ownReviewBefore =
            beforeReview === undefined || beforeReview.state === 'held' || beforeReview.state === 'waiting_attention'
              ? undefined
              : {
                  state:
                    beforeReview.state === 'admitted' || beforeReview.state === 'running'
                      ? ('running' as const)
                      : beforeReview.state === 'succeeded' && beforeReview.verdict === 'pass'
                        ? ('clear' as const)
                        : beforeReview.state === 'succeeded' && beforeReview.verdict === 'changes_requested'
                          ? ('found' as const)
                          : ('stopped' as const),
                  findings: beforeReview.findings ?? 0,
                  at: beforeReview.endedAt,
                }
          // What its review after the merge brings back: as the rule and its own word say now, and once owed, as it was kept then.
          const rule = yield* afterMergeNow(task.id)
          const holds: AfterMergeRule = review === undefined ? rule.holds : review.bringsBack === 'all' ? 'all' : 'major'
          const [reported] = yield* sql<{ at: string }>`
            SELECT created_at AS at FROM thread_items WHERE thread_id = ${threadId} AND kind = 'step_result'
              AND json_extract(content, '$.step') = 'implement' ORDER BY sequence LIMIT 1`
          const [checks] = yield* sql<{ at: string }>`
            SELECT created_at AS at FROM thread_items WHERE thread_id = ${threadId} AND kind = 'arrival'
              AND json_extract(content, '$.kind') = 'checks' AND coalesce(json_extract(content, '$.failed'), 0) = 0
            ORDER BY sequence DESC LIMIT 1`
          const [merged] = yield* sql<{ at: string }>`
            SELECT created_at AS at FROM thread_items WHERE thread_id = ${threadId} AND kind = 'arrival'
              AND json_extract(content, '$.kind') = 'merged' ORDER BY sequence DESC LIMIT 1`
          // Its review's report, where its findings are: the latest review report in this thread on the change that merged.
          const [verdict] =
            review === undefined
              ? []
              : yield* sql<{ id: string }>`
            SELECT id FROM thread_items WHERE thread_id = ${threadId} AND kind = 'step_result'
              AND json_extract(content, '$.step') = 'review' AND json_extract(content, '$.afterMerge.url') = ${change?.url ?? ''}
            ORDER BY sequence DESC LIMIT 1`
          // One file's line count where the lead left one: read from its worktree, or the pull request's numbers.
          const files =
            change !== null && change.changedFiles === 1
              ? yield* Effect.gen(function* () {
                  const [worktree] = yield* worktreesOf(task.id)
                  if (worktree?.baseCommit === null || worktree?.baseCommit === undefined) return []
                  return yield* changedFiles(worktree.path, worktree.baseCommit).pipe(Effect.orElseSucceed(() => []))
                })
              : []
          const words = changedWords({
            files,
            additions: change?.additions ?? null,
            deletions: change?.deletions ?? null,
            changedFiles: change?.changedFiles ?? null,
          })
          // Only checks its host doesn't require failed: they pass, as far as merging goes (#1117).
          const outcome = change === null ? 'none' : checkFailuresOf(change).outcome
          const passed = outcome === 'passed'
          const failed = outcome === 'failed'
          const afterMerge = change !== null && change.state === 'merged'
          const at = task.startedAt ?? plan?.proposedAt ?? task.createdAt
          // Only Make it a full task gives a small change a review task of its own (FastLane.makeFullTask).
          const reviewsBefore = reviewed !== undefined && !afterMerge
          const card: ThreadItem = {
            id: `small-change:${task.id}`,
            sequence: 0,
            agentId: null,
            createdAt: at,
            kind: 'small_change',
            content: {
              taskId: task.id,
              threadId,
              slug: task.slug,
              title: task.title,
              lead: {
                agentId: small.implement.agentId,
                model: small.implement.model,
                ...(small.implement.effort === undefined ? {} : { effort: small.implement.effort }),
              },
              skips: smallChangeSkips(reviewsBefore ? null : small.review, holds, small.afterMerge),
              reviewAfterMerge: small.afterMerge,

              steps: [
                { key: 'started', what: 'Started', at, done: true },
                {
                  key: 'changed',
                  what: reported === undefined ? 'Changing the code' : `Changed ${words}`,
                  at: reported?.at ?? null,
                  done: reported !== undefined,
                },
                ...(small.afterMerge || small.review == null || small.review.skipped ? [] : [beforeShipReviewStep(beforeReview)]),
                {
                  key: 'checks',
                  what: failed ? 'Checks failed' : passed ? 'Checks pass' : 'Checks',
                  at: checks?.at ?? null,
                  done: passed,
                },
                { key: 'merged', what: 'Merged', at: merged?.at ?? null, done: afterMerge },
                // Its review after the merge, in the task itself (MergeReviews.ts).
                ...(review === undefined
                  ? []
                  : [
                      {
                        key: 'review' as const,
                        what:
                          review.state === 'found'
                            ? `Review found ${review.findings}`
                            : review.state === 'owed' || review.state === 'running'
                              ? 'Reviewing'
                              : review.state === 'stopped'
                                ? 'Review stopped'
                                : review.state === 'clear' && review.verdict === 'changes_requested' && review.findings > 0
                                  ? 'Reviewed, nothing major'
                                  : 'Reviewed',
                        at: review.state === 'owed' || review.state === 'running' ? null : review.updatedAt,
                        done: review.state !== 'owed' && review.state !== 'running',
                      },
                    ]),
              ],
              change,
              ...(reviewed === undefined || !afterMerge
                ? {}
                : { review: { taskId: reviewed.taskId, slug: reviewed.slug, threadId: reviewed.threadId, title: reviewed.title } }),
              ...(reviewed === undefined || externalReviewBefore === undefined
                ? {}
                : {
                    fullTask: { taskId: reviewed.taskId, slug: reviewed.slug, threadId: reviewed.threadId, title: reviewed.title },
                    reviewBefore: externalReviewBefore,
                  }),
              ...(ownReviewBefore === undefined || reviewed !== undefined ? {} : { reviewBefore: ownReviewBefore }),
              ...(small.afterMerge || review !== undefined ? { afterMerge: { project: rule.project, task: rule.task, holds } } : {}),
              reviewer:
                small.review === null || (!small.afterMerge && small.review.skipped)
                  ? null
                  : { agentId: small.review.agentId, model: small.review.model ?? null },
              ...(review === undefined
                ? {}
                : {
                    reviewAfter: {
                      state:
                        review.state === 'found'
                          ? ('found' as const)
                          : review.state === 'owed' || review.state === 'running'
                            ? ('running' as const)
                            : review.state === 'stopped' || review.state === 'fixing' || review.state === 'left'
                              ? review.state
                              : review.verdict === 'changes_requested' && review.findings > 0
                                ? ('quiet' as const)
                                : ('clear' as const),
                      findings: review.findings ?? 0,
                      at: review.state === 'owed' || review.state === 'running' ? null : review.updatedAt,
                      item: verdict?.id ?? null,
                    },
                  }),
            },
          }
          return card
        })

      /** A page of a thread's items, as screens show them; a task's starts at a round (`fromRound`). */
      const pageOf = (
        threadId: string,
        page: {
          readonly before?: number
          readonly limit?: number
          readonly from?: number
          readonly until?: number
          readonly open?: boolean
        },
        rounds = false,
      ) =>
        Effect.gen(function* () {
          // A page ends before `until`, and before the one asked for, whichever is first.
          const before = page.until === undefined ? page.before : Math.min(page.before ?? page.until, page.until)
          const read = yield* itemRows(threadId, {
            ...(before === undefined ? {} : { before }),
            ...(page.from === undefined ? {} : { from: page.from }),
            ...(page.open === true ? { open: true } : {}),
            limit: page.limit ?? PAGE,
          })
          const { items, earlier } = rounds ? yield* fromRound(threadId, read) : read
          const shown = yield* Effect.forEach(items, (row) => (row.kind === 'task' ? cardOf(row) : Effect.succeed(itemOf(row))), {
            concurrency: AT_ONCE,
          })
          // A small change's card opens its thread, where the person meets it first: read from the task, so it is current.
          const card = page.before === undefined ? yield* smallChangeOfThread(threadId) : undefined
          const all = [...(card === undefined ? [] : [card]), ...shown.flatMap((item) => (item === undefined ? [] : [item]))]
          return { items: all, earlier, turns: yield* turnsOf(all) }
        })

      /**
       * A task's review after a merge that the card says: one whose findings wait on the person first, else one under way or
       * owed; undefined where none is.
       */
      const afterMergeOf = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<{ url: string; number: number | null; state: string; findings: number; prefix: string | null }>`
            SELECT r.url, r.number, r.state, json_array_length(r.findings) AS findings,
              (SELECT json_extract(l.snapshot, '$.words.prefix') FROM external_links l WHERE l.url = r.url AND l.task_id = r.task_id LIMIT 1) AS prefix
            FROM merge_reviews r WHERE r.task_id = ${taskId} AND r.state IN ('owed', 'running', 'found')
            ORDER BY r.state = 'found' DESC, r.updated_at DESC LIMIT 1`
          if (row === undefined) return undefined
          return {
            url: row.url,
            words: row.number === null ? 'the pull request' : `${row.prefix ?? '#'}${row.number}`,
            state: row.state === 'found' ? ('found' as const) : ('running' as const),
            findings: row.state === 'found' ? row.findings : 0,
          }
        })

      /** Where the time went of each turn the items came in, that kept it (turnTimes.ts). */
      const turnsOf = (items: ReadonlyArray<ThreadItem>) =>
        Effect.gen(function* () {
          const ids = [...new Set(items.flatMap((item) => (item.turn === undefined ? [] : [item.turn])))]
          if (ids.length === 0) return []
          const sql = yield* SqlClient.SqlClient
          const rows = yield* sql<{ id: string; timings: string | null }>`
            SELECT id, timings FROM turn_deliveries WHERE id IN ${sql.in(ids)} AND timings IS NOT NULL`
          return rows.flatMap((row): Array<TurnTime> => {
            const timings = timingsFrom(row.timings)
            return timings === null ? [] : [{ id: row.id, ...timings }]
          })
        })

      /**
       * A task's rounds of work as its graph had them (`graph.ts`): its newest runs, their steps and each step's tries with the
       * agent each ran on, what each began with and when a change added to it, what started each follow-up, and whether the
       * run under way ends in publishing, as `conclude` would decide it now.
       */
      const graphFor = (projectId: string, taskId: string, threadId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const runs = yield* sql<{
            id: string
            planId: string | null
            createdAt: string
            endedAt: string | null
            parameters: string
            executionId: string
          }>`
            SELECT * FROM (
              SELECT r.id, r.plan_id, r.created_at, r.ended_at, r.parameters, e.id AS execution_id, r.rowid AS n
              FROM runs r JOIN workflow_executions e ON e.run_id = r.id WHERE r.task_id = ${taskId}
              ORDER BY r.created_at DESC, r.rowid DESC LIMIT ${GRAPH_ROUNDS}
            ) ORDER BY created_at, n`
          if (runs.length === 0) return []
          const executions = runs.map((one) => one.executionId)
          const [tries, revisions] = yield* Effect.all(
            [
              sql<{
                id: string
                executionId: string
                nodeKey: string
                iteration: number
                state: string
                tryState: string | null
                holdReason: string | null
                agentId: string | null
                model: string | null
                startedAt: string | null
                endedAt: string | null
              }>`
                SELECT n.id, n.execution_id, n.node_key, n.iteration, n.state, a.state AS try_state, a.hold_reason, s.agent_id,
                  -- The model it ran on, as its session's last turn in it was given: a session's own is what it is on now, and
                  -- a switch would move what it did before to the new one; else that, as for a try not given a turn yet. The
                  -- person's turn that opens a follow-up comes just before its first step does, and is marked as that step's.
                  COALESCE((
                    SELECT t.model FROM turn_deliveries t
                    WHERE t.provider_session_id = a.provider_session_id AND t.model IS NOT NULL
                      AND (t.node_attempt_id = a.id
                        OR (t.requested_at >= a.admitted_at AND (a.ended_at IS NULL OR t.requested_at <= a.ended_at)))
                    ORDER BY t.requested_at DESC, t.rowid DESC LIMIT 1
                  ), s.model) AS model,
                  a.started_at, a.ended_at
                FROM nodes n LEFT JOIN node_attempts a ON a.node_id = n.id LEFT JOIN provider_sessions s ON s.id = a.provider_session_id
                WHERE ${sql.in('n.execution_id', executions)}
                ORDER BY n.created_at, n.iteration, n.rowid, a.attempt_number`,
              sql<{ executionId: string; cause: string; graph: string; createdAt: string }>`
                SELECT execution_id, cause, graph, created_at FROM execution_graph_revisions
                WHERE ${sql.in('execution_id', executions)} ORDER BY revision`,
            ],
            { concurrency: 'unbounded' },
          )
          const decodeSteps = Schema.decodeUnknownOption(GraphSteps)
          const isKey = Schema.is(NodeKey)
          const shaped = yield* Effect.forEach(runs, (run, index) =>
            Effect.gen(function* () {
              const parameters = yield* Schema.decodeUnknownEffect(Schema.fromJsonString(PlanParameters))(run.parameters).pipe(
                Effect.orElseSucceed(() => null),
              )
              const mine = revisions.filter((one) => one.executionId === run.executionId)
              const began = Option.match(decodeSteps(mine[0]?.graph), {
                onNone: () => [],
                onSome: (graph) => (graph.steps ?? []).filter((one) => one.skipped !== true).map((one) => one.key),
              })
              // A run under way publishes as `conclude` would decide now: a follow-up only where it was made a change in.
              const here = parameters?.here === true
              const publishes =
                run.endedAt === null &&
                parameters !== null &&
                (run.planId !== null || parameters.publishes === true || parameters.ships !== undefined) &&
                (parameters.end ??
                  (here ? null : yield* (yield* Changes).endFor(projectId, taskId).pipe(Effect.orElseSucceed(() => null)))) !== null
              // What started a follow-up: the person's message, or what the coordinator passed on, after the round before began.
              const before = runs[index - 1]?.createdAt ?? ''
              const ships = parameters?.ships !== undefined
              // A Ship is started by the person's press, not by what they said last.
              const [said] =
                run.planId === null && !ships
                  ? yield* sql<{ id: string; kind: string; content: string }>`
                      SELECT id, kind, content FROM thread_items
                      WHERE thread_id = ${threadId} AND created_at <= ${run.createdAt} AND created_at > ${before}
                        AND (kind = 'user_message' OR (kind = 'notice' AND json_extract(content, '$.role') = 'relayed'))
                      ORDER BY sequence DESC LIMIT 1`
                  : []
              const steps: StepRow[] = []
              for (const row of tries) {
                if (row.executionId !== run.executionId || !isKey(row.nodeKey)) continue
                const one =
                  row.tryState === null
                    ? []
                    : [
                        {
                          state: row.tryState,
                          hold: row.holdReason,
                          agentId: row.agentId,
                          model: row.model,
                          startedAt: row.startedAt,
                          endedAt: row.endedAt,
                        },
                      ]
                const had = steps.at(-1)
                if (had?.id === row.id) steps[steps.length - 1] = { ...had, tries: [...had.tries, ...one] }
                else steps.push({ id: row.id, key: row.nodeKey, iteration: row.iteration, state: row.state, tries: one })
              }
              return {
                id: run.id,
                planId: run.planId,
                createdAt: run.createdAt,
                endedAt: run.endedAt,
                planned: parameters?.steps ?? [],
                publishes,
                ...(ships ? { ships: true } : {}),
                began,
                changedAt: mine.find((one) => one.cause === 'patch')?.createdAt ?? null,
                said: said === undefined ? null : saidOf(said),
                steps,
              } satisfies RunRows
            }),
          )
          // Each helper on the round it started in, a lane of its model's on the Graph face (ADR-087).
          const rounds = graphOf(shaped)
          const helpers = yield* sql<{
            id: string
            name: string
            agentId: string
            model: string | null
            state: 'working' | 'done' | 'stopped' | 'failed'
            startedAt: string
            endedAt: string | null
          }>`SELECT id, name, agent_id, model, state, started_at, ended_at FROM helpers WHERE task_id = ${taskId} ORDER BY started_at`
          if (helpers.length === 0) return rounds
          return rounds.map((round, index) => {
            const next = rounds[index + 1]
            const its = helpers.filter(
              (helper) => (index === 0 || helper.startedAt >= round.createdAt) && (next === undefined || helper.startedAt < next.createdAt),
            )
            return its.length === 0 ? round : { ...round, helpers: its }
          })
        })

      /** A task's thread: its head, and a page of its items; `fresh` reads the files it changed from git, whatever is kept. */
      const thread = (threadId: string, page: { readonly before?: number; readonly limit?: number; readonly fresh?: boolean } = {}) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const at = yield* readAt
          const [head] = yield* sql<{
            threadId: string
            projectId: string
            projectName: string
            taskId: string
            title: string
            description: string
            request: string | null
            slug: string
            state: string
            branch: string | null
            worktree: string | null
            baseRef: string | null
            baseCommit: string | null
            settledAt: string | null
            resolveConflicts: number | null
            projectResolves: number | null
            allowEverything: number
            projectAllows: number | null
            madeChangeAt: string | null
          }>`
            SELECT t.id AS thread_id, p.id AS project_id, p.name AS project_name, k.id AS task_id, k.title, k.description, k.request, k.slug, k.state,
              k.settled_at, ${sql.unsafe(SHOWN_BRANCH)}, w.path AS worktree, w.base_ref, w.base_commit, k.resolve_conflicts,
              (SELECT e.occurred_at FROM record_events e WHERE e.aggregate_type = 'task' AND e.aggregate_id = k.id AND e.type = 'task.made_change'
                ORDER BY e.sequence DESC LIMIT 1) AS made_change_at,
              (SELECT json_extract(r.rules, '$.resolveConflicts') FROM policies r WHERE r.project_id = p.id ORDER BY r.revision DESC LIMIT 1) AS project_resolves,
              k.allow_everything, ${sql.unsafe(PROJECT_ALLOWS('p.id'))} AS project_allows
            FROM threads t JOIN tasks k ON k.id = t.task_id JOIN projects p ON p.id = t.project_id
            LEFT JOIN workspaces w ON w.id = (SELECT f.id FROM workspaces f JOIN repository_bindings fb ON fb.id = f.binding_id WHERE f.task_id = k.id AND f.device_id = ${instance.deviceId} ORDER BY fb.created_at, fb.rowid LIMIT 1)
            WHERE t.id = ${threadId} AND t.kind = 'task'`
          if (head === undefined) return yield* new NotFound({ kind: 'task thread', id: threadId })
          const sentWith = yield* sql<{ content: string }>`
            SELECT ti.content FROM task_request_inputs r JOIN thread_items ti ON ti.user_input_id = r.user_input_id AND ti.kind = 'user_message'
            WHERE r.task_id = ${head.taskId} ORDER BY r.position, ti.sequence`
          const requestPictures = sentWith.flatMap((row) => picturesOf(field(parse(row.content), 'pictures')))
          const requestFiles = sentWith.flatMap((row) =>
            Option.getOrElse(decodeAttached(field(parse(row.content), 'files') ?? []), () => []),
          )
          // What the store says comes first, together, so it is as of the cursor; git after.
          const { items, earlier, turns } = yield* pageOf(threadId, page, true)
          // Its steps' reports, whatever page they're on: the task's finished view is read from the lead's, its graph from all.
          const { reports, gallery } = yield* sql.withTransaction(
            Effect.gen(function* () {
              const reports = (yield* itemRows(threadId, { reports: true, limit: REPORTS })).items.map(itemOf)
              return { reports, gallery: yield* evidenceGallery(threadId) }
            }),
          )
          // The tasks its lead started, all of them: its thread's page may not reach the line that says so.
          const started = yield* sql<{ taskId: string; slug: string; title: string; threadId: string }>`
            SELECT k.id AS task_id, k.slug AS slug, k.title AS title, t.id AS thread_id
            FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            WHERE k.parent_task_id = ${head.taskId} ORDER BY k.created_at, k.id`
          const attention = yield* sql<{
            id: string
            kind: string
            payload: string
            createdAt: string
            askerAgentId: string | null
            askerModel: string | null
          }>`
            SELECT a.id, a.kind, a.payload, a.created_at, (SELECT agent_id FROM provider_sessions WHERE id = json_extract(a.payload, '$.sessionId')) AS asker_agent_id,
              (SELECT model FROM provider_sessions WHERE id = json_extract(a.payload, '$.sessionId')) AS asker_model
            FROM attention_requests a WHERE a.task_id = ${head.taskId} AND a.state = 'open' ORDER BY a.created_at`
          // Since when the step it is on has run, or been held.
          const [onStep] = yield* sql<{ admittedAt: string }>`
            SELECT a.admitted_at FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
            JOIN runs r ON r.id = e.run_id
            WHERE r.id = (SELECT id FROM runs WHERE task_id = ${head.taskId} ORDER BY created_at DESC LIMIT 1)
              AND a.state IN ('admitted', 'running', 'held') ORDER BY a.admitted_at DESC LIMIT 1`
          // Where it stands, from its card, which shows its links too: the header reads those with git, below.
          // Its links are read first and given to it: its kind, and where it opens, depend on its pull requests.
          const links = yield* linksOf(head.taskId)
          const sessions = yield* Sessions
          const [found, session, accepting] = yield* Effect.all(
            [keptCard(head.taskId, links), sessionOf(threadId), sessions.placement(threadId)],
            { concurrency: 'unbounded' },
          )
          const card: TaskCard | undefined = found
          // The last lead that actually started, for its account or a thread that has no plan. A failed replacement isn't its lead.
          const [last] = yield* sql<{ agentId: string; model: string | null; account: string | null }>`
            SELECT s.agent_id, s.model, a.name AS account FROM provider_sessions s LEFT JOIN agent_accounts a ON a.id = s.account_id
            WHERE s.thread_id = ${threadId} AND (s.id = ${session?.held === true ? session.id : ''} OR EXISTS (
              SELECT 1 FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id
                AND f.type = 'provider_session.active'))
            ORDER BY s.started_at DESC, s.rowid DESC LIMIT 1`
          const planned = card?.plan?.steps.find((step) => step.key === 'implement')
          // What the person can do to it as a whole, from where it stands.
          const standing = yield* standingOf(head.taskId)
          // Its folder, removed once it finished or on its way back (ADR-056).
          const folder = yield* folderOf(head.taskId)
          // Whether its run under way still has a review to come or under way, which the person can skip (ADR-034).
          const [reviewing] = yield* sql<{ left: number }>`
            SELECT count(*) AS left FROM runs r, json_each(r.parameters, '$.steps') s
            WHERE r.id = (SELECT id FROM runs WHERE task_id = ${head.taskId} ORDER BY created_at DESC, rowid DESC LIMIT 1)
              AND r.state = 'running' AND json_extract(s.value, '$.key') = 'review' AND NOT json_extract(s.value, '$.skipped')`
          const graph = yield* Effect.option(graphFor(head.projectId, head.taskId, threadId))
          // Looked at, its branches' remotes are asked where they are, and it is read again once they say.
          if (page.fresh === true) yield* (yield* Changes).askRemotes(head.taskId)
          // What git says of its worktrees, and its host, read at the same time.
          const [said, host] = yield* Effect.all(
            [gitOf(head.taskId, { changed: true, here: true, fresh: page.fresh === true }), hostOf(head.projectId)],
            {
              concurrency: 'unbounded',
            },
          )
          // What it used of each account its agents ran on: a reading that fails leaves it out, never the thread (ADR-084).
          const usage = yield* spendingOf({ taskId: head.taskId }).pipe(Effect.orElseSucceed(() => []))
          // Its lead's helpers at work (ADR-087), each on its change.
          const helpersAtWork = yield* sql<{ id: string; name: string; change: string | null; agentId: string; model: string | null }>`
            SELECT h.id, h.name, w.name AS change, h.agent_id, h.model FROM helpers h LEFT JOIN workspaces w ON w.id = h.workspace_id
            WHERE h.task_id = ${head.taskId} AND h.state = 'working' ORDER BY h.started_at`
          // Its changes, where it holds several: each with its stack, its wait, its pull request, what waits for Ship and its helper.
          const lineRows = yield* sql<{
            id: string
            name: string | null
            branch: string
            stackedOn: string | null
            waitsFor: string | null
            url: string | null
            helper: string | null
          }>`
            SELECT w.id, w.name, w.branch,
              (SELECT coalesce(o.name, o.branch) FROM workspaces o WHERE o.task_id = w.task_id AND o.binding_id = w.binding_id
                AND o.branch = w.toward AND o.id <> w.id LIMIT 1) AS stacked_on,
              (SELECT coalesce(o.name, o.branch) FROM workspaces o WHERE o.id = w.waits_for) AS waits_for,
              (SELECT c.pull_request_url FROM repository_changes c WHERE c.workspace_id = w.id AND c.pull_request_url IS NOT NULL
                ORDER BY c.created_at DESC, c.rowid DESC LIMIT 1) AS url,
              (SELECT h.name FROM helpers h WHERE h.task_id = w.task_id AND h.workspace_id = w.id AND h.state = 'working'
                ORDER BY h.started_at LIMIT 1) AS helper
            FROM workspaces w
            WHERE w.task_id = ${head.taskId} AND w.access = 'write' AND w.reviewing IS NULL AND w.state IN ('ready', 'away')
            ORDER BY w.created_at, w.rowid`
          // The route its Ship takes when pressed without one, while something waits for Ship (held, or commits for a pull request
          // still to open, as the card reads it): the same the press takes (shipRoute.ts).
          const toShip =
            card?.held !== undefined ||
            shipsToOpen({
              end: card?.plan?.end ?? null,
              open: false,
              commits: links.changes.length === 0 ? said.commits : (card?.unshipped?.commits ?? 0),
            })
          const shipRoute = toShip
            ? yield* taskShipRoute(yield* Changes, head.taskId).pipe(Effect.orElseSucceed(() => undefined))
            : undefined
          // Its Ship under way: the route, as changed since, and the stop it is at. One whose step waits for the person (a push
          // that failed, to try again) isn't: it does nothing until they answer, and its card says so, not a stop it is at.
          const [shipRun] = yield* sql<{ parameters: string; step: string | null; stepState: string | null }>`
            SELECT r.parameters,
              (SELECT n.node_key FROM node_attempts a JOIN nodes n ON n.id = a.node_id WHERE n.execution_id = e.id
                AND a.state IN ('admitted', 'running', 'held', 'waiting_attention') ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1) AS step,
              (SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id WHERE n.execution_id = e.id
                AND a.state IN ('admitted', 'running', 'held', 'waiting_attention') ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1)
                AS step_state
            FROM runs r JOIN workflow_executions e ON e.run_id = r.id
            WHERE r.id = (SELECT id FROM runs WHERE task_id = ${head.taskId} ORDER BY created_at DESC, rowid DESC LIMIT 1)
              AND r.state = 'running' AND json_type(r.parameters, '$.ships') = 'object'`
          const shipping =
            shipRun === undefined || shipRun.stepState === 'waiting_attention'
              ? undefined
              : shipUnderWayOf(shipRun.parameters, shipRun.step)
          // Several changes, by name: one in several repositories is one change, with its row there as it was.
          const severalChanges = new Set(lineRows.map((row) => row.name ?? '')).size > 1
          const waitingLines = !severalChanges
            ? new Set<string>()
            : new Set((yield* (yield* Changes).waitingChanges(head.taskId).pipe(Effect.orElseSucceed(() => []))).map((one) => one.id))
          // A move between a worktree and Local that waits: where to, why, and what it asks of the person, as last said.
          const [moving] = yield* sql<{ to: 'worktree' | 'checkout'; why: string | null; branch: string | null; head: string | null }>`
            SELECT w.moving_to AS "to", json_extract(e.payload, '$.why') AS why, json_extract(e.payload, '$.seen.branch') AS branch,
              json_extract(e.payload, '$.seen.head') AS head
            FROM workspaces w LEFT JOIN record_events e ON e.rowid = (
              SELECT max(x.rowid) FROM record_events x
              WHERE x.aggregate_type = 'workspace' AND x.aggregate_id = w.id AND x.type = 'workspace.move_waits')
            WHERE w.task_id = ${head.taskId} AND w.moving_to IS NOT NULL LIMIT 1`
          // An artifact's own chat opens as the artifact (ADR-104, "Talking to an artifact"): the canvas it is about.
          const [artifact] = yield* sql<{ artifactChat: number; artifactCanvasId: string | null }>`
            SELECT artifact_chat, artifact_canvas_id FROM tasks WHERE id = ${head.taskId}`
          return {
            threadId,
            accepting,
            cursor: at,
            usage,
            project: { id: head.projectId, name: head.projectName },
            host,
            task: {
              id: head.taskId,
              goal: yield* readGoal(threadId),
              title: head.title,
              description: head.description,
              request: head.request,
              ...(requestPictures.length === 0 ? {} : { requestPictures }),
              ...(requestFiles.length === 0 ? {} : { requestFiles }),
              slug: head.slug,
              state: head.state,
              branch: head.branch,
              worktree: head.worktree,
              ...(card?.local === true ? { local: true } : {}),
              ...(card?.scratch === true ? { scratch: true } : {}),
              ...(artifact?.artifactChat === 1 ? { artifact: { canvasId: artifact.artifactCanvasId } } : {}),
              ...(!severalChanges
                ? {}
                : {
                    lines: lineRows.map((one) => ({
                      id: one.id,
                      name: one.name ?? one.branch,
                      branch: one.branch,
                      stackedOn: one.stackedOn,
                      waitsFor: one.waitsFor,
                      url: one.url,
                      waiting: waitingLines.has(one.id),
                      helper: one.helper,
                    })),
                  }),
              ...(helpersAtWork.length === 0
                ? {}
                : {
                    helpers: helpersAtWork.map((one) => ({
                      id: one.id,
                      name: one.name,
                      change: one.change,
                      model: one.model ?? one.agentId,
                    })),
                  }),
              ...(moving === undefined
                ? {}
                : {
                    moving: {
                      to: moving.to,
                      why: moving.why ?? '',
                      ...(moving.head === null ? {} : { seen: { branch: moving.branch, head: moving.head } }),
                    },
                  }),
              ...(card?.waitsForCheckout == null ? {} : { waitsForCheckout: card.waitsForCheckout }),
              ...(card?.waitsFor === undefined ? {} : { waitsFor: card.waitsFor }),
              ...(card?.waitedBy === undefined ? {} : { waitedBy: card.waitedBy }),
              ...(card?.toward === undefined ? {} : { toward: card.toward }),
              ...(folder === undefined ? {} : { folder }),
              baseRef: head.baseRef,
              phase: card?.phase ?? null,
              ...(card?.stopped == null ? {} : { stopped: card.stopped }),
              ...(card?.mergeable === true ? { mergeable: true as const } : {}),
              kind: card?.kind,
              handedBack: card?.handedBack ?? null,
              checksBack: card?.checksBack ?? null,
              conflictUnsent: card?.conflictUnsent ?? null,
              conflictUnchecked: card?.conflictUnchecked ?? null,
              madeChangeAt: head.madeChangeAt,
              waits: card?.waits ?? null,
              ...(card?.reconnects == null ? {} : { reconnects: card.reconnects }),
              ...(card?.externalWait == null ? {} : { externalWait: card.externalWait }),
              queued: card?.queued ?? null,
              ...(card?.place === undefined ? {} : { place: card.place }),
              // In Up next behind another of its tasks, continuing or in the line, or a plan waiting to start, the person can put it
              // first from here.
              ...((card?.inLine === true || card?.continues === true) && card.queued !== null
                ? (yield* placeOf(head.taskId))?.behind === true
                  ? { front: true }
                  : {}
                : card?.phase === 'planned' || card?.phase === 'held'
                  ? { front: true }
                  : {}),
              steps: card?.plan?.steps ?? [],
              end: card?.plan?.end ?? null,
              // Its graph is a part of its own: one that can't be read leaves the face out, not the thread.
              ...Option.match(graph, { onNone: () => ({}), onSome: (rounds) => ({ graph: rounds }) }),
              lead:
                planned !== undefined
                  ? {
                      agentId: planned.agentId,
                      model: planned.model,
                      account: planned.agentId === last?.agentId && planned.model === last.model ? last.account : null,
                    }
                  : last === undefined
                    ? null
                    : { agentId: last.agentId, model: last.model, account: last.account },
              step: card?.step ?? null,
              startedAt: card?.startedAt ?? null,
              stepAt: onStep?.admittedAt ?? null,
              settledAt: head.settledAt,
              ...links,
              unshipped: card?.unshipped ?? null,
              ...(card?.held === undefined ? {} : { held: card.held }),
              ...(card?.replied === undefined ? {} : { replied: card.replied }),
              ...(card?.afterMerge === undefined ? {} : { afterMerge: card.afterMerge }),
              // As the board reads it: a ready change whose branch holds nothing and whose pull request, if any, closed.
              ...(card?.phase === 'ready' &&
              card.kind === 'change' &&
              card.unshipped == null &&
              (card.change === null || card.change.state === 'closed') &&
              said.commits === 0 &&
              said.files.length === 0 &&
              (yield* Effect.flatMap(Changes, (changes) => changes.nothingBuilt(head.taskId)).pipe(Effect.orElseSucceed(() => false)))
                ? { nothingBuilt: true }
                : {}),
              skipReview: (reviewing?.left ?? 0) > 0 && card?.step !== 'publish',
              ...(shipRoute === undefined ? {} : { shipRoute }),
              ...(shipping === undefined ? {} : { shipping }),
              // Begun, of its own work, not merged, and ending with no pull request: Make it a change gives it both at once.
              ...(card?.plan != null &&
              card.reviewing == null &&
              card.plan.end !== 'draft' &&
              card.plan.end !== 'ready' &&
              card.change?.state !== 'merged' &&
              card.phase !== null &&
              !['drafting', 'planned', 'held', 'settled'].includes(card.phase)
                ? { toChange: true }
                : {}),
              followUp: card?.followUp === true,
              files: said.files,
              commits: said.commits,
              here: said.here,
              merged: said.merged,
              // With commits after its last pull request in none yet, a merged task abandons them, leaving them out, and stays merged:
              // an open one only where every repository of it is merged, as settling it asks, else leaving out wouldn't settle it.
              actions: [
                ...actionsOf({
                  ...standing,
                  unshipped: card?.unshipped != null,
                  merged:
                    head.state === 'open' &&
                    card?.unshipped != null &&
                    (yield* (yield* Changes).merged(head.taskId).pipe(Effect.orElseSucceed(() => false))),
                }),
              ],
              planId: standing.planId,
              workerId: yield* taskWorker(head.taskId),
              placing: yield* placingOf(head.taskId).pipe(Effect.orElseSucceed(() => undefined)),
              runnables: yield* launches.runnables(head.projectId, head.taskId).pipe(Effect.orElseSucceed(() => [])),
              launches: (yield* launches.ofProject(head.projectId)).filter((launch) => launch.taskId === head.taskId),
              resolveConflicts: {
                task: head.resolveConflicts === null ? null : head.resolveConflicts === 1,
                // On unless the person turned it off (Policies.resolvesConflicts).
                project: head.projectResolves !== 0,
              },
              allowEverything: { task: head.allowEverything === 1, project: head.projectAllows === 1 },
              review: yield* reviewBriefOf(head.taskId),
            },
            session: session === null ? null : { ...session, accepting },
            retryable: yield* (yield* Sessions).retryable(threadId),
            conversationVersion:
              (yield* sql<{ version: number }>`SELECT conversation_version AS version FROM threads WHERE id = ${threadId}`)[0]?.version ??
              1,
            undoable: (yield* sql<{ id: string }>`
              SELECT i.id FROM thread_items i
              WHERE i.thread_id = ${threadId} AND i.kind = 'user_message' AND i.undone_at IS NULL
                AND EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN turn_deliveries d ON d.id = di.delivery_id
                  WHERE di.user_input_id = i.user_input_id AND d.checkpoints IS NOT NULL
                    AND d.undone_at IS NULL AND d.state NOT IN ('pending', 'delivered')
                    AND i.sequence = (SELECT min(first.sequence) FROM turn_delivery_inputs batch
                      JOIN thread_items first ON first.user_input_id = batch.user_input_id
                      WHERE batch.delivery_id = d.id AND first.undone_at IS NULL)
                    AND json_array_length(d.checkpoints) > 0
                    AND NOT EXISTS (SELECT 1 FROM json_each(d.checkpoints) c WHERE json_extract(c.value, '$.after') IS NULL))`).map(
              (row) => row.id,
            ),
            attention: attention.map(callOf),
            items,
            earlier,
            reports: reports.flatMap((item) => (item === undefined ? [] : [item])),
            gallery,
            turns,
            started,
          } satisfies ThreadSnapshot
        })

      /**
       * Where a project's repository is hosted, from its remotes: on a
       * connected instance, or on a hosted service Althar knows; null when
       * its remotes name neither, as a local one doesn't.
       */
      const hostOf = (projectId: string) =>
        Effect.gen(function* () {
          const changes = yield* Changes
          return yield* changes.hostFor(projectId)
        })

      /** The project's coordinator thread: the agent on it, the one it would start on, and a page of its items. */
      const coordinator = (projectId: string, page: { readonly before?: number; readonly limit?: number } = {}) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const coordinators = yield* Coordinator
          const at = yield* readAt
          const [project] = yield* sql<{ name: string }>`SELECT name FROM projects WHERE id = ${projectId}`
          if (project === undefined) return yield* new NotFound({ kind: 'project', id: projectId })
          const threadId = yield* coordinators.thread(projectId)
          // A cleared view starts at its mark, or, with the earlier conversation open, ends before it.
          const mark = yield* markOf(threadId)
          const within = mark === null ? {} : mark.earlierShown ? { until: mark.from } : { from: mark.from }
          // Its cards, the agent on it, the one it would start on and the project's host, read at the same time.
          const sessions = yield* Sessions
          const [read, session, suggested, host, view, accepting] = yield* Effect.all(
            [
              pageOf(threadId, { ...page, ...within }),
              sessionOf(threadId),
              coordinators.suggested(projectId),
              hostOf(projectId),
              viewOf(threadId),
              sessions.placement(threadId),
            ],
            { concurrency: 'unbounded' },
          )
          // What is still open stays in a cleared view: carried in at its start, once the page reaches it.
          const carried =
            mark === null || mark.earlierShown || read.earlier
              ? []
              : yield* pageOf(threadId, { until: mark.from, limit: CARRIED, open: true }).pipe(Effect.map((one) => one.items))
          const { earlier } = read
          const items = [...carried, ...read.items]
          const turns = yield* turnsOf(items)
          // What it used today, since this computer's midnight, of each account it ran on (ADR-084).
          const midnight = new Date(yield* Clock.currentTimeMillis)
          midnight.setHours(0, 0, 0, 0)
          const usage = yield* spendingOf({ threadId, since: midnight.toISOString() }).pipe(Effect.orElseSucceed(() => []))
          return {
            threadId,
            accepting,
            cursor: at,
            usage,
            project: { id: projectId, name: project.name },
            session: session === null ? null : { ...session, accepting },
            retryable: yield* (yield* Sessions).retryable(threadId),
            suggested,
            items,
            earlier,
            turns,
            view,
            host,
            runnables: yield* launches.runnables(projectId, null).pipe(Effect.orElseSucceed(() => [])),
            // Every run in the project, the tasks' too: the coordinator's screen is the project's.
            launches: yield* launches.ofProject(projectId),
          } satisfies CoordinatorSnapshot
        })

      /**
       * One item, read by id, as a window does each one it hears changed: null for one the thread keeps for Althar and never
       * shows (what a lead could see, say), which is there, only not for the window; not found, one that isn't.
       */
      const shown = (threadId: string, itemId: string) =>
        Effect.gen(function* () {
          const { items } = yield* itemRows(threadId, { itemId, limit: 1 })
          const row = items[0]
          if (row === undefined) return yield* new NotFound({ kind: 'thread item', id: itemId })
          return (row.kind === 'task' ? yield* cardOf(row) : itemOf(row)) ?? null
        })

      /** One item a page shows, by id; not found where the thread has none, or keeps it for Althar alone. */
      const item = (threadId: string, itemId: string) =>
        Effect.flatMap(shown(threadId, itemId), (found) =>
          found === null ? Effect.fail(new NotFound({ kind: 'thread item', id: itemId })) : Effect.succeed(found),
        )

      const changesSince = (after: number, limit: number) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          return yield* sql<ThreadChange>`
            SELECT c.cursor, c.checkpoint, c.aggregate_type, c.aggregate_id, c.project_id,
              CASE c.aggregate_type
                WHEN 'thread' THEN c.aggregate_id
                WHEN 'thread_item' THEN (SELECT thread_id FROM thread_items WHERE id = c.aggregate_id)
                WHEN 'turn_delivery' THEN (SELECT thread_id FROM turn_deliveries WHERE id = c.aggregate_id)
                WHEN 'provider_session' THEN (SELECT thread_id FROM provider_sessions WHERE id = c.aggregate_id)
                WHEN 'user_input' THEN (SELECT thread_id FROM user_inputs WHERE id = c.aggregate_id)
                WHEN 'permission_request' THEN (SELECT s.thread_id FROM permission_requests r
                  JOIN provider_sessions s ON s.id = r.provider_session_id WHERE r.id = c.aggregate_id)
                WHEN 'attention_request' THEN (SELECT t.id FROM attention_requests a
                  JOIN threads t ON t.task_id = a.task_id AND t.kind = 'task' WHERE a.id = c.aggregate_id)
                WHEN 'workspace' THEN (SELECT t.id FROM workspaces w
                  JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task' WHERE w.id = c.aggregate_id)
                WHEN 'task' THEN (SELECT id FROM threads WHERE task_id = c.aggregate_id AND kind = 'task')
                -- A task's card came out different: its thread's head says where it stands, as the card does.
                WHEN 'card' THEN (SELECT id FROM threads WHERE task_id = c.aggregate_id AND kind = 'task')
                WHEN 'external_link' THEN (SELECT t.id FROM external_links x
                  JOIN threads t ON t.task_id = x.task_id AND t.kind = 'task' WHERE x.id = c.aggregate_id)
                WHEN 'issue_draft' THEN (SELECT thread_id FROM issue_drafts WHERE id = c.aggregate_id)
                WHEN 'issue_change' THEN (SELECT thread_id FROM issue_changes WHERE id = c.aggregate_id)
                WHEN 'review_draft' THEN (SELECT thread_id FROM review_drafts WHERE id = c.aggregate_id)
                -- A run and a try at one of its steps belong to their task's thread, whose graph they change.
                WHEN 'run' THEN (SELECT t.id FROM runs r
                  JOIN threads t ON t.task_id = r.task_id AND t.kind = 'task' WHERE r.id = c.aggregate_id)
                WHEN 'node_attempt' THEN (SELECT t.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id
                  JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
                  JOIN threads t ON t.task_id = r.task_id AND t.kind = 'task' WHERE a.id = c.aggregate_id)
              END AS thread_id,
              -- A rename is told with who made it: the task's event of that revision, by the person, an agent, or Althar itself.
              (SELECT json_extract(e.payload, '$.title') FROM record_events e WHERE c.aggregate_type = 'task' AND e.aggregate_type = 'task'
                AND e.aggregate_id = c.aggregate_id AND e.aggregate_revision = c.aggregate_revision AND e.type = 'task.renamed' LIMIT 1) AS renamed_to,
              (SELECT e.actor_id NOT IN (${instance.personId}, ${instance.systemId}) FROM record_events e WHERE c.aggregate_type = 'task'
                AND e.aggregate_type = 'task' AND e.aggregate_id = c.aggregate_id AND e.aggregate_revision = c.aggregate_revision
                AND e.type = 'task.renamed' LIMIT 1) AS renamed_by_agent
            FROM change_log c WHERE c.cursor > ${after} ORDER BY c.cursor LIMIT ${limit}`
        })

      /*
       * The board keeps up (feed.ts): as a change of a task is recorded, whatever it changed, the task's card is worked
       * out again as its board shows it, with the calls it waits on, and where that came out different from the last time
       * the feed said `card` changes once. A window reads its boards, the home and the coordinator's cards again on that
       * alone, so no kind of change a card reads can be missed, and what is said in a thread, most of what is recorded,
       * reads one card here rather than every board there. What was kept of a settled card goes as its task changes.
       */
      let cardRevision = 0
      /*
       * Where each task the home shows stands, as the watcher last worked its card out, kept as each is worked out again:
       * what counts what waits on the person (the Dock's badge, the notifications, the projects' counts) reads these, and
       * never works a card out of its own. Read whole once, as the watcher starts.
       */
      const standing = new Map<string, HomeSnapshot['tasks'][number]>()
      const primed = yield* Deferred.make<void>()
      const keep = (taskId: string, projectId: string, read: ReadonlyArray<BoardSnapshot['tasks'][number]>) => {
        const [card] = read
        if (card !== undefined && onHome(card)) standing.set(taskId, { ...card, projectId })
        else standing.delete(taskId)
      }
      const waiting = Effect.gen(function* () {
        yield* Deferred.await(primed)
        const sql = yield* SqlClient.SqlClient
        const archived = new Set((yield* sql<{ id: string }>`SELECT id FROM projects WHERE archived_at IS NOT NULL`).map((row) => row.id))
        const calls = yield* callRows(null)
        return {
          tasks: [...standing.values()].filter((task) => !archived.has(task.projectId)),
          calls: calls.map((call): WaitingCall => ({
            id: call.id,
            kind: call.kind,
            payload: parse(call.payload),
            createdAt: call.createdAt,
            projectId: call.projectId,
            taskId: call.taskId,
            threadId: call.threadId,
            title: call.taskTitle ?? call.projectName,
          })),
        } satisfies Waiting
      })
      const cardShown = (taskId: string, calls: (projectId: string) => ReturnType<typeof callsIn>, changed: boolean) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<{ id: string; projectId: string; state: string; createdAt: string; settledAt: string | null }>`
            SELECT id, project_id, state, created_at, settled_at FROM tasks WHERE id = ${taskId}`
          if (row === undefined) {
            standing.delete(taskId)
            projections.forget(taskId)
            return 'gone'
          }
          if (changed) for (const key of settledCards.keys()) if (key.startsWith(`${taskId}:`)) settledCards.delete(key)
          const shown = yield* cardOnBoard(row)
          keep(taskId, row.projectId, shown.read)
          const its = (yield* calls(row.projectId)).filter((one) => one.call.taskId === taskId).map((one) => one.call)
          return { whole: `${shown.json}\n${JSON.stringify(its)}`, card: shown.json, projectId: row.projectId }
        })
      // What of a project's board is no task's: the questions its coordinator asks the person, which wait in Needs you.
      const shownCalls = new Map<string, string>()
      const cardsMoved = (ledger: Ledger['Service'], after: number) =>
        Effect.gen(function* () {
          // Every change up to where the feed stands, read for what it moved (`readUpTo`), by this or a read ahead of it.
          yield* readUpTo(yield* cursor)
          const to = readTo
          // Each task a change was of, by its project: the change's own, so a task removed is still said of its board.
          const tasks = new Map<string, string | undefined>(
            [...movedAt].filter(([, moved]) => moved.cursor > after).map(([id, moved]) => [id, moved.projectId]),
          )
          for (const id of projections.pending(AT_ONCE)) if (!tasks.has(id)) tasks.set(id, undefined)
          // And each project a change of no task was in, whose own calls it may have moved: not what this said of a card.
          const projects = [...projectMovedAt].filter(([, cursor]) => cursor > after).map(([projectId]) => projectId)
          // Each project's calls are read once, however many of its cards are worked out.
          const read = new Map<string, ReturnType<typeof callsIn>>()
          const calls = (projectId: string) =>
            Effect.gen(function* () {
              const found = read.get(projectId)
              if (found !== undefined) return yield* found
              const once = yield* Effect.cached(callsIn(projectId))
              read.set(projectId, once)
              return yield* once
            })
          yield* Effect.forEach(
            tasks,
            ([taskId, projectId]) =>
              Effect.gen(function* () {
                const shown = yield* cardShown(taskId, calls, projectId !== undefined)
                if (shown !== 'gone' && shownCards.get(taskId)?.whole === shown.whole) return yield* projections.checked(taskId)
                const sql = yield* SqlClient.SqlClient
                const owner = shown === 'gone' ? projectId : shown.projectId
                if (owner === undefined) return yield* projections.checked(taskId)
                yield* sql.withTransaction(
                  Effect.gen(function* () {
                    if (shown !== 'gone') yield* putProjection(taskId, shown.card)
                    cardRevision += 1
                    yield* ledger.notify({
                      projectId: owner as never,
                      aggregateType: 'card',
                      aggregateId: taskId,
                      aggregateRevision: cardRevision,
                    })
                  }),
                )
                if (shown === 'gone') shownCards.delete(taskId)
                else shownCards.set(taskId, shown)
                yield* projections.checked(taskId)
              }),
            { concurrency: AT_ONCE, discard: true },
          )
          // A project's own calls came out different: said as its card, of the project, so its board and the home read again.
          yield* Effect.forEach(
            projects,
            (projectId) =>
              Effect.gen(function* () {
                const shown = JSON.stringify((yield* calls(projectId)).filter((one) => one.call.taskId === null).map((one) => one.call))
                // Not yet worked out since Althar started, it is said changed: a window may hold calls read before, which a
                // change now may have answered.
                if (shownCalls.get(projectId) === shown) return
                shownCalls.set(projectId, shown)
                cardRevision += 1
                yield* ledger.notify({
                  projectId: projectId as never,
                  aggregateType: 'card',
                  aggregateId: projectId,
                  aggregateRevision: cardRevision,
                })
              }),
            { concurrency: AT_ONCE, discard: true },
          )
          return to
        })
      const ledger = yield* Ledger
      // Listening, and where the record stands, as Queries is made, not as the fiber first runs: what is recorded in between
      // (an answer given the moment Althar is up) would be past where it starts, and never looked at.
      const grown = yield* ledger.listen
      let at = yield* Effect.orElseSucceed(run(cursor), () => 0)
      // What moved before is no kept card's: none was kept yet.
      readTo = at
      yield* Effect.forkScoped(
        Effect.gen(function* () {
          // Where each task stands, read whole once before any change is worked out: what counts what waits waits for it.
          yield* run(Effect.map(homeTasks(true), (read) => read.tasks.forEach((task) => standing.set(task.taskId, task)))).pipe(
            Effect.catchCause((cause) =>
              Cause.hasInterruptsOnly(cause) ? Effect.interrupt : Effect.logWarning('Could not read where the tasks stand', cause),
            ),
          )
          yield* Deferred.succeed(primed, undefined)
          // Changes are gathered for a moment, so a burst works each card out once.
          const round = Effect.gen(function* () {
            yield* projections.wait(grown)
            yield* Effect.sleep(CARDS_GATHER)
            at = yield* run(cardsMoved(ledger, at))
          })
          yield* Effect.forever(
            round.pipe(
              Effect.catchCause((cause) =>
                Cause.hasInterruptsOnly(cause) ? Effect.interrupt : Effect.logWarning('Could not work out the cards that changed', cause),
              ),
            ),
          )
        }),
      )

      /*
       * A read asked again while the same one is under way, with nothing written to the store since that one began, waits
       * for it: several windows, and the edge, read the board and the home again on the same change. The store's own count
       * of the rows written says so, which every write moves, whether a change was recorded for it or not.
       */
      const written = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [row] = yield* sql<{ written: number }>`SELECT total_changes() AS written`
        return row?.written ?? 0
      })
      const sharing = <A, E>() => {
        const going = new Map<string, { readonly written: number; readonly answer: Deferred.Deferred<A, E> }>()
        return (key: string, read: Effect.Effect<A, E, Store>) =>
          Effect.gen(function* () {
            const now = yield* written
            const under = going.get(key)
            // Where the one under way was stopped before it answered, this read is its own.
            if (under !== undefined && under.written === now)
              return yield* Deferred.await(under.answer).pipe(
                Effect.catchCause((cause) => (Cause.hasInterruptsOnly(cause) ? read : Effect.failCause(cause))),
              )
            const answer = Deferred.makeUnsafe<A, E>()
            going.set(key, { written: now, answer })
            return yield* read.pipe(
              Effect.onExit((exit) =>
                Effect.andThen(
                  Effect.sync(() => {
                    if (going.get(key)?.answer === answer) going.delete(key)
                  }),
                  Deferred.done(answer, exit),
                ),
              ),
            )
          })
      }
      const boards = sharing<Effect.Success<ReturnType<typeof board>>, Effect.Error<ReturnType<typeof board>>>()
      const homes = sharing<Effect.Success<ReturnType<typeof home>>, Effect.Error<ReturnType<typeof home>>>()

      // The coordinator's list_tasks and read_task say how each task's pull request stands, from the same reads as the card.
      yield* (yield* Coordinator).reading((taskId) => run(pullRequestsOf(taskId)).pipe(Effect.orElseSucceed(() => undefined)))

      return Queries.of({
        projects: run(projects),
        tasks: (projectId) =>
          run(
            Effect.gen(function* () {
              const at = yield* cursor
              return { cursor: at, tasks: yield* taskRows({ projectId }) }
            }),
          ),
        task: (taskId) =>
          run(
            Effect.flatMap(taskRows({ taskId }), ([row]) =>
              row === undefined ? Effect.fail(new NotFound({ kind: 'task', id: taskId })) : Effect.succeed(row),
            ),
          ),
        thread: (threadId, page) => run(thread(threadId, page)),
        fileDiff: (taskId, path, untouched) => run(diffOf(taskId, path, untouched)),
        findings: (taskId, review) => run(findingsOf(taskId, review)),
        lineComments: (taskId) => run(Effect.flatMap(commentedWorktrees(taskId), (worktrees) => lineCommentsOf(taskId, worktrees))),
        keepLineComments: (threadId, comments) => run(keptComments(threadId, comments)),
        codeRoots: (threadId) => run(codeRoots(threadId)),
        findCode: (threadId, messages) => run(codeFound(threadId, messages)),
        readCode: (threadId, path, commit, line) =>
          run(Effect.flatMap(codeRoots(threadId), (place) => readCode(place, path, commit, line))),
        readCodeImage: (threadId, path) => run(Effect.flatMap(codeRoots(threadId), (place) => readCodeImage(place, path))),
        card: (taskId) =>
          run(
            Effect.flatMap(keptCard(taskId), (found) =>
              found === undefined ? Effect.fail(new NotFound({ kind: 'task', id: taskId })) : Effect.succeed(found),
            ),
          ),
        board: (projectId, cached = false) => run(boards(`${projectId} ${cached}`, board(projectId, cached))),
        olderSettled: (projectId, before, taskId) => run(olderSettled(projectId, before, taskId)),
        home: (since, deviceId, cached = false) => run(homes(`${since ?? ''} ${deviceId ?? ''} ${cached}`, home(since, deviceId, cached))),
        waiting: run(waiting),
        item: (threadId, itemId) => run(item(threadId, itemId)),
        shown: (threadId, itemId) => run(shown(threadId, itemId)),
        // A command still running is read from what it has printed so far; one that ended, from what was kept.
        output: (threadId, itemId) =>
          run(
            Effect.gen(function* () {
              const soFar = yield* (yield* Sessions).outputSoFar(threadId, itemId)
              return Option.isSome(soFar) ? { text: soFar.value.text, dropped: soFar.value.dropped } : yield* outputText(threadId, itemId)
            }),
          ),
        document: (threadId, path) =>
          run(
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              // A task's documents are in its worktrees here; the coordinator writes none.
              const [thread] = yield* sql<{ taskId: string | null }>`SELECT task_id FROM threads WHERE id = ${threadId}`
              if (thread?.taskId == null) return yield* new NotFound({ kind: 'document', id: path })
              const worktrees = yield* worktreesOf(thread.taskId)
              // Whose it is: the worktree an absolute path is in, else the first.
              const owner = isAbsolute(path)
                ? worktrees.find((worktree) => path === worktree.path || path.startsWith(`${worktree.path}${sep}`))
                : worktrees[0]
              // Its folder removed once it finished, a document it committed reads from the commit kept as it went (ADR-056).
              if (owner !== undefined && owner.state === 'cleaned' && owner.root !== null && !existsSync(owner.path)) {
                const [kept = null, branch = null] = yield* commitsOf(owner.root, [
                  `${KEPT}${owner.workspaceId}`,
                  `refs/heads/${owner.branch}`,
                ])
                const head = kept ?? branch
                if (head === null) return yield* new NotFound({ kind: 'document', id: path })
                return yield* documentKept(path, { root: owner.root, head, worktree: owner.path })
              }
              return yield* documentText(
                path,
                worktrees.map((worktree) => worktree.path),
              )
            }),
          ),
        coordinator: (projectId, page) => run(coordinator(projectId, page)),
        changesSince: (after, limit) => run(changesSince(after, limit)),
        cursor: run(cursor),
      })
    }),
  )
}
