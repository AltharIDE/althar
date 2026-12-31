import {
  AutomationCard,
  CheckLogShown,
  IssueChangesCard,
  IssueDraftCard,
  MergeLineItem,
  ModelMoveItem,
  PushRequestItem,
  ReviewDraftCard,
  ReviewInstructions,
  SettingChangeCard,
  SmallChangeItem,
  TaskAskItem,
} from '@althar/contracts'
import type { ThreadItemKind } from '@althar/domain'
import { canonicalJson } from '@althar/persistence-sqlite'
import { Effect, Option, Schema, SchemaTransformation } from 'effect'

/*
 * What a thread item keeps, by its kind: one schema each, which types every
 * write of an item's content and every read decodes with
 * (docs/plans/refactor.md, 2.4). The store keeps it as JSON in
 * `thread_items.content`; what a window reads of it is made from this in
 * `read/queries/items.ts`.
 *
 * A row an older release wrote is read as it was written: a field it kept of
 * another shape, or didn't keep, is read as absent, and a reader says what
 * absent means, as it did; a list reads without an entry of another shape. A
 * field a schema doesn't name, at any depth, is kept as it is; one it names
 * but read otherwise is written back as it was kept, unless its writer
 * changes it (`storedOf`). So a row read and written back loses nothing its
 * writer didn't change.
 * Cards Althar writes whole from a record (a draft's, an automation's) are
 * the contract's cards, read whole or not at all, as the window reads them.
 */

/** A field an item may keep: one an older release kept of another shape reads as absent, not as a broken item. */
const kept = <S extends Schema.Top>(schema: S) => Schema.optional(schema.pipe(Schema.catchDecoding(() => Effect.succeedNone)))

/** A list an item may keep: an entry an older release kept of another shape is left out, not the list. */
const Each = <S extends Schema.Top>(entry: S): Schema.Codec<ReadonlyArray<S['Type']>> =>
  Schema.Array(Schema.Unknown).pipe(
    Schema.decodeTo(
      Schema.Array(Schema.Unknown),
      SchemaTransformation.transform<ReadonlyArray<unknown>, ReadonlyArray<unknown>>({
        decode: (values) =>
          values.flatMap((value) => Option.toArray(Schema.decodeUnknownOption(entry as unknown as Schema.Codec<unknown>)(value))),
        encode: (values) => values,
      }),
    ),
  ) as never

/**
 * A part of an item that is an object: what it names is checked, what it doesn't is kept as it is, as at the top of an
 * item. Typed by what it names, so a writer of it is held to them.
 */
const Kept = <const Fields extends Schema.Struct.Fields>(fields: Fields): Schema.Struct<Fields> =>
  Schema.StructWithRest(Schema.Struct(fields), [Schema.Record(Schema.String, Schema.Unknown)]) as unknown as Schema.Struct<Fields>

const Text = kept(Schema.String)
const Flag = kept(Schema.Boolean)
const Count = kept(Schema.Number)
const Words = kept(Schema.NullOr(Schema.String))

/** A picture an item keeps (`store/artifacts/handed.ts`), by its place in the artifact store; or why it wasn't kept. */
const KeptPicture = Kept({
  artifactId: Words,
  sha256: Words,
  mediaType: Text,
  bytes: Count,
  width: kept(Schema.NullOr(Schema.Number)),
  height: kept(Schema.NullOr(Schema.Number)),
  name: Words,
  why: kept(Schema.Literals(['too_large', 'unsupported', 'unkept'])),
})

/** A file an agent wrote whole, or pointed at, by its path. */
const FileMention = Kept({
  path: Text,
  how: kept(Schema.Literals(['wrote', 'linked'])),
  mediaType: Words,
  bytes: kept(Schema.NullOr(Schema.Number)),
  title: Words,
})

/** What was handed back with a message or a tool's result. */
const handed = { pictures: kept(Each(KeptPicture)), files: kept(Each(FileMention)) }

/** What the person said, as they sent it: with the links Althar unfurled, and what they sent with it. */
const UserMessage = Schema.Struct({
  text: Text,
  /** Who sent it (`InputSender`): the window, a socket, Althar itself; and the tool it was brought in from (`workflow/tasks/elsewhere.ts`). */
  sender: kept(Schema.Unknown),
  brought: Text,
  /** Unfurled links (`Unfurl`), images (`picturesOf`), files (`AttachedFile`) and line comments (`connections/codeHosts/lineComments.ts`), read each by its own reader. */
  links: kept(Schema.Array(Schema.Unknown)),
  pictures: kept(Schema.Array(Schema.Unknown)),
  files: kept(Schema.Array(Schema.Unknown)),
  comments: kept(Schema.Array(Schema.Unknown)),
})

/** What an agent said or thought, and whether it was its answer, where its agent says (Codex). */
const AgentText = Schema.Struct({ text: Text, answer: Flag, ...handed, brought: Text })

/** A command's output, kept once it ended (`keepOutput`). */
const KeptOutput = Kept({
  artifactId: Words,
  sha256: Words,
  lines: Count,
  bytes: Count,
  dropped: Count,
  error: Words,
})

/**
 * A tool call: what it is (`kind`, ACP's), how it stands, its command and
 * paths but not what it wrote or got back (docs/architecture/07), and what
 * the thread says of it as it runs and once it ended.
 */
const ToolCall = Schema.Struct({
  title: Text,
  kind: Text,
  status: Text,
  /** Its input's essentials (`store/tools/toolCalls.ts`), which its command is read from. */
  rawInput: kept(Schema.Unknown),
  locations: kept(Each(Kept({ path: Text, line: kept(Schema.NullOr(Schema.Number)) }))),
  /** What was left out of it, as it says. */
  cut: kept(Each(Schema.String)),
  skill: kept(Kept({ names: kept(Each(Schema.String)), reported: Flag })),
  mcp: kept(Kept({ server: Text, tool: Text, acts: Flag, did: Text, words: Text, link: Text })),
  server: kept(Kept({ name: Text, down: Text, agentId: Text })),
  web: kept(Kept({ action: Text, query: Text, url: Text })),
  subAgent: kept(Kept({ label: Text, type: Text, model: Text, said: Text, guessed: Flag })),
  /** The sub-agent's call that made it, by its item; or, until that call is in the thread, by the agent's own id for it. */
  parent: Text,
  parentCall: Text,
  /** The Althar tools an agent's code tool called, each as it was called. */
  althar: kept(Each(Kept({ tool: Text, input: kept(Schema.Unknown), error: Text }))),
  output: kept(Schema.NullOr(KeptOutput)),
  exit: kept(Schema.NullOr(Schema.Number)),
  /** What a failed command said, in short (`store/artifacts/diagnostics.ts`), and what refused it, the sandbox or git's guard (`policy/permissions/tally.ts`). */
  diagnostic: kept(Schema.Unknown),
  stopped: kept(Schema.Unknown),
  ...handed,
})

/** The agent's plan, as it last said it. */
const Plan = Schema.Struct({ entries: kept(Each(Kept({ content: Text, status: Text }))) })

/** A skill an agent could see, as a lead's line of them keeps it. */
const ShownSkill = Kept({ name: Schema.String, path: Schema.String, from: Schema.Literals(['person', 'repository']) })

/**
 * Something the agent or Althar notes. Most say a line: who says it, how much
 * it matters, and its words. Some say more, for what reads them: what it is
 * `about` (a stall, a limit), the role it is drawn in, a failure, an offer.
 */
const Notice = Schema.Struct({
  source: kept(Schema.Literals(['agent', 'runtime'])),
  /** Info, a warning or an error; an agent's own notice says its own, which a reader takes as info where it is none of these. */
  severity: Text,
  title: Text,
  description: Words,
  /**
   * Which sentence this is, so a client says it in its own language. `key` names it; `with` is what the sentence places,
   * such as a host's name. The title and description stay the English, for a client that doesn't know the key.
   */
  copy: kept(Kept({ key: Schema.String, with: kept(Schema.Record(Schema.String, Schema.String)) })),
  details: Text,
  links: kept(Each(Kept({ label: Schema.String, url: Schema.String, at: kept(Schema.Number) }))),
  logs: kept(Each(CheckLogShown)),
  /** How the thread draws it (`NoticeItem`), and `skills` for what a lead could see, which it never draws. */
  role: Text,
  /** What it is about, for what looks for it: a stall, a usage limit, a permission. */
  about: Text,
  compaction: kept(Kept({ status: Text, summary: Text, error: Text })),
  task: kept(Kept({ taskId: Schema.String, slug: Schema.String, title: Schema.String, threadId: Schema.String })),
  /**
   * The repository's own server a session started without, so each is said once (`agents/tools/agentTools.ts`): the mark of
   * its set-up then, or, where its file no longer had it (`gone`), of the one it was turned on as.
   */
  server: kept(Kept({ name: Schema.String, setUp: Schema.String, gone: Flag })),
  /** An errand's line: what of it is left to merge (`connections/errands/errandNotes.ts`), and whether it only says it moved on. */
  errand: kept(
    Kept({
      id: Text,
      quiet: Flag,
      merges: kept(Each(Kept({ label: Text, url: Words, task: Words, once: Text }))),
    }),
  ),
  /** A step of the work it marks: a change started, shipped or merged, a helper started. */
  step: kept(Kept({ kind: Text, name: Text, branch: Text, toward: Words, by: Text, waits: Text, thread: Text, attemptId: Text })),
  /** What it offers, read whole as the contract's (`NoticeItem`). */
  offer: kept(Schema.Unknown),
  /** What was brought in from another tool, and from where (`workflow/tasks/elsewhere.ts`): a conversation by its agent and id, a worktree by its tool and path. */
  brought: kept(Schema.Unknown),
  failure: Text,
  /** A handover to another model as a limit was reached: always said, where other limits aren't. */
  handover: Flag,
  /** For a lead's line of what it could see (`role: 'skills'`): whose, the skills, and whether it went quiet. */
  lead: Text,
  skills: kept(Each(ShownSkill)),
  hidden: Flag,
  /** What older threads said of another task, for its lead: never drawn. */
  situation: kept(Schema.Unknown),
  /** A lead that couldn't start, with what it was asked to start on, which starting it again reads. */
  startFailed: kept(Kept({ agentId: Text, model: Words, effort: Words })),
  /** A step started again, or carried on after Althar restarted (by the step), and whether that was after a crash. */
  startedAgain: Text,
  restarted: Text,
  crashed: Flag,
  /** A lead's start that waits for its worker, by the worker. */
  waitsForWorker: Text,
  /** A call the coordinator allowed, by its request. */
  requestId: Text,
  /** What a lead was given to fix after a merge, for the pull request its fix opens to say what it answers. */
  fixing: kept(Kept({ url: Text, findings: kept(Schema.Array(Schema.Unknown)) })),
})

/** What a step reported: its summary, a review's verdict and findings, what a lead built and showed. */
const StepResult = Schema.Struct({
  step: Text,
  round: Count,
  summary: Text,
  /** For a lead's step: its pull request's title, as it gave one. */
  title: Text,
  verdict: Words,
  /** Read each by its own reader: findings, the pull request (`changeOf`), and what a lead built and showed (`store/artifacts/evidence.ts`). */
  findings: kept(Schema.Array(Schema.Unknown)),
  change: kept(Schema.Unknown),
  built: kept(Schema.Unknown),
  evidence: kept(Schema.Array(Schema.Unknown)),
  unverified: kept(Schema.Unknown),
  descriptions: kept(Schema.Record(Schema.String, Schema.Unknown)),
  keptViews: kept(Schema.Unknown),
  gallery: kept(Schema.Unknown),
  afterMerge: kept(Kept({ url: Text, words: Text, kept: Flag })),
  /** For a review: the repository's own instructions its reviewer was given (policy/reviewInstructions.ts). */
  instructions: kept(Each(ReviewInstructions)),
  agentId: Words,
  model: Words,
})

/** A task in the coordinator's thread, by its task: its card is worked out from the task (`read/queries/cards.ts`). */
const Task = Schema.Struct({ taskId: Text })

/** Something heard from outside: a comment, a review, checks, a merge. */
const Arrival = Schema.Struct({
  source: Text,
  kind: Text,
  from: Words,
  where: Text,
  text: Words,
  verdict: Words,
  path: Words,
  line: kept(Schema.NullOr(Schema.Number)),
  passed: kept(Schema.NullOr(Schema.Number)),
  failed: kept(Schema.NullOr(Schema.Number)),
  failing: kept(Schema.Array(Schema.Unknown)),
  optional: kept(Schema.Array(Schema.Unknown)),
  logs: kept(Schema.Array(Schema.Unknown)),
  url: Words,
  outsider: Flag,
  bot: kept(Kept({ login: Text, name: Text, trusted: Flag })),
})

/** A question an agent asked, by its call (`attention_requests`), where its answer is kept. */
const Question = Schema.Struct({
  attentionId: Text,
  message: Text,
  toolCallId: Words,
  fields: kept(Schema.Array(Schema.Unknown)),
})

/** How a run or a setup ended. */
const Ended = { at: Text, code: kept(Schema.NullOr(Schema.Number)), stopped: Flag, last: Words }

/** A run of the project Althar started. */
const Run = Schema.Struct({
  launchId: Text,
  taskId: Words,
  runnableId: Words,
  name: Words,
  where: Text,
  branch: Words,
  ref: kept(Schema.NullOr(Kept({ kind: Text, which: Text }))),
  command: Text,
  url: Words,
  shown: Text,
  startedAt: Text,
  ended: kept(Schema.NullOr(Kept(Ended))),
})

/** Althar setting up a worktree. */
const Setup = Schema.Struct({
  repository: Text,
  command: Text,
  kept: Flag,
  startedAt: Text,
  /** What it cloned from the person's checkout before it ran, and what it copied byte by byte (DEV-349). */
  cloned: kept(Each(Schema.String)),
  copied: kept(Each(Schema.String)),
  ended: kept(Schema.NullOr(Kept({ ...Ended, timedOut: Flag, missing: kept(Each(Schema.String)) }))),
})

/** Pictures a lead showed, each with its caption, kept as a step's are. */
const Pictures = Schema.Struct({
  pictures: kept(Schema.Array(Schema.Unknown)),
  /** Where they came from, where not the lead's show_pictures: the computer's screenshot. */
  source: Text,
})

/** A version of a canvas an agent published or opened. */
const Canvas = Schema.Struct({
  canvasId: Text,
  name: Text,
  title: Text,
  canvasKind: Text,
  /** The file of it drawn first. */
  entry: Text,
  version: Count,
  note: Words,
  action: Text,
  open: Flag,
})

/** An artifact in the thread that started it, by its chat's task and thread. */
const Artifact = Schema.Struct({
  taskId: Text,
  threadId: Text,
  projectId: Text,
  title: Text,
  version: kept(Schema.NullOr(Schema.Number)),
})

/** An automation's card, as the window reads it, and where the automation stood before a change it shows, for Undo. */
const Automation = Schema.Struct({ ...AutomationCard.fields, wasState: Text })

/** What each kind of item keeps. */
const SHAPES = {
  user_message: UserMessage,
  agent_message: AgentText,
  agent_thought: AgentText,
  tool_call: ToolCall,
  plan: Plan,
  step_result: StepResult,
  notice: Notice,
  task: Task,
  arrival: Arrival,
  question: Question,
  run: Run,
  issue_draft: IssueDraftCard,
  setup: Setup,
  push_request: PushRequestItem.fields.content,
  review_draft: ReviewDraftCard,
  issue_changes: IssueChangesCard,
  automation: Automation,
  pictures: Pictures,
  task_ask: TaskAskItem.fields.content,
  setting: SettingChangeCard,
  small_change: SmallChangeItem.fields.content,
  model_move: ModelMoveItem.fields.content,
  canvas: Canvas,
  merge_line: MergeLineItem.fields.content,
  artifact: Artifact,
} satisfies Record<ThreadItemKind, Schema.Struct<Schema.Struct.Fields>>

/** Kinds Althar writes whole, as the contract's cards: read whole, or not at all. */
const WHOLE: ReadonlySet<ThreadItemKind> = new Set([
  'issue_draft',
  'push_request',
  'review_draft',
  'issue_changes',
  'automation',
  'task_ask',
  'setting',
  'small_change',
  'model_move',
  'merge_line',
])

type Shapes = typeof SHAPES

/** What an item of a kind keeps, as its writer gives it and its reader reads it. */
export type ItemContent<K extends ThreadItemKind> = K extends ThreadItemKind ? Shapes[K]['Type'] : never

/** What each kind keeps, and what a field it doesn't name keeps beside. */
const codecs = Object.fromEntries(
  Object.entries(SHAPES).map(([kind, shape]) => [
    kind,
    Schema.StructWithRest(shape as Schema.Struct<Schema.Struct.Fields>, [Schema.Record(Schema.String, Schema.Unknown)]),
  ]),
) as unknown as { readonly [K in ThreadItemKind]: Schema.Codec<ItemContent<K>> }

/**
 * The record an item of a kind stands for, by the field of its content that
 * names it, kept beside it in `thread_items.subject_id` (migration 0110): what
 * finds the card of a task, a draft or a question finds it by that column, not
 * by every item's JSON. A task's card and an artifact stand for their task, a
 * draft's card for its draft, a question for its call. A kind not here stands
 * for nothing.
 */
const SUBJECTS = {
  task: 'taskId',
  artifact: 'taskId',
  issue_draft: 'draftId',
  review_draft: 'draftId',
  issue_changes: 'changesId',
  automation: 'automationId',
  question: 'attentionId',
} as const satisfies { readonly [K in ThreadItemKind]?: keyof ItemContent<K> }

/** The record an item stands for, as `SUBJECTS` names it; null for a kind that stands for none. */
export const subjectOf = <K extends ThreadItemKind>(kind: K, content: ItemContent<K>): string | null => {
  const key = (SUBJECTS as Readonly<Partial<Record<ThreadItemKind, string>>>)[kind]
  const subject =
    key === undefined || typeof content !== 'object' || content === null ? undefined : (content as Readonly<Record<string, unknown>>)[key]
  return typeof subject === 'string' && subject !== '' ? subject : null
}

/**
 * A step result's step, kept beside it in `thread_items.step` (migration 0112): what finds a step's latest report, or
 * a review's, finds it by that column, not by every report's JSON. Null for any other kind, and for a report that names
 * no step.
 */
export const stepOf = <K extends ThreadItemKind>(kind: K, content: ItemContent<K>): string | null => {
  const step = kind === 'step_result' ? (content as ItemContent<'step_result'>).step : undefined
  return typeof step === 'string' && step !== '' ? step : null
}

/**
 * The fields of a content read from the store that its schema read otherwise
 * than they were kept: each as it was read (absent where it didn't read at
 * all) and as it was kept. It rides on the content, and on what is spread
 * from it, so a field its writer leaves as it was read is written back as it
 * was kept (`storedOf`), and nothing is lost by a read and a write.
 */
const AS_KEPT = Symbol('asKept')

interface ReadOtherwise {
  readonly read: unknown
  readonly kept: unknown
}

type Carrying = { readonly [AS_KEPT]?: ReadonlyMap<string, ReadOtherwise> }

const isRecord = (value: unknown): value is Readonly<Record<string, unknown>> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

/** A content as it was read, with the fields it read otherwise than they were kept. */
const carrying = <A>(read: A, kept: unknown, json: string): A => {
  // As long as the text kept, whatever the order of its fields: nothing read otherwise. That holds because a schema
  // here only leaves out what doesn't read (a field, an entry), never adds a default or changes a value, so anything
  // read otherwise reads shorter. A schema that comes to add or change one must compare the fields here instead.
  if (!isRecord(read) || !isRecord(kept) || JSON.stringify(read).length === json.length) return read
  const otherwise = new Map<string, ReadOtherwise>()
  for (const [key, value] of Object.entries(kept))
    if (!(key in read) || canonicalJson(read[key]) !== canonicalJson(value)) otherwise.set(key, { read: read[key], kept: value })
  return otherwise.size === 0 ? read : Object.assign(read, { [AS_KEPT]: otherwise })
}

/** A field of a content read from the store as the store kept it, where its schema read it otherwise. */
export const asKept = <K extends ThreadItemKind, F extends string>(content: ItemContent<K>, field: F): unknown => {
  const otherwise = (content as Carrying)[AS_KEPT]?.get(field)
  return otherwise === undefined ? (content as Readonly<Record<string, unknown>>)[field] : otherwise.kept
}

/**
 * An item's content as the store keeps it: as its writer gave it, which its
 * kind's schema types, with each field read from the store that its writer
 * left as it was read written as it was kept (`AS_KEPT`). The schemas change
 * nothing as they encode but the order of a content's fields, which code
 * compares as text (a line not said twice in `workflow/changes/shipping.ts`, a merge line
 * not written again in `coordinator/mergeLine.ts`), so no encoding runs here yet: a kind
 * whose schema comes to change a field as it is written encodes here.
 */
export const storedOf = <K extends ThreadItemKind>(_kind: K, content: ItemContent<K>): string => {
  const otherwise = (content as Carrying)[AS_KEPT]
  if (otherwise === undefined) return JSON.stringify(content)
  const given = content as Readonly<Record<string, unknown>>
  const written: Record<string, unknown> = { ...given }
  for (const [key, { read, kept }] of otherwise) if (read === undefined ? !(key in given) : given[key] === read) written[key] = kept
  return JSON.stringify(written)
}

const parsed = (json: string): unknown => {
  try {
    return JSON.parse(json)
  } catch {
    return null
  }
}

/**
 * An item's content, read from the store through its kind's schema. A field
 * of another shape reads as absent, and a list without the entries that
 * don't read; each is written back as it was kept, unless its writer changes
 * it (`storedOf`). Any kind but a card reads as nothing where its JSON isn't
 * an object at all. A card written whole that doesn't read whole reads as it
 * was kept, for a writer to write back with what it changes, as cards were
 * before: the window reads cards whole itself, and leaves such a one out.
 */
export const contentOf = <K extends ThreadItemKind>(kind: K, json: string): ItemContent<K> | undefined => {
  const codec = codecs[kind] as Schema.Codec<ItemContent<K>>
  const kept = parsed(json)
  const read = Schema.decodeUnknownOption(codec)(kept)
  if (Option.isSome(read)) return carrying(read.value, kept, json)
  if (WHOLE.has(kind)) return isRecord(kept) ? (kept as ItemContent<K>) : undefined
  return Option.getOrUndefined(Schema.decodeUnknownOption(codec)({}))
}
