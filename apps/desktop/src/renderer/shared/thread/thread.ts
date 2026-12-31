import { plainTitle, startStepWords, toolWordsOf } from '@althar/contracts'
import type {
  AllowedBy,
  AnsweredFrom,
  AttachedFile,
  CheckLogShown,
  FileMention,
  Picture,
  SentLineComment,
  ShownPicture,
  StartServers,
  StartStepName,
  ThreadItem,
  TurnTime,
  Unfurl,
} from '@althar/contracts'
import { Delivery, PlanState, ToolKind, ToolState } from '@althar/ui/foundations'
import { headingOf, oneLine } from '@althar/ui/thread'
import { words } from '@althar/words'

import { type Handed, handedBy, type OutputSoFar, type PartHanded, type Ran, ranOf } from '../items/handed'
import { isSending, locallyReading, messageMove } from '../items/items'
import { allIn, newestCards } from '../merges/merging'
import { took } from '../words/time'
import type { LinesBlock } from './lines/foldLines'
import { type Spent, spentOf, turnOfItems } from './turnTime'

/*
 * A thread's items as the blocks the kit draws, in order: what the person
 * said, each turn of the agent (its messages, thoughts, tool calls and plan,
 * grouped under one name), what a step reported when it ended, a task's card
 * and an automation's in the coordinator's thread, and the lines that mark a
 * change of scene.
 * Text still streaming replaces the stored text of its item.
 *
 * A turn's work folds (docs/plans/mvp.md, "Work is collapsed"): its tool
 * calls, thoughts and plan, and what it said on the way, under how long it
 * worked. Only its last message stays open, or nothing when a step's result
 * follows, since the step's summary is what the person reads. While it runs,
 * only what it is writing now stands apart, where its answer will; the rest
 * is its work, which shows how long it has worked so far, what it said on
 * the way and what it is doing now (ADR-099). Once what it writes after its
 * work is its answer, its work is over, and folds: where the agent says so
 * (Codex), or once it is more than a word on the way (`answers`). Before it
 * has said anything, where its reply will start is held for it.
 *
 * A thought says how long it took (until whatever came next), and the
 * message or thought the running turn is on now is live: still being
 * written, so it streams in view (ThreadBlocks, TaskThread).
 */

/** What a message or a tool call handed back beside its words (renderer/shared/items/handed.ts). */
interface HandedParts {
  readonly pictures: ReadonlyArray<Picture>
  readonly files: ReadonlyArray<FileMention>
}

export type Part =
  | ({
      readonly kind: 'message'
      readonly id: string
      readonly text: string
      /** Still being written: the running turn's last part. */
      readonly live?: boolean
      /** It is the agent's answer, ending its turn, or a word on the way between its steps, where the agent says (Codex). */
      readonly answer?: boolean
    } & HandedParts)
  | {
      readonly kind: 'thought'
      readonly id: string
      readonly text: string
      /** How long it thought, until what came next, once that is a second or more; null while it thinks, or where it isn't known. */
      readonly took?: string | null
      /** It is thinking now: the running turn's last part. */
      readonly live?: boolean
    }
  | ({
      readonly kind: 'tool'
      readonly id: string
      readonly toolKind: ToolKind
      readonly verb: string
      readonly target: string
      readonly state: ToolState
      /** The whole command, when it runs one: what the row opens to, and what Copy takes. */
      readonly command: string | null
      /** The command as it reads at a glance, which the row shows in its place, where it can be said shorter. */
      readonly label?: string
      /** The skills it loads, or read the `SKILL.md` of: a row naming them, or, for a command, said beside it. */
      readonly skills?: { readonly names: ReadonlyArray<string>; readonly reported: boolean }
      /** For a refused call: who refused it and why, as the row says it; absent where the person refused it. */
      readonly why?: string
      /** For a call the person's own Never rule refused: the words the lead was given, naming the rule; Althar's line under the call says them. */
      readonly refused?: string
      /** For a call to one of the person's MCP servers that failed because it was down: which, and how, under it as Althar's line. */
      readonly server?: NonNullable<ToolContent['server']>
      /** The project's rule that let it through without asking (ADR-018), where one did. */
      readonly allowedBy?: AllowedBy
      /** For a call that asked the person: where they answered it, where Althar kept it. */
      readonly answeredFrom?: AnsweredFrom
      /** For a command: its output so far, or how much it printed once it ended (renderer/shared/items/handed.ts). */
      readonly ran: Ran | null
      /** How a command ended, where it says. */
      readonly exit: number | null
      /** Every file it names, as it names them: what it touched, wrote or pointed at. */
      readonly touches: ReadonlyArray<string>
      /** A call to one of the person's MCP servers: which, and what it did; one that acted outside stands out as a card (ADR-097). */
      readonly mcp?: ToolMcp
      /** A search on the web, by its query, or a page the agent read, by its address: drawn as from outside the repository. */
      readonly web?: NonNullable<ToolContent['web']>
      /** A sub-agent it started, with the calls it made under it (`nested`), and the start of what it reported back. */
      readonly subAgent?: ToolSubAgent
      /** The sub-agent's call that made it, by its item: it stands under that call, where that is in the same turn. */
      readonly parent?: string
    } & HandedParts)
  | {
      readonly kind: 'plan'
      readonly id: string
      readonly steps: ReadonlyArray<{ readonly id: string; readonly label: string; readonly state: PlanState }>
    }
  | {
      readonly kind: 'notice'
      readonly id: string
      readonly text: string
      readonly tone: 'info' | 'warning' | 'error'
      /** What the line offers: a review a lead or the coordinator offered a task. */
      readonly offer?: Offer
      /** For an agent's turn that failed: why, as the runtime classes it (`auth_required`…), and the agent's own words, apart. */
      readonly failure?: string
      readonly detail?: string
    }
  /** Pictures the agent showed the person, in order, each with its caption: open under its work, where it showed them. */
  | { readonly kind: 'pictures'; readonly id: string; readonly pictures: ReadonlyArray<ShownPicture> }
  /** A version of one of the project's canvases the agent published or opened (ADR-104): open under its work, a line that opens it. */
  | { readonly kind: 'canvas'; readonly id: string; readonly canvas: CanvasContent }
  /** An artifact the agent started (ADR-104): open under what it said, a picture of it. */
  | { readonly kind: 'artifact'; readonly id: string; readonly artifact: ArtifactContent }

/** What a notice offers: parts set up twice, as a preset; or a review a lead or the coordinator offered a task (`offer_review`). */
export type Offer = NonNullable<Extract<ThreadItem, { kind: 'notice' }>['content']['offer']>
export type StepResult = Extract<ThreadItem, { kind: 'step_result' }>['content']
export type TaskCardContent = Extract<ThreadItem, { kind: 'task' }>['content']
export type ArrivalContent = Extract<ThreadItem, { kind: 'arrival' }>['content']
export type QuestionContent = Extract<ThreadItem, { kind: 'question' }>['content']
export type RunContent = Extract<ThreadItem, { kind: 'run' }>['content']
export type CanvasContent = Extract<ThreadItem, { kind: 'canvas' }>['content']
export type IssueDraftContent = Extract<ThreadItem, { kind: 'issue_draft' }>['content']
export type IssueChangesContent = Extract<ThreadItem, { kind: 'issue_changes' }>['content']
export type SetupContent = Extract<ThreadItem, { kind: 'setup' }>['content']
export type PushRequestContent = Extract<ThreadItem, { kind: 'push_request' }>['content']
export type ReviewDraftContent = Extract<ThreadItem, { kind: 'review_draft' }>['content']
export type AutomationCardContent = Extract<ThreadItem, { kind: 'automation' }>['content']
export type TaskAskContent = Extract<ThreadItem, { kind: 'task_ask' }>['content']
export type SettingChangeContent = Extract<ThreadItem, { kind: 'setting' }>['content']
export type SmallChangeContent = Extract<ThreadItem, { kind: 'small_change' }>['content']
export type ModelMoveContent = Extract<ThreadItem, { kind: 'model_move' }>['content']
export type ArtifactContent = Extract<ThreadItem, { kind: 'artifact' }>['content']
export type MergeLineContent = Extract<ThreadItem, { kind: 'merge_line' }>['content']

/**
 * How a setup stands: under way; stopped as Althar quit; gone through; or
 * failed, as its command did, or as it couldn't copy a file a recorded setup
 * names (ADR-080), though its command exited 0. The one rule the thread's
 * line for it and its round's fold both read.
 */
export const setupStanding = (setup: SetupContent): 'running' | 'stopped' | 'done' | 'failed' | 'missing' => {
  const { ended } = setup
  if (ended === null) return 'running'
  if (ended.stopped) return 'stopped'
  if (ended.code !== 0) return 'failed'
  return (ended.missing?.length ?? 0) > 0 ? 'missing' : 'done'
}

export type Block =
  | {
      readonly kind: 'you'
      readonly move?: string
      readonly id: string
      readonly text: string
      readonly at: string
      readonly delivery: Delivery
      /** The links in it Althar could unfurl: issues and pull requests. */
      readonly links: ReadonlyArray<Unfurl>
      /** The images the person sent with it. */
      readonly pictures: ReadonlyArray<Picture>
      /** The files and folders the person sent with it. */
      readonly files: ReadonlyArray<AttachedFile>
      /** What they said of lines of the task's diff, each with its code (decisions: desktop-app § Comments on the diff). */
      readonly comments?: ReadonlyArray<SentLineComment>
    }
  | {
      readonly kind: 'turn'
      readonly id: string
      readonly agentId: string | null
      /** The model its turn ran on, where the runtime recorded it: the round keeps it when the session moves on. */
      readonly model: string | null
      readonly at: string
      /** Everything it did and said, in order. */
      readonly parts: ReadonlyArray<Part>
      /** What folds: all but its last message. */
      readonly work: ReadonlyArray<Part>
      /** What stays open under the fold: its last message, unless a step's result follows. */
      readonly said: ReadonlyArray<Part>
      /** It is still running. */
      readonly live: boolean
      /** It runs, and what it writes now is its answer: its work is over, and folds (`answers`). */
      readonly answering: boolean
      /** How long it worked, from its first item to its last, until now while it works, or until it began to answer. */
      readonly took: string
      /** While it runs, what it is doing now, in one line; none while it writes. */
      readonly doing: Doing | null
      /** What it handed back beside its words: pictures, documents, files. */
      readonly handed: Handed
      /** Once it is over, where its time went, as the runtime kept it for its turns; null where none of them did. */
      readonly spent: Spent | null
    }
  | {
      readonly kind: 'divider'
      readonly id: string
      readonly text: string
      /** Something went wrong, or needs the person: said as a problem. */
      readonly tone: 'info' | 'warning'
      /** Words in the text that are links, and what the line is built on, folded under it. */
      readonly links?: ReadonlyArray<{ readonly label: string; readonly url: string; readonly at?: number }>
      readonly details?: string
      /** The failed checks it names: the end of each one's log, or why it couldn't be read, folded under it. */
      readonly logs?: ReadonlyArray<CheckLogShown>
    }
  /**
   * The agent compacting its context, as it reported it, with the summary it
   * kept and how far it took the context, where Althar knows: one of the
   * thread's small lines (lines/foldLines.ts), or a problem where it failed.
   */
  | {
      readonly kind: 'compacted'
      readonly id: string
      readonly status: 'in_progress' | 'completed' | 'failed' | 'cancelled'
      readonly summary: string | null
      readonly span: string | null
      readonly error: string | null
    }
  /** The person stopped the agent's turn here. */
  | { readonly kind: 'interrupted'; readonly id: string }
  /** A review a lead or the coordinator offers a task: its line and its buttons. */
  | {
      readonly kind: 'offer'
      readonly id: string
      readonly text: string
      readonly detail: string | null
      readonly offer: Offer
    }
  | {
      readonly kind: 'step'
      readonly id: string
      readonly at: string
      /** The model its step ran on, where the runtime recorded it. */
      readonly model: string | null
      readonly result: StepResult
    }
  | { readonly kind: 'card'; readonly id: string; readonly card: TaskCardContent }
  /** Something heard from outside: a comment on the task's pull request, its checks, its merge. */
  | {
      readonly kind: 'arrival'
      readonly id: string
      readonly at: string
      /** When it was heard, as an instant: the latest of them, where several say the same. */
      readonly when: string
      readonly arrival: ArrivalContent
      readonly count: number
    }
  /** A question an agent asked the person, standing on its own, as the turn waited on it: answered where it is. */
  | { readonly kind: 'question'; readonly id: string; readonly at: string; readonly question: QuestionContent }
  /** A run of the project Althar started, where it was asked for (ADR-023). */
  | { readonly kind: 'run'; readonly id: string; readonly run: RunContent }
  /** An issue the coordinator drafted, filed only when the person says. */
  | { readonly kind: 'draft'; readonly id: string; readonly draft: IssueDraftContent }
  /** Changes to issues the coordinator, a lead or Althar proposed, applied only when the person says; or a comment or link, applied at once. */
  | { readonly kind: 'changes'; readonly id: string; readonly changes: IssueChangesContent }
  /** Althar setting up the task's worktree, before its lead starts (ADR-023). */
  | { readonly kind: 'setup'; readonly id: string; readonly setup: SetupContent }
  /** The lead asking the person to push its new commits to the task's pull request: when it asked, or when it settled. */
  | { readonly kind: 'push'; readonly id: string; readonly at: string; readonly request: PushRequestContent }
  /** A review the lead drafted of someone else's pull request, posted only when the person says. */
  | { readonly kind: 'review'; readonly id: string; readonly review: ReviewDraftContent }
  /** An automation the coordinator proposed or changed, or asks the person to resume or run now: turned on, undone or answered where it is. */
  | { readonly kind: 'automation'; readonly id: string; readonly automation: AutomationCardContent }
  /** The coordinator asking the person to stop, hold, restart or settle a task: answered where it is. */
  | { readonly kind: 'task_ask'; readonly id: string; readonly ask: TaskAskContent }
  /** An agent's change to a setting: a line with Undo, or a card the person presses first (ADR-097). */
  | { readonly kind: 'setting'; readonly id: string; readonly change: SettingChangeContent }
  /** A small change's card: what its one-step path skipped, each step with its time, and Merge (README section 6). */
  | { readonly kind: 'small_change'; readonly id: string; readonly card: SmallChangeContent }
  /** Auto's line on moving the lead to a lighter model, with the way back (README section 7). */
  | { readonly kind: 'model_move'; readonly id: string; readonly move: ModelMoveContent }
  /** The merge line for a branch: one card, kept current in place. */
  | { readonly kind: 'merge_line'; readonly id: string; readonly line: MergeLineContent }
  /** What Althar did between two messages, as one line (`foldLines`, lines/foldLines.ts). */
  | LinesBlock
  /** A later version of an artifact this thread started, arrived as a picture of its own (ADR-104). */
  | { readonly kind: 'artifact'; readonly id: string; readonly artifact: ArtifactContent }
  /**
   * The agent's turn runs on what it was last asked, and it hasn't said
   * anything yet: where its reply will start, held for it, with how long it
   * has been once that is worth saying, and whether that is longer than usual.
   */
  | {
      readonly kind: 'waiting'
      readonly id: string
      readonly took: string | null
      readonly slow: boolean
      /** Where the agent's start has gone on a few seconds, the step it is on in words ("Signing in to Codex"); null while it is quick. */
      readonly starting: string | null
    }

/** A sub-agent the agent started, as its row says it, and the calls it made, under it. */
export interface ToolSubAgent {
  readonly label: string
  readonly type?: string
  readonly model?: string
  readonly said?: string
  readonly calls: ReadonlyArray<Extract<Part, { kind: 'tool' }>>
}

/** What a call to one of the person's MCP servers did, as its row and card say it. */
export interface ToolMcp {
  readonly server: string
  readonly acts: boolean
  readonly did: string
  readonly words?: string
  readonly link?: string
}

/** ACP's tool kinds, as the kit's. */
/** The notice earlier versions left in a thread when Althar restarted under its lead. */
const RESTARTED = 'Althar restarted.'

/** What Althar says as it carries a step on after a restart, under a new turn of its lead's; and what earlier versions said. */
const CARRIED_ON = new Set(['Carried on after Althar restarted.', 'Althar restarted; the step carried on from here.'])

/** Whether a notice is Althar carrying a step on after a restart: the turn before it is over, whatever runs now. */
export const carriedOn = (content: { readonly source: string; readonly title: string }): boolean =>
  content.source === 'runtime' && CARRIED_ON.has(content.title)

/** What the coordinator passed on to a lead, before notices had roles: by its title. */
const RELAYED_TITLE = 'From the coordinator'

/** What the coordinator passed on to a lead, which Althar says as the lead reads it: by its role, or before roles, its title. */
export const relayed = (content: { readonly title: string; readonly role?: string }): boolean =>
  content.role === 'relayed' || (content.role === undefined && content.title.startsWith(RELAYED_TITLE))

/** How many seconds an agent's first word is waited for before the thread says how long it has been, and then that it's longer than usual. */
export const WAIT = { counted: 3, slow: 30 }

/** The agent's session start going on, as its home says it (`SessionSummary.starting`), with whose it is. */
export interface StartingNow {
  readonly step: StartStepName | 'unknown'
  readonly began: string
  readonly servers?: StartServers
  readonly agentName: string
}

/** The start going on in a session as the window reads it, with whose it is; null where none is, or its home doesn't say. */
export const startingOf = (
  session:
    | { readonly agentName: string; readonly starting?: (Omit<StartingNow, 'agentName'> & { readonly agentName?: string }) | undefined }
    | null
    | undefined,
): StartingNow | null => (session?.starting === undefined ? null : { agentName: session.agentName, ...session.starting })

/**
 * What the line over a turn that waits says while the agent's start is slow: the step it is on, once the start has gone on
 * about as long as a wait is counted, and nothing before, so a quick start never shows its steps (DEV-288). A step this
 * client doesn't know says the start of the agent, which it knows of every start.
 */
export const startingLine = (starting: StartingNow | null | undefined, now: string): string | null =>
  starting == null || (Date.parse(now) - Date.parse(starting.began)) / 1000 < WAIT.counted
    ? null
    : startStepWords(starting.step === 'unknown' ? 'agent' : starting.step, starting.agentName, starting.servers)

export const toolKindOf = (kind: string): ToolKind => {
  switch (kind) {
    case 'read':
      return ToolKind.Read
    case 'edit':
      return ToolKind.Edit
    case 'delete':
      return ToolKind.Delete
    case 'move':
      return ToolKind.Move
    case 'search':
      return ToolKind.Search
    case 'execute':
      return ToolKind.Run
    case 'think':
      return ToolKind.Think
    case 'fetch':
      return ToolKind.Fetch
    default:
      return ToolKind.Other
  }
}

/**
 * What a tool call does, in a word, before what it does it to: as it runs
 * ("Running"), once done ("Ran"), and otherwise, when it was declined, failed
 * or stopped, the plain verb ("Run"), which the kit marks as such. A command
 * that failed still ran: it says so, and the kit's red cross says how it went.
 */
export const verbs: Readonly<Record<ToolKind, { readonly plain: string; readonly running: string; readonly done: string }>> =
  words.app.conversation.thread.verbs

/** The verb for a tool call as it stands. */
export const verbFor = (toolKind: ToolKind, state: ToolState): string => {
  const verb = verbs[toolKind]
  const ran = state === ToolState.Done || (state === ToolState.Failed && toolKind === ToolKind.Run)
  return state === ToolState.Running ? verb.running : ran ? verb.done : verb.plain
}

/** A tool call's status, as the kit's. One declined says so; one left running when its turn has ended was stopped with it. */
export const toolStateOf = (status: string, turnRunning: boolean, declined = false): ToolState => {
  if (declined) return ToolState.Declined
  switch (status) {
    case 'completed':
      return ToolState.Done
    case 'failed':
      return ToolState.Failed
    default:
      return turnRunning ? ToolState.Running : ToolState.Cancelled
  }
}

/** Who refused a call and why, in a few words for its row. The person's own refusal needs none. */
export const declinedWords = (by?: 'rules' | 'coordinator' | 'person', why?: string): string | undefined => {
  if (by !== 'rules' && by !== 'coordinator') return undefined
  const who = by === 'rules' ? text.refusedByRules : text.refusedByCoordinator
  const reason = why?.replace(/`/g, '').replace(/\.$/, '').trim()
  return reason ? text.refusedWhy(who, reason) : who
}

/** What the lead is told of a command the person's Never rule refused, which Althar says under the call (runtime permissions/permissions.ts). */
const REFUSED = 'Refused by your rule'

type RefusableCall = { readonly declinedBy?: 'rules' | 'coordinator' | 'person'; readonly declinedWhy?: string }

/** The words of a refusal by the person's own rule, where the call was one. */
export const ruleRefusal = (call: RefusableCall): string | undefined =>
  call.declinedBy === 'rules' && call.declinedWhy?.startsWith(REFUSED) === true ? call.declinedWhy : undefined

/** A plan step's status, as the kit's. A step still in progress when its turn has ended waits for the next. */
export const planStateOf = (status: string, turnRunning: boolean): PlanState =>
  status === 'completed' ? PlanState.Done : status === 'in_progress' && turnRunning ? PlanState.Running : PlanState.Queued

type ToolContent = Extract<ThreadItem, { kind: 'tool_call' }>['content']
type NoticeContent = Extract<ThreadItem, { kind: 'notice' }>['content']

/** A path inside the worktree, from the worktree; any other, whole. */
const within = (path: string, worktree: string | null) =>
  worktree !== null && path.startsWith(`${worktree}/`) ? path.slice(worktree.length + 1) : path

/** Words an agent's title may start with that say what it does, which the row's own verb says already. */
const TITLE_VERBS = new Set([
  'read',
  'write',
  'edit',
  'create',
  'delete',
  'move',
  'list',
  'search',
  'find',
  'fetch',
  'run',
  'open',
  'call',
  'use',
])

/**
 * What a tool call acts on: the file it touches or the command it runs when
 * it says, and otherwise its title. A title that starts with a verb of its
 * own ("Write hello.txt", Codex's "Run command") gives the rest, since the
 * row's verb comes from the call's kind. Any other title, such as a command
 * Claude gives as its title ("grep -n …"), is kept whole.
 */
export const targetOf = (content: ToolContent, worktree: string | null): string => {
  const path = content.locations[0]?.path
  if (path !== undefined) return within(path, worktree)
  if (content.command !== null) return content.label ?? content.command
  const space = content.title.indexOf(' ')
  const first = space > 0 ? content.title.slice(0, space).toLowerCase() : ''
  return TITLE_VERBS.has(first) ? content.title.slice(space + 1) : plainTitle(content.title)
}

/** Text an agent is still writing, by the item it will be. */
export interface Streamed {
  readonly kind: 'agent_message' | 'agent_thought'
  readonly agentId: string
  readonly text: string
  /** Where the thread places the item it will be. */
  readonly sequence: number
  /** When it was first heard. */
  readonly at: string
}

/**
 * A notice as the window says it. One the runtime marked with a key is the locale's sentence; the title and description
 * it stored are the English, which is what shows for a key this window doesn't know, and for what an agent wrote.
 */
export const noticeWords = (content: {
  readonly title: string
  readonly description: string | null
  readonly copy?: { readonly key: string; readonly with?: Readonly<Record<string, string>> }
}): { readonly title: string; readonly description: string | null } => {
  const host = content.copy?.with?.host
  const notices = words.app.task.notices
  switch (content.copy?.key) {
    case 'endsOnBranch':
      return { title: notices.endsOnBranch, description: null }
    case 'endsOnBranchHost':
      return host === undefined || host === ''
        ? { title: content.title, description: content.description }
        : { title: notices.endsOnBranchHost(host), description: notices.connectHost(host) }
    case 'mcpLeftOut': {
      const worker = content.copy?.with?.worker
      const servers = leftOutOf(content.copy?.with?.servers)
      const [first] = servers
      if (worker === undefined || worker === '' || first === undefined) return { title: content.title, description: content.description }
      return {
        title: notices.mcpLeftOut(servers.length, first.name, worker),
        description: servers
          .map((server) =>
            server.why === 'missing' || server.why === 'checking'
              ? notices.mcpWhy[server.why](server.name, worker, server.program)
              : notices.mcpWhy[server.why](server.name, worker),
          )
          .join(' '),
      }
    }
    default:
      return { title: content.title, description: content.description }
  }
}

/** An MCP server a lead started without on its worker, and why, as the runtime kept it on its line. */
type LeftOut =
  | { readonly name: string; readonly why: 'update' | 'unreachable' }
  | { readonly name: string; readonly why: 'missing' | 'checking'; readonly program: string }

/** Each MCP server a lead started without on its worker, as the runtime kept it on its line; none where it can't be read. */
const leftOutOf = (kept: string | undefined): ReadonlyArray<LeftOut> => {
  try {
    const servers: unknown = JSON.parse(kept ?? '[]')
    if (!Array.isArray(servers)) return []
    const read = servers.map((server: unknown): LeftOut | undefined => {
      if (typeof server !== 'object' || server === null) return undefined
      const { name, why, program } = server as Record<string, unknown>
      if (typeof name !== 'string' || name === '') return undefined
      if ((why === 'missing' || why === 'checking') && typeof program === 'string' && program !== '') return { name, why, program }
      if (why === 'update' || why === 'unreachable') return { name, why }
      return undefined
    })
    // A why this window doesn't know, from a newer workspace: its English is what shows.
    return read.every((server): server is LeftOut => server !== undefined) ? read : []
  } catch {
    return []
  }
}

/** A notice's whole sentence, as the window says it. */
export const noticeText = (content: NoticeContent) => {
  const shown = noticeWords(content)
  return shown.description === null || shown.description === '' ? shown.title : `${shown.title} ${shown.description}`
}

const partOf = (
  item: Extract<
    ThreadItem,
    { kind: 'agent_message' | 'agent_thought' | 'tool_call' | 'plan' | 'notice' | 'pictures' | 'canvas' | 'artifact' }
  >,
  streaming: ReadonlyMap<string, Streamed>,
  turnRunning: boolean,
  worktree: string | null,
  outputs: ReadonlyMap<string, OutputSoFar>,
): Part => {
  switch (item.kind) {
    case 'agent_message':
    case 'agent_thought': {
      const live = streaming.get(item.id)?.text
      // Streaming text is whole each time; the store catches up behind it.
      const text = live !== undefined && live.length >= item.content.text.length ? live : item.content.text
      return item.kind === 'agent_thought'
        ? { kind: 'thought', id: item.id, text }
        : {
            kind: 'message',
            id: item.id,
            text,
            pictures: item.content.pictures,
            files: item.content.files,
            ...(item.content.answer === undefined ? {} : { answer: item.content.answer }),
          }
    }
    case 'tool_call': {
      const { mcp } = item.content
      if (mcp !== undefined) {
        const state = toolStateOf(item.content.status, turnRunning, item.content.declined)
        const why = declinedWords(item.content.declinedBy, item.content.declinedWhy)
        const space = mcp.did.indexOf(' ')
        return {
          kind: 'tool',
          id: item.id,
          toolKind: mcp.acts ? ToolKind.Comment : ToolKind.Mcp,
          verb: space > 0 ? mcp.did.slice(0, space) : mcp.did,
          target: space > 0 ? mcp.did.slice(space + 1) : '',
          state,
          command: null,
          ...(state === ToolState.Declined && why !== undefined ? { why } : {}),
          ...(item.content.answeredFrom === undefined ? {} : { answeredFrom: item.content.answeredFrom }),
          ran: null,
          exit: null,
          touches: [],
          pictures: item.content.pictures,
          files: item.content.files,
          mcp: {
            server: mcp.server,
            acts: mcp.acts,
            did: mcp.did,
            ...(mcp.words === undefined ? {} : { words: mcp.words }),
            ...(mcp.link === undefined ? {} : { link: mcp.link }),
          },
        }
      }
      const { skill, web, subAgent, parent } = item.content
      // A web call is a search, or a page read; a sub-agent's, the agent it started: whatever kind its agent gave it.
      const ranKind =
        web !== undefined
          ? web.action === 'search'
            ? ToolKind.Search
            : ToolKind.Fetch
          : subAgent !== undefined
            ? ToolKind.Agent
            : toolKindOf(item.content.toolKind)
      // A load is a row of its own, naming the skill; a command that printed one stays what it ran, and says so.
      const toolKind = skill !== undefined && ranKind !== ToolKind.Run ? ToolKind.Skill : ranKind
      const state = toolStateOf(item.content.status, turnRunning, item.content.declined)
      const refused = ruleRefusal(item.content)
      const why = refused === undefined ? declinedWords(item.content.declinedBy, item.content.declinedWhy) : undefined
      // An MCP tool's raw name never shows: it reads as what it does, in the tense of how far it is.
      const own =
        toolKind === ToolKind.Other
          ? toolWordsOf(item.content.title, state === ToolState.Running ? 'running' : state === ToolState.Done ? 'done' : 'plain')
          : undefined
      const ownSpace = own === undefined ? -1 : own.indexOf(' ')
      return {
        kind: 'tool',
        id: item.id,
        toolKind,
        verb:
          own !== undefined
            ? ownSpace > 0
              ? own.slice(0, ownSpace)
              : own
            : toolKind === ToolKind.Skill && skill?.reported === false
              ? text.readSkillVerb
              : verbFor(toolKind, state),
        target:
          own !== undefined
            ? ownSpace > 0
              ? own.slice(ownSpace + 1)
              : ''
            : toolKind === ToolKind.Skill && skill !== undefined
              ? text.skillNames(skill.names)
              : web !== undefined
                ? web.action === 'search'
                  ? text.web(web.query)
                  : web.url
                : subAgent !== undefined
                  ? subAgent.label
                  : targetOf(item.content, worktree),
        ...(skill === undefined ? {} : { skills: skill }),
        ...(web === undefined ? {} : { web }),
        ...(subAgent === undefined ? {} : { subAgent: { ...subAgent, calls: [] } }),
        ...(parent === undefined ? {} : { parent }),
        state,
        command: item.content.command,
        ...(item.content.label === undefined ? {} : { label: item.content.label }),
        ...(item.content.allowedBy === undefined ? {} : { allowedBy: item.content.allowedBy }),
        ...(item.content.answeredFrom === undefined ? {} : { answeredFrom: item.content.answeredFrom }),
        ...(state === ToolState.Declined && why !== undefined ? { why } : {}),
        ...(state === ToolState.Declined && refused !== undefined ? { refused } : {}),
        ...(state === ToolState.Failed && item.content.server !== undefined ? { server: item.content.server } : {}),
        ran: ranOf(item.content, state, outputs.get(item.id)),
        exit: item.content.exit,
        touches: [...item.content.locations.map((location) => location.path), ...item.content.files.map((file) => file.path)],
        pictures: item.content.pictures,
        files: item.content.files,
      }
    }
    case 'plan':
      return {
        kind: 'plan',
        id: item.id,
        steps: item.content.entries.map((entry, index) => ({
          id: `${item.id}-${index}`,
          label: entry.content,
          state: planStateOf(entry.status, turnRunning),
        })),
      }
    case 'notice': {
      const { failure, title, description, severity } = item.content
      // A failed turn's headline says what went wrong; the agent's own words stand apart, under it.
      if (failure !== undefined)
        return {
          kind: 'notice',
          id: item.id,
          text: title,
          tone: severity,
          failure,
          ...(description === null ? {} : { detail: description }),
        }
      if (item.content.offer !== undefined)
        return {
          kind: 'notice',
          id: item.id,
          text: title,
          tone: severity,
          offer: item.content.offer,
          ...(description === null ? {} : { detail: description }),
        }
      return { kind: 'notice', id: item.id, text: noticeText(item.content), tone: severity }
    }
    case 'pictures':
      return { kind: 'pictures', id: item.id, pictures: item.content.pictures }
    case 'canvas':
      return { kind: 'canvas', id: item.id, canvas: item.content }
    case 'artifact':
      return { kind: 'artifact', id: item.id, artifact: item.content }
  }
}

/** What blocks are made from: a thread's items, whether its agent is mid-turn, and the worktree its paths are under. */
export interface ThreadSource {
  readonly items: ReadonlyArray<ThreadItem>
  readonly turnRunning: boolean
  readonly worktree: string | null
  /** What waits its turn is in the composer's queue, not here: see `queueShown`. The turn running, when not said. */
  readonly queue?: boolean
  /** Commands' output as far as it has come, by their tool call's item, while they run. */
  readonly outputs?: ReadonlyMap<string, OutputSoFar>
  /** When the turn running started, by the runtime's clock: what the wait for its first word is counted from. */
  readonly turnStarted?: string | null
  /** The agent's start going on, where its session is starting: what a slow start says it is on. */
  readonly starting?: StartingNow | null
  /** When what opens the thread was asked, where it isn't one of its items, as a task's request: the agent's first turn answers it. */
  readonly openedAt?: string | null
  /**
   * What waits after the agent's last reply is being read now, with nothing
   * to wait behind (see `readingNow`): it is what the reply is waited for,
   * not a queue, though the agent may still be starting to read it.
   */
  readonly reading?: boolean
  /** The person just sent again what wasn't sent: it shows as on its way, not as not sent. */
  readonly resending?: boolean
  /** A locally sent first message is starting an absent session. */
  readonly readingLocally?: boolean
  /** When the agent's last turn ended, by the runtime's clock: a message delivered before it was answered, if with nothing. */
  readonly turnEnded?: string | null
  /** When the newest of what comes before these items was written, where they are the last stretch of a longer thread. */
  readonly earlierAt?: string
  /** Where each turn's time went, by its id, as the snapshot carries them (`turnsById`). */
  readonly turns?: ReadonlyMap<string, TurnTime>
}

/** What a part handed back, for the turn to gather. */
const partHanded = (part: Part): PartHanded => {
  switch (part.kind) {
    case 'message':
      return { id: part.id, pictures: part.pictures, files: part.files }
    case 'tool':
      return { id: part.id, pictures: part.pictures, files: part.files, undone: part.state !== ToolState.Done, target: part.target }
    default:
      return { id: part.id, pictures: [], files: [] }
  }
}

/**
 * A turn's work and what it said: all but its last message folds, and all of it before a step's result; while it runs,
 * all but what it is writing now. Pictures it showed the person never fold.
 */
const splitOf = (parts: ReadonlyArray<Part>, beforeStep: boolean, running: boolean) => {
  // A turn an error ended says so in the open: there's no answer to come.
  const ending = parts.at(-1)
  const failed = ending?.kind === 'notice' && ending.tone === 'error' ? parts.length - 1 : -1
  const last = running
    ? ending?.kind === 'message'
      ? parts.length - 1
      : -1
    : beforeStep
      ? -1
      : parts.findLastIndex((part) => part.kind === 'message')
  const open = (part: Part, index: number) =>
    index === last || index === failed || part.kind === 'pictures' || part.kind === 'canvas' || part.kind === 'artifact'
  const said = parts.filter(open)
  return {
    work: parts.filter((part, index) => !open(part, index)),
    // An artifact it started shows under what it said of it, however the turn went.
    said: [...said.filter((part) => part.kind !== 'artifact'), ...said.filter((part) => part.kind === 'artifact')],
  }
}

/**
 * A turn's parts, each thought with how long it took, until the next part
 * or, for its last, until the turn ended; and the part a running turn is on
 * now, live.
 */
const timed = (
  parts: ReadonlyArray<Part>,
  atOf: ReadonlyMap<string, string>,
  running: boolean,
  ended: string | undefined,
): ReadonlyArray<Part> =>
  parts.map((part, index) => {
    const last = index === parts.length - 1
    const live = running && last
    if (part.kind === 'message') return live ? { ...part, live } : part
    if (part.kind !== 'thought') return part
    const from = atOf.get(part.id)
    const to = last ? (running ? undefined : ended) : atOf.get(parts[index + 1]?.id ?? '')
    const thought = from === undefined || to === undefined || Date.parse(to) - Date.parse(from) < 1000 ? null : took(from, to)
    return { ...part, took: thought, ...(live ? { live } : {}) }
  })

/** What a running turn is doing now, as its one line says it: a step, by the kind of tool it is, or what it thinks about. */
export interface Doing {
  /** The kind of tool it is running, for its icon; null while it thinks. */
  readonly tool: ToolKind | null
  readonly text: string
}

/**
 * What a running turn is doing now, from its latest step: the tool it runs,
 * or ran last, as it runs ("Reading MEMORY.md"), until the next replaces it;
 * a thought by its latest heading, where it has one (Codex's), else
 * Thinking; Thinking too before any step. What it says, its plan and
 * Althar's notes aren't steps. While it writes, none: its words are.
 */
export const doingOf = (work: ReadonlyArray<Part>, writing: boolean): Doing | null => {
  if (writing) return null
  const step = work.findLast((part) => part.kind === 'tool' || part.kind === 'thought')
  if (step?.kind === 'tool') return { tool: step.toolKind, text: text.doing(verbs[step.toolKind].running, oneLine(step.target)) }
  return { tool: null, text: (step?.kind === 'thought' ? headingOf(step.text) : null) ?? text.thinking }
}

/**
 * How long what an agent writes after its steps may grow, where it doesn't say whether it is its answer (Claude Code,
 * OpenCode), before it reads as one: what an agent says between its steps is a sentence or two.
 */
const NOTE_LENGTH = 280
/** A list, a heading, a table or code: what an answer has, and a word on the way between steps doesn't. */
const ANSWER_BLOCK = /^ {0,3}(?:[-*+] |\d{1,3}[.)] |#{1,6} |```|~~~|\|)/m

/**
 * What a turn writes after its steps is its answer, ending its turn, rather than a word on the way to its next step: where
 * the agent says which (Codex), as it says; else once it is more than a note, longer than a sentence or two, or with a
 * list, a heading, a table or code. Should a step follow after all, it was a word on the way, and its work goes on.
 */
export const answers = (message: { readonly text: string; readonly answer?: boolean }): boolean =>
  message.answer ?? (message.text.trim().length > NOTE_LENGTH || ANSWER_BLOCK.test(message.text))

/** Whether news is only that: it says the same again, with no words of someone's to lose. */
const FOLDS = new Set(['checks', 'merged', 'closed', 'ready'])

/**
 * Where the news repeats the line just before it (same kind, outcome, pull
 * request by its address and sender, and the same failures, nothing between), one line with the latest time and a
 * count. The records keep both.
 */
export const foldArrival = (last: Block | undefined, next: Extract<Block, { kind: 'arrival' }>): Block => {
  if (last?.kind !== 'arrival') return next
  const a = last.arrival
  const b = next.arrival
  const same =
    FOLDS.has(b.kind) &&
    a.kind === b.kind &&
    a.where === b.where &&
    a.url === b.url &&
    a.from === b.from &&
    ((a.failed ?? 0) === 0) === ((b.failed ?? 0) === 0) &&
    // A failure is read by its details, so only runs that show the same ones fold.
    JSON.stringify([a.failing, a.logs]) === JSON.stringify([b.failing, b.logs])
  return same ? { ...next, id: last.id, count: last.count + 1 } : next
}

export const text = words.app.conversation.thread

/**
 * A turn's parts with each sub-agent's calls under it: a call made by a
 * sub-agent of the same turn (`parent`) goes from the turn's own steps into
 * its sub-agent's, in order. One whose sub-agent isn't in the turn stays
 * where it is.
 */
export const nested = (parts: ReadonlyArray<Part>): ReadonlyArray<Part> => {
  const agents = new Set(parts.flatMap((part) => (part.kind === 'tool' && part.subAgent !== undefined ? [part.id] : [])))
  if (agents.size === 0) return parts
  const parentOf = new Map(
    parts.flatMap((part) =>
      part.kind === 'tool' && part.parent !== undefined && agents.has(part.parent) ? [[part.id, part.parent] as const] : [],
    ),
  )
  // A call goes under its sub-agent where following its sub-agents up ends at one of the turn's own steps: calls that
  // name each other in a ring stay where they are, all of them shown.
  const rooted = (id: string) => {
    const seen = new Set([id])
    for (let up = parentOf.get(id); up !== undefined; up = parentOf.get(up)) {
      if (seen.has(up)) return false
      seen.add(up)
    }
    return true
  }
  const under = new Map<string, Array<Extract<Part, { kind: 'tool' }>>>()
  const top: Array<Part> = []
  for (const part of parts) {
    const parent = parentOf.get(part.id)
    if (part.kind === 'tool' && parent !== undefined && rooted(part.id)) {
      const calls = under.get(parent) ?? []
      calls.push(part)
      under.set(parent, calls)
    } else top.push(part)
  }
  // A sub-agent's own sub-agents keep theirs under them, as deep as they go: what is nested is a tree, so this ends.
  const withCalls = <P extends Part>(part: P): P =>
    part.kind === 'tool' && part.subAgent !== undefined
      ? { ...part, subAgent: { ...part.subAgent, calls: (under.get(part.id) ?? []).map(withCalls) } }
      : part
  return top.map(withCalls)
}

/** The blocks of a thread, oldest first, with what is still being written but not yet read at the end. */
export const blocksOf = (
  source: ThreadSource,
  streaming: ReadonlyMap<string, Streamed>,
  ago: (iso: string) => string,
  now: string = new Date().toISOString(),
): ReadonlyArray<Block> => {
  const { turnRunning, worktree } = source
  const queue = source.queue ?? turnRunning
  const outputs = source.outputs ?? new Map<string, OutputSoFar>()
  const blocks: Array<Block> = []
  /** What the agent was last asked, in the thread: what the person said it has, or what the coordinator passed on. */
  let asked: ThreadItem | null = null
  /** When the newest item so far was written; and whether what was last asked waited behind something newer, as a turn at work. */
  let newest = source.earlierAt === undefined ? 0 : Date.parse(source.earlierAt)
  let waitedBehind = false
  /** Whether what was last asked is still on its way to the agent: the window's copy of what the person sent, or queued in the store. */
  let onItsWay = false
  /** Where Althar last carried a step on after a restart, among the blocks. */
  let restartedAt = -1
  /** When each turn began and last grew, by its id. */
  const spans = new Map<string, { from: string; to: string }>()
  const deliveryOf = new Map<string, string | undefined>()
  /** When each part was first heard, by its id: how long a thought took is read from them. */
  const atOf = new Map<string, string>()
  /** Each branch's newest merge card, which the pill on the composer's edge holds while it moves (renderer/shared/merges/merging.ts). */
  const newestCard = newestCards(source.items)
  const add = (agentId: string | null, at: string, part: Part, model: string | null = null, delivery?: string) => {
    atOf.set(part.id, at)
    const last = blocks.at(-1)
    if (
      last?.kind === 'turn' &&
      last.agentId === agentId &&
      (model === null || last.model === null || last.model === model) &&
      (delivery === undefined || deliveryOf.get(last.id) === delivery) &&
      (source.turnStarted == null ||
        Date.parse(at) < Date.parse(source.turnStarted) ||
        Date.parse(spans.get(last.id)?.to ?? at) >= Date.parse(source.turnStarted))
    ) {
      if (delivery !== undefined) deliveryOf.set(last.id, delivery)
      blocks[blocks.length - 1] = { ...last, parts: [...last.parts, part] }
      const span = spans.get(last.id)
      if (span !== undefined) spans.set(last.id, { ...span, to: at })
      return
    }
    blocks.push({
      kind: 'turn',
      id: part.id,
      agentId,
      model,
      at: ago(at),
      parts: [part],
      work: [],
      said: [],
      live: false,
      answering: false,
      took: '',
      doing: null,
      handed: handedBy([], null),
      spent: null,
    })
    spans.set(part.id, { from: at, to: at })
    deliveryOf.set(part.id, delivery)
  }
  for (const item of source.items) {
    const before = newest
    newest = Math.max(newest, Date.parse(item.createdAt))
    // The agent asking the person something: its question stands in its place.
    if (item.kind === 'tool_call' && item.content.asks === true) continue
    switch (item.kind) {
      case 'user_message': {
        // What waits its turn shows in the composer's queue, where it can be edited or taken back; what was taken back is gone.
        // One held for the person stays where it is, saying it waits for them.
        if (
          item.input?.state === 'withdrawn' ||
          (queue &&
            item.input?.state === 'queued' &&
            item.input.held !== true &&
            !item.input.interrupting &&
            item.input.claimed !== true &&
            !(source.readingLocally === true && locallyReading(item)))
        )
          continue
        // Being read now, it is the agent's already, in the store's word a moment later. One no agent is on its way to read
        // says so, with Send again, unless the person just sent it again: one in the composer's queue stays there, to edit.
        // One its failed turn held for the person waits for them, with Try again: nothing else sends it, as theirs.
        const delivery =
          item.input?.state === 'queued' && item.input.held === true
            ? Delivery.Held
            : item.input?.state === 'queued' && item.input.unsent === true && source.resending !== true
              ? Delivery.NotSent
              : item.input?.state === 'queued' && item.input.claimed !== true && (item.input.interrupting || source.reading !== true)
                ? item.input.interrupting
                  ? Delivery.Interrupting
                  : Delivery.Queued
                : Delivery.Delivered
        blocks.push({
          kind: 'you',
          id: item.id,
          move: messageMove(item),
          text: item.content.text,
          at: ago(item.createdAt),
          delivery,
          links: item.content.links,
          pictures: item.content.pictures,
          files: item.content.files,
          ...(item.content.comments === undefined || item.content.comments.length === 0 ? {} : { comments: item.content.comments }),
        })
        if (delivery === Delivery.Delivered) {
          asked = item
          waitedBehind = before > Date.parse(item.createdAt)
          onItsWay = isSending(item.id) || item.input?.state === 'queued'
        }
        continue
      }
      case 'arrival':
        const folded = foldArrival(blocks.at(-1), {
          kind: 'arrival',
          id: item.id,
          at: ago(item.createdAt),
          when: item.createdAt,
          arrival: item.content,
          count: 1,
        })
        if (folded.kind === 'arrival' && folded.count > 1) blocks[blocks.length - 1] = folded
        else blocks.push(folded)
        continue
      case 'step_result': {
        // The step ended with this: the turn that did the work ran until now.
        const last = blocks.at(-1)
        const span = last?.kind === 'turn' ? spans.get(last.id) : undefined
        if (last?.kind === 'turn' && span !== undefined) spans.set(last.id, { ...span, to: item.createdAt })
        blocks.push({ kind: 'step', id: item.id, at: ago(item.createdAt), model: item.content.model ?? null, result: item.content })
        continue
      }
      case 'task':
        blocks.push({ kind: 'card', id: item.id, card: item.content })
        continue
      case 'question':
        blocks.push({ kind: 'question', id: item.id, at: ago(item.createdAt), question: item.content })
        continue
      case 'run':
        blocks.push({ kind: 'run', id: item.id, run: item.content })
        continue
      case 'issue_draft':
        blocks.push({ kind: 'draft', id: item.id, draft: item.content })
        continue
      case 'issue_changes':
        blocks.push({ kind: 'changes', id: item.id, changes: item.content })
        continue
      case 'setup':
        blocks.push({ kind: 'setup', id: item.id, setup: item.content })
        continue
      case 'push_request':
        blocks.push({ kind: 'push', id: item.id, at: ago(item.content.settledAt ?? item.createdAt), request: item.content })
        continue
      case 'review_draft':
        blocks.push({ kind: 'review', id: item.id, review: item.content })
        continue
      case 'automation':
        blocks.push({ kind: 'automation', id: item.id, automation: item.content })
        continue
      case 'task_ask':
        blocks.push({ kind: 'task_ask', id: item.id, ask: item.content })
        continue
      case 'setting':
        blocks.push({ kind: 'setting', id: item.id, change: item.content })
        continue
      case 'small_change':
        blocks.push({ kind: 'small_change', id: item.id, card: item.content })
        continue
      case 'model_move':
        blocks.push({ kind: 'model_move', id: item.id, move: item.content })
        continue
      case 'artifact':
        // Started here, it is part of the turn that started it; a later version arrives as a picture of its own.
        if (item.content.version === null) break
        blocks.push({ kind: 'artifact', id: item.id, artifact: item.content })
        continue
      case 'merge_line':
        // A card still moving is the pill's, on the composer's edge; one all in stands where it was asked.
        if (!newestCard.has(item.id) || allIn(item.content)) blocks.push({ kind: 'merge_line', id: item.id, line: item.content })
        continue
      case 'notice':
        // An errand that merges, moving on: what it waits for joins the pill, and its line folds there.
        if (item.content.errand?.quiet === true) continue
        // A restart is Althar's business, not the person's; earlier versions said so in the thread.
        if (item.content.source === 'runtime' && item.content.title === RESTARTED) continue
        // The agent's context compacted: a line of its own, with what it kept behind it.
        if (item.content.role === 'compacted') {
          const { compaction } = item.content
          blocks.push({
            kind: 'compacted',
            id: item.id,
            status: compaction?.status ?? 'completed',
            summary: compaction?.summary ?? null,
            span: item.content.description,
            error: compaction?.error ?? null,
          })
          continue
        }
        // The person stopped the turn: said where it stopped.
        if (item.content.role === 'interrupted') {
          blocks.push({ kind: 'interrupted', id: item.id })
          continue
        }
        // A review offered a task stands on its own with its buttons.
        if (item.content.offer !== undefined) {
          blocks.push({
            kind: 'offer',
            id: item.id,
            text: item.content.title,
            detail: item.content.description,
            offer: item.content.offer,
          })
          continue
        }
        // What Althar itself says, such as a change of agent, is a line across the thread.
        if (item.content.source === 'runtime') {
          blocks.push({
            kind: 'divider',
            id: item.id,
            text: noticeText(item.content),
            tone: item.content.severity === 'info' ? 'info' : 'warning',
            ...(item.content.links === undefined ? {} : { links: item.content.links }),
            ...(item.content.details === undefined ? {} : { details: item.content.details }),
            ...(item.content.logs === undefined ? {} : { logs: item.content.logs }),
          })
          if (carriedOn(item.content)) restartedAt = blocks.length - 1
          if (relayed(item.content)) {
            asked = item
            waitedBehind = before > Date.parse(item.createdAt)
            onItsWay = false
          }
          continue
        }
    }
    add(item.agentId, item.createdAt, partOf(item, streaming, turnRunning, worktree, outputs), item.model ?? null, item.turn)
  }
  // A message the store has placed but the window hasn't read yet shows from its first words.
  const read = new Set(source.items.map((item) => item.id))
  for (const [id, streamed] of streaming) {
    if (read.has(id)) continue
    add(
      streamed.agentId,
      streamed.at,
      streamed.kind === 'agent_thought'
        ? { kind: 'thought', id, text: streamed.text }
        : { kind: 'message', id, text: streamed.text, pictures: [], files: [] },
    )
  }
  // The turn running is the last one, unless what the agent was last asked came after it: then the last is over, and the
  // running one hasn't said anything yet; or none runs yet, as the agent starts to read it.
  const lastTurn = blocks.findLastIndex((block) => block.kind === 'turn')
  const lastBlock = blocks[lastTurn]
  const lastSpan = lastBlock?.kind === 'turn' ? spans.get(lastBlock.id) : undefined
  const startingTurn =
    turnRunning && source.turnStarted != null && lastSpan !== undefined && Date.parse(source.turnStarted) > Date.parse(lastSpan.to)
  const askedId = asked?.id
  // Where what it was last asked stands: among the blocks, or before them all, where it opens the thread from outside it.
  const askedAt = askedId !== undefined ? blocks.findLastIndex((block) => block.id === askedId) : source.openedAt == null ? null : -0.5
  const askedWhen = startingTurn ? source.turnStarted : (asked?.createdAt ?? source.openedAt)
  // Between turns it is waited on only on its way to the agent, or given to it with no turn ended since: a turn that ended on it,
  // interrupted or with nothing said, has answered it as far as it will.
  const over = !onItsWay && source.turnEnded != null && askedWhen != null && Date.parse(source.turnEnded) >= Date.parse(askedWhen)
  // The person stopped the turn on it: answered as far as it will be, even where the session starting next knows of no turn ended.
  const stoppedAt = blocks.findLastIndex((block) => block.kind === 'interrupted')
  const stopped = askedAt !== null && stoppedAt > askedAt && stoppedAt > lastTurn
  const waiting =
    startingTurn || (askedAt !== null && askedAt > lastTurn && !stopped && (turnRunning || (source.reading === true && !over)))
  // Nor where Althar carried the step on after it, after a restart: the turn running is a later one that has said nothing yet.
  const runningTurn = turnRunning && !waiting && restartedAt < lastTurn ? lastTurn : -1
  // What an agent says after its step's result, closing its turn, folds with the work that led to it. A run it starts on its own after, with tool calls or a plan, is work of its own: it folds under its own time, and its last message shows.
  const merged: Array<Block> = []
  blocks.forEach((block, index) => {
    const step = merged.at(-1)
    const before = merged.at(-2)
    const closing =
      block.kind === 'turn' &&
      step?.kind === 'step' &&
      before?.kind === 'turn' &&
      before.agentId === block.agentId &&
      (before.model === null || block.model === null || before.model === block.model) &&
      (deliveryOf.get(before.id) === undefined ||
        deliveryOf.get(block.id) === undefined ||
        deliveryOf.get(before.id) === deliveryOf.get(block.id)) &&
      !block.parts.some((part) => part.kind === 'tool' || part.kind === 'plan')
    if (!closing || index === runningTurn) return void merged.push(block)
    const span = spans.get(before.id)
    const after = spans.get(block.id)
    if (span !== undefined && after !== undefined) spans.set(before.id, { ...span, to: after.to })
    merged[merged.length - 2] = { ...before, parts: [...before.parts, ...block.parts] }
  })
  // Each turn folds its work; the one still running says what it is doing now.
  const live = runningTurn === -1 ? -1 : merged.findLastIndex((block) => block.kind === 'turn')
  // The last turn, over, ran until the runtime says it ended, where that is after its last part and nothing came since but its
  // step's result: a turn stopped while it thought thought until then. Others ran until their last part.
  const lastOver = merged.findLastIndex((block) => block.kind === 'turn')
  const endOf = (index: number, span: { from: string; to: string }) => {
    const ended = source.turnEnded
    if (index !== lastOver || index === live || ended == null || Date.parse(ended) <= Date.parse(span.to)) return span.to
    // The line that says the person stopped it comes after it too.
    const since = merged.slice(index + 1).every((block) => block.kind === 'step' || block.kind === 'interrupted')
    return since && (askedWhen == null || Date.parse(askedWhen) <= Date.parse(span.to)) ? ended : span.to
  }
  // Each item's turn, by which a block over is told where its time went.
  const turnOf = turnOfItems(source.items)
  const drawn = merged.map((block, index): Block => {
    if (block.kind !== 'turn') return block
    const known = spans.get(block.id)
    const span = known === undefined ? undefined : { ...known, to: endOf(index, known) }
    const running = index === live
    const parts = nested(timed(block.parts, atOf, running, span?.to))
    const { work, said } = splitOf(parts, !running && merged[index + 1]?.kind === 'step', running)
    // Running, what it writes after its work may be its answer: its work is over then, as long as it took until it began it.
    const writing = running ? parts.at(-1) : undefined
    const answer = writing?.kind === 'message' && work.length > 0 && answers(writing) ? writing : undefined
    const until = answer === undefined ? (running ? now : span?.to) : (atOf.get(answer.id) ?? now)
    return {
      ...block,
      parts,
      work,
      said,
      live: running,
      answering: answer !== undefined,
      took: span === undefined || until === undefined ? '' : took(span.from, until),
      doing: running ? doingOf(work, writing?.kind === 'message') : null,
      handed: handedBy(block.parts.map(partHanded), worktree),
      spent:
        running || source.turns === undefined
          ? null
          : spentOf(
              block.parts.flatMap((part) => turnOf.get(part.id) ?? []),
              source.turns,
            ),
    }
  })
  if (!waiting || askedWhen == null) return drawn
  // Counted from when it was asked, through the agent's start where it starts for it. Where it waited behind something first,
  // as what the person sent while the agent was at work, or a task's request behind its setup, from when the turn on it started,
  // or from when it was asked where that is later, as when the turn heard of is the one before; uncounted until then.
  const since = startingTurn
    ? Date.parse(askedWhen!)
    : asked !== null && !waitedBehind
      ? Date.parse(askedWhen)
      : source.turnStarted == null || !turnRunning
        ? null
        : Math.max(Date.parse(source.turnStarted), Date.parse(askedWhen))
  const waited = since === null ? 0 : (Date.parse(now) - since) / 1000
  return [
    ...drawn,
    {
      kind: 'waiting',
      // One of its own, whatever it waits on, so it never starts again as the store's copy of a message takes the window's place.
      id: 'waiting',
      took: since !== null && waited >= WAIT.counted ? took(new Date(since).toISOString(), now) : null,
      slow: waited >= WAIT.slow,
      starting: startingLine(source.starting, now),
    },
  ]
}
