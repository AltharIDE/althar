import { existsSync } from 'node:fs'
import { isAbsolute, sep } from 'node:path'

import {
  AllowedBy,
  AttachedFile,
  AutomationCard,
  CheckLogShown,
  IssueChangesCard,
  IssueDraftCard,
  ReviewDraftCard,
  SettingChangeCard,
  Unfurl,
  FieldAnswer,
  PushRequestItem,
  TaskAskItem,
  type ThreadItem,
  MergeLineItem,
  ModelMoveItem,
  NoticeItem,
  toolPhrase,
} from '@althar/contracts'
import { Effect, Option, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { galleryUpdateIn } from '../evidenceGallery'
import { builtIn, descriptionsIn, evidenceOf, keptViewsIn, shownOf, unverifiedIn } from '../evidence'
import { keptIn, sentOf } from '../lineComments'
import { filesOf, outputOf, picturesOf } from '../handed'
import { changeOf, field, number, parse, PRODUCTS, text } from '../changeSnapshot'
import { documentKept, documentText, outputText } from '../reading'
import { NotFound } from '../errors'
import { KEPT } from '../bringBack'
import { commitsOf } from '../git'
import { commandIn } from '../toolCalls'
import { shortCommand } from '../shellCommands'
import { Sessions } from '../Sessions'
import type { Queries } from '../Queries'
import { questionOf } from './calls'
import type { Cards } from './cards'
import type { QueriesKit } from './kit'

/*
 * A thread's items as screens show them: each kind with its own content, as the contract has it, from what the store
 * keeps of it (`itemOf`); and an item at a time, as a window reads one it hears changed.
 */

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

/** A tool call's skills, as `threads.ts` keeps them. */
const skillOf = (skill: unknown) => {
  const names = field(skill, 'names')
  return Array.isArray(names) && names.length > 0
    ? { skill: { names: names.filter((name): name is string => typeof name === 'string'), reported: field(skill, 'reported') === true } }
    : {}
}

export interface ItemRow {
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

const decodeAnswers = Schema.decodeUnknownOption(Schema.Record(Schema.String, FieldAnswer))
const decodeAllowedBy = Schema.decodeUnknownOption(Schema.fromJsonString(Schema.Array(AllowedBy)))

/** The first of the allow rules a decision keeps, or none where it keeps none. */
const allowedByOf = (rule: string | null | undefined) =>
  rule === null || rule === undefined ? undefined : Option.getOrUndefined(decodeAllowedBy(rule))?.[0]

/** Failed checks' logs as an arrival kept them; one not of that shape, or from before they were kept, is left out. */
const logsShown = (value: unknown): ReadonlyArray<CheckLogShown> =>
  Array.isArray(value) ? value.flatMap((one) => Option.toArray(Schema.decodeUnknownOption(CheckLogShown)(one))) : []

const decodeLinks = Schema.decodeUnknownOption(Schema.Array(Unfurl))
export const decodeAttached = Schema.decodeUnknownOption(Schema.Array(AttachedFile))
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

/** A thread's items one by one, as a window reads each it hears changed; what a command printed; a document an agent wrote. */
export const itemReads = ({ run, onReaders, itemRows, worktreesOf }: QueriesKit, { cardOf }: Cards) => {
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

  return {
    item: (threadId, itemId) => run(onReaders(item(threadId, itemId))),
    shown: (threadId, itemId) => run(onReaders(shown(threadId, itemId))),
    // A command still running is read from what it has printed so far; one that ended, from what was kept.
    output: (threadId, itemId) =>
      run(
        onReaders(
          Effect.gen(function* () {
            const soFar = yield* (yield* Sessions).outputSoFar(threadId, itemId)
            return Option.isSome(soFar) ? { text: soFar.value.text, dropped: soFar.value.dropped } : yield* outputText(threadId, itemId)
          }),
        ),
      ),
    document: (threadId, path) =>
      run(
        onReaders(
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
      ),
  } satisfies Partial<Queries['Service']>
}
