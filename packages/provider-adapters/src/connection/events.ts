import { createHash } from 'node:crypto'

import type * as acp from '@agentclientprotocol/sdk'
import type { ToolKind } from '@althar/domain'

import type { BackgroundEvent } from './background'
import type { Classified } from '../failures/failures'
import { type AgentCommand, commandsAmong, type SeenSkill, skillLoadedBy, skillsAmong } from '../servers/skills'
import type { SyncedAgent } from '../servers/agentServers'
import { serverOfCall, serverStatusOf, type ServerStatus } from '../servers/serverStatus'
import { claudeRateLimitWindows, record, type UsageWindow } from '../usage/usage'
import { altharToolOf, anyMcpCallOf, type McpCall, mcpCallOf, type ToolNames } from '../servers/mcpCalls'
import { parentOf, subAgentOf, type SubAgentCall, type WebCall, webCallOf } from './activity'

/*
 * What an agent's updates become inside Althar. The runtime turns these
 * into thread items. An update this version doesn't know is kept as `Other`
 * with its raw payload, never dropped and never fatal (docs/architecture/03).
 */

export type ToolCallStatus = 'pending' | 'in_progress' | 'completed' | 'failed'

/** Why a turn stopped, as ACP reports it. */
export type StopReason = 'end_turn' | 'max_tokens' | 'max_turn_requests' | 'refusal' | 'cancelled'

/** How far an answer to a permission request reaches: this action, the rest of the turn, or the session. */
export type PermissionScope = 'once' | 'turn' | 'session'

export interface TokenUsage {
  readonly inputTokens: number
  readonly outputTokens: number
  readonly totalTokens: number
  readonly thoughtTokens?: number
  readonly cachedReadTokens?: number
  readonly cachedWriteTokens?: number
}

export interface ConfigOption {
  readonly id: string
  readonly name: string
  readonly category?: string
  readonly type: 'select' | 'boolean'
  readonly currentValue: string | boolean
  /** Every value a select option allows, flattened out of any groups. Empty for a boolean. */
  readonly values: ReadonlyArray<string>
  /** The same values, each with the name the agent gives it and what it says of it: Opus 4.1, the most capable. */
  readonly choices: ReadonlyArray<{ readonly value: string; readonly name: string; readonly description?: string }>
}

/** A file a tool call touches, and the line, when it says. */
export interface ToolLocation {
  readonly path: string
  readonly line?: number
}

/**
 * What a message or a tool's result carries beside its words, as the agent
 * sent it: a picture, a file it points at, or a resource's contents. The
 * runtime decides what of it to keep.
 */
export type Handed =
  /** A picture, its bytes in base64 as ACP carries them, and where it came from, when the agent says. */
  | { readonly _tag: 'Image'; readonly data: string; readonly mimeType: string; readonly uri?: string }
  /** A file or a resource it points at, not its contents. */
  | {
      readonly _tag: 'Link'
      readonly uri: string
      readonly name: string
      readonly title?: string
      readonly mimeType?: string
      readonly size?: number
    }
  /** A resource's contents: text, or bytes in base64. */
  | { readonly _tag: 'Embedded'; readonly uri: string; readonly mimeType?: string; readonly text?: string; readonly blob?: string }

/**
 * What a tool call holds, as its content says: words (a result, or a
 * command's output where the agent has no other way to send it), what it
 * hands back, a file it changes, or the terminal its command runs in. A
 * diff keeps its path, and whether the file is new, not its text: what it
 * changes is only a digest (`changeOf`), to tell one edit from another.
 */
export type ToolContent =
  | { readonly _tag: 'Text'; readonly text: string }
  | Handed
  | { readonly _tag: 'Diff'; readonly path: string; readonly created: boolean; readonly change: string }
  | { readonly _tag: 'Terminal'; readonly terminalId: string }

/**
 * A command's output as it comes, and how it ended: what Claude Code's and
 * Codex's adapters send in a tool call's `_meta` (`terminal_output_delta`,
 * `terminal_exit`) to a client that asks for it, as Althar does.
 */
export interface TerminalReport {
  /** More of what it printed, after what came before. */
  readonly output?: string
  /** It ended: its exit code, or the signal that stopped it, where it says. */
  readonly exit?: { readonly code: number | null; readonly signal: string | null }
}

export type SessionEvent =
  | {
      readonly _tag: 'AgentMessage'
      readonly text: string
      readonly messageId?: string
      /**
       * Whether the message is the agent's answer, ending its turn, or a word on the way between its steps, where it says
       * (`answerOf`); absent where it doesn't.
       */
      readonly answer?: boolean
    }
  /** Something in a message that isn't words: a picture, or a file it points at. */
  | { readonly _tag: 'AgentContent'; readonly content: Handed; readonly messageId?: string }
  | { readonly _tag: 'AgentThought'; readonly text: string }
  | {
      readonly _tag: 'ToolCall'
      readonly toolCallId: string
      readonly title: string
      readonly kind: ToolKind
      readonly status: ToolCallStatus
      readonly rawInput?: unknown
      /** What came back, where the call arrives already ended. */
      readonly rawOutput?: unknown
      /** The files it touches, when it says. */
      readonly locations?: ReadonlyArray<ToolLocation>
      readonly content?: ReadonlyArray<ToolContent>
      readonly terminal?: TerminalReport
      /** The skill it loads, where it says. */
      readonly skill?: string
      /** The person's MCP server and tool it calls, where it is a call to one. */
      readonly mcp?: McpCall
      /** The person's MCP server it calls, where it is a call to one (`servers/serverStatus.ts`). */
      readonly server?: string
      /** A search on the web, or a page it reads, where it is one (`activity.ts`). */
      readonly web?: WebCall
      /** The sub-agent it starts, where it starts one (`activity.ts`). */
      readonly subAgent?: SubAgentCall
      /** The call of the sub-agent that makes it, by its id, where it is a sub-agent's (Claude Code). */
      readonly parent?: string
      /** The tool of Althar's own server it calls, by its name there, as its bridge names it when it begins: draft_task. For showing it, never for what it may do. */
      readonly althar?: string
    }
  | {
      readonly _tag: 'ToolCallUpdate'
      readonly toolCallId: string
      readonly status?: ToolCallStatus
      readonly title?: string
      /** Some agents, Claude Code's among them, send a call's input only once they have all of it, in an update. */
      readonly rawInput?: unknown
      readonly rawOutput?: unknown
      readonly locations?: ReadonlyArray<ToolLocation>
      /** What it holds now, whole: each update that has content says all of it again. */
      readonly content?: ReadonlyArray<ToolContent>
      readonly terminal?: TerminalReport
      readonly skill?: string
      /** The person's server's tool it calls; null where it was shown as one and turns out to be the agent's own. */
      readonly mcp?: McpCall | null
      readonly server?: string
      readonly web?: WebCall
      readonly subAgent?: SubAgentCall
      readonly parent?: string
      /** Null where its permission request says it is not the tool of Althar's it was shown as, with whose it is in `mcp`. */
      readonly althar?: null
    }
  /** The skills it could see, as it says, whole each time (`servers/skills.ts`). */
  | { readonly _tag: 'SkillsSeen'; readonly skills: ReadonlyArray<SeenSkill> }
  /**
   * The commands it says it has, whole each time, skills and its own alike, for the composer's `/` (`commandsAmong`); and
   * the skills it could see among them, where it says which are (`skillsAmong`), as `SkillsSeen` has them.
   */
  | { readonly _tag: 'CommandsSeen'; readonly commands: ReadonlyArray<AgentCommand>; readonly skills?: ReadonlyArray<SeenSkill> }
  /**
   * The agent compacting its context (ACP's `compaction_update`, which it
   * sends only to a client that says it takes them): how it stands, the
   * summary it kept, whole, where it says one, and why it failed. Its
   * summary may also come in pieces as it is written (`CompactionSummary`).
   */
  | {
      readonly _tag: 'Compaction'
      readonly compactionId: string
      readonly status: 'in_progress' | 'completed' | 'failed' | 'cancelled'
      readonly summary?: string
      readonly error?: string
    }
  /** More of the summary a compaction under way keeps, after what came before (`compaction_summary_chunk`). */
  | { readonly _tag: 'CompactionSummary'; readonly compactionId: string; readonly text: string }
  | { readonly _tag: 'Plan'; readonly entries: ReadonlyArray<{ readonly content: string; readonly status: string }> }
  | {
      readonly _tag: 'ContextUsage'
      readonly used: number
      readonly size: number
      readonly cost?: { readonly amount: number; readonly currency: string }
      /** Claude Code's adapter sends the plan's windows with the usage it streams (`usage/usage.ts`), each it tracks. */
      readonly planWindows?: ReadonlyArray<UsageWindow>
    }
  /** Plan windows with no context figure to go with them (`usage_update` below): the context is as it was. */
  | { readonly _tag: 'PlanWindows'; readonly windows: ReadonlyArray<UsageWindow> }
  | { readonly _tag: 'OptionsChanged'; readonly options: ReadonlyArray<ConfigOption> }
  /** The mode changed. `byAgent` when Althar didn't ask for it, such as a plan session leaving plan mode. */
  | { readonly _tag: 'ModeChanged'; readonly modeId: string; readonly byAgent: boolean }
  | {
      readonly _tag: 'Notice'
      readonly severity: string
      readonly title: string
      readonly description?: string
      /**
       * Where the notice is a server's status: which of the person's MCP servers, how it stands (`servers/serverStatus.ts`), and
       * which of the person's agents keeps it, as the notice's own format says.
       */
      readonly server?: { readonly name: string; readonly status: ServerStatus; readonly keeper: SyncedAgent }
    }
  /**
   * Althar answered a permission request. `optionId` is what was sent to
   * the agent (null when the request was cancelled), and `stopsTurn` says the
   * agent stops the turn on it; the adapter then resumes the turn itself.
   */
  | {
      readonly _tag: 'PermissionAnswered'
      readonly toolCallId: string
      readonly decision: 'allow' | 'reject'
      readonly optionId: string | null
      readonly scope: PermissionScope | null
      readonly stopsTurn: boolean
    }
  /** A permission request was dropped before Althar decided it: the turn was cancelled, by Althar or the agent. */
  | { readonly _tag: 'PermissionWithdrawn'; readonly toolCallId: string }
  /** The adapter resumed a turn the agent stopped on a rejection, telling it why. */
  | { readonly _tag: 'Resumed'; readonly reason: string }
  /** The agent reported a failure in structured form, during a turn or between turns. */
  | {
      readonly _tag: 'AgentFailure'
      readonly severity: 'warning' | 'error'
      readonly classified: Classified
      readonly connectionLost?: true
    }
  | { readonly _tag: 'Other'; readonly update: string; readonly raw: unknown }
  /** A command it left running started, said where its output goes, or ended (background.ts). */
  | BackgroundEvent
  /**
   * The turn is over. `failure` is set when the agent reported one in
   * structured form, even if the turn itself ended normally, as Claude does
   * when its account runs out.
   */
  | {
      readonly _tag: 'TurnEnded'
      readonly stopReason: StopReason
      readonly usage?: TokenUsage
      readonly failure?: Classified
      /**
       * The agent ended its turn as cancelled though Althar asked no stop, as Codex does on a refusal it was given its
       * `cancel` for: never the person's interruption. `refused` is the refusal it stopped on, said for the person.
       */
      readonly stoppedItself?: { readonly refused?: string }
    }

const COMPACTION_STATUSES = ['in_progress', 'completed', 'failed', 'cancelled'] as const

const toolKinds: ReadonlyArray<string> = ['read', 'edit', 'delete', 'move', 'search', 'execute', 'think', 'fetch', 'switch_mode', 'other']
const asToolKind = (kind: string | null | undefined): ToolKind =>
  kind !== null && kind !== undefined && toolKinds.includes(kind) ? (kind as ToolKind) : 'other'

const defined = <K extends string, V>(key: K, value: V | null | undefined): { [P in K]?: V } =>
  value === null || value === undefined ? {} : ({ [key]: value } as { [P in K]: V })

const locationsOf = (locations: ReadonlyArray<acp.ToolCallLocation> | null | undefined): ReadonlyArray<ToolLocation> | undefined =>
  locations === null || locations === undefined
    ? undefined
    : locations.map((location) => ({ path: location.path, ...defined('line', location.line ?? undefined) }))

const textOf = (content: acp.ContentBlock): string | undefined => (content.type === 'text' ? content.text : undefined)

/** A resource's name, from the end of where it is, before any query or fragment. */
const nameOf = (uri: string) => {
  const end = uri.search(/[?#]/)
  return (end === -1 ? uri : uri.slice(0, end)).split('/').findLast((part) => part !== '') ?? uri
}

/** What a content block carries beside words, or nothing for words and sound. */
export const handedOf = (content: acp.ContentBlock): Handed | undefined => {
  switch (content.type) {
    case 'image':
      // Claude Code sends a picture it only has the address of with no bytes: it is a link to it.
      if (content.data === '')
        return content.uri === null || content.uri === undefined || content.uri === ''
          ? undefined
          : { _tag: 'Link', uri: content.uri, name: nameOf(content.uri), ...defined('mimeType', content.mimeType || undefined) }
      return { _tag: 'Image', data: content.data, mimeType: content.mimeType, ...defined('uri', content.uri) }
    case 'resource_link':
      return {
        _tag: 'Link',
        uri: content.uri,
        name: content.name,
        ...defined('title', content.title),
        ...defined('mimeType', content.mimeType),
        ...defined('size', content.size),
      }
    case 'resource': {
      const resource = content.resource
      return {
        _tag: 'Embedded',
        uri: resource.uri,
        ...defined('mimeType', resource.mimeType),
        ...('text' in resource ? { text: resource.text } : { blob: resource.blob }),
      }
    }
    case 'text':
    case 'audio':
      return undefined
  }
}

/**
 * What a diff changes, as a digest: the same text before and after gives the
 * same digest, and nothing of the text can be read back from it. Claude
 * Code's adapter leaves an edit's text out of its input for a client that
 * asks as Althar does, so the diff is all that tells two edits to a file apart.
 */
export const changeOf = (oldText: string | null | undefined, newText: string) =>
  createHash('sha256')
    .update(JSON.stringify([oldText ?? null, newText]))
    .digest('hex')
    .slice(0, 16)

const toolContentOf = (content: ReadonlyArray<acp.ToolCallContent> | null | undefined): ReadonlyArray<ToolContent> | undefined =>
  content === null || content === undefined
    ? undefined
    : content.flatMap((entry): ReadonlyArray<ToolContent> => {
        switch (entry.type) {
          case 'content': {
            const text = textOf(entry.content)
            if (text !== undefined) return [{ _tag: 'Text', text }]
            const handed = handedOf(entry.content)
            return handed === undefined ? [] : [handed]
          }
          case 'diff':
            return [
              {
                _tag: 'Diff',
                path: entry.path,
                created: entry.oldText === null || entry.oldText === undefined,
                change: changeOf(entry.oldText, entry.newText),
              },
            ]
          case 'terminal':
            return [{ _tag: 'Terminal', terminalId: entry.terminalId }]
        }
      })

const recordOf = (value: unknown): Readonly<Record<string, unknown>> | undefined =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Readonly<Record<string, unknown>>) : undefined

/**
 * What a client puts in `clientCapabilities._meta` to hear a command's
 * output: as chunks while it runs where the agent streams it (Codex), or
 * whole when it ends (Claude Code), each with its exit code. Both adapters
 * read Althar as a JetBrains AIR client (for structured failures), and send
 * an AIR client no command output unless it asks for it this way.
 */
export const terminalOutputCapability = { terminal_output_delta: true }

/** What a tool call's `_meta` says of its command's terminal, where it says anything. */
export const terminalOf = (meta: unknown): TerminalReport | undefined => {
  const fields = recordOf(meta)
  const chunk = recordOf(fields?.terminal_output_delta) ?? recordOf(fields?.terminal_output)
  const output = typeof chunk?.data === 'string' && chunk.data !== '' ? chunk.data : undefined
  const ended = recordOf(fields?.terminal_exit)
  const exit =
    ended === undefined
      ? undefined
      : {
          code: typeof ended.exit_code === 'number' ? ended.exit_code : null,
          signal: typeof ended.signal === 'string' ? ended.signal : null,
        }
  return output === undefined && exit === undefined ? undefined : { ...defined('output', output), ...defined('exit', exit) }
}

export const normalizeOptions = (options: ReadonlyArray<acp.SessionConfigOption> | null | undefined): ReadonlyArray<ConfigOption> =>
  (options ?? []).map((option) => {
    const choices: Array<{ readonly value: string; readonly name: string; readonly description?: string }> = []
    const choice = (entry: acp.SessionConfigSelectOption) =>
      choices.push({ value: entry.value, name: entry.name, ...defined('description', entry.description ?? undefined) })
    if (option.type === 'select') {
      for (const entry of option.options) {
        if ('value' in entry) choice(entry)
        else if ('options' in entry) for (const inner of entry.options) choice(inner)
      }
    }
    return {
      id: option.id,
      name: option.name,
      ...defined('category', option.category),
      type: option.type,
      currentValue: option.currentValue,
      values: choices.map((entry) => entry.value),
      choices,
    }
  })

export const normalizeUsage = (usage: acp.Usage | null | undefined): TokenUsage | undefined =>
  usage === null || usage === undefined
    ? undefined
    : {
        inputTokens: usage.inputTokens,
        outputTokens: usage.outputTokens,
        totalTokens: usage.totalTokens,
        ...defined('thoughtTokens', usage.thoughtTokens),
        ...defined('cachedReadTokens', usage.cachedReadTokens),
        ...defined('cachedWriteTokens', usage.cachedWriteTokens),
      }

/**
 * Whether a message is the agent's answer: Codex says of each one whether it
 * is its final answer or commentary on the way, and codex-acp passes that on
 * to an AIR client, as Althar is, on each of its chunks from the first.
 * Claude Code and OpenCode don't say.
 */
export const answerOf = (meta: unknown): boolean | undefined => {
  const phase = recordOf(recordOf(recordOf(meta)?.jetbrains)?.air)?.phase
  return phase === 'final_answer' ? true : phase === 'commentary' ? false : undefined
}

/** A server's status in a notice: in Claude Code's own `_meta.claudeCode`, so a server Claude Code keeps. */
const serverNoticeOf = (meta: unknown) => {
  const status = serverStatusOf(meta)
  return status === undefined ? undefined : { name: status.server, status: status.status, keeper: 'claude' as const }
}

/**
 * An update as Althar's own event. `names` is where the agent's bridge says whose tool a call is (the registry's
 * `permissions.names`): a call to one of Althar's own tools is read only from there, never from its title or
 * input. A call to one of the person's servers is shown by how it reads too, where the bridge names none.
 * `offered` says whether Althar offered the session a tool of its own by a name: a call to any other is none of Althar's.
 * `known` is what is known of the call it is about, this update included: a read titled by its file (`Read: notes.md`) is
 * titled there so it reads as no server's tool, and one shown as a server's before it said its file is taken back (`unserved`).
 */
export const normalize = (
  update: acp.SessionUpdate,
  names?: ToolNames,
  offered: (tool: string) => boolean = () => false,
  known: { readonly title?: string | undefined; readonly unserved?: boolean | undefined } = {},
): SessionEvent => {
  switch (update.sessionUpdate) {
    case 'agent_message_chunk': {
      const text = textOf(update.content)
      if (text !== undefined)
        return { _tag: 'AgentMessage', text, ...defined('messageId', update.messageId), ...defined('answer', answerOf(update._meta)) }
      const handed = handedOf(update.content)
      return handed === undefined
        ? { _tag: 'Other', update: update.sessionUpdate, raw: update }
        : { _tag: 'AgentContent', content: handed, ...defined('messageId', update.messageId) }
    }
    case 'agent_thought_chunk': {
      const text = textOf(update.content)
      return text === undefined ? { _tag: 'Other', update: update.sessionUpdate, raw: update } : { _tag: 'AgentThought', text }
    }
    case 'tool_call': {
      const said = { title: known.title ?? update.title, kind: update.kind, meta: update._meta, input: update.rawInput }
      return {
        _tag: 'ToolCall',
        toolCallId: update.toolCallId,
        title: update.title,
        kind: asToolKind(update.kind),
        status: update.status ?? 'pending',
        ...defined('rawInput', update.rawInput),
        ...defined('rawOutput', update.rawOutput),
        ...defined('locations', locationsOf(update.locations)),
        ...defined('content', toolContentOf(update.content)),
        ...defined('terminal', terminalOf(update._meta)),
        ...defined('skill', skillLoadedBy(update)),
        ...defined('mcp', mcpCallOf(said, names)),
        ...defined('server', serverOfCall(update.title, update._meta)),
        // A call to one of the person's servers, Althar's page tools too, stays theirs: never a web call, whatever it reads.
        ...defined(
          'web',
          anyMcpCallOf(said, names) === undefined
            ? webCallOf(asToolKind(update.kind), update.rawInput, update._meta, update.title)
            : undefined,
        ),
        ...defined('subAgent', subAgentOf(update.title, update.rawInput, update._meta)),
        ...defined('parent', parentOf(update._meta)),
        ...defined('althar', altharToolOf(said, names, offered)),
      }
    }
    case 'tool_call_update': {
      const said = {
        title: (update.title ? known.title : undefined) ?? update.title ?? '',
        kind: update.kind,
        meta: update._meta,
        input: update.rawInput,
      }
      return {
        _tag: 'ToolCallUpdate',
        toolCallId: update.toolCallId,
        ...defined('status', update.status),
        ...defined('title', update.title),
        ...defined('rawInput', update.rawInput),
        ...defined('rawOutput', update.rawOutput),
        ...defined('locations', locationsOf(update.locations)),
        ...defined('content', toolContentOf(update.content)),
        ...defined('terminal', terminalOf(update._meta)),
        ...defined('skill', skillLoadedBy(update)),
        ...(known.unserved === true && mcpCallOf(said, names) === undefined ? { mcp: null } : defined('mcp', mcpCallOf(said, names))),
        ...defined('server', serverOfCall(update.title ?? '', update._meta)),
        ...defined(
          'web',
          anyMcpCallOf(said, names) === undefined
            ? webCallOf(update.kind == null ? undefined : asToolKind(update.kind), update.rawInput, update._meta, update.title ?? undefined)
            : undefined,
        ),
        ...defined('subAgent', subAgentOf(update.title ?? '', update.rawInput, update._meta)),
        ...defined('parent', parentOf(update._meta)),
      }
    }
    case 'plan':
      return { _tag: 'Plan', entries: update.entries.map((entry) => ({ content: entry.content, status: entry.status })) }
    case 'usage_update': {
      const said = claudeRateLimitWindows(record(update._meta)?.['_claude/rateLimit'])
      const planWindows = said.length === 0 ? undefined : said
      // Althar's patch of Claude Code's adapter sends a rate limit before the session has a context figure, with 0 for it: a context is never empty once the agent has asked its model, so that 0 is no figure, and the meter and the handover check keep theirs.
      if (planWindows !== undefined && update.used === 0) return { _tag: 'PlanWindows', windows: planWindows }
      return {
        _tag: 'ContextUsage',
        used: update.used,
        size: update.size,
        ...defined(
          'cost',
          update.cost === null || update.cost === undefined ? undefined : { amount: update.cost.amount, currency: update.cost.currency },
        ),
        ...defined('planWindows', planWindows),
      }
    }
    case 'config_option_update':
      return { _tag: 'OptionsChanged', options: normalizeOptions(update.configOptions) }
    case 'current_mode_update':
      return { _tag: 'ModeChanged', modeId: update.currentModeId, byAgent: true }
    case 'notice':
      return {
        _tag: 'Notice',
        severity: update.severity,
        title: update.title,
        ...defined('description', update.description),
        ...defined('server', serverNoticeOf((update as { readonly _meta?: unknown })._meta)),
      }
    case 'available_commands_update': {
      const skills = skillsAmong(update.availableCommands)
      return { _tag: 'CommandsSeen', commands: commandsAmong(update.availableCommands), ...defined('skills', skills) }
    }
    case 'user_message_chunk':
    case 'plan_update':
    case 'plan_removed':
    case 'session_info_update':
      return { _tag: 'Other', update: update.sessionUpdate, raw: update }
    case 'compaction_update': {
      const status = COMPACTION_STATUSES.find((one) => one === update.status)
      if (status === undefined) return { _tag: 'Other', update: update.sessionUpdate, raw: update }
      const summary = (update.summary ?? []).flatMap((block) => textOf(block) ?? []).join('')
      return {
        _tag: 'Compaction',
        compactionId: update.compactionId,
        status,
        ...defined('summary', summary === '' ? undefined : summary),
        ...defined('error', update.error),
      }
    }
    case 'compaction_summary_chunk': {
      const text = textOf(update.content)
      return text === undefined
        ? { _tag: 'Other', update: update.sessionUpdate, raw: update }
        : { _tag: 'CompactionSummary', compactionId: update.compactionId, text }
    }
    default:
      return { _tag: 'Other', update: String((update as { readonly sessionUpdate?: unknown }).sessionUpdate), raw: update }
  }
}
