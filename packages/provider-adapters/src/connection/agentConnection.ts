import { pathToFileURL } from 'node:url'

import * as acp from '@agentclientprotocol/sdk'
import type { ToolKind } from '@althar/domain'
import { Cause, Data, DateTime, Deferred, Duration, Effect, Exit, Option, PubSub, Queue, Ref, Scope, Stream } from 'effect'

import { AgentExited, AgentRequestFailed, type AgentStartFailed, OptionUnavailable, TurnInProgress } from '../failures/errors'
import {
  type ConfigOption,
  normalize,
  normalizeOptions,
  normalizeUsage,
  type PermissionScope,
  type SessionEvent,
  terminalOutputCapability,
} from './events'
import { type Classified, classify, rawOf, structuredFailure, structuredFailureCapability } from '../failures/failures'
import {
  asyncTasksCapability,
  type BackgroundEvent,
  stopBackgroundMethod,
  type StopBackgroundResponse,
  takingBackground,
} from './background'
import { type CapturedFrame, type OwnedProcess, type ProcessExit, spawnOwned, type StopReport } from '../processes/process'
import { type SteerRequest, type SteerResponse, steeredIn, steeringMethod } from './steering'
import {
  type CallSaid,
  heardOf,
  marksServers,
  overtakes,
  personsCallOf,
  replacesArguments,
  replacesPaths,
  type Said,
  type SaidAs,
  streams,
} from '../servers/callSaid'
import { altharToolOf, askedOfAlthar, type McpCall, ownToolAsked, type ToolNames, UNKNOWN_SERVER, unwrapped } from '../servers/mcpCalls'
import { type Question, type QuestionAnswer, type QuestionField, questionFields } from './questions'
import { type LaunchSpec, type PermissionMeanings, REFUSAL_META } from '../registry/registry'

/*
 * One connection to one agent over ACP (docs/architecture/03). It negotiates
 * capabilities, starts sessions in the mode it is told (never a bypass mode,
 * ADR-007), runs one turn at a time per session, answers permission requests
 * with the narrowest option that carries out the caller's decision, resumes a
 * turn a rejection stopped, and classifies every failure. No ACP type appears in its interface, so a native
 * adapter for one agent (ADR-002) can stand in without callers changing.
 */

/** An agent that runs in this process, for tests: the fake agent in `@althar/provider-adapters/testing`. */
export interface InProcessAgent {
  readonly _tag: 'InProcessAgent'
  readonly app: acp.AgentApp
}

export type Transport =
  /**
   * The agent runs as a process Althar owns. `capture` receives the raw protocol, numbered, in both directions; `stderr`, what
   * the process writes there, for the app's log.
   */
  | {
      readonly _tag: 'Process'
      readonly spec: LaunchSpec
      readonly cwd: string
      /** External connections are checked again when their reported version changes. */
      readonly expectedVersion?: string
      readonly capture?: (frame: CapturedFrame) => void
      readonly stderr?: (chunk: string, pid: number, ended?: boolean) => void
    }
  | { readonly _tag: 'InProcess'; readonly agent: InProcessAgent }
  | {
      readonly _tag: 'Remote'
      readonly stdin: WritableStream<Uint8Array>
      readonly stdout: ReadableStream<Uint8Array>
      readonly exited: Effect.Effect<ProcessExit>
      readonly stop: Effect.Effect<void>
      readonly expectedVersion?: string
    }

export type PermissionOptionKind = 'allow_once' | 'allow_always' | 'reject_once' | 'reject_always'

export interface PermissionOption {
  readonly optionId: string
  readonly name: string
  readonly kind: PermissionOptionKind
}

export interface PermissionRequest {
  readonly sessionId: string
  readonly toolCallId: string
  readonly title: string
  readonly kind: ToolKind
  readonly rawInput?: unknown
  /** Whether that is the MCP call itself, `{ server, tool, arguments }`, as its bridge gives every one (Codex's), and not only shaped as one. */
  readonly inputIsCall?: true
  /** The files the action touches, as the agent reported them. */
  readonly paths: ReadonlyArray<string>
  readonly options: ReadonlyArray<PermissionOption>
  /** The MCP server and tool it calls, where it is or reads as a call to one, by Althar's name too where it is none of Althar's (`althar`). */
  readonly mcp?: McpCall
  /**
   * Whether that is only claimed, by its title or its input, and not said by the agent's bridge itself: it may as well be what it
   * says it does here (`Edit: notes.md`), and is held to that as well as to what the tool does.
   */
  readonly claimed?: true
  /** Where that server's definition came from, as Claude Code's bridge says it (`user`, `project`): two may share a name. */
  readonly serverFrom?: string
  /**
   * Whether the agent said two things of this call, one of them an MCP tool (`servers/callSaid.ts`). It is read by what was said last, but no
   * telling which is true: no rule lets it through, whatever it says, and it waits for the person.
   */
  readonly changed?: true
  /** Where it changed, every name it was given, as one string to compare: an answer to one contradiction is none to another. */
  readonly named?: string
  /** Where it changed, everything the agent said it is, for the person to see before they decide it. */
  readonly saidAs?: ReadonlyArray<SaidAs>
  /** Where it changed, every input it was given, before that too: any of them may be the input of any of those. */
  readonly saidInputs?: ReadonlyArray<unknown>
  /** Where it changed, whether one of those gives its tool nothing in place of another, and so is one of them as any is. */
  readonly saidEmpty?: true
  /** Where it changed, every kind it was said to be, and every path it was said to touch. */
  readonly saidKinds?: ReadonlyArray<ToolKind>
  readonly saidPaths?: ReadonlyArray<string>
  /** Where it changed, whether it was said to be more than those say, which none can judge. */
  readonly saidMore?: true
  /**
   * The tool of Althar's own server it calls, by its name there (`draft_review`), where it is one by everything the
   * agent's bridge itself says of the call (`ownToolAsked`), which a role that only reads may call. Never from its title
   * or its input.
   */
  readonly althar?: string
  /**
   * The tool it asks Althar's own server for, by the same word of the bridge's, where Althar offered the session none of that
   * name: it is none of Althar's own (`mcp` says it too), which no role may call, as the server would refuse it.
   */
  readonly unoffered?: string
}

/**
 * Althar's permission decision. A refusal by the project's rules or the coordinator is explained in the refused call's
 * own result where the agent reads it there (`PermissionMeanings.reasonInBand`), else at the next turn boundary, even
 * when the provider's rejection carries on: the agent's own message says only that the person refused (a session's
 * `refusals` says how). No `decidedBy` is the person's answer on a card.
 */
export interface PermissionDecision {
  readonly decision: 'allow' | 'reject'
  readonly reason?: string
  readonly decidedBy?: 'coordinator' | 'rules'
  /** Whether the reason asks for the call to be made again, so the agent isn't told to carry on without it. */
  readonly again?: true
}

/** A refusal, who by and why, as it is said: `refusalSaid` to the agent, alone where the person reads why a turn stopped. */
export const refusalLine = (title: string, decided: PermissionDecision): string => {
  const why = decided.reason === undefined || decided.reason === '' ? '' : `: ${decided.reason.replace(/\.$/, '')}`
  return decided.decidedBy === 'rules'
    ? `Althar's rules refused this (${title})${why}.`
    : decided.decidedBy === 'coordinator'
      ? `${title} was not allowed by the coordinator${why}.`
      : `The person declined ${title}${why}.`
}

/** What an agent is told when a request was refused and its provider could not say who by or why. */
export const refusalSaid = (title: string, decided: PermissionDecision): string =>
  `${refusalLine(title, decided)}${decided.again === true ? '' : ' Carry on without it.'}`

/** What was sent back for a decision: an option (and how far it reaches), or a cancelled request. */
export interface PermissionAnswer {
  readonly optionId: string | null
  readonly scope: PermissionScope | null
  /** The agent stops its turn on this answer. */
  readonly stopsTurn: boolean
}

const NO_MEANINGS: PermissionMeanings = { rejectAndContinue: [], rejectAndStop: [], allowScopes: {} }

/**
 * The option Althar sends for a decision (ADR-007). Never an "always"
 * option: the agent could remember it, and later requests would stop reaching
 * Althar.
 * - Allow: an option for this action; failing that, one for the rest of the
 *   turn; failing that, the request is cancelled.
 * - Reject: an option that skips the action and carries on, the one the
 *   agent's entry says it takes (`carryOn`) where none is offered; failing
 *   that, one that stops the turn; failing that, the request is cancelled,
 *   which also stops it.
 */
export const answerFor = (
  options: ReadonlyArray<PermissionOption>,
  decision: PermissionDecision['decision'],
  meanings: PermissionMeanings = NO_MEANINGS,
): PermissionAnswer => {
  if (decision === 'allow') {
    const scopeOf = (option: PermissionOption): PermissionScope | undefined =>
      meanings.allowScopes[option.optionId] ?? (option.kind === 'allow_once' ? 'once' : undefined)
    const allowed = options.filter((option) => option.kind === 'allow_once' || option.optionId in meanings.allowScopes)
    const chosen = allowed.find((option) => scopeOf(option) === 'once') ?? allowed.find((option) => scopeOf(option) === 'turn')
    return chosen === undefined
      ? { optionId: null, scope: null, stopsTurn: true }
      : { optionId: chosen.optionId, scope: scopeOf(chosen) ?? 'once', stopsTurn: false }
  }
  const stops = (option: PermissionOption) => meanings.rejectAndStop.includes(option.optionId)
  const rejections = options.filter((option) => option.kind === 'reject_once')
  const carriesOn =
    rejections.find((option) => meanings.rejectAndContinue.includes(option.optionId)) ??
    rejections.find((option) => !stops(option)) ??
    // The one it takes, offered or not, before one that would end its turn.
    (meanings.carryOn === undefined ? undefined : { optionId: meanings.carryOn, name: meanings.carryOn, kind: 'reject_once' as const })
  const stopping = rejections.find(stops)
  const chosen = carriesOn ?? stopping
  return chosen === undefined
    ? { optionId: null, scope: null, stopsTurn: true }
    : { optionId: chosen.optionId, scope: 'once', stopsTurn: chosen === stopping }
}

export interface AgentInfo {
  readonly name: string
  readonly version?: string
  readonly protocolVersion: number
  readonly loadSession: boolean
  readonly closeSession: boolean
  /** The agent says it accepts input during a turn (an extension some agents advertise in `_meta`). */
  readonly steering: boolean
  readonly mcp: { readonly http: boolean; readonly sse: boolean }
  readonly authMethods: ReadonlyArray<string>
  /** It takes images in a prompt (ACP's `promptCapabilities.image`); without it, a prompt is text only. */
  readonly images: boolean
  /** It takes a file's words in a prompt (ACP's `promptCapabilities.embeddedContext`); without it, a file goes as a link alone. */
  readonly embeddedContext: boolean
}

/** An image sent in a prompt, after its text: its bytes in base64, and what they are. */
export interface PromptImage {
  readonly data: string
  readonly mimeType: string
}

/**
 * A file or folder sent in a prompt, after its text, by its path on this
 * computer: the agent opens it with its own tools. A text file's words, where
 * the caller read them, go in the prompt too, to an agent that takes them.
 */
export interface PromptFile {
  readonly path: string
  readonly name: string
  readonly mimeType: string | null
  readonly bytes: number
  readonly folder: boolean
  /** Its words, for a small text file. */
  readonly text?: string
}

/** What goes after a prompt's text, in order. */
export type PromptPart = PromptImage | PromptFile

/** A folder's media type, as a link to it says. */
const FOLDER_TYPE = 'inode/directory'

/**
 * A prompt's blocks: its text, then what goes with it, in order. An image
 * goes only to an agent that takes images (ACP's baseline is text), and the
 * caller says what became of it otherwise. A file or folder goes to every
 * agent as a `resource_link` to its `file://` address, which ACP has every
 * agent take, for it to open: Claude Code and Codex both show it to the model
 * as `[@name](file:///…)`. A small text file goes as a `resource` with its
 * words instead, to an agent that takes them: Claude Code puts the words at
 * the end of the message, and Codex under the link, each as a `<context>`
 * with the address. Never a file's bytes as a `blob`: Claude Code drops one,
 * and Codex pastes it in as base64.
 */
export const promptBlocks = (
  text: string,
  parts: ReadonlyArray<PromptPart>,
  takes: Pick<AgentInfo, 'images' | 'embeddedContext'>,
): Array<acp.ContentBlock> => [
  { type: 'text', text },
  ...parts.flatMap((part): ReadonlyArray<acp.ContentBlock> => {
    if (!('path' in part)) return takes.images ? [{ type: 'image', data: part.data, mimeType: part.mimeType }] : []
    const uri = pathToFileURL(part.path).href
    const mimeType = part.folder ? FOLDER_TYPE : (part.mimeType ?? undefined)
    if (part.text !== undefined && !part.folder && takes.embeddedContext)
      return [{ type: 'resource', resource: { uri, text: part.text, ...(mimeType === undefined ? {} : { mimeType }) } }]
    return [
      {
        type: 'resource_link',
        uri,
        name: part.name,
        ...(mimeType === undefined ? {} : { mimeType }),
        ...(part.folder ? {} : { size: part.bytes }),
      },
    ]
  }),
]

/** An MCP server a session may use. Althar gives every session its own tools this way. */
export type McpServer =
  | {
      readonly type: 'stdio'
      readonly name: string
      readonly command: string
      readonly args: ReadonlyArray<string>
      readonly env: Readonly<Record<string, string>>
    }
  | { readonly type: 'http'; readonly name: string; readonly url: string; readonly headers: Readonly<Record<string, string>> }

export interface NewSessionOptions {
  readonly cwd: string
  /**
   * The mode to start in: a session never runs in the mode the agent
   * defaults to (ADR-007). Null only for an agent that has no modes and asks
   * by what `meta` holds it to (the registry's entry says so): one that
   * offers modes after all is refused, as its entry no longer says what it is.
   */
  readonly mode: string | null
  /** The id of the agent's mode option (the registry's `options.mode`). Without it, the option in the `mode` category is used. */
  readonly modeOptionId?: string
  readonly mcpServers?: ReadonlyArray<McpServer>
  readonly additionalDirectories?: ReadonlyArray<string>
  /** Extra `_meta` for `session/new`: the registry's `sessionMeta`. */
  readonly meta?: Readonly<Record<string, unknown>>
  /**
   * Config options held at a value for the session's whole life, such as one
   * that approves every request while on (Copilot's `allow_all`): set as it
   * starts, where the agent offers them, and set back whenever the agent says
   * one moved. Where it can't be set back, the turn is stopped as failed, and
   * the session takes no more prompts.
   */
  readonly held?: Readonly<Record<string, string>>
  /**
   * How a refusal is explained (ADR-019): `resume`, the default, sends it at
   * the turn's end as a turn of its own, which the agent answers. `withNext`
   * never starts a turn for it, for an agent that talks with the person, whose
   * every turn is a reply they read: a refusal that stopped the turn goes
   * before the next prompt's text, and one the agent carried on past is
   * dropped, as it has worked around it.
   */
  readonly refusals?: 'resume' | 'withNext'
}

/** A refusal `withNext` carries, as it goes before the next prompt's text. */
export const carriedRefusal = (said: string, text: string): string => `(From Althar, about your last turn: ${said})\n\n${text}`

type Failure = AgentRequestFailed | AgentExited

export interface AgentSession {
  readonly sessionId: string
  /** The session's config options as last reported. */
  readonly options: Effect.Effect<ReadonlyArray<ConfigOption>>
  /** The mode the session is in, as last set or reported. */
  readonly mode: Effect.Effect<string>
  /**
   * Sends a prompt and streams the turn, ending with `TurnEnded`. One turn
   * runs at a time: a prompt while one is running fails with
   * `TurnInProgress`. A turn reads to its own end even if the stream is
   * stopped early, so nothing it says reaches a later turn. Images, files
   * and folders go after the text, in their order (`promptBlocks`); an image
   * only to an agent that takes them (`AgentInfo.images`): the caller says
   * what became of any it can't. `started` runs once the prompt is sent and
   * the turn can be interrupted, so what it sets off may stop the turn at once.
   */
  prompt(
    text: string,
    parts?: ReadonlyArray<PromptPart>,
    started?: Effect.Effect<void>,
  ): Stream.Stream<SessionEvent, Failure | TurnInProgress>
  /** Updates that arrive between turns, such as the agent changing its own mode. */
  readonly events: Stream.Stream<SessionEvent>
  /**
   * Says this in the turn running, without stopping it, where the agent takes words steered into a turn
   * (`AgentInfo.steering`; `steering.ts`): true once it has them, and the turn goes on to answer them before it ends; false
   * where no turn of Althar's runs, the agent doesn't steer, or it says no turn could take them now, as when the turn
   * ended first. False, nothing was said, and the caller says it as a prompt of its own. Images and files go after the
   * words as in a prompt (`promptBlocks`).
   */
  steer(text: string, parts?: ReadonlyArray<PromptPart>): Effect.Effect<boolean, Failure>
  /** Asks the agent to stop the current turn; the turn then ends with `cancelled`. */
  readonly cancel: Effect.Effect<void, Failure>
  /** Cancels the current turn, if there is one, and waits until it has ended. The start of interrupt-and-continue. */
  readonly interrupt: Effect.Effect<void, Failure>
  /** Sets a config option, such as the model, and returns every option as the agent now reports it. */
  setOption(configId: string, value: string): Effect.Effect<ReadonlyArray<ConfigOption>, Failure | OptionUnavailable>
  /** Stops a command it left running (background.ts); whether there was one to stop. Closing the session stops them all. */
  stopBackground(id: string): Effect.Effect<boolean, Failure>
}

export interface ProcessInfo {
  readonly pid: number
  readonly osStartedAt?: string
  readonly environmentDigest: string
  /** Its temporary folder, which `$TMPDIR`, `$TMP` and `$TEMP` name in its commands, where its launch made it one of its own. */
  readonly temp?: string
  /** Completes once the connection's scope has stopped the process group, with what it took. */
  readonly stopped: Effect.Effect<StopReport>
}

export interface AgentConnection {
  readonly info: AgentInfo
  /** The agent's process, when it runs as one. */
  readonly process?: ProcessInfo
  /** Completes when the agent's process exits or its connection closes. */
  readonly closed: Effect.Effect<ProcessExit>
  /** Starts a session; the scope closes it. */
  newSession(options: NewSessionOptions): Effect.Effect<AgentSession, Failure | OptionUnavailable, Scope.Scope>
}

export interface ConnectOptions {
  readonly transport: Transport
  /** Receives folder changes before a remote turn can finish. */
  readonly checkpoint?: Effect.Effect<void, AgentRequestFailed>
  /** Decides a permission request, from the project's rules (docs/architecture/03). It is interrupted if the agent withdraws the request. */
  readonly onPermission: (request: PermissionRequest) => Effect.Effect<PermissionDecision>
  /** Whether Althar offered this session a tool of its own by this name: a request for any other is none of Althar's. Without it, none is. */
  readonly offersTool?: (tool: string) => boolean
  /** What the agent's permission options mean: the registry's `permissions`. */
  readonly permissions?: PermissionMeanings
  /** The words that open a failure it says as a message rather than an error: the registry's `failsInText`. */
  readonly failsInText?: string
  /**
   * Answers a question the agent asks the person. Without it the agent is
   * offered no way to ask (no form elicitation), so it asks in what it says
   * or decides for itself. It is interrupted if the agent withdraws the
   * question or Althar cancels the turn.
   */
  readonly onQuestion?: (question: Question) => Effect.Effect<QuestionAnswer>
}

/** An error thrown by the SDK, before it is classified. */
class RawFailure extends Data.TaggedError('RawFailure')<{ readonly cause: unknown }> {}

/** How many times one turn is resumed after rejections that stopped it, before it is left stopped. */
const MAX_RESUMES = 3

/** What an agent is told when a refusal ended its turn with nothing said, and Althar has no reason of its own to give. */
const SILENT_AFTER_REFUSAL =
  "Althar's rules refused this call of yours, and your turn ended without a reply. Carry on without it, and tell the person."

const toolKinds: ReadonlyArray<string> = ['read', 'edit', 'delete', 'move', 'search', 'execute', 'think', 'fetch', 'switch_mode', 'other']

/** The kind a call is said to be, or `other` for none Althar knows. */
const kindOf = (kind: string | null | undefined): ToolKind =>
  kind !== null && kind !== undefined && toolKinds.includes(kind) ? (kind as ToolKind) : 'other'

/**
 * A call its bridge marks as a server's, or names as one's by a name Althar can't read, whose tool nothing it says names: held
 * as a call to a server none knows, whatever its kind and its input, which would pass it as a look at files or as a command
 * run here. One that changed is read by what it said last, and let through by neither.
 */
const markedOnly = ({ names, title, changed }: CallSaid): McpCall | undefined =>
  marksServers(names) && changed !== true ? { server: UNKNOWN_SERVER, tool: title ?? '' } : undefined

/** Whose tool a call is, as a request about it says: one of Althar's own, or a tool of the person's server and where that came from. */
const whoseTool = (
  heard: CallSaid,
  names: ToolNames | undefined,
  offered: (tool: string) => boolean,
): Pick<PermissionRequest, 'althar' | 'unoffered' | 'mcp' | 'claimed' | 'serverFrom'> => {
  const own = heard.changed !== true && heard.named === true
  const meta = { claudeCode: { mcpServer: heard.server } }
  const althar = own ? ownToolAsked(heard.call, meta, names, offered) : undefined
  if (althar !== undefined) return { althar }
  const unoffered = own ? askedOfAlthar(heard.call, meta, names) : undefined
  // One that only reads as Althar's own, in any case, is held as a call to anyone's server, never as no call.
  const mcp = heard.call ?? markedOnly(heard)
  if (mcp === undefined) return {}
  return {
    mcp,
    ...(unoffered === undefined ? {} : { unoffered }),
    ...(heard.named === true ? {} : { claimed: true as const }),
    ...(typeof heard.server?.source === 'string' ? { serverFrom: heard.server.source } : {}),
  }
}

/**
 * A permission request as Althar reads it. Whose tool it asks for is what the agent's bridge itself says, where `names`
 * says it speaks: on the request, or on the tool call the request follows, as Claude Code's and Codex's bridges name a call
 * when it begins and ask about it by its id (`heard`, the request's own words among it). Where any of it disagreed it is none
 * of Althar's. Never its title or its input alone: by those it is only read as a call to someone else's server (`mcp`), which
 * the rules hold to what its tool does.
 */
export const permissionRequest = (
  params: acp.RequestPermissionRequest,
  names: ToolNames | undefined,
  offered: (tool: string) => boolean,
  heard: CallSaid,
): PermissionRequest => {
  // As its tool is given it, where the bridge wraps it (`unwrapped`).
  const rawInput: unknown = names === 'envelope' ? heard.rawInput : params.toolCall.rawInput
  return {
    sessionId: params.sessionId,
    toolCallId: params.toolCall.toolCallId,
    title: params.toolCall.title ?? '',
    kind: kindOf(params.toolCall.kind),
    ...(rawInput === undefined ? {} : { rawInput }),
    ...(names === 'input' ? { inputIsCall: true as const } : {}),
    paths: (params.toolCall.locations ?? []).map((location) => location.path),
    options: params.options.map((option) => ({ optionId: option.optionId, name: option.name, kind: option.kind })),
    ...(heard.changed === true
      ? {
          changed: true as const,
          named: JSON.stringify([heard.names, heard.saidAs, heard.saidInputs, heard.saidEmpty, heard.saidKinds, heard.saidPaths]),
          saidAs: heard.saidAs ?? [],
          saidInputs: heard.saidInputs ?? [],
          saidKinds: [...new Set((heard.saidKinds ?? []).map(kindOf))],
          saidPaths: heard.saidPaths ?? [],
          ...(heard.saidEmpty === true ? { saidEmpty: true as const } : {}),
          ...(heard.saidMore === true ? { saidMore: true as const } : {}),
        }
      : {}),
    ...whoseTool(heard, names, offered),
  }
}

const mcpServer = (server: McpServer): acp.McpServer =>
  server.type === 'stdio'
    ? {
        name: server.name,
        command: server.command,
        args: [...server.args],
        env: Object.entries(server.env).map(([name, value]) => ({ name, value })),
      }
    : {
        type: 'http',
        name: server.name,
        url: server.url,
        headers: Object.entries(server.headers).map(([name, value]) => ({ name, value })),
      }

interface Turn {
  readonly queue: Queue.Queue<SessionEvent, Failure | Cause.Done>
  readonly done: Deferred.Deferred<void>
  /** A stopping rejection or coordinator denial to explain at the next turn boundary. */
  resumeWith: string | undefined
  refusedBecause: string | undefined
  /** The last refusal with nothing done since, as the person reads it: why the turn ended, where the agent ended it then. */
  refusal: string | undefined
  /** A rejection that stopped the turn was among those explained. */
  stoppedByRefusal: boolean
  resumes: number
  cancelled: boolean
  failure: Classified | undefined
  /** Althar refused one of its calls in this turn. */
  refused: boolean
  /** The agent said something to the person in this turn. */
  spoke: boolean
  /** The agent was asked to carry on after a refusal that ended its turn: where it ends again with nothing said, the thread says so. */
  recovering: boolean
}

/**
 * What is known of a call once an update has said its part (`servers/callSaid.ts`): whether it was said to be something else
 * than before, its title as it reads, and whether it was taken for a server's tool until now.
 */
interface CallNow {
  readonly changed?: boolean
  readonly title?: string | undefined
  readonly unserved?: boolean
}

/** What reaches a session from the agent, in the order it arrived. */
type Inbound =
  /** An update, with what is known of the call it is about, where it is about one. */
  | { readonly _tag: 'Update'; readonly update: acp.SessionUpdate; readonly call?: CallNow }
  | {
      readonly _tag: 'Event'
      readonly event: SessionEvent
      readonly resumeWith?: string
      readonly refusedBecause?: string
      /** The refusal as the person reads it. */
      readonly refusal?: string
      readonly stops?: boolean
    }
  | { readonly _tag: 'Stopped'; readonly response: acp.PromptResponse }
  | { readonly _tag: 'PromptFailed'; readonly cause: unknown }

interface SessionState {
  readonly inbox: Queue.Queue<Inbound>
  readonly current: Ref.Ref<Option.Option<Turn>>
  readonly between: PubSub.PubSub<SessionEvent>
}

const CANCELLED: acp.RequestPermissionResponse = { outcome: { outcome: 'cancelled' } }

export const connect = (options: ConnectOptions): Effect.Effect<AgentConnection, AgentStartFailed | Failure, Scope.Scope> =>
  Effect.gen(function* () {
    const context = yield* Effect.context<never>()
    // Where this agent's bridge says whose tool a call is: nothing else names one (`servers/mcpCalls.ts`).
    const names: ToolNames | undefined = options.permissions?.names
    const offered = options.offersTool ?? (() => false)
    const sessions = new Map<string, SessionState>()
    /** What arrived for a session before `session/new` returned, kept while one is starting. */
    const early = new Map<string, Array<Inbound>>()
    let starting = 0

    /*
     * Everything that reaches a session goes into its inbox the moment it
     * arrives: updates, permission answers, and the end of each prompt. The
     * SDK hands messages over in the order they came, and one reader per
     * session takes from the inbox, so a permission answer never overtakes
     * the tool call it answers, and a turn's last update never follows its end.
     */
    const receive = (sessionId: string, inbound: Inbound) => {
      const state = sessions.get(sessionId)
      if (state !== undefined) Queue.offerUnsafe(state.inbox, inbound)
      else if (starting > 0) early.set(sessionId, [...(early.get(sessionId) ?? []), inbound])
    }

    /** The commands each session left running, as the agent last said, so closing it can stop them. */
    const leftRunning = new Map<string, Set<string>>()
    const heardBackground = (sessionId: string, event: BackgroundEvent) => {
      const running = leftRunning.get(sessionId) ?? new Set<string>()
      leftRunning.set(sessionId, running)
      if (event._tag === 'BackgroundStarted') running.add(event.id)
      if (event._tag === 'BackgroundEnded') running.delete(event.id)
      receive(sessionId, { _tag: 'Event', event })
    }

    /** The tool of Althar's own each call was shown as when it began, by session and call, until it ends or that is taken back. */
    const shownAs = new Map<string, string>()
    /** Takes back that a call was shown as one of Althar's own tools, once, where it was: what follows it, a draft, ends there. */
    const takeBack = (sessionId: string, toolCallId: string, mcp: McpCall | undefined) => {
      if (!shownAs.delete(`${sessionId}\u0000${toolCallId}`)) return
      receive(sessionId, {
        _tag: 'Event',
        event: { _tag: 'ToolCallUpdate', toolCallId, althar: null, ...(mcp === undefined ? {} : { mcp }) },
      })
    }

    /** Permission requests and questions waiting for an answer, by session: each entry drops its request. */
    const waiting = new Map<string, Set<() => void>>()
    const waitingIn = (sessionId: string) => {
      const found = waiting.get(sessionId) ?? new Set<() => void>()
      waiting.set(sessionId, found)
      return found
    }

    /** The requests about each call still being decided, by session and call: what each was shown, and how it is refused. */
    const undecided = new Map<string, Set<{ readonly shown: PermissionRequest; readonly refuse: () => void }>>()
    /** The calls that ended while a request about them was still being decided: forgotten once the last of those is. */
    const endedUndecided = new Set<string>()
    /**
     * What is known of a call once a message has said its part. Where that makes it something else than was asked about, or
     * the same tool said to be another kind, or given other arguments or paths, or says whose tool it is otherwise than the
     * request did, what is still being decided is refused at once, so no answer to what it was lets through what it became. A
     * call that never was an MCP call, by what a request about it would say (`whoseTool`), is held to neither (`servers/callSaid.ts`).
     */
    const heardNow = (key: string, own: Said, asks: boolean): CallSaid => {
      const before = calls.get(key) ?? {}
      const heard = heardOf(before, own, names, asks)
      calls.set(key, heard)
      const overtaken = overtakes(before, heard)
      const streamed = !asks && streams(names)
      const { input } = unwrapped(own.input, names)
      const whose = whoseTool(heard, names, offered)
      const served = whose.althar !== undefined || whose.mcp !== undefined
      const replaced = ({ kind, rawInput, paths, althar, unoffered, mcp, claimed, serverFrom }: PermissionRequest) =>
        (own.kind != null && kindOf(own.kind) !== kind) ||
        whose.althar !== althar ||
        whose.unoffered !== unoffered ||
        whose.serverFrom !== serverFrom ||
        whose.claimed !== claimed ||
        whose.mcp?.server !== mcp?.server ||
        whose.mcp?.tool !== mcp?.tool ||
        replacesArguments(rawInput, input, streamed) ||
        replacesPaths(paths, own.locations, streamed)
      for (const { shown, refuse } of [...(undecided.get(key) ?? [])])
        if (overtaken || ((served || shown.mcp !== undefined) && replaced(shown))) refuse()
      return heard
    }

    /**
     * Decides a permission request through the caller. The request is dropped,
     * answered `cancelled` and recorded as withdrawn, when the agent withdraws
     * it or when Althar cancels the turn (ACP: a client that cancels a turn
     * answers its pending requests itself). It is refused, and the caller's
     * deciding dropped, when the agent says its call is something else.
     */
    const answerPermission = (
      params: acp.RequestPermissionRequest,
      fromAgent: AbortSignal,
      heard: CallSaid,
    ): Promise<acp.RequestPermissionResponse> => {
      const request = permissionRequest(params, names, offered, heard)
      const callKey = `${params.sessionId}\u0000${params.toolCall.toolCallId}`
      // Shown as one of Althar's own tools since it began, and by its request not that one: what follows it is told so before
      // anything is decided, by what it was shown as, whatever its updates have named since.
      if (shownAs.get(callKey) !== request.althar) takeBack(params.sessionId, request.toolCallId, request.mcp)
      const dropped = new AbortController()
      const drop = () => dropped.abort()
      const pending = waitingIn(params.sessionId)
      pending.add(drop)
      fromAgent.addEventListener('abort', drop, { once: true })
      let settled = false
      // Recorded the moment the request is dropped, before the agent can end its turn.
      const withdraw = () => {
        if (settled) return
        settled = true
        receive(params.sessionId, { _tag: 'Event', event: { _tag: 'PermissionWithdrawn', toolCallId: request.toolCallId } })
      }
      dropped.signal.addEventListener('abort', withdraw, { once: true })
      const answer = (decided: PermissionDecision): acp.RequestPermissionResponse => {
        if (settled) return CANCELLED
        settled = true
        const { decision } = decided
        const chosen = answerFor(request.options, decision, options.permissions)
        // Said with the refusal where the agent reads it there, so no turn of its own follows the reply (ADR-071); else after.
        const inBand = decision === 'reject' && !chosen.stopsTurn && options.permissions?.reasonInBand === true
        const explain = decision === 'reject' && !inBand && (chosen.stopsTurn || decided.decidedBy !== undefined)
        receive(params.sessionId, {
          _tag: 'Event',
          event: { _tag: 'PermissionAnswered', toolCallId: request.toolCallId, decision, ...chosen },
          ...(explain ? { resumeWith: refusalSaid(request.title, decided), stops: chosen.stopsTurn } : {}),
          ...(decision === 'reject'
            ? { refusedBecause: refusalSaid(request.title, decided), refusal: refusalLine(request.title, decided) }
            : {}),
        })
        return chosen.optionId === null
          ? CANCELLED
          : {
              outcome: { outcome: 'selected', optionId: chosen.optionId },
              ...(inBand ? { _meta: { [REFUSAL_META]: refusalSaid(request.title, decided) } } : {}),
            }
      }
      let overtaken: acp.RequestPermissionResponse | undefined
      const refuse = () => {
        if (settled) return
        overtaken = answer({
          decision: 'reject',
          reason:
            'The agent changed what it says this call does while it was being decided. Make it again as a new call, saying the same of it from start to end',
          decidedBy: 'rules',
          again: true,
        })
        dropped.abort()
      }
      const deciding = undecided.get(callKey) ?? new Set()
      const undecidedHere = { shown: request, refuse }
      undecided.set(callKey, deciding.add(undecidedHere))
      // A decision that fails is a rejection: nothing runs that Althar did not allow.
      return Effect.runPromiseWith(context)(options.onPermission(request), { signal: dropped.signal })
        .then(answer, () =>
          dropped.signal.aborted ? (withdraw(), CANCELLED) : answer({ decision: 'reject', reason: 'Althar could not decide' }),
        )
        .then((response) => overtaken ?? response)
        .finally(() => {
          pending.delete(drop)
          deciding.delete(undecidedHere)
          if (deciding.size === 0) {
            undecided.delete(callKey)
            if (endedUndecided.delete(callKey)) calls.delete(callKey)
          }
          fromAgent.removeEventListener('abort', drop)
        })
    }

    /**
     * Asks the person through the caller. The question is dropped, and
     * answered `cancel`, when the agent withdraws it or Althar cancels the
     * turn, as a permission request is. The agent going is not the agent
     * withdrawing it: the question still waits, and the caller lets it go
     * when the session ends (ADR-021).
     */
    const askQuestion = (params: acp.CreateElicitationRequest, fromAgent: AbortSignal): Promise<acp.CreateElicitationResponse> => {
      if (options.onQuestion === undefined || params.mode !== 'form' || !('requestedSchema' in params))
        return Promise.resolve({ action: 'cancel' })
      const sessionId = 'sessionId' in params && typeof params.sessionId === 'string' ? params.sessionId : undefined
      const toolCallId = 'toolCallId' in params && typeof params.toolCallId === 'string' ? params.toolCallId : undefined
      return asked(sessionId, toolCallId, params.message, questionFields(params.requestedSchema, params.message), fromAgent).then(
        (answer): acp.CreateElicitationResponse =>
          answer.action === 'accept'
            ? { action: 'accept', content: { ...answer.content } as Record<string, string | number | boolean | Array<string>> }
            : { action: answer.action },
      )
    }

    /*
     * A permission request that is the model asking the person (the registry's
     * `questions`: Antigravity's `interaction_` tool calls, one option for each
     * answer, all `allow_once`): a question of one choice, never the rules', as
     * the rules would allow the first answer. With no one to ask, it is cancelled.
     */
    const askChoice = (params: acp.RequestPermissionRequest, fromAgent: AbortSignal): Promise<acp.RequestPermissionResponse> => {
      if (options.onQuestion === undefined) return Promise.resolve(CANCELLED)
      const toolCall = params.toolCall as { readonly toolCallId: string; readonly title?: string | null }
      const known = calls.get(`${params.sessionId}\u0000${toolCall.toolCallId}`)
      const asking = toolCall.title?.trim() || known?.title?.trim() || 'The agent asks you to choose.'
      const field: QuestionField = {
        id: 'answer',
        question: asking,
        type: 'choice',
        options: params.options.map((option) => ({ value: option.optionId, label: option.name })),
        multiple: false,
        required: true,
      }
      return asked(params.sessionId, toolCall.toolCallId, asking, [field], fromAgent).then((answer) => {
        const chosen = answer.action === 'accept' ? answer.content.answer : undefined
        return typeof chosen === 'string' && params.options.some((option) => option.optionId === chosen)
          ? { outcome: { outcome: 'selected', optionId: chosen } }
          : CANCELLED
      })
    }

    /** Asks the person, until the agent withdraws the question or the connection closes; a cancel where no one could. */
    const asked = (
      sessionId: string | undefined,
      toolCallId: string | undefined,
      message: string,
      fields: ReadonlyArray<QuestionField>,
      fromAgent: AbortSignal,
    ): Promise<QuestionAnswer> => {
      const ask = options.onQuestion
      if (ask === undefined) return Promise.resolve({ action: 'cancel' })
      // What it said just before: since its last tool call, or else the last it said before that, in this turn.
      const heard = sessionId === undefined ? undefined : said.get(sessionId)
      const before = heard?.current.trim() || heard?.last.trim() || ''
      const question: Question = {
        ...(sessionId === undefined ? {} : { sessionId }),
        ...(toolCallId === undefined ? {} : { toolCallId }),
        message,
        fields,
        ...(before === '' ? {} : { said: before }),
      }
      const dropped = new AbortController()
      const drop = () => dropped.abort()
      // The connection closing aborts every request still open on it, before the agent could say anything.
      const withdrawn = () => {
        if (!connection.signal.aborted) drop()
      }
      const pending = sessionId === undefined ? undefined : waitingIn(sessionId)
      pending?.add(drop)
      fromAgent.addEventListener('abort', withdrawn, { once: true })
      return Effect.runPromiseWith(context)(ask(question), { signal: dropped.signal })
        .then(
          (answer): QuestionAnswer => (dropped.signal.aborted ? { action: 'cancel' } : answer),
          (): QuestionAnswer => ({ action: 'cancel' }),
        )
        .finally(() => {
          pending?.delete(drop)
          fromAgent.removeEventListener('abort', withdrawn)
        })
    }

    /*
     * What each tool call said about itself, by session and call. Codex asks
     * permission for an MCP tool with no title or input of its own; the call
     * it asks about said both when it began, so the request takes them from it.
     * A call is kept until it ends, or its session does: what it said, the
     * whole file of a write among it, is asked about only while it runs.
     */
    const calls = new Map<string, CallSaid>()
    /**
     * What the agent has said in its turn, by session: its words since its
     * last tool call, and the last it said before that. A question it asks
     * carries them, as what it said before asking.
     */
    const said = new Map<string, { current: string; last: string }>()
    const hear = (sessionId: string, update: acp.SessionUpdate) => {
      const heard = said.get(sessionId) ?? { current: '', last: '' }
      if (update.sessionUpdate === 'agent_message_chunk' && update.content.type === 'text') heard.current += update.content.text
      else if (update.sessionUpdate === 'tool_call' && heard.current.trim() !== '') {
        heard.last = heard.current
        heard.current = ''
      } else if (update.sessionUpdate === 'tool_call') heard.current = ''
      said.set(sessionId, heard)
    }

    /** Remembers what an update says of a call: whether it has been said to be two things by now, and how it reads. */
    const remember = (sessionId: string, update: acp.SessionUpdate): CallNow => {
      if (update.sessionUpdate !== 'tool_call' && update.sessionUpdate !== 'tool_call_update') return {}
      const key = `${sessionId}\u0000${update.toolCallId}`
      // Whose tool it is, as the bridge names it when the call begins: a request that says only the call's id asks about that.
      const own = { title: update.title, kind: update.kind, meta: update._meta, input: update.rawInput, locations: update.locations }
      // Its id begins a call again once it ended: what is still being decided was asked about the one that ended, and nothing
      // said of that one is said of this.
      if (update.sessionUpdate === 'tool_call' && endedUndecided.delete(key)) {
        for (const { refuse } of undecided.get(key) ?? []) refuse()
        calls.delete(key)
      }
      const before = update.sessionUpdate === 'tool_call' ? undefined : calls.get(key)
      const heard = heardNow(key, own, false)
      const now: CallNow = {
        changed: heard.changed === true,
        title: heard.title,
        unserved: heard.changed !== true && before?.call !== undefined && heard.call === undefined,
      }
      // Said before the update itself, so a call that ends with it isn't taken to have gone through as Althar's.
      if (heard.changed === true) takeBack(sessionId, update.toolCallId, personsCallOf(heard))
      if (update.status === 'completed' || update.status === 'failed') {
        // Kept while a request about it is still being decided, which its id begun again refuses.
        if (undecided.has(key)) endedUndecided.add(key)
        else calls.delete(key)
        shownAs.delete(key)
        return now
      }
      const shown =
        update.sessionUpdate === 'tool_call' && heard.changed !== true
          ? altharToolOf({ ...own, title: update.title }, names, offered)
          : undefined
      if (shown !== undefined) shownAs.set(key, shown)
      return now
    }
    const described = (params: acp.RequestPermissionRequest): acp.RequestPermissionRequest => {
      const known = calls.get(`${params.sessionId}\u0000${params.toolCall.toolCallId}`)
      if (known === undefined) return params
      const { toolCall } = params
      return {
        ...params,
        toolCall: {
          ...toolCall,
          ...(toolCall.title === undefined || toolCall.title === null || toolCall.title === '' ? { title: known.title } : {}),
          ...(toolCall.kind === undefined || toolCall.kind === null ? { kind: known.kind as acp.ToolKind } : {}),
          ...(toolCall.rawInput === undefined || toolCall.rawInput === null ? { rawInput: known.rawInput } : {}),
          ...(toolCall.locations == null && known.locations !== undefined ? { locations: [...known.locations] } : {}),
        },
      }
    }

    const askedAbout = (params: acp.RequestPermissionRequest, signal: AbortSignal) => {
      const { toolCallId, title, kind, _meta: meta, rawInput: input, locations } = params.toolCall
      const key = `${params.sessionId}\u0000${toolCallId}`
      // Remembered as an update is: asked about again by its id alone, the call is what this request said of it.
      const heard = heardNow(key, { title, kind, meta, input, locations }, true)
      return answerPermission(described(params), signal, heard)
    }

    // Updates are handled before anything else, so each is in its session's inbox before a later message is looked at.
    const app = acp
      .client({ name: 'althar' })
      .onNotification(acp.methods.client.session.update, ({ params }) => {
        const call = remember(params.sessionId, params.update)
        hear(params.sessionId, params.update)
        receive(params.sessionId, { _tag: 'Update', update: params.update, call })
      })
      .onRequest(acp.methods.client.session.requestPermission, (request) =>
        options.permissions?.questions !== undefined && request.params.toolCall.toolCallId.startsWith(options.permissions.questions)
          ? askChoice(request.params, request.signal)
          : askedAbout(request.params, request.signal),
      )
      .onRequest(acp.methods.client.elicitation.create, (request) => askQuestion(request.params, request.signal))

    let owned: OwnedProcess | undefined
    let connection: acp.ClientConnection
    const transport = options.transport
    if (transport._tag === 'Process') {
      const { capture, stderr } = transport
      owned = yield* spawnOwned(transport.spec, transport.cwd, {
        ...(capture === undefined ? {} : { capture }),
        ...(stderr === undefined ? {} : { stderr }),
        // An agent and all it starts, its builds and tests, run in the background: Althar's window, and the person's other apps, first.
        background: true,
      })
      connection = app.connect(takingBackground(acp.ndJsonStream(owned.stdin, owned.stdout), heardBackground))
    } else if (transport._tag === 'Remote') {
      yield* Effect.addFinalizer(() => transport.stop)
      connection = app.connect(takingBackground(acp.ndJsonStream(transport.stdin, transport.stdout), heardBackground))
    } else {
      // In process, over a pair of streams, so what it leaves running is taken off them as a process's would be.
      const toAgent = new TransformStream<acp.AnyMessage, acp.AnyMessage>()
      const toClient = new TransformStream<acp.AnyMessage, acp.AnyMessage>()
      const peer = transport.agent.app.connect({ readable: toAgent.readable, writable: toClient.writable })
      const client = app.connect(takingBackground({ readable: toClient.readable, writable: toAgent.writable }, heardBackground))
      void client.closed.then(() => peer.close())
      void peer.closed.then(() => client.close())
      connection = client
    }
    yield* Effect.addFinalizer(() => Effect.sync(() => connection.close()))

    const streamClosed = Effect.as(
      Effect.promise(() => connection.closed.catch(() => undefined)),
      { code: null, signal: null },
    )
    const exited = transport._tag === 'Remote' ? transport.exited : owned === undefined ? undefined : Deferred.await(owned.exited)
    const closed = exited ?? streamClosed

    /** Turns an SDK error into an agent that has gone, or a classified request failure. */
    const failure = (method: string, cause: unknown): Effect.Effect<never, Failure> =>
      Effect.gen(function* () {
        const exit =
          exited === undefined
            ? connection.signal.aborted
              ? { code: null, signal: null }
              : undefined
            : yield* Effect.map(exited.pipe(Effect.timeoutOption(Duration.millis(250))), (option) => Option.getOrUndefined(option))
        if (exit !== undefined) {
          return yield* new AgentExited({
            code: exit.code,
            signal: exit.signal,
            stderr: owned?.stderrTail() ?? '',
            ...('reason' in exit && exit.reason !== undefined ? { reason: exit.reason } : {}),
          })
        }
        const classified = classify(cause, yield* DateTime.nowAsDate)
        const raw = rawOf(cause)
        return yield* new AgentRequestFailed({ method, ...classified, ...(raw === undefined ? {} : { raw }) })
      })

    /*
     * `run` is given a signal that aborts when the call is cut off, as by a
     * timeout: a request sent with it as its `cancellationSignal` asks the
     * agent to drop it, and its answer to that lets the request go.
     */
    const call = <A>(method: string, run: (signal: AbortSignal) => Promise<A>): Effect.Effect<A, Failure> =>
      Effect.tryPromise({ try: run, catch: (cause) => new RawFailure({ cause }) }).pipe(
        Effect.catchTag('RawFailure', (raw) => failure(method, raw.cause)),
      )

    const init = yield* call('initialize', () =>
      connection.agent.request(acp.methods.agent.initialize, {
        protocolVersion: acp.PROTOCOL_VERSION,
        clientCapabilities: {
          // A way to ask only where someone answers: without it Claude Code turns AskUserQuestion off.
          ...(options.onQuestion === undefined ? {} : { elicitation: { form: {} } }),
          // What the agent says of itself, such as a command stopped, as a notice rather than in its own words.
          // Its context compacting as a lifecycle of its own, with the summary it keeps, rather than a tool call or a notice.
          session: { notices: {}, compaction: {} },
          _meta: {
            jetbrains: {
              air: {
                ...structuredFailureCapability.jetbrains.air,
                capabilities: [...structuredFailureCapability.jetbrains.air.capabilities, asyncTasksCapability],
              },
            },
            ...terminalOutputCapability,
          },
        },
      }),
    )
    const capabilities = init.agentCapabilities ?? {}
    const steering =
      (init._meta as { readonly steering?: { readonly supported?: unknown } } | null | undefined)?.steering?.supported === true
    const info: AgentInfo = {
      name: init.agentInfo?.name ?? 'unknown',
      ...(init.agentInfo?.version === undefined ? {} : { version: init.agentInfo.version }),
      protocolVersion: init.protocolVersion,
      loadSession: capabilities.loadSession === true,
      closeSession: capabilities.sessionCapabilities?.close !== undefined && capabilities.sessionCapabilities.close !== null,
      steering,
      mcp: { http: capabilities.mcpCapabilities?.http === true, sse: capabilities.mcpCapabilities?.sse === true },
      authMethods: (init.authMethods ?? []).map((method) => method.id),
      images: capabilities.promptCapabilities?.image === true,
      embeddedContext: capabilities.promptCapabilities?.embeddedContext === true,
    }
    if (transport._tag !== 'InProcess' && transport.expectedVersion !== undefined && info.version !== transport.expectedVersion)
      return yield* new AgentRequestFailed({
        method: 'initialize',
        failure: 'invalid_request',
        message: 'This agent changed version. Check its compatibility again in Settings → Agents.',
      })

    /** Asks the agent to stop a command a session left running; whether it did. */
    const stopBackground = (sessionId: string, id: string) =>
      Effect.map(
        call(stopBackgroundMethod, (signal) =>
          connection.agent.request<StopBackgroundResponse>(
            stopBackgroundMethod,
            { sessionId, asyncTaskId: id },
            { cancellationSignal: signal },
          ),
        ),
        (response) => response.stopped === true,
      )

    const startSession = (sessionOptions: NewSessionOptions): Effect.Effect<AgentSession, Failure | OptionUnavailable, Scope.Scope> =>
      Effect.gen(function* () {
        const state: SessionState = {
          inbox: yield* Queue.unbounded<Inbound>(),
          current: yield* Ref.make(Option.none<Turn>()),
          between: yield* PubSub.unbounded<SessionEvent>(),
        }
        starting += 1
        const started = yield* Effect.acquireRelease(
          call('session/new', () =>
            connection.agent.request(acp.methods.agent.session.new, {
              cwd: sessionOptions.cwd,
              mcpServers: (sessionOptions.mcpServers ?? []).map(mcpServer),
              ...(sessionOptions.additionalDirectories === undefined
                ? {}
                : { additionalDirectories: [...sessionOptions.additionalDirectories] }),
              ...(sessionOptions.meta === undefined ? {} : { _meta: { ...sessionOptions.meta } }),
            }),
          ).pipe(
            Effect.map((response) => {
              for (const inbound of early.get(response.sessionId) ?? []) Queue.offerUnsafe(state.inbox, inbound)
              early.delete(response.sessionId)
              sessions.set(response.sessionId, state)
              return response
            }),
            Effect.ensuring(
              Effect.sync(() => {
                starting -= 1
                if (starting === 0) early.clear()
              }),
            ),
          ),
          (response) =>
            Effect.gen(function* () {
              // What it left running is stopped first: it runs in a process group of its own, which stopping the agent's misses.
              for (const id of leftRunning.get(response.sessionId) ?? []) {
                if (connection.signal.aborted) break
                yield* Effect.ignore(stopBackground(response.sessionId, id).pipe(Effect.timeout(Duration.seconds(2))))
              }
              leftRunning.delete(response.sessionId)
              sessions.delete(response.sessionId)
              waiting.delete(response.sessionId)
              said.delete(response.sessionId)
              for (const kept of [calls, shownAs, endedUndecided])
                for (const key of kept.keys()) if (key.startsWith(`${response.sessionId}\u0000`)) kept.delete(key)
              yield* Queue.shutdown(state.inbox)
              if (info.closeSession && !connection.signal.aborted) {
                yield* Effect.ignore(
                  call('session/close', () => connection.agent.request(acp.methods.agent.session.close, { sessionId: response.sessionId })),
                )
              }
            }),
          // Interruptible so the runtime's startup timeout can cut off a handshake that hangs; don't make it uninterruptible.
          { interruptible: true },
        )
        const sessionId = started.sessionId
        const current = yield* Ref.make(normalizeOptions(started.configOptions))
        const mode = yield* Ref.make(started.modes?.currentModeId ?? '')
        const modeOptionOf = (all: ReadonlyArray<ConfigOption>) =>
          all.find((option) =>
            sessionOptions.modeOptionId === undefined ? option.category === 'mode' : option.id === sessionOptions.modeOptionId,
          )

        const setOption = (configId: string, value: string) =>
          Effect.gen(function* () {
            const option = (yield* Ref.get(current)).find((candidate) => candidate.id === configId)
            if (option === undefined || (option.type === 'select' && !option.values.includes(value))) {
              return yield* new OptionUnavailable({ configId, value, available: option?.values ?? [] })
            }
            const response = yield* call('session/set_config_option', (signal) =>
              connection.agent.request(
                acp.methods.agent.session.setConfigOption,
                { sessionId, configId, value },
                { cancellationSignal: signal },
              ),
            )
            const updated = normalizeOptions(response.configOptions)
            yield* Ref.set(current, updated)
            const modeNow = modeOptionOf(updated)
            if (modeNow !== undefined) yield* Ref.set(mode, String(modeNow.currentValue))
            return updated
          })

        /*
         * The mode is set before anything else, and checked. Agents expose it
         * as a config option, or as legacy session modes; an agent with
         * neither can't be made to ask, so the session is refused, unless it
         * is one that asks by its `_meta` and is started with no mode.
         */
        const modeOption = modeOptionOf(yield* Ref.get(current))
        const legacy = started.modes
        const legacyIds = legacy?.availableModes.map((candidate) => candidate.id) ?? []
        if (sessionOptions.mode === null) {
          if (modeOption !== undefined || legacyIds.length > 0) {
            return yield* new OptionUnavailable({
              configId: modeOption?.id ?? 'mode',
              value: '',
              available: modeOption?.values ?? legacyIds,
            })
          }
        } else if (modeOption !== undefined) {
          yield* setOption(modeOption.id, sessionOptions.mode)
          if ((yield* Ref.get(mode)) !== sessionOptions.mode) {
            return yield* new OptionUnavailable({ configId: modeOption.id, value: sessionOptions.mode, available: modeOption.values })
          }
        } else if (legacy !== null && legacy !== undefined) {
          const modeId = sessionOptions.mode
          if (!legacyIds.includes(modeId)) return yield* new OptionUnavailable({ configId: 'mode', value: modeId, available: legacyIds })
          yield* call('session/set_mode', (signal) =>
            connection.agent.request(acp.methods.agent.session.setMode, { sessionId, modeId }, { cancellationSignal: signal }),
          )
          yield* Ref.set(mode, modeId)
        } else {
          return yield* new OptionUnavailable({ configId: 'mode', value: sessionOptions.mode, available: [] })
        }

        /** Each held option the agent offers that isn't where it is held, as it now says. */
        const held = Object.entries(sessionOptions.held ?? {})
        const loose = (all: ReadonlyArray<ConfigOption>) =>
          held.filter(([configId, value]) => {
            const option = all.find((candidate) => candidate.id === configId)
            return option !== undefined && String(option.currentValue) !== value
          })
        // Where the agent can't be held there, the session is refused, as for a mode it can't be put in: an agent that
        // answers yes and leaves the option where it was is held no more than one that answers no.
        for (const [configId, value] of loose(yield* Ref.get(current))) yield* setOption(configId, value)
        const [stillLoose] = loose(yield* Ref.get(current))
        if (stillLoose !== undefined) {
          const [configId, value] = stillLoose
          const option = (yield* Ref.get(current)).find((candidate) => candidate.id === configId)
          return yield* new OptionUnavailable({ configId, value, available: option?.type === 'select' ? option.values : [] })
        }

        const cancel = Effect.gen(function* () {
          const turn = yield* Ref.get(state.current)
          if (Option.isSome(turn)) turn.value.cancelled = true
          yield* call('session/cancel', () => connection.agent.notify(acp.methods.agent.session.cancel, { sessionId }))
          for (const drop of waiting.get(sessionId) ?? []) drop()
        })

        /**
         * A held option the agent moved and Althar couldn't set back: the
         * session no longer asks as it was started to, so its turn is stopped
         * and it takes no more prompts. A new one is held from its start.
         */
        let unheld: { readonly configId: string; readonly value: string } | undefined
        const unheldWords = (moved: { readonly configId: string; readonly value: string }) =>
          `The agent's ${moved.configId} moved, and Althar couldn't set it back to ${moved.value}, so it stopped the session.`
        /** Leaves the session unheld: its turn fails and stops, and it takes no more prompts. */
        const letGo = (configId: string, value: string) =>
          Effect.gen(function* () {
            unheld ??= { configId, value }
            const turn = Option.getOrUndefined(yield* Ref.get(state.current))
            if (turn !== undefined) turn.failure = { failure: 'unknown', message: unheldWords(unheld) }
            yield* Effect.ignore(cancel)
            const said: SessionEvent = { _tag: 'Notice', severity: 'error', title: unheldWords(unheld) }
            return said
          })
        /** A mode held where the agent offers only its legacy modes, no option to hold it by: set back by `session/set_mode`. */
        const modeKey = sessionOptions.modeOptionId ?? 'mode'
        const heldMode = modeOption === undefined && legacyIds.length > 0 ? sessionOptions.held?.[modeKey] : undefined

        /** What an update means here: the mode it changes, and a failure the agent reported in structured form. A call it says two things of is shown as none of Althar's. */
        const interpret = (update: acp.SessionUpdate, about: CallNow = {}) =>
          Effect.gen(function* () {
            const event = normalize(update, names, about.changed === true ? () => false : offered, about)
            const events: Array<SessionEvent> = [event]
            const failsInText = options.failsInText
            if (event._tag === 'AgentMessage' && failsInText !== undefined && event.text.startsWith(failsInText)) {
              // A failure it says as a message, its turn ending as if done: the turn fails with it, as with an error.
              const classified = classify(event.text.slice(failsInText.length), yield* DateTime.nowAsDate)
              const turn = yield* Ref.get(state.current)
              if (Option.isSome(turn) && classified.failure !== 'unknown') turn.value.failure = classified
            } else if (event._tag === 'OptionsChanged') {
              yield* Ref.set(current, event.options)
              // A held option the agent moved goes back before anything else it says is read, for as long as an agent
              // that answers one request at a time may take; nothing Althar answers waits on this reader meanwhile.
              for (const [configId, value] of loose(event.options)) {
                const restored = yield* Effect.exit(setOption(configId, value).pipe(Effect.timeout(Duration.seconds(10))))
                // Set back only where the agent says it is: a yes that leaves it where it was is no.
                if (Exit.isSuccess(restored) && !loose(restored.value).some(([id]) => id === configId)) {
                  events.push({ _tag: 'Notice', severity: 'info', title: `Althar set the agent's ${configId} back to ${value}.` })
                  continue
                }
                // Left where it approves without asking, it goes no further: the turn fails, and nothing more is sent.
                events.push(yield* letGo(configId, value))
              }
              const changed = modeOptionOf(yield* Ref.get(current))
              if (changed !== undefined && String(changed.currentValue) !== (yield* Ref.get(mode))) {
                yield* Ref.set(mode, String(changed.currentValue))
                events.push({ _tag: 'ModeChanged', modeId: String(changed.currentValue), byAgent: true })
              }
            } else if (event._tag === 'ModeChanged') {
              if (event.modeId === (yield* Ref.get(mode))) return []
              if (heldMode !== undefined && event.modeId !== heldMode) {
                const restored = yield* Effect.exit(
                  call('session/set_mode', (signal) =>
                    connection.agent.request(
                      acp.methods.agent.session.setMode,
                      { sessionId, modeId: heldMode },
                      { cancellationSignal: signal },
                    ),
                  ).pipe(Effect.timeout(Duration.seconds(10))),
                )
                if (Exit.isSuccess(restored)) {
                  yield* Ref.set(mode, heldMode)
                  const back: SessionEvent = {
                    _tag: 'Notice',
                    severity: 'info',
                    title: `Althar set the agent's ${modeKey} back to ${heldMode}.`,
                  }
                  return [back]
                }
                yield* Ref.set(mode, event.modeId)
                return [event, yield* letGo(modeKey, heldMode)]
              }
              yield* Ref.set(mode, event.modeId)
            } else if (update.sessionUpdate === 'session_info_update') {
              const reported = structuredFailure(update._meta, yield* DateTime.nowAsDate)
              if (reported !== undefined) {
                const turn = yield* Ref.get(state.current)
                if (Option.isSome(turn) && reported.severity === 'error') turn.value.failure = reported.classified
                return [{ _tag: 'AgentFailure' as const, ...reported }]
              }
            }
            return events
          })

        /** Passes an event to the current turn, or to the between-turns stream. */
        const deliver = (event: SessionEvent) =>
          Effect.flatMap(Ref.get(state.current), (turn) => {
            if (!Option.isSome(turn)) return Effect.asVoid(PubSub.publish(state.between, event))
            if (event._tag === 'AgentMessage') turn.value.spoke = true
            // A tool call done since it was carried on past a refusal: at work, as an action allowed says (below). A stop after
            // it is no longer the refusal's.
            if (event._tag === 'ToolCallUpdate' && event.status === 'completed') {
              turn.value.resumes = 0
              turn.value.refusal = undefined
            }
            return Effect.asVoid(Queue.offer(turn.value.queue, event))
          })

        const endTurn = (turn: Turn, ending: Effect.Effect<void>) =>
          Effect.gen(function* () {
            yield* Ref.set(state.current, Option.none())
            yield* ending
            yield* Deferred.succeed(turn.done, undefined)
          })

        /** Sends a prompt; how it ends arrives in the inbox, after every update it produced. */
        const send = (text: string, parts: ReadonlyArray<PromptPart> = []) =>
          Effect.sync(() => {
            const prompt = promptBlocks(text, parts, info)
            connection.agent.request(acp.methods.agent.session.prompt, { sessionId, prompt }).then(
              (response) => receive(sessionId, { _tag: 'Stopped', response }),
              (cause: unknown) => receive(sessionId, { _tag: 'PromptFailed', cause }),
            )
          })

        /** A refusal kept for the next prompt (`refusals: 'withNext'`). */
        let carried: string | undefined
        /** Why the agent's work on its worker didn't come back as its last turn ended: said once, until it does. */
        let unsynced: string | undefined

        /** Explain pending refusals before ending the turn. ACP's permission response has no portable reason field. */
        const stopped = (turn: Turn, response: acp.PromptResponse) =>
          Effect.gen(function* () {
            // A turn the agent cut short (stop reason cancelled, though the person did not) after a refusal, with no word to the person, is never left so: the agent is asked once more,
            // where refusals go with the next prompt too, and where it still says nothing the thread says what happened.
            const unanswered = !turn.cancelled && turn.refused && !turn.spoke
            const cutShort = unanswered && (response.stopReason === 'cancelled' || !turn.recovering)
            // Asked once to carry on, an agent that ends again with nothing said, however it ends, is not asked again: the thread says so.
            const silent = unanswered
            const again =
              turn.cancelled || turn.resumes >= MAX_RESUMES
                ? undefined
                : sessionOptions.refusals === 'withNext'
                  ? cutShort
                    ? (turn.resumeWith ?? SILENT_AFTER_REFUSAL)
                    : undefined
                  : turn.resumeWith
            if (again !== undefined) {
              turn.resumeWith = undefined
              turn.resumes += 1
              if (turn.refused) turn.recovering = true
              yield* Queue.offer(turn.queue, { _tag: 'Resumed', reason: again })
              yield* send(again)
              return
            }
            if (sessionOptions.refusals === 'withNext') {
              // No turn of its own: one that stopped the turn goes with the next prompt, one it carried on past is dropped.
              carried = !turn.cancelled && turn.stoppedByRefusal ? turn.resumeWith : undefined
              turn.resumeWith = undefined
            }
            // Its work on its worker brought back before the turn ends. Where it can't come now (a worker that dropped, a
            // stream that timed out), the turn has answered all the same: its work stays on the worker and comes back as soon
            // as it can, as the worker's own sync brings it, and the thread says why once, not at each turn.
            const captured = options.checkpoint === undefined ? undefined : yield* Effect.exit(options.checkpoint)
            const unsent =
              captured !== undefined && Exit.isFailure(captured)
                ? Option.getOrElse(
                    Option.map(Cause.findErrorOption(captured.cause), (error) => error.message),
                    () => 'The worker didn’t answer.',
                  )
                : undefined
            const sayUnsent = unsent !== undefined && unsent !== unsynced
            unsynced = unsent
            const usage = normalizeUsage(response.usage)
            // Claude Code and Codex end a turn that failed as any other, `end_turn`, with the failure on the response itself.
            const reported = structuredFailure(response._meta, yield* DateTime.nowAsDate)
            if (reported?.severity === 'error') turn.failure = reported.classified
            yield* endTurn(
              turn,
              Effect.gen(function* () {
                if (silent)
                  yield* Queue.offer(turn.queue, {
                    _tag: 'Notice',
                    severity: 'warning',
                    title: 'A command was refused and the agent stopped without saying anything.',
                    description: turn.refusedBecause ?? 'Ask it to carry on, and it will go on without what was refused.',
                  })
                if (sayUnsent)
                  yield* Queue.offer(turn.queue, {
                    _tag: 'Notice',
                    severity: 'warning',
                    title: 'What the agent did on its worker hasn’t come back yet.',
                    description: `${unsent} It stays on the worker, and comes back as soon as it can.`,
                  })
                yield* Queue.offer(turn.queue, {
                  _tag: 'TurnEnded',
                  stopReason: response.stopReason,
                  ...(usage === undefined ? {} : { usage }),
                  ...(turn.failure === undefined ? {} : { failure: turn.failure }),
                  // Cut short with no stop of Althar's: the agent's own end, on the refusal it ended on where there was one.
                  ...(response.stopReason === 'cancelled' && !turn.cancelled
                    ? { stoppedItself: turn.refusal === undefined ? {} : { refused: turn.refusal } }
                    : {}),
                })
                yield* Queue.end(turn.queue)
              }),
            )
          })

        /* One reader for the session's life. It reads everything, so a turn always reads to its own end. */
        yield* Effect.forkScoped(
          Effect.forever(
            Effect.gen(function* () {
              const inbound = yield* Queue.take(state.inbox)
              const turn = Option.getOrUndefined(yield* Ref.get(state.current))
              switch (inbound._tag) {
                case 'Update':
                  for (const event of yield* interpret(inbound.update, inbound.call)) yield* deliver(event)
                  return
                case 'Event':
                  if (turn !== undefined && inbound.refusedBecause !== undefined) turn.refusedBecause = inbound.refusedBecause
                  if (turn !== undefined && inbound.refusal !== undefined) turn.refusal = inbound.refusal
                  // Allowed something since it was last carried on past a refusal, it is at work: what it is carried on past
                  // counts afresh, so only a run of refusals with nothing done between leaves its turn stopped.
                  // A stop after it is no longer the refusal's either.
                  if (turn !== undefined && inbound.event._tag === 'PermissionAnswered' && inbound.event.decision === 'allow') {
                    turn.resumes = 0
                    turn.refusal = undefined
                  }
                  if (turn !== undefined && inbound.event._tag === 'PermissionAnswered' && inbound.event.decision === 'reject')
                    turn.refused = true
                  if (turn !== undefined && inbound.resumeWith !== undefined) {
                    turn.resumeWith = [turn.resumeWith, inbound.resumeWith]
                      .filter((line) => line !== undefined)
                      .join('\n')
                      .slice(0, 8000)
                    if (inbound.stops === true) turn.stoppedByRefusal = true
                  }
                  return yield* deliver(inbound.event)
                case 'Stopped':
                  if (turn !== undefined) yield* stopped(turn, inbound.response)
                  return
                case 'PromptFailed': {
                  if (turn === undefined) return
                  const error = yield* Effect.flip(failure('session/prompt', inbound.cause))
                  return yield* endTurn(turn, Effect.asVoid(Queue.fail(turn.queue, error)))
                }
              }
            }),
          ),
        )

        const prompt = (
          text: string,
          parts?: ReadonlyArray<PromptPart>,
          started: Effect.Effect<void> = Effect.void,
        ): Stream.Stream<SessionEvent, Failure | TurnInProgress> =>
          Stream.unwrap(
            Effect.gen(function* () {
              if (unheld !== undefined)
                return yield* new AgentRequestFailed({
                  method: 'session/set_config_option',
                  failure: 'unknown',
                  message: unheldWords(unheld),
                })
              const turn: Turn = {
                queue: yield* Queue.unbounded<SessionEvent, Failure | Cause.Done>(),
                done: yield* Deferred.make<void>(),
                resumeWith: undefined,
                refusedBecause: undefined,
                refusal: undefined,
                stoppedByRefusal: false,
                resumes: 0,
                cancelled: false,
                failure: undefined,
                refused: false,
                spoke: false,
                recovering: false,
              }
              const idle = yield* Ref.modify(state.current, (running) =>
                Option.isSome(running) ? [false, running] : [true, Option.some(turn)],
              )
              if (!idle) return yield* new TurnInProgress({ sessionId })
              // A new turn: what it says before a question is of this turn only.
              said.delete(sessionId)
              const note = carried
              carried = undefined
              yield* send(note === undefined ? text : carriedRefusal(note, text), parts)
              yield* started
              return Stream.fromQueue(turn.queue)
            }),
          )

        const interrupt = Effect.gen(function* () {
          const turn = yield* Ref.get(state.current)
          if (Option.isNone(turn)) return
          yield* cancel
          yield* Deferred.await(turn.value.done)
        })

        /*
         * Only into a turn of Althar's, and never one stopping: the agent is asked to keep the words where it has no turn
         * to take them, rather than start one of its own, so a turn's end it hears first leaves them unsaid, for the caller.
         */
        const steer = (text: string, parts: ReadonlyArray<PromptPart> = []) =>
          Effect.gen(function* () {
            const turn = Option.getOrUndefined(yield* Ref.get(state.current))
            if (!info.steering || unheld !== undefined || turn === undefined || turn.cancelled) return false
            const request: SteerRequest = {
              sessionId,
              prompt: promptBlocks(text, parts, info),
              _meta: { steering: { idleBehavior: 'promptRequired' } },
            }
            return steeredIn(
              yield* call(steeringMethod, (signal) =>
                connection.agent.request<SteerResponse>(steeringMethod, request, { cancellationSignal: signal }),
              ),
            )
          })

        return {
          sessionId,
          options: Ref.get(current),
          mode: Ref.get(mode),
          prompt,
          steer,
          events: Stream.fromPubSub(state.between),
          cancel,
          interrupt,
          setOption,
          stopBackground: (id) => stopBackground(sessionId, id),
        } satisfies AgentSession
      })

    /** Each session gets a scope of its own inside the caller's, so one that fails to start is closed at once. */
    const newSession = (sessionOptions: NewSessionOptions): Effect.Effect<AgentSession, Failure | OptionUnavailable, Scope.Scope> =>
      Effect.gen(function* () {
        const scope = yield* Scope.fork(yield* Scope.Scope, 'sequential')
        return yield* startSession(sessionOptions).pipe(
          Scope.provide(scope),
          Effect.onError((cause) => Scope.close(scope, Exit.failCause(cause))),
        )
      })

    return {
      info,
      ...(owned === undefined
        ? {}
        : {
            process: {
              pid: owned.pid,
              ...(owned.osStartedAt === undefined ? {} : { osStartedAt: owned.osStartedAt }),
              environmentDigest: owned.environmentDigest,
              ...(owned.temp === undefined ? {} : { temp: owned.temp }),
              stopped: Deferred.await(owned.stopped),
            },
          }),
      closed,
      newSession,
    } satisfies AgentConnection
  })
