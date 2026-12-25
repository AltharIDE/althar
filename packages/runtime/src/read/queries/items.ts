import { existsSync } from 'node:fs'
import { isAbsolute, sep } from 'node:path'

import {
  AllowedBy,
  AnsweredFrom,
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

import { galleryUpdateIn } from '../../workflow/runs/evidenceGallery'
import { builtIn, descriptionsIn, evidenceOf, keptViewsIn, shownOf, unverifiedIn } from '../../store/artifacts/evidence'
import { keptIn, sentOf } from '../../connections/codeHosts/lineComments'
import { filesOf, outputOf, picturesOf } from '../../store/artifacts/handed'
import { changeOf, field, parse, PRODUCTS, text } from '../../connections/codeHosts/changeSnapshot'
import { documentKept, documentText, outputText, tablePage, tablePageKept, tableRows, tableRowsKept } from '../../sessions/reading'
import { NotFound } from '../../kit/errors/errors'
import { KEPT } from '../../workspace/worktrees/bringBack'
import { asHere } from '../../kit/files/separators'
import { commitsOf } from '../../kit/git/git'
import { commandIn } from '../../store/tools/toolCalls'
import { contentOf, type ItemContent } from '../../store/threads/itemContent'
import { shortCommand } from '../../policy/rules/shellCommands'
import { Sessions } from '../../sessions/sessions'
import type { Queries } from './queries'
import { questionOf } from './calls'
import type { Cards } from './cards'
import type { QueriesKit } from './kit'

/*
 * A thread's items as screens show them: each kind with its own content, as the contract has it, from what the store
 * keeps of it (`itemOf`); and an item at a time, as a window reads one it hears changed.
 */

/** A tool call, as its item keeps it. */
type ToolCallContent = ItemContent<'tool_call'>

/** What a call to one of the person's MCP servers did, as its item keeps it (ADR-097); nothing for any other call. */
const mcpOf = (kept: ToolCallContent['mcp']) => {
  const server = kept?.server ?? ''
  const tool = kept?.tool ?? ''
  if (server === '' || tool === '') return {}
  const words = kept?.words ?? ''
  const link = kept?.link ?? ''
  const did = kept?.did ?? ''
  return {
    mcp: {
      server,
      tool,
      acts: kept?.acts === true,
      // What it did, in words: a read kept only the tool's own name, which reads as a phrase here.
      did: did !== tool && did !== '' ? did : toolPhrase(server, tool),
      ...(words === '' ? {} : { words }),
      ...(link.startsWith('https://') ? { link } : {}),
    },
  }
}

/** A search on the web or a page read, as `store/threads/threads.ts` keeps it; nothing for anything else. */
const webOf = (kept: ToolCallContent['web']) => {
  const action = kept?.action
  if (action === 'search') return { web: { action: 'search' as const, query: kept?.query ?? '' } }
  const url = kept?.url ?? ''
  return action === 'fetch' && /^https?:\/\//.test(url) ? { web: { action: 'fetch' as const, url } } : {}
}

/** A sub-agent the agent started, as `store/threads/threads.ts` keeps it, and the call that made a sub-agent's call. */
const subAgentOf = (kept: ToolCallContent['subAgent'], parent: string | undefined) => {
  const label = kept?.label ?? ''
  const type = kept?.type ?? ''
  const model = kept?.model ?? ''
  const said = kept?.said ?? ''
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
    ...(parent === undefined || parent === '' ? {} : { parent }),
  }
}

const COMPACTION_STATUSES = ['in_progress', 'completed', 'failed', 'cancelled'] as const

/** How a compaction stood, as `store/threads/threads.ts` keeps it on its notice. */
const compactionOf = (kept: ItemContent<'notice'>['compaction']) => {
  const said = kept?.status
  const status = COMPACTION_STATUSES.find((one) => one === said)
  if (status === undefined) return {}
  const summary = kept?.summary ?? ''
  const error = kept?.error ?? ''
  return { compaction: { status, ...(summary === '' ? {} : { summary }), ...(error === '' ? {} : { error }) } }
}

const ROLES = new Set(['aside', 'relayed', 'folder', 'compacted', 'interrupted'] as const)
type Role = typeof ROLES extends Set<infer R> ? R : never
const isRole = (role: string): role is Role => ROLES.has(role as Role)

/** A tool call's skills, as `store/threads/threads.ts` keeps them. */
const skillOf = (skill: ToolCallContent['skill']) => {
  const names = skill?.names ?? []
  return names.length > 0 ? { skill: { names, reported: skill?.reported === true } } : {}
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
  /** A queued message of the person's held for them, as its turn failed: it waits for their own word (`held_for_person`). */
  readonly inputHeld?: number
  /** A draft's revision, from its row: what its card's Post or File sends, whatever changed it last. */
  readonly draftRevision?: number | null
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
  /** For a tool call that asked, or a question: where the person answered it, as JSON; null where Althar did, or it wasn't kept. */
  readonly answeredFrom?: string | null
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

const decodeAnsweredFrom = Schema.decodeUnknownOption(Schema.fromJsonString(AnsweredFrom))

/** Where the person answered a call or a question, where their decision kept it. */
const answeredFromOf = (row: ItemRow) =>
  Option.match(row.answeredFrom == null ? Option.none() : decodeAnsweredFrom(row.answeredFrom), {
    onNone: () => ({}),
    onSome: (answeredFrom) => ({ answeredFrom }),
  })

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

/** A draft's card with its row's revision, where the row is there to say it; else the revision its card kept, if any. */
const withRevision = <C extends { readonly revision?: number | undefined }>(card: C, revision: number | null | undefined): C =>
  revision == null ? card : { ...card, revision }
const decodePushRequest = Schema.decodeUnknownOption(PushRequestItem.fields.content)
const decodeTaskAsk = Schema.decodeUnknownOption(TaskAskItem.fields.content)
const decodeSettingChange = Schema.decodeUnknownOption(SettingChangeCard)
const decodeModelMove = Schema.decodeUnknownOption(ModelMoveItem.fields.content)
const decodeMergeLine = Schema.decodeUnknownOption(MergeLineItem.fields.content)
/** What a notice offers: parts kept as a preset, or a review a lead or the coordinator offered a task, which its buttons answer. */
const decodeNoticeOffer = Schema.decodeUnknownOption(NoticeItem.fields.content.fields.offer)
/** The step of the work a notice marks, which draws it as a row of its own; one kept short of what the row says is a plain line. */
const decodeNoticeStep = Schema.decodeUnknownOption(NoticeItem.fields.content.fields.step)
/** The words of a notice that are links: none where what was kept doesn't read as them. */
const decodeNoticeLinks = Schema.decodeUnknownOption(NoticeItem.fields.content.fields.links)

/**
 * A stored item as the contract has it: each kind with its own content. A
 * tool call keeps what a screen shows (the command it runs and the files it
 * touches), not its raw input and output. Kinds the contract doesn't have yet,
 * such as a step's result, are left out.
 */
export const itemOf = (row: ItemRow): ThreadItem | undefined => {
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
      const content = contentOf('user_message', row.content) ?? {}
      const comments = keptIn(content.comments)
      return {
        ...base,
        kind: 'user_message',
        content: {
          text: content.text ?? '',
          links: Option.getOrElse(decodeLinks(content.links ?? []), () => []),
          pictures: picturesOf(content.pictures),
          files: Option.getOrElse(decodeAttached(content.files ?? []), () => []),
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
                ...(row.inputState === 'queued' && row.inputHeld === 1 ? { held: true } : {}),
                ...(row.dictated === 1 ? { dictated: true } : {}),
              },
      }
    }
    case 'agent_message':
    case 'agent_thought': {
      const content = contentOf(row.kind, row.content) ?? {}
      return {
        ...base,
        kind: row.kind,
        content: {
          text: content.text ?? '',
          pictures: picturesOf(content.pictures),
          files: filesOf(content.files),
          ...(content.answer === undefined ? {} : { answer: content.answer }),
        },
      }
    }
    case 'tool_call': {
      const content = contentOf('tool_call', row.content) ?? {}
      const command = commandIn(content.rawInput) ?? null
      const label = command === null ? command : shortCommand(command)
      const allowedBy = row.decision === 'allow' ? allowedByOf(row.rule) : undefined
      return {
        ...base,
        kind: 'tool_call',
        content: {
          title: content.title ?? '',
          toolKind: content.kind || 'other',
          status: content.status || 'pending',
          command,
          ...(label !== null && label !== command ? { label } : {}),
          locations: (content.locations ?? []).flatMap(({ path, line }) =>
            path === undefined || path === '' ? [] : [{ path, ...(typeof line === 'number' ? { line } : {}) }],
          ),
          declined: row.decision === 'reject',
          ...(row.decision === 'reject' && row.decidedBy ? { declinedBy: row.decidedBy } : {}),
          ...(row.decision === 'reject' && row.reason ? { declinedWhy: row.reason } : {}),
          ...answeredFromOf(row),
          ...(row.asks === 1 ? { asks: true } : {}),
          ...(allowedBy === undefined ? {} : { allowedBy }),
          ...skillOf(content.skill),
          ...mcpOf(content.mcp),
          ...webOf(content.web),
          ...subAgentOf(content.subAgent, content.parent),
          pictures: picturesOf(content.pictures),
          files: filesOf(content.files),
          output: outputOf(content.output),
          exit: content.exit ?? null,
        },
      }
    }
    case 'plan': {
      const content = contentOf('plan', row.content) ?? {}
      return {
        ...base,
        kind: 'plan',
        content: { entries: (content.entries ?? []).map((entry) => ({ content: entry.content ?? '', status: entry.status ?? '' })) },
      }
    }
    case 'notice': {
      const content = contentOf('notice', row.content) ?? {}
      // Quota belongs in Plan usage, and blocking work keeps its actionable task state; but a handover to another model is
      // always said, where it happens: who ran out, who took over, until when (never a silent switch).
      if (content.source === 'runtime' && content.about === 'limit' && content.handover !== true) return undefined
      const severity = content.severity
      const description = content.description ?? ''
      const role = content.role ?? ''
      // Why an agent's turn failed, so the thread offers the way out that fits.
      const failure = content.failure
      // Older threads kept the agent's explanation of a refusal as a notice; the refused call's own row says it now.
      const title = content.title ?? ''
      if (title === 'Resumed after a rejection.') return undefined
      // The coordinator's offer of a preset, as a line of its own, from before its task's card offered it: the card says it now.
      if (field(content.offer, 'kind') === 'preset') return undefined
      // What a lead's agent could see is kept for `skillsRead`, not for a chat: a line for it never reaches the window.
      if (role === 'skills') return undefined
      // What older threads said of another task (one that ended, or one changing the same files): news for the lead, not for the chat.
      if (content.situation !== undefined) return undefined
      // Likewise the coordinator's receipt of a denial, kept by older threads.
      if (title.startsWith('Denied ') && description.startsWith('By the coordinator:') && content.about === 'permission') return undefined
      const links = Option.getOrUndefined(decodeNoticeLinks(content.links)) ?? []
      const logs = logsShown(content.logs)
      return {
        ...base,
        kind: 'notice',
        content: {
          source: content.source === 'runtime' ? 'runtime' : 'agent',
          severity: severity === 'error' || severity === 'warning' ? severity : 'info',
          title,
          description: description === '' ? null : description,
          ...(content.copy?.key === undefined
            ? {}
            : { copy: { key: content.copy.key, ...(content.copy.with === undefined ? {} : { with: content.copy.with }) } }),
          ...(isRole(role) ? { role } : {}),
          ...(role === 'compacted' ? compactionOf(content.compaction) : {}),
          ...(failure === undefined || failure === '' ? {} : { failure }),
          ...(content.task === undefined
            ? {}
            : {
                task: { taskId: content.task.taskId, slug: content.task.slug, title: content.task.title, threadId: content.task.threadId },
              }),
          // What it is built on, folded under it: the host's answer, what a command printed, the ends of failed checks' logs. What
          // an errand has left to merge (`errand`) stays here: one on hold doesn't hear of a merge the person made by hand, so the
          // merging line would say a merged pull request still waits.
          ...(content.details === undefined || content.details === '' ? {} : { details: content.details }),
          ...(logs.length === 0 ? {} : { logs }),
          ...(links.length === 0 ? {} : { links }),
          ...Option.match(decodeNoticeStep(content.step), {
            onNone: () => ({}),
            onSome: (step) => (step === undefined ? {} : { step }),
          }),
          ...Option.match(decodeNoticeOffer(content.offer), {
            onNone: () => ({}),
            onSome: (offer) => (offer === undefined ? {} : { offer }),
          }),
        },
      }
    }
    case 'step_result': {
      const content = contentOf('step_result', row.content) ?? {}
      const { step, verdict, findings, model } = content
      const agentId = content.agentId ?? ''
      const gallery = galleryUpdateIn(content.gallery)
      const { afterMerge, instructions } = content
      return {
        ...base,
        kind: 'step_result',
        content: {
          step: step === 'review' || step === 'settle' || step === 'publish' ? step : 'implement',
          round: content.round ?? 0,
          summary: content.summary ?? '',
          change: changeOf(content.change, text(content.change, 'product'), false),
          verdict: verdict === 'pass' || verdict === 'changes_requested' ? verdict : null,
          findings: (findings ?? []).map((finding) => {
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
          built: builtIn(content.built),
          evidence: evidenceOf(content.evidence),
          unverified: unverifiedIn(content.unverified),
          ...descriptionsIn(content.descriptions),
          ...keptViewsIn(content.keptViews),
          ...(gallery === undefined ? {} : { gallery }),
          // A review after a merge says which pull request it read.
          ...(afterMerge?.url === undefined || afterMerge.url === ''
            ? {}
            : { afterMerge: { url: afterMerge.url, words: afterMerge.words ?? '', ...(afterMerge.kept === true ? { kept: true } : {}) } }),
          // A review says which of the repository's own instructions its reviewer went by.
          ...(instructions === undefined || instructions.length === 0 ? {} : { instructions }),
          agentId: agentId === '' ? null : agentId,
          ...(model === undefined || model === null || model === '' ? {} : { model }),
        },
      }
    }
    case 'pictures':
      return { ...base, kind: 'pictures', content: { pictures: shownOf(contentOf('pictures', row.content)?.pictures) } }
    case 'canvas': {
      const content = contentOf('canvas', row.content) ?? {}
      const canvasKind = content.canvasKind
      const note = content.note ?? ''
      return {
        ...base,
        kind: 'canvas',
        content: {
          canvasId: content.canvasId ?? '',
          name: content.name ?? '',
          title: content.title ?? '',
          canvasKind:
            canvasKind === 'markdown' ||
            canvasKind === 'mermaid' ||
            canvasKind === 'svg' ||
            canvasKind === 'picture' ||
            canvasKind === 'boards'
              ? canvasKind
              : 'html',
          ...(content.entry == null ? {} : { entry: content.entry }),
          version: content.version ?? 1,
          note: note === '' ? null : note,
          action: content.action === 'opened' ? 'opened' : 'published',
          open: content.open === true,
        },
      }
    }
    case 'artifact': {
      const content = contentOf('artifact', row.content) ?? {}
      return {
        ...base,
        kind: 'artifact',
        content: {
          taskId: content.taskId ?? '',
          threadId: content.threadId ?? '',
          projectId: content.projectId ?? '',
          title: content.title ?? '',
          version: content.version ?? null,
        },
      }
    }
    case 'question': {
      const content = contentOf('question', row.content) ?? {}
      const payload = parse(row.questionPayload ?? '{}')
      const state = row.questionState === 'answered' ? 'answered' : row.questionState === 'open' ? 'open' : 'withdrawn'
      const toolCallId = content.toolCallId ?? ''
      return {
        ...base,
        kind: 'question',
        content: {
          attentionId: content.attentionId ?? '',
          ...questionOf(content),
          toolCallId: toolCallId === '' ? null : toolCallId,
          state,
          answers: state === 'answered' ? Option.getOrNull(decodeAnswers(field(payload, 'answers'))) : null,
          ...(state === 'answered' ? answeredFromOf(row) : {}),
          withdrawn: state === 'withdrawn' ? (text(payload, 'withdrawn') === 'turn' ? 'turn' : 'task') : null,
        },
      }
    }
    case 'arrival': {
      const content = contentOf('arrival', row.content) ?? {}
      const { verdict, bot } = content
      const product = PRODUCTS.find((candidate) => candidate === content.source)
      const kinds = ['comment', 'review', 'checks', 'merged', 'closed', 'ready'] as const
      const what = kinds.find((candidate) => candidate === content.kind)
      const named = (names: ReadonlyArray<unknown> | undefined) => (names ?? []).filter((name): name is string => typeof name === 'string')
      const optional = named(content.optional)
      if (product === undefined || what === undefined) return undefined
      return {
        ...base,
        kind: 'arrival',
        content: {
          source: product,
          kind: what,
          from: content.from || null,
          where: content.where ?? '',
          text: content.text || null,
          verdict: verdict === 'approved' || verdict === 'changes_requested' || verdict === 'commented' ? verdict : null,
          path: content.path || null,
          line: content.line ?? null,
          passed: content.passed ?? null,
          failed: content.failed ?? null,
          failing: named(content.failing),
          ...(optional.length === 0 ? {} : { optional }),
          logs: logsShown(content.logs),
          url: content.url || null,
          outsider: content.outsider === true,
          // Only one known by its login can be trusted.
          ...(bot?.login ? { bot: { login: bot.login, name: bot.name || bot.login, trusted: bot.trusted === true } } : {}),
        },
      }
    }
    case 'run': {
      const content = contentOf('run', row.content) ?? {}
      const { ended, ref } = content
      const kind = ref?.kind
      return {
        ...base,
        kind: 'run',
        content: {
          launchId: content.launchId ?? '',
          taskId: content.taskId || null,
          runnableId: content.runnableId || null,
          name: content.name || null,
          where: content.where ?? '',
          // A branch's or a pull request's run (ADR-066): what it is at a glance, and what was asked for, to run it again.
          branch: content.branch || null,
          ref: kind === 'branch' || kind === 'pull_request' ? { kind, which: ref?.which ?? '' } : null,
          command: content.command ?? '',
          url: content.url || null,
          // A run on a worker: where it answers there, as the person reads it.
          ...(content.shown ? { shown: content.shown } : {}),
          startedAt: content.startedAt ?? '',
          ended:
            ended === undefined || ended === null
              ? null
              : { at: ended.at ?? '', code: ended.code ?? null, stopped: ended.stopped === true, last: ended.last || null },
        },
      }
    }
    // An issue draft's card: Althar writes it whole with each change to the draft. Its revision is the row's, as a change
    // that writes no card, as a connection made again taking the draft over, still moves it.
    case 'issue_draft':
      return Option.match(decodeDraft(parse(row.content)), {
        onNone: () => undefined,
        onSome: (card) => ({ ...base, kind: 'issue_draft' as const, content: withRevision(card, row.draftRevision) }),
      })
    // An automation's card, written whole as the coordinator proposes or changes it, and kept current with where it stands.
    case 'automation':
      return Option.match(decodeAutomation(parse(row.content)), {
        onNone: () => undefined,
        onSome: (card): ThreadItem => ({ ...base, kind: 'automation', content: card }),
      })
    // Changes to issues, written whole with each change, as an issue draft's card is.
    case 'issue_changes':
      return Option.match(decodeIssueChanges(parse(row.content)), {
        onNone: () => undefined,
        onSome: (card): ThreadItem => ({ ...base, kind: 'issue_changes', content: card }),
      })
    // A review draft's card, written whole with each change to the draft, as an issue draft's is, with its row's revision.
    case 'review_draft':
      return Option.match(decodeReviewDraft(parse(row.content)), {
        onNone: () => undefined,
        onSome: (card): ThreadItem => ({ ...base, kind: 'review_draft', content: withRevision(card, row.draftRevision) }),
      })
    case 'push_request':
      // Althar writes it whole, as the contract has it; one that doesn't read so is left out.
      return Option.match(decodePushRequest(parse(row.content)), {
        onNone: () => undefined,
        onSome: (asked): ThreadItem => ({ ...base, kind: 'push_request', content: asked }),
      })
    // The coordinator asking the person to move a task on, written whole as it is asked and answered.
    case 'task_ask':
      return Option.match(decodeTaskAsk(parse(row.content)), {
        onNone: () => undefined,
        onSome: (asked): ThreadItem => ({ ...base, kind: 'task_ask', content: asked }),
      })
    // A setting changed, or a change that loosens what asks waiting on the person's card (coordinator/tools/settingsTools.ts).
    case 'setting':
      return Option.match(decodeSettingChange(parse(row.content)), {
        onNone: () => undefined,
        onSome: (card): ThreadItem => ({ ...base, kind: 'setting', content: card }),
      })
    // Auto's line on moving the lead to a lighter model (agents/models/modelMoves.ts), written whole, and kept current with the person's keep.
    case 'model_move':
      return Option.match(decodeModelMove(parse(row.content)), {
        onNone: () => undefined,
        onSome: (move): ThreadItem => ({ ...base, kind: 'model_move', content: move }),
      })
    // The merge line for a branch (coordinator/mergeLine.ts), kept current in place.
    case 'merge_line':
      return Option.match(decodeMergeLine(parse(row.content)), {
        onNone: () => undefined,
        onSome: (card): ThreadItem => ({ ...base, kind: 'merge_line', content: card }),
      })
    case 'setup': {
      const content = contentOf('setup', row.content) ?? {}
      const { ended } = content
      // The files a recorded setup names that it couldn't copy, which fail it as they fail the lead's (workspace/launches/setups.ts).
      const missing = ended?.missing ?? []
      return {
        ...base,
        kind: 'setup',
        content: {
          repository: content.repository ?? '',
          command: content.command ?? '',
          kept: content.kept === true,
          startedAt: content.startedAt ?? '',
          ended:
            ended === undefined || ended === null
              ? null
              : {
                  at: ended.at ?? '',
                  code: ended.code ?? null,
                  timedOut: ended.timedOut === true,
                  stopped: ended.stopped === true,
                  last: ended.last || null,
                  ...(missing.length > 0 ? { missing } : {}),
                },
        },
      }
    }
    default:
      return undefined
  }
}

/** A thread's items one by one, as a window reads each it hears changed; what a command printed; a document or a table an agent handed back. */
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

  /**
   * Where a file a thread's agent handed back is read from: its task's worktrees as they are here, or, its folder removed
   * once it finished, the commit kept as it went (ADR-056), where one it committed still reads. Whose it is: the worktree
   * an absolute path is in, else the first. The coordinator hands back none.
   */
  const placeOf = (threadId: string, path: string, kind: 'document' | 'file') =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [thread] = yield* sql<{ taskId: string | null }>`SELECT task_id FROM threads WHERE id = ${threadId}`
      if (thread?.taskId == null) return yield* new NotFound({ kind, id: path })
      const worktrees = yield* worktreesOf(thread.taskId)
      const owner = isAbsolute(path)
        ? worktrees.find((worktree) => asHere(path) === worktree.path || asHere(path).startsWith(`${worktree.path}${sep}`))
        : worktrees[0]
      if (owner !== undefined && owner.state === 'cleaned' && owner.root !== null && !existsSync(owner.path)) {
        const [kept = null, branch = null] = yield* commitsOf(owner.root, [`${KEPT}${owner.folderId}`, `refs/heads/${owner.branch}`])
        const head = kept ?? branch
        if (head === null) return yield* new NotFound({ kind, id: path })
        return { kept: { root: owner.root, head, worktree: owner.path } }
      }
      return { worktrees: worktrees.map((worktree) => worktree.path) }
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
          Effect.flatMap(placeOf(threadId, path, 'document'), (place) =>
            'kept' in place ? documentKept(path, place.kept) : documentText(path, place.worktrees),
          ),
        ),
      ),
    table: (threadId, path, after) =>
      run(
        onReaders(
          Effect.flatMap(placeOf(threadId, path, 'file'), (place) =>
            'kept' in place ? tablePageKept(path, place.kept, after) : tablePage(path, place.worktrees, after),
          ),
        ),
      ),
    tableRows: (threadId, path) =>
      run(
        onReaders(
          Effect.flatMap(placeOf(threadId, path, 'file'), (place) =>
            'kept' in place ? tableRowsKept(path, place.kept) : tableRows(path, place.worktrees),
          ),
        ),
      ),
  } satisfies Partial<Queries['Service']>
}
