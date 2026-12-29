import { realpathSync } from 'node:fs'
import { relative } from 'node:path'

import { toolPhrase } from '@althar/contracts'
import { Ids, newId, type ProjectId, type ThreadItemKind } from '@althar/domain'
import { canonicalJson, Database, Ledger } from '@althar/persistence-sqlite'
import { type Handed, type QuestionField, pagesIn, type SeenSkill, serverOfCall, type SessionEvent } from '@althar/provider-adapters'
import { Cause, Clock, Duration, Effect, Exit, Fiber, Scope, Semaphore } from 'effect'
import { SqlClient } from 'effect/sql'

import {
  errorIn,
  exitIn,
  type FileMention,
  handedByTool,
  handedNow,
  type HandedNow,
  type KeptPicture,
  keepOutput,
  Output,
  printedIn,
  together,
} from '../artifacts/handed'
import { broughtTool } from '../tools/broughtTools'
import { diagnosticIn, diagnosticOf, printedFields } from '../artifacts/diagnostics'
import { commandIn, essentials, stoppedIn } from '../tools/toolCalls'
import { changeLinesWords } from './issueChangeWords'
import { change, timestamp } from '../records/records'
import { asKept, contentOf, type ItemContent, stepOf, storedOf, subjectOf } from './itemContent'
import { indexThread } from './searchRows'
import { mcpActOf } from '../tools/mcpActs'
import { toolCallMoved } from '../tools/toolMoves'
import { missingMcpKey, missingMcpWords } from '../words/words'
import type { LeftOut } from '../../agents/tools/workerMcp'

/** How long the words an MCP call posted are kept on its item: what it said, at a glance. */
const WORDS_KEPT = 600

/**
 * What a call to one of the person's MCP servers did, kept on its item
 * (ADR-097): its server and tool, whether it acts, in a few words, the words
 * it posted and where to see it, read from its result. Its input and result
 * themselves aren't kept (docs/architecture/07).
 */
const mcpKept = (
  event: Extract<SessionEvent, { _tag: 'ToolCall' | 'ToolCallUpdate' }>,
  stored: ToolCallContent | undefined,
): Pick<ToolCallContent, 'mcp'> => {
  const had = stored?.mcp
  const call =
    event.mcp ?? (typeof had?.server === 'string' && typeof had.tool === 'string' ? { server: had.server, tool: had.tool } : undefined)
  if (call === undefined) return {}
  const act = event.rawInput === undefined ? undefined : mcpActOf(call, event.rawInput)
  const link = event.rawOutput === undefined ? undefined : linkIn(event.rawOutput)
  return {
    mcp: {
      ...had,
      server: call.server,
      tool: call.tool,
      ...(act === undefined
        ? had?.acts === undefined
          ? { acts: false, did: toolPhrase(call.server, call.tool) }
          : {}
        : { acts: act.acts, did: act.done, ...(act.words === undefined ? {} : { words: act.words.slice(0, WORDS_KEPT) }) }),
      ...(link === undefined ? {} : { link }),
    },
  }
}

/** How much of what a sub-agent reported back is kept on its call: what it found, at a glance. */
const REPORT_KEPT = 600

/** How much of the summary a compaction kept is kept on its line: enough to read what the agent still knows. */
export const SUMMARY_KEPT = 20_000

/**
 * What a sub-agent's call keeps (`activity.ts`): what it was asked, its kind
 * and model, and, once it ended, the start of what it reported back. Its
 * prompt itself isn't kept.
 */
const subAgentKept = (
  event: Extract<SessionEvent, { _tag: 'ToolCall' | 'ToolCallUpdate' }>,
  stored: ToolCallContent | undefined,
): Pick<ToolCallContent, 'subAgent'> => {
  const had = stored?.subAgent
  if (event.subAgent === undefined && had === undefined) return {}
  const ended = event.status === 'completed' || event.status === 'failed'
  const report = ended
    ? (event.content ?? [])
        .flatMap((entry) => (entry._tag === 'Text' ? [entry.text] : []))
        .join('\n')
        .trim()
    : ''
  // What it was asked, as the agent last said it; a label that only stands in for it (`guessed`) never replaces one it had.
  const { guessed, ...said } = event.subAgent ?? { guessed: true }
  return {
    subAgent: {
      ...(guessed === true ? { ...said, ...had } : { ...had, ...said }),
      ...(report === '' ? {} : { said: report.length > REPORT_KEPT ? `${report.slice(0, REPORT_KEPT - 1)}…` : report }),
    },
  }
}

/** A web call as it stands: a search an update says no query of keeps the query it had. */
const webKept = (
  event: Extract<SessionEvent, { _tag: 'ToolCall' | 'ToolCallUpdate' }>,
  stored: ToolCallContent | undefined,
): Pick<ToolCallContent, 'web'> => {
  if (event.web === undefined) return {}
  const had = stored?.web
  const empty = event.web.action === 'search' && event.web.query === ''
  return empty && had?.action === 'search' && typeof had.query === 'string' && had.query !== '' ? {} : { web: event.web }
}

/** Tokens in a line: 412k, 1.2M. */
export const tokensWord = (tokens: number) =>
  tokens >= 1_000_000 ? `${Math.round(tokens / 100_000) / 10}M` : `${Math.round(tokens / 1000)}k`

/** How far a compaction took the context, from how full to how full, where the agent said both and it went down. */
export const compactedSpan = (before: { readonly used: number } | null, after: { readonly used: number } | null) =>
  before !== null && after !== null && after.used < before.used ? `${tokensWord(before.used)} → ${tokensWord(after.used)} tokens` : null

/** What the thread says of a compaction, as it stands: its line draws its own words, and a transcript reads these. */
const COMPACTION_TITLES = {
  in_progress: 'Compacting the context.',
  completed: 'Context compacted.',
  failed: 'Couldn’t compact the context.',
  cancelled: 'Compacting the context stopped.',
} as const

/** Where to see what an MCP call did: the first web address its result names, a review's or a comment's. */
const linkIn = (output: unknown): string | undefined => {
  const text = typeof output === 'string' ? output : (JSON.stringify(output) ?? '')
  const found = /https:\/\/[^\s"'<>)\\]+/.exec(text)
  return found === null ? undefined : found[0]
}

/*
 * The thread's items: what the person reads (docs/architecture/01). An
 * agent's message arrives in chunks and becomes one item, written when
 * something else happens or the turn ends, so the store isn't written for
 * every few words. A tool call is one item, updated as it runs.
 */

export type ItemKind = ThreadItemKind

/** A tool call, as its item keeps it. */
type ToolCallContent = ItemContent<'tool_call'>

export interface ItemPlace {
  readonly projectId: ProjectId
  readonly threadId: string
  readonly sessionId?: string
  readonly deliveryId?: string
  /** The folders the agent works in: a picture a link points at is read only from inside them. */
  readonly folders?: ReadonlyArray<string>
  /** A sandbox holds its shell commands (ADR-071): what one says it couldn't do there, the sandbox refused. */
  readonly sandboxed?: boolean
  /** A task's lead, by its agent's name: the thread says which skills it could see. */
  readonly lead?: string
  /** The same agent's id, so a line about it can lead to its sign-in. */
  readonly leadId?: string
}

/** Adds an item at the end of the thread, with what its kind keeps (`itemContent.ts`). */
export const addItem = <K extends ItemKind>(
  place: ItemPlace,
  kind: K,
  content: ItemContent<K>,
  /** What it answers, and its id where the caller made it first, to keep what belongs to it before it is added. */
  links: { readonly toolCallId?: string; readonly userInputId?: string; readonly id?: string } = {},
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const ledger = yield* Ledger
    const id = links.id ?? (yield* newId(Ids.threadItem))
    yield* sql.withTransaction(
      Effect.gen(function* () {
        yield* sql`
          INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, user_input_id, delivery_id, provider_session_id, tool_call_id, content, subject_id, step, created_at)
          VALUES (${id}, ${place.projectId}, ${place.threadId},
            (SELECT coalesce(max(sequence), 0) + 1 FROM thread_items WHERE thread_id = ${place.threadId}),
            ${kind}, ${links.userInputId ?? null}, ${place.deliveryId ?? null}, ${place.sessionId ?? null}, ${links.toolCallId ?? null},
            ${storedOf(kind, content)}, ${subjectOf(kind, content)}, ${stepOf(kind, content)}, ${yield* timestamp})`
        yield* ledger.notify({ projectId: place.projectId, aggregateType: 'thread_item', aggregateId: id, aggregateRevision: 1 })
        // What the person asks of a task, and what its lead reports, are what it is found by.
        if (kind === 'user_message' || kind === 'step_result') yield* indexThread(place.threadId)
      }),
    )
    // A tool call started: what the lead's edits left is read again (store/tools/toolMoves.ts).
    if (kind === 'tool_call') toolCallMoved(place.threadId)
    return id
  })

/**
 * Moves an item to the end of its thread, unless nothing but `after`
 * follows it already. It keeps when it was made; windows read it again,
 * and place it by its new sequence.
 */
export const moveToEnd = (projectId: ProjectId, threadId: string, id: string, after: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const ledger = yield* Ledger
    yield* sql.withTransaction(
      Effect.gen(function* () {
        const [behind] = yield* sql<{ count: number; last: number }>`
          SELECT count(*) AS count, (SELECT max(sequence) FROM thread_items WHERE thread_id = ${threadId}) AS last
          FROM thread_items
          WHERE thread_id = ${threadId} AND sequence > (SELECT sequence FROM thread_items WHERE id = ${id})
            AND id NOT IN ${sql.in([id, ...after])}`
        if (behind === undefined || behind.count === 0) return
        const revision = yield* change('thread_items', id, { sequence: behind.last + 1 })
        yield* ledger.notify({ projectId, aggregateType: 'thread_item', aggregateId: id, aggregateRevision: revision })
      }),
    )
  })

/**
 * Replaces an item's content, with what its kind keeps (`itemContent.ts`). Unless `logged` is false, as for a message
 * saved while it streams, which watching clients have from the live lane, the change goes on its project's log.
 */
export const updateItem = <K extends ItemKind>(
  projectId: ProjectId,
  id: string,
  kind: K,
  content: ItemContent<K>,
  { logged = true }: { readonly logged?: boolean } = {},
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const ledger = yield* Ledger
    const status = typeof content === 'object' && content !== null && 'status' in content ? content.status : undefined
    const moved = yield* sql.withTransaction(
      Effect.gen(function* () {
        // A tool call's status, as it stood: one that changes moves what the lead's edits left (store/tools/toolMoves.ts).
        const [was] =
          status === undefined
            ? []
            : yield* sql<{ threadId: string; kind: string; status: unknown }>`
                SELECT thread_id, kind, json_extract(content, '$.status') AS status FROM thread_items WHERE id = ${id}`
        const revision = yield* change('thread_items', id, {
          content: storedOf(kind, content),
          subjectId: subjectOf(kind, content),
          step: stepOf(kind, content),
        })
        if (logged) yield* ledger.notify({ projectId, aggregateType: 'thread_item', aggregateId: id, aggregateRevision: revision })
        return was !== undefined && was.kind === 'tool_call' && was.status !== status ? was.threadId : null
      }),
    )
    if (moved !== null) toolCallMoved(moved)
  })

/**
 * The calls of a session that wait for the sub-agent's call they were made by
 * (`parentCall`, the agent's own id for it): they came before it did.
 */
const waitingFor = (sessionId: string, toolCallId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ id: string; content: string }>`
      SELECT id, content FROM thread_items
      WHERE provider_session_id = ${sessionId} AND kind = 'tool_call' AND json_extract(content, '$.parentCall') = ${toolCallId}`
    return rows.map((row) => ({ id: row.id, content: contentOf('tool_call', row.content) ?? {} }))
  })

/** A session's tool call, as the thread keeps it, and the revision it is at. */
export const toolItem = (sessionId: string, toolCallId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{
      id: string
      content: string
      revision: number
    }>`SELECT id, content, revision FROM thread_items WHERE provider_session_id = ${sessionId} AND tool_call_id = ${toolCallId}`
    return row === undefined ? undefined : { id: row.id, content: contentOf('tool_call', row.content) ?? {}, revision: row.revision }
  })

/** How much of an Althar tool's input, and of its error, a thread keeps of a call made inside another tool. */
const CALL_KEPT = 300

/**
 * Keeps on an agent's code tool (OpenCode 2.x's `execute`, which runs the model's JavaScript and names nothing it calls)
 * the Althar tool that code called, what it was given, shortened, and why it failed where it did. Without it the thread
 * shows a bare `execute`, and a refusal or a malformed argument is lost with it. The latest such call still open takes it;
 * none, or a call that already says its command, takes nothing.
 */
export const keepAltharCall = (
  place: { readonly projectId: ProjectId; readonly threadId: string; readonly sessionId: string },
  call: { readonly tool: string; readonly input: unknown; readonly error?: string },
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const open = yield* sql<{ id: string; content: string }>`
      SELECT id, content FROM thread_items
      WHERE thread_id = ${place.threadId} AND provider_session_id = ${place.sessionId} AND kind = 'tool_call'
      ORDER BY sequence DESC LIMIT 8`
    for (const row of open) {
      const content = contentOf('tool_call', row.content) ?? {}
      const running = content.status === 'pending' || content.status === 'in_progress'
      const bare =
        content.rawInput === undefined || (typeof content.rawInput === 'object' && Object.keys(content.rawInput ?? {}).length === 0)
      if (content.kind !== 'execute' || !running || !bare) continue
      const shown = (value: unknown) => {
        const text = typeof value === 'string' ? value : (JSON.stringify(value) ?? '')
        return text.length > CALL_KEPT ? `${text.slice(0, CALL_KEPT)}…` : text
      }
      const input =
        typeof call.input === 'object' && call.input !== null && !Array.isArray(call.input)
          ? Object.fromEntries(Object.entries(call.input).map(([key, value]) => [key, shown(value)]))
          : {}
      const kept = {
        tool: call.tool,
        input,
        ...(call.error === undefined ? {} : { error: shown(call.error) }),
      }
      // The calls it kept as it kept them, those of another shape too.
      const had = asKept(content, 'althar')
      const before = (Array.isArray(had) ? had : []) as NonNullable<ToolCallContent['althar']>
      return yield* updateItem(place.projectId, row.id, 'tool_call', { ...content, althar: [...before, kept] })
    }
  })

/** Whether two contents say the same, whatever the order of their fields: one read from the store has its schema's. */
const sameContent = (a: unknown, b: unknown) => canonicalJson(a) === canonicalJson(b)

/** Whether a path is inside a folder: the folder itself isn't. */
const inside = (path: string, folder: string) => path.startsWith(`${folder}/`) || path.startsWith(`${folder}\\`)

/** The folders an agent works in, each also as its real path, which is how an agent may say one under it (`/home` a link to `/var/home`). */
const spelledBoth = (folders: ReadonlyArray<string> = []) =>
  folders.flatMap((folder) => {
    try {
      return [folder, realpathSync(folder)]
    } catch {
      return [folder]
    }
  })

interface ShownSkill extends SeenSkill {
  readonly from: 'person' | 'repository'
}

/** A line of the thread saying what a lead could see: the whole list as it stands, and what it changed from the line before. */
interface SkillsLine {
  readonly id: string
  readonly sessionId: string | null
  readonly content: ItemContent<'notice'>
}

/** The thread's lines of what its lead could see, newest first. Each carries its whole list, which `skillsRead` reads from the latest. */
const skillsLines = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ id: string; content: string; providerSessionId: string | null }>`
      SELECT id, content, provider_session_id FROM thread_items
      WHERE thread_id = ${threadId} AND kind = 'notice' AND json_extract(content, '$.role') = 'skills'
      ORDER BY sequence DESC`
    return rows.map((row): SkillsLine => ({
      id: row.id,
      sessionId: row.providerSessionId,
      content: contentOf('notice', row.content) ?? {},
    }))
  })

/** The line the marks read: the newest one the thread shows, which each session's report keeps current, not a hidden one it left behind. */
const skillsLine = (threadId: string) => Effect.map(skillsLines(threadId), (lines) => lines.find((line) => line.content.hidden !== true))

/** Whose line it is: the agent it names, which lines from before it said so have in their title. */
const leadOfLine = (line: SkillsLine) => line.content.lead ?? (line.content.title ?? '').split(' could see ')[0]

const NAMES_SHOWN = 3
const namesOf = (names: ReadonlyArray<string>) =>
  names.length <= NAMES_SHOWN ? names.join(', ') : `${names.slice(0, NAMES_SHOWN).join(', ')} and ${names.length - NAMES_SHOWN} more`

/**
 * Keeps on the session what its agent could see, as lines of the thread. The
 * first says what its lead could see, once; a later session adds a line only
 * where the names changed, and says which. A session that hears more updates
 * its own line, and one that ends up where the last left it hides it again.
 * Another lead says it afresh, as it is another agent's.
 */
const sawSkills = (place: ItemPlace & { readonly lead: string }, skills: ReadonlyArray<SeenSkill>) =>
  Effect.gen(function* () {
    const worksIn = spelledBoth(place.folders)
    const shown: ReadonlyArray<ShownSkill> = skills
      .map((skill) => ({
        ...skill,
        from: worksIn.some((folder) => inside(skill.path, folder)) ? ('repository' as const) : ('person' as const),
      }))
      .toSorted((a, b) => a.name.localeCompare(b.name))
    const all = yield* skillsLines(place.threadId)
    const [last] = all
    if (last === undefined && shown.length === 0) return
    // This session's own line, if its last is: what it changed is from the line before.
    const own = last !== undefined && last.sessionId === place.sessionId && leadOfLine(last) === place.lead ? last : undefined
    // What the thread last said of this lead: a line it hid says nothing.
    const before = all.find((line) => line !== own && line.content.hidden !== true && leadOfLine(line) === place.lead)
    const baseline = before === undefined ? undefined : before.content.skills
    const names = new Set(shown.map((skill) => skill.name))
    const was = new Set((baseline ?? []).map((skill) => skill.name))
    const added = shown.map((skill) => skill.name).filter((name) => !was.has(name))
    const removed = [...was].filter((name) => !names.has(name)).toSorted()
    const base = { source: 'runtime', severity: 'info', role: 'skills', lead: place.lead, skills: shown } as const
    if (baseline === undefined) {
      const title =
        shown.length === 0
          ? `${place.lead} could see no skills`
          : `${place.lead} could see ${shown.length === 1 ? 'a skill' : `${shown.length} skills`}`
      const content = { ...base, title }
      if (own !== undefined) {
        if (!sameContent(own.content, content)) yield* updateItem(place.projectId, own.id, 'notice', content)
      } else yield* addItem(place, 'notice', content)
      return
    }
    if (added.length === 0 && removed.length === 0) {
      // The same names, perhaps spelled otherwise (a path): the line the thread shows keeps what this session says, which `skillsRead` reads.
      if (before !== undefined && !sameContent(before.content.skills, shown))
        yield* updateItem(place.projectId, before.id, 'notice', { ...before.content, skills: shown })
      // Where the names are as the line before said, this session has nothing to add: its own line, if it made one, goes quiet.
      if (own !== undefined && own.content.hidden !== true)
        yield* updateItem(place.projectId, own.id, 'notice', { ...base, title: own.content.title, hidden: true })
      return
    }
    const title = `${place.lead} ${[
      added.length === 0 ? null : `can now also see ${namesOf(added)}`,
      removed.length === 0 ? null : `no longer sees ${namesOf(removed)}`,
    ]
      .filter((part) => part !== null)
      .join(' and ')}`
    const content = { ...base, title }
    if (own !== undefined) {
      if (!sameContent(own.content, content)) yield* updateItem(place.projectId, own.id, 'notice', content)
    } else yield* addItem(place, 'notice', content)
  })

/** Commands that print a file, for a shell command that reads a skill's `SKILL.md`. */
const PRINTS = /\b(cat|sed|head|tail|less|more|bat|nl|awk)\b/

/**
 * The skills a finished call read the `SKILL.md` of, of those the thread says
 * its agent could see: all Codex shows of using one (`skills.ts`). A file read,
 * or a shell command that prints it: never one that only names it.
 */
const skillsRead = (place: ItemPlace, content: ToolCallContent) =>
  Effect.gen(function* () {
    if (content.status !== 'completed' || (content.kind !== 'read' && content.kind !== 'execute')) return []
    const paths = (content.locations ?? []).flatMap((location) => (location.path === undefined ? [] : [location.path]))
    const command = content.kind === 'execute' ? (commandIn(content.rawInput) ?? '') : ''
    if (!command.includes('SKILL.md') && !paths.some((path) => path.endsWith('SKILL.md'))) return []
    const printing = command.split(/&&|\|\||;|\|/).filter((part) => PRINTS.test(part))
    const line = yield* skillsLine(place.threadId)
    return (line?.content.skills ?? []).flatMap((skill) => {
      // From the repository too, as Windows spells it and with forward slashes, which agents' shells take there as well.
      const spellings = [
        skill.path,
        ...spelledBoth(place.folders).flatMap((folder) => {
          if (!inside(skill.path, folder)) return []
          const from = relative(folder, skill.path)
          return [...new Set([from, from.replaceAll('\\', '/')])]
        }),
      ]
      return paths.some((path) => spellings.includes(path)) || printing.some((part) => spellings.some((one) => part.includes(one)))
        ? [skill.name]
        : []
    })
  })

/**
 * How often a message being streamed is written: every so many characters, or so many milliseconds, so a crash loses
 * only its last few seconds. Those saves go on no log: clients watching have it from the live lane as it streams.
 */
export const WRITE_EVERY_CHARACTERS = 2_000
const WRITE_EVERY_MILLIS = 2_000

/**
 * What a card shows of an agent's message (read/queries/standing.ts): its first line, to 400 characters. A save while
 * it streams goes on the log only where this moved, so a card read meanwhile says what the item says.
 */
export const shownOfMessage = (text: string) => text.trim().split('\n')[0]?.slice(0, 400) ?? ''

/**
 * How long what changes of a running tool call, other than where it stands,
 * is gathered before it is written: what a window shows of it lags by no
 * more. A call that starts, moves on, ends or fails is written at once.
 */
export const TOOL_GATHER = Duration.millis(150)

/**
 * A tool call as this recorder last wrote it, so an event that changes
 * nothing of it writes nothing, and one that changes only what it says
 * while it runs waits a moment for the next.
 */
interface Call {
  readonly id: string
  /** Its content as it will be written, with what is held. */
  content: ToolCallContent
  /** Its content as last written, as written. */
  written: string
  /** Where it stood as last written: a call that moves on is written at once. */
  stood: unknown
  /** The revision it was last written or read at: another writer moved it where the store's differs (`keepAltharCall`). */
  revision: number
  /** What its events said since it was last written, to put over what another writer kept on it meanwhile. */
  held: ToolCallContent
}

/** Whether a tool call has ended: what comes after changes little, and it needn't be kept to hand. */
const over = (status: unknown) => status === 'completed' || status === 'failed'

/** What was left out of a stored tool call, as it says. */
const cutOf = (content: ToolCallContent | undefined): ReadonlyArray<string> => content?.cut ?? []

/** What is said, without what isn't. */
const defined = <A extends object>(entries: A) =>
  Object.fromEntries(Object.entries(entries).filter(([, value]) => value !== undefined)) as { [K in keyof A]?: Exclude<A[K], undefined> }

const NOTHING: HandedNow = { pictures: [], files: [] }

/** What an item already holds of what was handed back, as it was stored. */
const handedIn = (content: ToolCallContent | undefined): HandedNow => ({
  pictures: (content?.pictures ?? []) as ReadonlyArray<KeptPicture>,
  files: (content?.files ?? []) as ReadonlyArray<FileMention>,
})

/** An item's content with what was handed back, where there is any. */
const withHanded = <A extends object>(content: A, handed: HandedNow) => ({
  ...content,
  ...(handed.pictures.length === 0 ? {} : { pictures: handed.pictures }),
  ...(handed.files.length === 0 ? {} : { files: handed.files }),
})

/** A command's output as far as it has come, for a client watching it: by the item it is, its last lines, and how many came before. */
export interface OutputSoFar {
  readonly itemId: string
  readonly text: string
  readonly dropped: number
}

/**
 * Turns one session's events into items. `record` takes each event as it
 * streams; `flush` writes the message being gathered, and what is held of
 * tool calls, and is called when the turn ends. `gather` is how long what a
 * running call says is held before it is written (`TOOL_GATHER`).
 */
/**
 * What the agent said of how full its context is, kept for the whole session so each recorder of it, a turn's and the one
 * between turns, reads the same: the last reading, the compaction under way with the first reading since it began, and
 * the completed one still waiting for the reading after it.
 */
/** A write to an item of the thread. */
type ItemWrite = ReturnType<typeof updateItem>

export interface ContextTrail {
  used?: number
  started?: { from?: number | undefined; reading?: number | undefined } | undefined
  waiting?: ((used: number) => ItemWrite) | undefined
}

export const recorder = (
  place: ItemPlace & { readonly sessionId: string; readonly gather?: Duration.Input; readonly trail?: ContextTrail },
) => {
  const trail: ContextTrail = place.trail ?? {}
  let gathering:
    | {
        readonly kind: 'agent_message' | 'agent_thought'
        readonly id: string
        /** Where the thread places it, which a window reads against the view's mark. */
        readonly sequence: number
        /** The id the agent gave this message, where it gives one. */
        messageId: string | undefined
        /** It is the agent's answer, or a word on the way, where the agent says (Codex). */
        answer: boolean | undefined
        text: string
        written: number
        writtenAt: number
        /** What a card shows of it, as the log last said it (`shownOfMessage`). */
        shown: string
        /** Pictures and files it handed back between its words. */
        handed: HandedNow
      }
    | undefined
  let plan: string | undefined
  /** Commands' output as it comes, by tool call, until each ends. */
  const outputs = new Map<string, Output>()
  /** The person's MCP servers the agent said are down in this session, and how: a call to one that fails says so under it. */
  const down = new Map<string, 'needs-auth' | 'failed'>()
  /** Which of the person's servers each call went to, from the event that named it: an update that only says it failed doesn't. */
  const servers = new Map<string, string>()
  /** Commands that ended, whose output is kept. */
  const finished = new Set<string>()
  /** Each compaction the agent reported, by its id: its line, and what it says so far. */
  const compactions = new Map<
    string,
    {
      id: string | undefined
      content: ItemContent<'notice'>
      summary: string
      from?: number | undefined
      said?: true
      later?: string | undefined
    }
  >()
  /** The compaction reported last, by its id. */
  let lastCompaction: string | undefined
  /** Each tool call as last written, by its id, while it runs. */
  const calls = new Map<string, Call>()
  /** Recording a tool call, and writing what was held of one, take turns: a gathered write never meets an event midway. */
  const writing = Semaphore.makeUnsafe(1)
  /** Whether a gathered write of what is held of tool calls is on its way. */
  let writeDue = false
  const folders = place.folders ?? []
  const where = (itemId: string) => ({ projectId: place.projectId, itemId, folders })

  /** What a message says, and whether it is the agent's answer where it says. */
  const said = (open: { readonly text: string; readonly answer: boolean | undefined }) =>
    open.answer === undefined ? { text: open.text } : { text: open.text, answer: open.answer }

  /**
   * Writes the message being gathered; its item was placed when its first chunk arrived.
   * It is let go once written, or failed; a write cut short by interruption leaves it
   * to be written again, as when a session ends while one is under way.
   */
  const flushMessage = Effect.gen(function* () {
    const open = gathering
    if (open === undefined) return
    yield* updateItem(place.projectId, open.id, open.kind, withHanded(said(open), open.handed)).pipe(
      Effect.onExit((exit) =>
        Exit.isFailure(exit) && Cause.hasInterrupts(exit.cause)
          ? Effect.void
          : Effect.sync(() => {
              if (gathering === open) gathering = undefined
            }),
      ),
    )
  })

  /** The message being gathered, or a new one: what it hands back goes with its words. */
  const gathered = (kind: 'agent_message' | 'agent_thought', text: string, messageId?: string, answer?: boolean) =>
    Effect.gen(function* () {
      // A different kind, or a message id other than the open one's, starts a new item; without ids, chunks run on.
      if (
        gathering !== undefined &&
        (gathering.kind !== kind || (messageId !== undefined && gathering.messageId !== undefined && messageId !== gathering.messageId))
      )
        yield* flushMessage
      if (gathering !== undefined) return { open: gathering, fresh: false }
      // The item is placed when its first chunk arrives, so the thread keeps the order things happened in.
      const id = yield* addItem(place, kind, said({ text, answer }))
      const sql = yield* SqlClient.SqlClient
      const [placed] = yield* sql<{ sequence: number }>`SELECT sequence FROM thread_items WHERE id = ${id}`
      const open = {
        kind,
        id,
        sequence: placed?.sequence ?? 0,
        messageId,
        answer,
        text,
        written: text.length,
        writtenAt: yield* Clock.currentTimeMillis,
        shown: shownOfMessage(text),
        handed: NOTHING,
      }
      gathering = open
      return { open, fresh: true }
    })

  const gather = (kind: 'agent_message' | 'agent_thought', text: string, messageId?: string, answer?: boolean) =>
    Effect.gen(function* () {
      const { open, fresh } = yield* gathered(kind, text, messageId, answer)
      if (fresh) return
      if (open.messageId === undefined && messageId !== undefined) open.messageId = messageId
      if (open.answer === undefined && answer !== undefined) open.answer = answer
      const now = yield* Clock.currentTimeMillis
      open.text += text
      // A long message is written as it grows, so a crash loses only its last few seconds; logged only where what a card
      // shows of a message moved, as it is when it is made and once written whole. A thought no card shows.
      if (open.text.length - open.written >= WRITE_EVERY_CHARACTERS || now - open.writtenAt >= WRITE_EVERY_MILLIS) {
        const shown = shownOfMessage(open.text)
        yield* updateItem(place.projectId, open.id, open.kind, withHanded(said(open), open.handed), {
          logged: open.kind === 'agent_message' && shown !== open.shown,
        })
        open.written = open.text.length
        open.writtenAt = now
        open.shown = shown
      }
    })

  /** A picture or a file in what the agent says: kept with the message it is in, and written at once. */
  const handedInMessage = (content: Handed, messageId?: string) =>
    Effect.gen(function* () {
      const { open } = yield* gathered('agent_message', '', messageId)
      const now = yield* handedNow(where(open.id), content)
      if (now.pictures.length === 0 && now.files.length === 0) return
      open.handed = together(open.handed, now)
      yield* updateItem(place.projectId, open.id, open.kind, withHanded(said(open), open.handed))
      open.written = open.text.length
      open.writtenAt = yield* Clock.currentTimeMillis
      open.shown = shownOfMessage(open.text)
    })

  /**
   * Writes a tool call as it stands now, in one statement with its next
   * revision, unless it is as last written. Where another writer kept
   * something on it since, what that kept stays, under what this call's
   * events said since.
   */
  const writeCall = (toolCallId: string, call: Call) =>
    Effect.gen(function* () {
      const json = storedOf('tool_call', call.content)
      if (json === call.written) {
        call.held = {}
        return
      }
      const sql = yield* SqlClient.SqlClient
      const ledger = yield* Ledger
      const wrote = yield* sql.withTransaction(
        Effect.gen(function* () {
          const [moved] = yield* sql<{ revision: number }>`
            UPDATE thread_items SET content = ${json}, revision = revision + 1
            WHERE id = ${call.id} AND revision = ${call.revision} RETURNING revision`
          let wrote = { content: call.content, json, revision: moved?.revision ?? 0 }
          if (moved === undefined) {
            const [now] = yield* sql<{ content: string }>`SELECT content FROM thread_items WHERE id = ${call.id}`
            // Gone from the thread: nothing to show it on, and a later event of it starts it again.
            if (now === undefined) return undefined
            const content = { ...contentOf('tool_call', now.content), ...call.held }
            const merged = storedOf('tool_call', content)
            wrote = { content, json: merged, revision: yield* change('thread_items', call.id, { content: merged }) }
          }
          yield* ledger.notify({
            projectId: place.projectId,
            aggregateType: 'thread_item',
            aggregateId: call.id,
            aggregateRevision: wrote.revision,
          })
          return wrote
        }),
      )
      if (wrote === undefined) return void calls.delete(toolCallId)
      // Its status changed: what the lead's edits left is read again (store/tools/toolMoves.ts).
      if (wrote.content.status !== call.stood) toolCallMoved(place.threadId)
      call.content = wrote.content
      call.written = wrote.json
      call.stood = wrote.content.status
      call.revision = wrote.revision
      call.held = {}
      // Ended, its next event (if any) reads it again from the store.
      if (over(wrote.content.status)) calls.delete(toolCallId)
    })

  /** Writes every tool call with something held, each on its own: one that fails says so and the rest are written. */
  const writeHeld = Effect.suspend(() =>
    Effect.forEach(
      [...calls].filter(([, call]) => storedOf('tool_call', call.content) !== call.written),
      ([toolCallId, call]) =>
        writeCall(toolCallId, call).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not record a tool call', cause))),
      { discard: true },
    ),
  )

  /** Writes what is held of tool calls a moment from now, gathering whatever else comes meanwhile; once, however much is held. */
  const writeSoon = Effect.suspend(() => {
    if (writeDue) return Effect.void
    writeDue = true
    return Effect.asVoid(
      Effect.forkChild(
        Effect.andThen(
          Effect.sleep(place.gather ?? TOOL_GATHER),
          writing.withPermits(1)(
            Effect.andThen(
              Effect.sync(() => {
                writeDue = false
              }),
              writeHeld,
            ),
          ),
        ),
      ),
    )
  })

  /** Writes the message being gathered, and what is held of tool calls: the thread as far as it has come. */
  const flush = Effect.andThen(flushMessage, writing.withPermits(1)(writeHeld))

  /** Keeps a command's output once it ends, and its exit, on its item. */
  const ended = (toolCallId: string, output: Output) =>
    Effect.gen(function* () {
      outputs.delete(toolCallId)
      finished.add(toolCallId)
      return { output: yield* keepOutput(where(output.itemId), output), exit: output.exit }
    })

  /**
   * What a tool call's event adds to its item beyond what it is: pictures and
   * files it hands back, and, for a command, its output once it ends. Its
   * output so far is held here, for watching clients, until then.
   */
  const extrasOf = (
    toolCallId: string,
    itemId: string,
    stored: ToolCallContent,
    event: Extract<SessionEvent, { _tag: 'ToolCall' | 'ToolCallUpdate' }>,
  ) =>
    Effect.gen(function* () {
      const kind = stored.kind ?? 'other'
      const content = event.content ?? []
      let extras: ToolCallContent | undefined
      if (content.length > 0 || kind === 'edit') {
        const had = handedIn(stored)
        const now = together(had, yield* handedByTool(where(itemId), content, event.rawInput, kind))
        if (now.pictures.length > had.pictures.length || now.files.length > had.files.length) extras = withHanded({}, now)
      }
      const command = kind === 'execute' || event.terminal !== undefined || content.some((entry) => entry._tag === 'Terminal')
      // A command that ended keeps what it printed: what comes after, in this turn or a later one, changes none of it.
      if (!command || finished.has(toolCallId) || stored.output !== undefined) return extras
      const output = outputs.get(toolCallId) ?? new Output(itemId)
      outputs.set(toolCallId, output)
      if (event.terminal?.output !== undefined) output.add(event.terminal.output)
      else if (!output.terminal && kind === 'execute') {
        // OpenCode says a command's output as the tool's own words, whole each time, and whole in its raw output's metadata where it has it.
        // Its error report is the error, not its output: what it printed stays, and the error is kept beside it.
        const words = content.flatMap((entry) => (entry._tag === 'Text' ? [entry.text] : []))
        const raw = event.rawOutput
        const whole = printedIn(raw)
        const failed = event.status === 'failed'
        if (whole !== null) output.replace(whole)
        else if (!failed && words.length > 0) output.replace(words.join('\n'))
        if (failed) output.error = errorIn(raw) ?? (words.length > 0 ? words.join('\n') : null)
      }
      const exit = event.terminal?.exit?.code ?? exitIn(event.rawOutput)
      if (exit !== null) output.exit = exit
      if (event.status !== 'completed' && event.status !== 'failed') return extras
      // What a failed command printed goes on its item with its status, in short, before the agent says anything of it.
      const diagnostic =
        event.status === 'failed'
          ? diagnosticOf({
              command: commandIn(stored.rawInput),
              printed: output.text,
              error: output.error,
              exit: output.exit,
              rawOutput: event.rawOutput,
            })
          : undefined
      // What the boundary refused, git's guard or the sandbox, is counted as a refusal of its kind (policy/permissions/tally.ts).
      // A call that went on after a refusal (`|| true`, a script that carried on) still had it.
      const stopped =
        event.status === 'failed' || event.status === 'completed'
          ? stoppedIn([output.text, output.error ?? '', ...printedFields(event.rawOutput)].join('\n'), {
              sandboxed: place.sandboxed === true,
              failed: event.status === 'failed',
            })
          : undefined
      return {
        ...extras,
        ...(yield* ended(toolCallId, output)),
        ...(diagnostic === undefined ? {} : { diagnostic }),
        ...(stopped === undefined ? {} : { stopped }),
      }
    })

  /** Ends what the turn left open: a command's output, kept as far as it came, as when the turn was stopped. */
  const end = Effect.andThen(
    flush,
    writing.withPermits(1)(
      Effect.gen(function* () {
        // A Map lets the entry being visited go as it is kept.
        for (const [toolCallId, output] of outputs) {
          const item = yield* toolItem(place.sessionId, toolCallId)
          const kept = yield* ended(toolCallId, output)
          calls.delete(toolCallId)
          if (item !== undefined) yield* updateItem(place.projectId, item.id, 'tool_call', { ...item.content, ...kept })
        }
      }),
    ),
  )

  /** A tool call as last written, or as the store has it where another writer moved it since, or this recorder never saw it. */
  const callOf = (toolCallId: string) =>
    Effect.gen(function* () {
      const known = calls.get(toolCallId)
      if (known !== undefined) {
        const sql = yield* SqlClient.SqlClient
        const [now] = yield* sql<{ revision: number }>`SELECT revision FROM thread_items WHERE id = ${known.id}`
        if (now?.revision === known.revision) return known
      }
      const found = yield* toolItem(place.sessionId, toolCallId)
      if (found === undefined) return void calls.delete(toolCallId)
      // What was held of it goes over what the store has now.
      const call: Call = {
        id: found.id,
        content: { ...found.content, ...known?.held },
        written: storedOf('tool_call', found.content),
        stood: found.content.status,
        revision: found.revision,
        held: { ...known?.held },
      }
      calls.set(toolCallId, call)
      return call
    })

  const notice = (content: ItemContent<'notice'>) => Effect.andThen(flushMessage, addItem(place, 'notice', defined(content)))

  const record = (event: SessionEvent) => {
    switch (event._tag) {
      case 'AgentMessage':
        return gather('agent_message', event.text, event.messageId, event.answer)
      case 'AgentThought':
        return gather('agent_thought', event.text)
      case 'AgentContent':
        return handedInMessage(event.content, event.messageId)
      case 'ToolCall':
      case 'ToolCallUpdate':
        return writing.withPermits(1)(
          Effect.gen(function* () {
            yield* flushMessage
            // The call's command and paths are kept, not what it writes or what came back (docs/architecture/07).
            const kept = event.rawInput === undefined ? undefined : essentials(event.rawInput)
            const output = event.rawOutput !== undefined
            const existing = yield* callOf(event.toolCallId)
            // A web call's title names the address it reads: kept to where its page is, as its block keeps it.
            const web = event.web !== undefined || (typeof existing?.content.web === 'object' && existing.content.web !== null)
            const content = defined({
              title: web && event.title !== undefined ? pagesIn(event.title) : event.title,
              kind: event._tag === 'ToolCall' ? event.kind : undefined,
              status: event.status,
              rawInput: kept?.input,
              locations: event.locations,
            })
            const cut = [...new Set([...cutOf(existing?.content), ...(kept?.cut ?? []), ...(output ? ['output'] : [])])]
            const marked = {
              ...(cut.length === 0 ? content : { ...content, cut }),
              ...(event.skill === undefined ? {} : { skill: { names: [event.skill], reported: true } }),
              ...mcpKept(event, existing?.content),
              ...serverDown(event),
              ...webKept(event, existing?.content),
              ...subAgentKept(event, existing?.content),
              ...(typeof existing?.content.parent === 'string' ? {} : yield* parentKept(event)),
            }
            // Only what it read of the skills its agent listed: an agent that says what it loads has said so.
            const read = (stored: ToolCallContent) =>
              stored.skill === undefined
                ? Effect.map(skillsRead(place, stored), (names) => (names.length === 0 ? {} : { skill: { names, reported: false } }))
                : Effect.succeed({})
            if (existing === undefined) {
              // Placed at once, as it is when it happened, with what it handed back already: one write.
              const first = { title: '', kind: 'other', status: 'pending', ...marked }
              const stored = { ...first, ...(yield* read(first)) }
              const id = yield* newId(Ids.threadItem)
              const whole = { ...stored, ...(yield* extrasOf(event.toolCallId, id, stored, event)) }
              yield* addItem(place, 'tool_call', whole, { toolCallId: event.toolCallId, id })
              if (!over(whole.status))
                calls.set(event.toolCallId, {
                  id,
                  content: whole,
                  written: storedOf('tool_call', whole),
                  stood: whole.status,
                  revision: 1,
                  held: {},
                })
              if (marked.subAgent !== undefined) yield* adopt(event.toolCallId, id)
              return
            }
            const wasSubAgent = existing.content.subAgent !== undefined
            const { parentCall: _, ...had } = existing.content
            const merged = { ...(marked.parent === undefined ? existing.content : had), ...marked }
            const said = yield* read(merged)
            const extras = yield* extrasOf(event.toolCallId, existing.id, { ...merged, ...said }, event)
            existing.content = { ...merged, ...said, ...extras }
            existing.held = { ...existing.held, ...marked, ...said, ...extras }
            // Where it stands, and what it handed back, show at once; what it says as it runs, a moment later, gathered.
            if (existing.content.status !== existing.stood || extras !== undefined) yield* writeCall(event.toolCallId, existing)
            else if (storedOf('tool_call', existing.content) !== existing.written) yield* writeSoon
            if (marked.subAgent !== undefined && !wasSubAgent) yield* adopt(event.toolCallId, existing.id)
          }),
        )
      case 'Compaction':
      case 'CompactionSummary':
        return compacted(event)
      // How full the context is, as the agent says: where a compaction began from, or what it took it to.
      case 'ContextUsage':
        return Effect.suspend(() => {
          const used = event.used
          trail.used = used
          // The first reading below where the compaction began is what it took the context to: later ones, which the next
          // calls move, never replace it.
          if (trail.started !== undefined && trail.started.reading === undefined && used < (trail.started.from ?? 0))
            trail.started.reading = used
          const waiting = trail.waiting
          if (trail.started !== undefined || waiting === undefined) return Effect.void
          trail.waiting = undefined
          return waiting(used)
        })
      // What it left running is read from its call next: written now, as far as it has come.
      case 'BackgroundStarted': {
        const toolCallId = event.toolCallId
        if (toolCallId === undefined) return Effect.void
        return writing.withPermits(1)(
          Effect.suspend(() => {
            const call = calls.get(toolCallId)
            return call === undefined ? Effect.void : writeCall(toolCallId, call)
          }),
        )
      }
      case 'Plan':
        return Effect.gen(function* () {
          yield* flushMessage
          if (plan === undefined) plan = yield* addItem(place, 'plan', { entries: event.entries })
          else yield* updateItem(place.projectId, plan, 'plan', { entries: event.entries })
        })
      case 'SkillsSeen':
      case 'CommandsSeen':
        // Of its commands, only the skills it says it could see are kept here; the rest are its running session's (`heardContext`).
        return place.lead === undefined || event.skills === undefined
          ? Effect.void
          : Effect.andThen(flushMessage, sawSkills({ ...place, lead: place.lead }, event.skills))
      case 'Notice':
        if (event.server !== undefined) {
          if (event.server.status === 'needs-auth' || event.server.status === 'failed') down.set(event.server.name, event.server.status)
          else down.delete(event.server.name)
        }
        return notice({ source: 'agent', severity: event.severity, title: event.title, description: event.description })
      case 'AgentFailure':
        return notice({ source: 'agent', severity: event.severity, title: event.classified.message, failure: event.classified.failure })
      case 'ModeChanged':
        return event.byAgent
          ? notice({ source: 'runtime', severity: 'info', title: `The agent moved to its ${event.modeId} mode.` })
          : Effect.void
      // The agent is told why; the person reads it on the refused call, not as a notice of its own.
      case 'Resumed':
        return Effect.void
      default:
        return Effect.void
    }
  }

  /**
   * The sub-agent's call a call is made by, by that call's item, where the
   * agent says: or, where that call isn't in the thread yet, the agent's id
   * for it, until it comes (`adopt`).
   */
  const parentKept = (event: Extract<SessionEvent, { _tag: 'ToolCall' | 'ToolCallUpdate' }>) => {
    const call = event.parent
    return call === undefined
      ? Effect.succeed<{ readonly parent?: string; readonly parentCall?: string }>({})
      : Effect.map(toolItem(place.sessionId, call), (parent) => (parent === undefined ? { parentCall: call } : { parent: parent.id }))
  }

  /** A sub-agent's call come after calls it made: they go under it now. */
  const adopt = (toolCallId: string, id: string) =>
    Effect.gen(function* () {
      for (const child of yield* waitingFor(place.sessionId, toolCallId)) {
        const { parentCall: _, ...content } = child.content
        yield* updateItem(place.projectId, child.id, 'tool_call', { ...content, parent: id })
        // One held to hand is read again on its next event; what it holds names its sub-agent's item now too.
        for (const call of calls.values())
          if (call.id === child.id) {
            const { parentCall: __, ...held } = call.held
            call.held = { ...held, parent: id }
          }
      }
    })

  /**
   * Writes under a compaction's line how far it took the context, once: the first figure stands. One that comes before the
   * line is written waits for it (`later`).
   */
  const say = (
    known: { id: string | undefined; content: ItemContent<'notice'>; said?: true; later?: string | undefined },
    description: string,
  ) =>
    Effect.suspend(() => {
      if (known.said === true) return Effect.void
      if (known.id === undefined) {
        known.later ??= description
        return Effect.void
      }
      known.said = true
      known.later = undefined
      known.content = { ...known.content, description }
      return updateItem(place.projectId, known.id, 'notice', known.content)
    })

  /**
   * A compaction began, was left under way or ended, settled the moment it is heard and before anything is written, so a
   * reading heard meanwhile by the other recorder of the session meets it as it stands: where it completed, its span is made
   * of how full the context was before it and the first reading below that since, or the one that comes next.
   */
  const concluded = (
    known: { id: string | undefined; content: ItemContent<'notice'>; from?: number | undefined; said?: true; later?: string | undefined },
    status: string,
  ) => {
    if (status === 'in_progress') {
      trail.started ??= { from: known.from }
      return
    }
    const reading = trail.started?.reading
    trail.started = undefined
    trail.waiting = undefined
    const from = known.from
    if (status !== 'completed' || from === undefined) return
    const span = (used: number) => compactedSpan({ used: from }, { used })
    const words = reading === undefined ? null : span(reading)
    if (words !== null) known.later ??= words
    else
      trail.waiting = (used) => {
        const found = span(used)
        return found === null ? Effect.void : say(known, found)
      }
  }

  /**
   * The agent compacting its context: one line in the thread, placed when it
   * is first heard of and kept as it goes, with the summary it kept, whole
   * or as it came in pieces, and why it failed. Pieces of the summary are
   * written with how it ended, not one by one.
   */
  const compacted = (event: Extract<SessionEvent, { _tag: 'Compaction' | 'CompactionSummary' }>) =>
    Effect.suspend(() => {
      const known = compactions.get(event.compactionId) ?? { id: undefined, content: {}, summary: '', from: trail.used }
      compactions.set(event.compactionId, known)
      lastCompaction = event.compactionId
      if (event._tag === 'Compaction') concluded(known, event.status)
      return writeCompaction(event, known)
    })

  const writeCompaction = (
    event: Extract<SessionEvent, { _tag: 'Compaction' | 'CompactionSummary' }>,
    known: NonNullable<ReturnType<typeof compactions.get>>,
  ) =>
    Effect.gen(function* () {
      yield* flush
      if (event._tag === 'CompactionSummary') {
        known.summary = `${known.summary}${event.text}`.slice(0, SUMMARY_KEPT)
        if (known.id !== undefined) return
      } else if (event.summary !== undefined) known.summary = event.summary.slice(0, SUMMARY_KEPT)
      const status = event._tag === 'Compaction' ? event.status : 'in_progress'
      const had = known.content.compaction ?? {}
      const error = event._tag === 'Compaction' ? event.error : undefined
      known.content = {
        ...known.content,
        source: 'runtime',
        severity: status === 'failed' ? 'warning' : 'info',
        role: 'compacted',
        title: COMPACTION_TITLES[status],
        compaction: {
          ...had,
          status,
          ...(known.summary === '' ? {} : { summary: known.summary }),
          ...(error === undefined ? {} : { error }),
        },
      }
      if (known.id === undefined) known.id = yield* addItem(place, 'notice', known.content)
      else yield* updateItem(place.projectId, known.id, 'notice', known.content)
      if (known.later !== undefined) yield* say(known, known.later)
    })

  /**
   * Settles the compaction reported last, where it is still under way as the
   * turn ends without saying how it went: as `status`, with what of its
   * summary came in.
   */
  const settleCompaction = (status: 'completed' | 'cancelled') =>
    Effect.suspend(() => {
      const known = lastCompaction === undefined ? undefined : compactions.get(lastCompaction)
      const had = known?.content.compaction
      if (known?.id === undefined || had?.status !== 'in_progress') return Effect.void
      known.content = {
        ...known.content,
        title: COMPACTION_TITLES[status],
        compaction: { ...had, status, ...(known.summary === '' ? {} : { summary: known.summary }) },
      }
      const id = known.id
      concluded(known, status)
      return Effect.andThen(
        updateItem(place.projectId, id, 'notice', known.content),
        known.later === undefined ? Effect.void : say(known, known.later),
      )
    })

  /** How the compaction reported last stands, where one was. */
  const compaction = (): 'in_progress' | 'completed' | 'failed' | 'cancelled' | undefined => {
    const known = lastCompaction === undefined ? undefined : compactions.get(lastCompaction)
    const status = known?.content.compaction?.status
    return status === 'in_progress' || status === 'completed' || status === 'failed' || status === 'cancelled' ? status : undefined
  }

  /** Says under the compaction reported last how far it took the context, as Althar knows it: unless the agent's own readings already said. */
  const describeCompaction = (description: string) =>
    Effect.suspend(() => {
      const known = lastCompaction === undefined ? undefined : compactions.get(lastCompaction)
      return known === undefined ? Effect.void : say(known, description)
    })

  /** A call to a server that was down, once it failed: which, and how, for the thread to say under it. */
  const serverDown = (event: Extract<SessionEvent, { _tag: 'ToolCall' | 'ToolCallUpdate' }>) => {
    if (event.server !== undefined) servers.set(event.toolCallId, event.server)
    const name = event.server ?? servers.get(event.toolCallId) ?? serverOfCall(event.title ?? '')
    const how = name === undefined ? undefined : down.get(name)
    return name === undefined || how === undefined || event.status !== 'failed'
      ? {}
      : { server: { name, down: how, ...(place.leadId === undefined ? {} : { agentId: place.leadId }) } }
  }

  /** The message being gathered, as far as it has come: what a watching client shows while it streams. */
  const current = () =>
    gathering === undefined ? undefined : { id: gathering.id, sequence: gathering.sequence, kind: gathering.kind, text: gathering.text }

  /** Commands' output that grew since this was last asked, each as far as it has come. */
  const outputsSoFar = (): ReadonlyArray<OutputSoFar> =>
    [...outputs.values()].flatMap((output) => {
      if (!output.changed) return []
      output.changed = false
      return [{ itemId: output.itemId, ...output.tail() }]
    })

  /** A command's output as far as it has come, while it runs, by its item. */
  const outputOf = (itemId: string): OutputSoFar | undefined => {
    const output = [...outputs.values()].find((candidate) => candidate.itemId === itemId)
    return output === undefined ? undefined : { itemId, ...output.tail() }
  }

  return { record, flush, end, current, outputsSoFar, outputOf, compaction, describeCompaction, settleCompaction }
}

/** How long an agent has to be quiet between turns before the message it was saying is closed. */
const QUIET_MILLIS = 3_000

/**
 * Records what an agent says on its own between turns, as a turn does: a
 * message stays one item as it grows, and is closed once the agent goes quiet
 * (there is no turn end to wait for), when something else arrives, or when
 * `close` says the stream is handed on or ends: a prompted turn takes over, or
 * the session does.
 */
export const betweenTurns = (
  items: Pick<ReturnType<typeof recorder>, 'record' | 'flush'>,
  scope: Scope.Scope,
  quiet: Duration.Input = Duration.millis(QUIET_MILLIS),
) =>
  Effect.gen(function* () {
    // Recording, the quiet close and `close` take turns, and the timer is only ever interrupted by one holding the lock, never mid-write.
    const lock = yield* Semaphore.make(1)
    let timer: Fiber.Fiber<void> | undefined
    const stopTimer = Effect.suspend(() => {
      const waiting = timer
      timer = undefined
      return waiting === undefined ? Effect.void : Fiber.interrupt(waiting)
    })
    const flush = items.flush.pipe(Effect.catchCause((cause) => Effect.logWarning('Could not record an agent message', cause)))
    const record = (event: SessionEvent) =>
      lock.withPermits(1)(
        Effect.gen(function* () {
          yield* stopTimer
          yield* items.record(event)
          timer = yield* Effect.forkIn(Effect.andThen(Effect.sleep(quiet), lock.withPermits(1)(flush)), scope)
        }),
      )
    const close = lock.withPermits(1)(Effect.andThen(stopTimer, flush))
    // What it was saying when the scope ends is kept: the timer that would close it goes with the scope first, so this goes after.
    const services = yield* Effect.context<Effect.Services<typeof items.flush>>()
    yield* Scope.addFinalizer(scope, Effect.provideContext(close, services))
    return { record, close }
  })

/** Where a line longer than the budget is cut, so each part of it fits: `[…]` says it goes on. */
const CUT = ' […]'
const GOES_ON = '[…] '

/** A line in parts that each fit the budget, marked where it was cut; one that fits as it is. */
export const piecesOf = (line: string, budget: number): ReadonlyArray<string> => {
  if (line.length <= budget) return [line]
  const size = Math.max(1, budget - CUT.length - GOES_ON.length)
  const pieces: Array<string> = []
  for (let at = 0; at < line.length; at += size) {
    const more = at + size < line.length
    pieces.push(`${at === 0 ? '' : GOES_ON}${line.slice(at, at + size)}${more ? CUT : ''}`)
  }
  return pieces
}

/** A line of the thread as text, and the kind of item it says. */
export interface TranscriptLine {
  readonly kind: ItemKind
  readonly text: string
}

/** How the thread is said as text: by whom, and with or without what still waits. */
interface Saying {
  /** What the thread's agent is called, in place of its agent's id. */
  readonly agent?: string
  /** False leaves out what still waits in the thread's queue: a brief's next turn says it itself, so it isn't said twice. */
  readonly waiting?: boolean
}

const isRecord = (value: unknown): value is Readonly<Record<string, unknown>> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

/** Text a card kept, or none where it kept none or something else. */
const textIn = (value: unknown) => (typeof value === 'string' ? value : '')

/** Where a message is that no agent will read: the person took it back, or a later one took its place. */
const NEVER_READ = ['withdrawn', 'superseded'] as const

/** Where a message is that no agent has read: one still waiting, for the next turn to say, or one that never will be. */
export const UNREAD = ['queued', 'noted', ...NEVER_READ] as const

/** An item of the thread as its words are read from: its content, and what the records it stands for say. */
interface SaidItem {
  readonly sequence: number
  readonly kind: ItemKind
  readonly content: string
  readonly agentId: string | null
  readonly task: string | null
  readonly draft: string | null
  readonly review: string | null
  readonly changes: string | null
  /** What the person answered a question, in words, field by field: none where they haven't, or where what waits tells it. */
  readonly answered: string | null
  readonly askedState: string | null
}

/** How the message that tells an answer begins, where the agent that asked has gone (`Questions`): its words follow, a line each. */
export const ANSWERED_EARLIER = 'Earlier in this thread, the agent then on it asked the person a question. The person answered:'

/**
 * What the person answered a question (`i`, its call `a`), as `answerWords` says it, a part for each field: worked out where
 * it is read, so an answer of any length is cut there.
 */
const answersIn = (sql: SqlClient.SqlClient, between: string) => sql`(
  SELECT group_concat((f.value ->> '$.question') || ' ' || coalesce((
      SELECT nullif(concat_ws(', ',
        (SELECT group_concat((SELECT o.value ->> '$.label' FROM json_each(f.value, '$.options') o
            WHERE o.type = 'object' AND o.value ->> '$.value' = v.value ORDER BY o.key LIMIT 1), ', ' ORDER BY v.key)
          FROM json_each(n.value, '$.values') v),
        nullif(trim(n.value ->> '$.words'), '')), '')
      FROM json_each(a.payload, '$.answers') n WHERE n.type = 'object' AND n.key = f.value ->> '$.id' LIMIT 1), '(no answer)'), ${between} ORDER BY f.key)
  FROM json_each(i.content, '$.fields') f WHERE f.type = 'object')`

/**
 * Whether what waits tells a question's answer: kept for a place, on its way to the queue in this launch, or in the queue. One
 * queued by a release that didn't keep which message tells it is known by its words.
 */
const toldByWhatWaits = (sql: SqlClient.SqlClient) => sql`(
  a.payload ->> '$.waitsForPlace' IS NOT NULL
  OR a.payload ->> '$.telling' = (SELECT id FROM runtime_instances ORDER BY started_at DESC, rowid DESC LIMIT 1)
  OR EXISTS (SELECT 1 FROM user_inputs u WHERE u.id = a.payload ->> '$.toldAs' AND u.state IN ('queued', 'noted'))
  OR (a.payload ->> '$.toldAs' IS NULL AND EXISTS (SELECT 1 FROM user_inputs u
    WHERE u.thread_id = i.thread_id AND u.state IN ('queued', 'noted') AND u.sender_kind = 'internal'
      AND CASE WHEN substr(u.body, 1, ${ANSWERED_EARLIER.length}) = ${ANSWERED_EARLIER}
        THEN u.body = ${`${ANSWERED_EARLIER}\n`} || ${answersIn(sql, '\n')} ELSE 0 END)))`

/**
 * The thread's items as `saidIn` reads them, without what was undone or no agent will read; `read` is what is read of each
 * one's content, and of the answer to a question. An answer still to be told is left out where what waits is: its turn tells it.
 */
const saidItems = (
  sql: SqlClient.SqlClient,
  threadId: string,
  options: Saying,
  read = { content: sql`i.content`, answered: answersIn(sql, ' / ') },
) => sql<SaidItem>`
  SELECT i.sequence, i.kind, ${read.content} AS content, s.agent_id,
    (SELECT k.slug || ': ' || k.title FROM tasks k WHERE i.kind = 'task' AND k.id = i.subject_id) AS task,
    (SELECT d.title || ' (' || d.state || CASE WHEN d.issue_key IS NULL THEN '' ELSE ', ' || d.issue_key || ' ' || d.issue_url END || ')'
      FROM issue_drafts d WHERE i.kind = 'issue_draft' AND d.id = i.subject_id) AS draft,
    (SELECT 'of #' || r.number || ', suggesting ' || r.suggested || ' (' || r.state || CASE WHEN r.review_url IS NULL THEN '' ELSE ', ' || r.review_url END || ')'
      FROM review_drafts r WHERE i.kind = 'review_draft' AND r.id = i.subject_id) AS review,
    (SELECT c.state FROM issue_changes c WHERE i.kind = 'issue_changes' AND c.id = i.subject_id) AS changes,
    CASE WHEN a.state IS NOT 'answered' OR json_type(a.payload, '$.answers') IS NOT 'object' THEN NULL
      ${options.waiting === false ? sql`WHEN ${toldByWhatWaits(sql)} THEN NULL` : sql``}
      ELSE ${read.answered} END AS answered, a.state AS asked_state
  FROM thread_items i
  LEFT JOIN provider_sessions s ON s.id = i.provider_session_id
  LEFT JOIN attention_requests a ON i.kind = 'question' AND a.id = i.subject_id
  WHERE i.thread_id = ${threadId} AND i.undone_at IS NULL
    AND NOT EXISTS (SELECT 1 FROM user_inputs u WHERE u.id = i.user_input_id
      AND u.state IN ${sql.in(options.waiting === false ? UNREAD : NEVER_READ)})`

/** Items that say nothing to an agent reading the thread: they have no lines, and its end is read without them. */
const SILENT: ReadonlyArray<ItemKind> = [
  'agent_thought',
  'plan',
  'arrival',
  'run',
  'setup',
  'automation',
  'setting',
  'small_change',
  'model_move',
  'canvas',
  'merge_line',
]

/**
 * An item's lines. Each item is read through its kind's schema (itemContent.ts): a field of another shape reads as absent, as
 * it reads nothing here. A card Althar writes whole that doesn't read whole reads as it was kept, so what it says is read as
 * far as it goes.
 */
const saidIn = (item: SaidItem, options: Saying): ReadonlyArray<string> => {
  if (SILENT.includes(item.kind)) return []
  // A message brought in from another tool (workflow/tasks/elsewhere.ts) was said by the agent there, in no session of Althar's.
  const agentOf = (brought: unknown) => broughtTool(brought)?.agentId ?? options.agent ?? item.agentId ?? 'agent'
  switch (item.kind) {
    case 'user_message': {
      const content = contentOf('user_message', item.content)
      // Images the person sent are said, though only the agent they went to saw them.
      const pictures = content?.pictures?.length ?? 0
      const sent = pictures === 0 ? '' : ` [sent ${pictures === 1 ? 'an image' : `${pictures} images`}]`
      // Files they sent are said by where their copies are, so an agent taking over can open them too.
      const files = (content?.files ?? []).flatMap((file) => (isRecord(file) && typeof file.path === 'string' ? [file.path] : []))
      const filed = files.length === 0 ? '' : ` [sent ${files.length === 1 ? 'a file' : `${files.length} files`}: ${files.join(', ')}]`
      return [`[person] ${content?.text ?? ''}${sent}${filed}`]
    }
    case 'agent_message': {
      const content = contentOf('agent_message', item.content)
      return [`[${agentOf(content?.brought)}] ${content?.text ?? ''}`]
    }
    case 'tool_call': {
      const content = contentOf('tool_call', item.content)
      // What a failed command printed, in short: what the tool reported, not why it failed.
      const printed = diagnosticIn(content?.diagnostic)
      return [`[tool] ${content?.title ?? ''} (${content?.status ?? ''})${printed === null ? '' : `\n[it printed] ${printed.text}`}`]
    }
    case 'notice': {
      const content = contentOf('notice', item.content)
      // What an agent could see is the person's to read: its own agent finds what it finds.
      if (content?.role === 'skills') return []
      const description = content?.description ?? ''
      return [`[note] ${content?.title ?? ''}${description === '' ? '' : `: ${description}`}`]
    }
    // What the lead showed the person, by its captions: an agent that takes the thread over knows what they have seen.
    case 'pictures': {
      const content = contentOf('pictures', item.content)
      const captions = (content?.pictures ?? []).flatMap((piece) =>
        isRecord(piece) && typeof piece.caption === 'string' ? [piece.caption] : [],
      )
      return [`[${agentOf(content === undefined ? undefined : asKept(content, 'brought'))} showed the person] ${captions.join(' / ')}`]
    }
    case 'step_result': {
      const content = contentOf('step_result', item.content)
      const verdict = content?.verdict ?? ''
      return [`[${content?.step ?? ''}${verdict === '' ? '' : `, ${verdict}`}] ${content?.summary ?? ''}`]
    }
    case 'task':
      return item.task === null ? [] : [`[task] ${item.task}`]
    case 'issue_draft':
      return item.draft === null ? [] : [`[issue draft] ${item.draft}`]
    // Changes to issues, and where they stand: an agent that takes the thread over doesn't propose again what was applied.
    case 'issue_changes': {
      const issues: unknown = contentOf('issue_changes', item.content)?.issues
      const said = Array.isArray(issues)
        ? issues
            .map((issue) => `${isRecord(issue) ? textIn(issue.key) : ''}: ${changeLinesWords(isRecord(issue) ? issue.changes : undefined)}`)
            .join('; ')
        : ''
      return item.changes === null ? [] : [`[issue changes] ${said} (${item.changes})`]
    }
    // The lead's review draft, and where it stands: an agent that takes the thread over doesn't draft again what was posted.
    case 'review_draft':
      return item.review === null ? [] : [`[review draft] ${item.review}`]
    case 'question': {
      const content = contentOf('question', item.content)
      // What was asked of the person, and what they answered: an agent that takes the thread over knows both.
      const fields = (content?.fields ?? []) as ReadonlyArray<QuestionField>
      const asked = fields.map((field) => field.question).filter((question) => question !== '')
      const line = `[${agentOf(content === undefined ? undefined : asKept(content, 'brought'))} asked the person] ${asked.length > 0 ? asked.join(' / ') : (content?.message ?? '')}`
      if (item.answered !== null) return [line, `[person answered] ${item.answered}`]
      return item.askedState === 'withdrawn' ? [line, '[not answered]'] : [line]
    }
    case 'push_request': {
      const content = contentOf('push_request', item.content)
      // What the lead asked the person to push, and how it stands: an agent that takes the thread over doesn't ask again for what went.
      const count: unknown = content?.count
      const states: Readonly<Record<string, string>> = {
        pushed: 'pushed',
        replaced: 'asked again later',
        closed: 'not pushed: the pull request closed',
      }
      const blocked: Readonly<Record<string, string>> = {
        rewritten: 'not pushed yet: the branch no longer has what the pull request has',
        behind: "not pushed yet: the pull request has commits the branch doesn't",
        unknown: "not pushed yet: Althar can't tell what the pull request has",
      }
      const how = states[textIn(content?.state)] ?? blocked[textIn(content?.blocked)]
      const commits = typeof count === 'number' ? count : 0
      return [
        `[the lead asked the person to push] ${commits === 1 ? '1 commit' : `${commits} commits`} to ${textIn(content?.where)}: ${how ?? 'not pushed yet'}`,
      ]
    }
    case 'task_ask': {
      const content = contentOf('task_ask', item.content)
      // What the coordinator asked the person to do to a task, and how they answered: one taking over doesn't ask again.
      const states: Readonly<Record<string, string>> = { open: 'not answered yet', done: 'done', declined: 'they said not now' }
      return [
        `[asked the person] ${textIn(content?.move).replaceAll('_', ' ')} ${textIn(content?.slug)}: ${states[textIn(content?.state)] ?? textIn(content?.said)}`,
      ]
    }
    default:
      return []
  }
}

/** The thread's lines as text, oldest first, each with the kind of item it says: what `transcript` keeps a part of. */
export const transcriptLines = (threadId: string, options: Saying = {}) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const items = yield* sql<SaidItem>`${saidItems(sql, threadId, options)} ORDER BY i.sequence`
    return items.flatMap((item) => saidIn(item, options).map((text): TranscriptLine => ({ kind: item.kind, text })))
  })

/** The last of these lines that fit the budget, and at most `last` of them; what doesn't fit is left out from the start. */
export const lastWithin = <Line extends { readonly text: string }>(lines: ReadonlyArray<Line>, budget: number, last?: number) => {
  const kept: Array<Line> = []
  let used = 0
  for (const line of lines.toReversed()) {
    if (kept.length === last) break
    if (used + line.text.length > budget) break
    kept.unshift(line)
    used += line.text.length + 1
  }
  return { kept, omitted: lines.length - kept.length }
}

/**
 * The thread as text, oldest first: what a new agent reads when it takes over
 * (ADR-005), its most recent part within the budget. A line longer than the
 * budget comes in parts (`piecesOf`), so none of it is out of reach.
 * `omitted` says how many lines came before what is kept; read again with
 * that as `before`, it gives the ones before.
 */
export const transcript = (
  threadId: string,
  budget: number,
  options: Saying & {
    /** Only the lines before this one, counting from the first: an earlier part. */
    readonly before?: number
    /** Only items of these kinds. */
    readonly kinds?: ReadonlyArray<ItemKind>
    /** At most this many lines, the last. */
    readonly last?: number
  } = {},
) =>
  Effect.map(transcriptLines(threadId, options), (lines) => {
    const pieces = lines
      .filter((line) => options.kinds === undefined || options.kinds.includes(line.kind))
      .flatMap((line) => piecesOf(line.text, budget).map((text) => ({ text })))
    const read = pieces.slice(0, Math.max(0, Math.min(options.before ?? pieces.length, pieces.length)))
    const { kept, omitted } = lastWithin(read, budget, options.last)
    return { text: kept.map((line) => line.text).join('\n'), omitted }
  })

/** At most so many items are read of a thread's end at a time. */
const END_PAGE = 200

/** An item of the thread's end: `content` is null where it is too long to be read at all, which its line says. */
type EndItem = Omit<SaidItem, 'content'> & { readonly content: string | null }

/**
 * A thread's items from its newest, before `before`: as many as may fill `room` by the length of what is read of them, one at
 * least, and whether none come before them. Read on the store's readers, which work out there what is read of each: only what
 * its lines say, each text and answer at most its last `budget` characters, and nothing of any other item more than twice as
 * long. So what comes back to be decoded is bounded, however long the thread or an item in it is.
 */
export const endPage = (threadId: string, before: number, room: number, budget: number, options: Saying = {}) =>
  Effect.gen(function* () {
    const sql = (yield* Database.ReadLane).client
    // JSON made in a subquery goes through json() into what holds it: SQLite may pass it on as plain text, by its version.
    const end = (path: string) => sql`substr(i.content ->> ${path}, ${-budget})`
    const tooLong = sql`length(i.content) > ${budget * 2}`
    const content = sql`CASE i.kind
      WHEN 'user_message' THEN json_object('text', ${end('$.text')},
        'pictures', json((SELECT json_group_array(0) FROM json_each(i.content, '$.pictures'))),
        'files', json((SELECT json_group_array(json_object('path', f.value ->> '$.path')) FROM json_each(i.content, '$.files') f WHERE f.type = 'object')))
      WHEN 'agent_message' THEN json_object('text', ${end('$.text')}, 'brought', i.content -> '$.brought')
      WHEN 'tool_call' THEN json_object('title', ${end('$.title')}, 'status', i.content -> '$.status',
        'diagnostic', json_object('text', ${end('$.diagnostic.text')}))
      WHEN 'notice' THEN json_object('title', ${end('$.title')}, 'description', ${end('$.description')}, 'role', i.content -> '$.role')
      WHEN 'step_result' THEN json_object('step', i.content -> '$.step', 'verdict', i.content -> '$.verdict', 'summary', ${end('$.summary')})
      ELSE CASE WHEN ${tooLong} THEN NULL ELSE i.content END END`
    const answered = sql`CASE WHEN ${tooLong} THEN NULL ELSE substr(${answersIn(sql, ' / ')}, ${-budget}) END`
    const items = yield* sql<EndItem & { readonly found: number }>`
      WITH page AS (${saidItems(sql, threadId, options, { content, answered })} AND i.kind NOT IN ${sql.in(SILENT)} AND i.sequence < ${before} ORDER BY i.sequence DESC LIMIT ${END_PAGE}),
        measured AS (SELECT *, coalesce(length(content), 0) + coalesce(length(answered), 0) AS size FROM page),
        sized AS (SELECT *, count(*) OVER () AS found, sum(size) OVER (ORDER BY sequence DESC) - size AS newer FROM measured)
      SELECT * FROM sized WHERE newer < ${room} OR newer = 0 ORDER BY sequence DESC`
    const found = items[0]?.found ?? 0
    return { items, first: found < END_PAGE && items.length === found }
  }).pipe(Effect.provideService(Database.ReadPriority, 'interactive'))

/** The least room a line is cut to: in less, too little of it would be left to be worth reading. */
const LEAST_ROOM = 200

/** The end of a line that doesn't fit, after who says it, in the room left: nothing where there is too little. */
const endOf = (line: string, room: number): string | undefined => {
  const label = `${/^\[[^\]\n]*\] /.exec(line)?.[0] ?? ''}${GOES_ON}`
  return room < LEAST_ROOM || room <= label.length ? undefined : `${label}${line.slice(label.length - room)}`
}

/**
 * The end of the thread as text, read from its newest item until the budget is full: what a session that carries it on is
 * told, which the person waits on. The line that no longer fits is cut to the room left, its end kept. `omitted` counts the
 * thread's items up to the last one left out whole.
 */
export const transcriptEnd = (threadId: string, budget: number, options: Saying = {}) =>
  Effect.gen(function* () {
    const kept: Array<string> = []
    let used = 0
    let before = Number.MAX_SAFE_INTEGER
    const read = (omitted: number) => ({ text: kept.toReversed().join('\n'), omitted })
    for (;;) {
      const page = yield* endPage(threadId, before, budget - used, budget, options)
      for (const item of page.items) {
        const { content } = item
        const lines =
          content === null ? [`[note] Too long to repeat here: ${item.kind.replaceAll('_', ' ')}.`] : saidIn({ ...item, content }, options)
        for (const [at, line] of lines.toReversed().entries()) {
          const room = budget - used
          const fits = line.length <= room ? line : endOf(line, room)
          if (fits !== undefined) kept.push(fits)
          if (fits !== line) return read(fits === undefined && at === 0 ? item.sequence : item.sequence - 1)
          used += line.length + 1
        }
        before = item.sequence
      }
      if (page.first) return read(0)
    }
  })

/**
 * Says the MCP servers a lead started without on its worker, each with why, once: a quiet line when the set (with the
 * worker and each why) differs from what the thread's last start lacked, and nothing where it is the same. A start that
 * lacks none keeps that too, so a server missing again after it is said again. `workerName` is the worker as Settings ›
 * Computers shows it.
 */
export const sayMissingMcp = (place: ItemPlace, workerId: string | null, workerName: string, left: ReadonlyArray<LeftOut>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const key = workerId === null ? null : missingMcpKey(workerId, left)
    const [row] = yield* sql<{ last: string | null }>`SELECT worker_mcp_missing AS last FROM threads WHERE id = ${place.threadId}`
    if (row === undefined || row.last === key) return
    yield* sql`UPDATE threads SET worker_mcp_missing = ${key} WHERE id = ${place.threadId}`
    if (key !== null) yield* addItem(place, 'notice', { source: 'runtime', severity: 'info', ...missingMcpWords(workerName, left) })
  })
