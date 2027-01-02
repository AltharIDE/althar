import { mkdir, readFile, stat, writeFile } from 'node:fs/promises'
import { basename, isAbsolute, join, relative, resolve, sep } from 'node:path'

import type { Evidence, ShownPicture } from '@althar/contracts'
import { cleanUp } from '@althar/provider-adapters'
import { Effect, Schema } from 'effect'
import { SqlClient } from 'effect/sql'
import { pictureType, pictureViewKey } from '@althar/contracts'

import { Artifacts } from './artifacts'
import { inside, keepPicture, type HandedPlace, type KeptPicture, PICTURE_KEPT, picturesOf } from './handed'
import { ToolRefused } from '../../kit/errors/toolErrors'

/*
 * What a lead shows of its work when it finishes a step: evidence that the
 * change does what it should, in whatever form fits the task (a screenshot,
 * a command and what it printed, a test run, a response, a log, a note), each
 * with a caption saying what it shows; and what it couldn't show, as
 * unverified. A screenshot is a picture file in the task's worktree, kept in
 * the artifact store as a picture an agent hands back is (handed.ts); the
 * file itself stays where it is, and needn't be committed.
 */

export const EVIDENCE_KINDS = ['screenshot', 'recording', 'command', 'test_run', 'response', 'log', 'note'] as const
type Kind = (typeof EVIDENCE_KINDS)[number]

/** Kinds shown as a picture. */
const PICTURED: ReadonlyArray<Kind> = ['screenshot', 'recording']

/** How much of a command's output, or a text, is kept: its end, cut at a line. */
export const EVIDENCE_TEXT_KEPT = 12_000
/** How many pieces of evidence a step keeps. */
export const EVIDENCE_MOST = 24

export const EvidenceGiven = Schema.Struct({
  kind: Schema.Literals(EVIDENCE_KINDS),
  caption: Schema.String,
  path: Schema.optional(Schema.String),
  computer_capture: Schema.optional(Schema.String),
  command: Schema.optional(Schema.String),
  exit_code: Schema.optional(Schema.Int),
  output: Schema.optional(Schema.String),
  text: Schema.optional(Schema.String),
  view: Schema.optional(Schema.String),
  option: Schema.optional(Schema.Boolean),
  before: Schema.optional(Schema.Boolean),
})
export type EvidenceGiven = typeof EvidenceGiven.Type

/** What a note's caption says where it says only that there was nothing to show: "Nothing to show", "No evidence to check". */
const NOTHING_TO_SHOW =
  /^(?:there (?:is|was|'s) )?(?:nothing|none|no evidence)\b[^.\n]{0,40}?\b(?:show|shown|check|checked|verify|verified|test|tested|evidence)\b/i

/**
 * A note that says only that there was nothing to show, as the lead's brief once asked for where nothing fits: blank, or
 * captioned "Nothing to show" over a line of why. It shows nothing, so it isn't kept, and a step with nothing else draws no
 * "What it checked". Every other note is kept, whatever its task changed.
 */
export const saysNothing = (given: EvidenceGiven) => {
  if (given.kind !== 'note') return false
  const caption = given.caption.trim()
  const text = (given.text ?? '').trim()
  return (caption === '' && text === '') || (NOTHING_TO_SHOW.test(caption) && text.length <= 280)
}

/** A piece of evidence as a step result keeps it. */
export interface KeptEvidence {
  readonly kind: Kind
  readonly caption: string
  readonly picture: KeptPicture | null
  /** The picture's path, from the worktree it's in, and that worktree: so it isn't counted as left uncommitted, or changed. */
  readonly path: string | null
  readonly worktree: string | null
  readonly command: string | null
  readonly exit: number | null
  readonly text: string | null
  /** Lines from the start of the text that weren't kept. */
  readonly dropped: number
  /** For a picture of the work as built: the view it shows, by the name its lead keeps for it. */
  readonly view?: string
  /** For a picture: an option the person chose between, or an exploration, kept out of Outputs and the pull request. */
  readonly option?: true
  /** For a picture: the before of the view it names. */
  readonly before?: true
}

/** A picture evidence names, found and read, before it is kept. */
interface FoundPicture {
  /** Its bytes; null for one too large to keep. */
  readonly bytes: Uint8Array | null
  readonly size: number
  readonly name: string
}

type FoundInWorktree = FoundPicture & { readonly worktree: string; readonly file: string }
type Found = FoundInWorktree | (FoundPicture & { readonly worktree: null; readonly file: null })

/** A text's end, up to EVIDENCE_TEXT_KEPT characters, from a line; and how many lines before it went. */
export const textKept = (whole: string): { readonly text: string; readonly dropped: number } => {
  if (whole.length <= EVIDENCE_TEXT_KEPT) return { text: whole, dropped: 0 }
  let from = whole.length - EVIDENCE_TEXT_KEPT
  const line = whole.indexOf('\n', from)
  if (line !== -1 && line + 1 < whole.length) from = line + 1
  return { text: whole.slice(from), dropped: whole.slice(0, from).split('\n').length - 1 }
}

const refuse = (message: string) => new ToolRefused({ message })

const PICTURE_NAME = /\.(png|jpe?g|gif|webp)$/i

/**
 * Reads the picture a piece of evidence names, from inside the task's worktrees (or the coordinator's copies), or refuses
 * it with what to do. A relative path is of whichever folder holds it, in order: a task of several repositories, or the
 * coordinator in any of its copies, names it as it sees it.
 */
const findPicture = (path: string, worktrees: ReadonlyArray<string>, where = 'the task’s worktree') =>
  Effect.gen(function* () {
    const [first] = worktrees
    if (first === undefined) return yield* refuse(`Althar keeps a screenshot only from ${where}, and this has none.`)
    const candidates = isAbsolute(path) ? [path] : worktrees.map((folder) => resolve(folder, path))
    const held = yield* Effect.promise(async () => {
      for (const one of candidates) if ((await stat(one).catch(() => null)) !== null) return one
      return candidates[0] ?? path
    })
    const real = yield* inside(held, worktrees)
    if (real === null) return yield* refuse(`Althar couldn’t find ${path} in ${where}. Save the picture there, and name it from there.`)
    if (!PICTURE_NAME.test(real))
      return yield* refuse(
        `${path} isn’t a picture Althar shows: a PNG, JPEG, GIF or WebP. A recording is kept as a GIF; otherwise describe it in a note.`,
      )
    const found = yield* Effect.promise(() => stat(real).catch(() => null))
    if (found === null || !found.isFile()) return yield* refuse(`${path} isn’t a file.`)
    const bytes = found.size > PICTURE_KEPT ? null : yield* Effect.promise(() => readFile(real).then((read) => new Uint8Array(read)))
    // Which worktree it's in, as the task names it, and where in it.
    let at = { worktree: first, file: real }
    for (const root of worktrees) {
      const realRoot = yield* inside(root, [root])
      if (realRoot !== null && real.startsWith(`${realRoot}${sep}`)) {
        // Where in it, the way git and the person write it: with `/`, on Windows too.
        at = { worktree: root, file: relative(realRoot, real).split(sep).join('/') }
        break
      }
    }
    return { bytes, size: found.size, name: basename(real), ...at } satisfies Found
  })

/**
 * Reads the evidence a lead gave, refusing what can't be kept with what to
 * do about it: a caption is needed, a screenshot names a picture in the
 * worktree, a command says what it ran. Pictures are read now and kept
 * later, once the step is taken.
 */
export const findComputerCapture = (threadId: string, capture: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const artifacts = yield* Artifacts
    const [picture] = yield* sql<{ sha256: string; size: number; mediaType: string }>`
      SELECT a.sha256, a.size, a.media_type FROM thread_items i
      JOIN artifact_links l ON l.subject_id = i.id AND l.project_id = i.project_id AND l.subject_type = 'thread_item'
      JOIN artifacts a ON a.id = l.artifact_id AND a.project_id = i.project_id AND a.kind = 'image'
      WHERE i.id = ${capture} AND i.thread_id = ${threadId}
        AND i.kind = 'pictures' AND json_extract(i.content, '$.source') = 'computer'
      LIMIT 1
    `.pipe(Effect.mapError(() => refuse('Althar could not find that computer screenshot.')))
    const bytes = picture === undefined || picture.size > PICTURE_KEPT ? null : yield* artifacts.read(picture.sha256)
    if (picture === undefined || bytes === null) return yield* refuse('That computer screenshot is unavailable in this task.')
    return {
      bytes,
      size: bytes.length,
      name: picture.mediaType === 'image/jpeg' ? 'computer.jpg' : 'computer.png',
      worktree: null,
      file: null,
    } satisfies Found
  })

export const readEvidence = <R = never>(
  given: ReadonlyArray<EvidenceGiven>,
  worktrees: ReadonlyArray<string>,
  findCapture?: (id: string) => Effect.Effect<Found, ToolRefused, R>,
) =>
  Effect.gen(function* () {
    if (given.length > EVIDENCE_MOST)
      return yield* refuse(`That's ${given.length} pieces of evidence; Althar keeps up to ${EVIDENCE_MOST}. Keep what shows the most.`)
    const read: Array<{ readonly given: EvidenceGiven; readonly found: Found | null }> = []
    for (const [index, piece] of given.entries()) {
      const which = `Evidence ${index + 1}`
      if (piece.caption.trim() === '') return yield* refuse(`${which} needs a caption: a line on what it shows.`)
      if (piece.computer_capture !== undefined) {
        if (piece.kind !== 'screenshot' || piece.path !== undefined || findCapture === undefined)
          return yield* refuse(`${which} must name either a worktree picture or one computer screenshot captured in this task.`)
        read.push({ given: piece, found: yield* findCapture(piece.computer_capture) })
        continue
      }
      if (PICTURED.includes(piece.kind)) {
        if (piece.path === undefined || piece.path.trim() === '')
          return yield* refuse(`${which} is a ${piece.kind}: give the picture’s path in the worktree, in \`path\`.`)
        read.push({ given: piece, found: yield* findPicture(piece.path.trim(), worktrees) })
        continue
      }
      // A run is what ran and how it went; a response or a log, what it said. A claim without them is a note, or unverified.
      if (
        (piece.kind === 'command' || piece.kind === 'test_run') &&
        (piece.command === undefined || piece.command.trim() === '' || piece.exit_code === undefined || piece.output === undefined)
      )
        return yield* refuse(
          `${which} is a ${piece.kind === 'command' ? 'command' : 'test run'}: give what you ran in \`command\`, its \`exit_code\`, and what it printed in \`output\` (the part that shows the result; empty if it printed nothing). What you didn't run belongs in \`unverified\`.`,
        )
      if ((piece.kind === 'response' || piece.kind === 'log') && (piece.text ?? piece.output ?? '').trim() === '')
        return yield* refuse(`${which} is a ${piece.kind}: give what it said, in \`text\`.`)
      read.push({ given: piece, found: null })
    }
    return read
  })

/*
 * Pictures a lead shows in the thread at any time, step or no step
 * (show_pictures): each from the task's worktree, with a caption, read as a
 * screenshot handed as evidence is, and kept in the artifact store the same
 * way, so they stay when the worktree goes. Only what can be shown is: a
 * picture too large, or one that isn't what its name says, is refused.
 */

/** How many pictures one show keeps. */
export const SHOWN_MOST = EVIDENCE_MOST

export const PictureGiven = Schema.Struct({ path: Schema.String, caption: Schema.String })
export type PictureGiven = typeof PictureGiven.Type

/** What a picture's name says it is, by its end. */
const NAMED_TYPE: ReadonlyArray<readonly [RegExp, string]> = [
  [/\.png$/i, 'image/png'],
  [/\.jpe?g$/i, 'image/jpeg'],
  [/\.gif$/i, 'image/gif'],
  [/\.webp$/i, 'image/webp'],
]

const megabytes = (bytes: number) => `${(bytes / (1024 * 1024)).toFixed(1)} MB`

/** Reads the pictures a lead shows, in order, refusing the whole show with why where one can't be shown. */
export const readShown = (given: ReadonlyArray<PictureGiven>, worktrees: ReadonlyArray<string>, where?: string) =>
  Effect.gen(function* () {
    if (given.length === 0) return yield* refuse('Name the pictures to show, each with its path in the worktree and a caption.')
    if (given.length > SHOWN_MOST)
      return yield* refuse(
        `That's ${given.length} pictures; Althar shows up to ${SHOWN_MOST} at once. Show what matters most, or show them in turns.`,
      )
    const read: Array<{ readonly caption: string; readonly found: FoundInWorktree & { readonly bytes: Uint8Array } }> = []
    for (const [index, piece] of given.entries()) {
      const which = `Picture ${index + 1}`
      if (piece.caption.trim() === '') return yield* refuse(`${which} needs a caption: a line on what it shows.`)
      if (piece.path.trim() === '') return yield* refuse(`${which} needs its path in the worktree, in \`path\`.`)
      const path = piece.path.trim()
      const found = yield* findPicture(path, worktrees, where)
      if (found.bytes === null)
        return yield* refuse(
          `${path} is ${megabytes(found.size)}; Althar shows pictures up to ${PICTURE_KEPT / (1024 * 1024)} MB. Take it smaller, or of only the part that matters.`,
        )
      const named = NAMED_TYPE.find(([pattern]) => pattern.test(found.name))?.[1]
      if (pictureType(found.bytes) !== named)
        return yield* refuse(
          `${path} isn’t the picture its name says: its contents aren’t a ${named?.slice('image/'.length).toUpperCase()}.`,
        )
      read.push({ caption: piece.caption.trim(), found: { ...found, bytes: found.bytes } })
    }
    return read
  })

/** A picture shown in the thread, as its item keeps it: by its place in the store, and where it was, so it needn't be committed. */
export interface KeptShown {
  readonly caption: string
  readonly picture: KeptPicture
  readonly path: string
  readonly worktree: string
}

/** Keeps the pictures read, in the artifact store, for the item that shows them. */
export const keepShown = (place: HandedPlace, read: Effect.Success<ReturnType<typeof readShown>>) =>
  Effect.forEach(read, ({ caption, found }) =>
    Effect.map(keepPicture(place, found.bytes, '', found.name), (picture): KeptShown => ({
      caption,
      picture,
      path: found.file,
      worktree: found.worktree,
    })),
  )

/** The pictures an item shows, as a screen shows them. */
export const shownOf = (value: unknown): ReadonlyArray<ShownPicture> =>
  (Array.isArray(value) ? value : []).flatMap((entry) => {
    const piece = recordIn(entry)
    const caption = stringOrNull(piece.caption)
    const [picture] = picturesOf(piece.picture === null || piece.picture === undefined ? [] : [piece.picture])
    return caption === null || picture === undefined ? [] : [{ caption, picture }]
  })

/** The files evidence names, by worktree: left out of what must be committed. */
export const evidenceFiles = (read: ReadonlyArray<{ readonly found: Found | null }>) =>
  read.flatMap((piece) => {
    const found = piece.found
    return found === null || found.worktree === null || found.file === null ? [] : [{ worktree: found.worktree, file: found.file }]
  })

/**
 * The pictures a task's lead handed as evidence, or showed in its thread, by
 * their paths in their worktrees, and whether Althar keeps a copy of each in
 * its artifact store: one too large, of a kind it doesn't keep, or that
 * couldn't be written has none.
 */
const handedPictures = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    // Each kind by its own index (thread_items_gallery_reports, thread_items_pictures): a card reads this as it is worked
    // out, and the two kinds together, which no index holds, read every item of the thread, thousands in a long one.
    const rows = yield* sql<{ path: string | null; worktree: string | null; artifactId: string | null }>`
      SELECT DISTINCT json_extract(e.value, '$.path') AS path, json_extract(e.value, '$.worktree') AS worktree,
        json_extract(e.value, '$.picture.artifactId') AS artifact_id
      FROM (
        SELECT i.content, '$.evidence' AS at FROM threads t JOIN thread_items i ON i.thread_id = t.id AND i.kind = 'step_result'
        WHERE t.task_id = ${taskId} AND t.kind = 'task'
        UNION ALL
        SELECT i.content, '$.pictures' FROM threads t JOIN thread_items i ON i.thread_id = t.id AND i.kind = 'pictures'
        WHERE t.task_id = ${taskId} AND t.kind = 'task'
      ) handed, json_each(handed.content, handed.at) e`
    return rows.flatMap((row) => (row.path === null ? [] : [{ path: row.path, worktree: row.worktree, kept: row.artifactId !== null }]))
  })

/** Whether a file, by its path in a worktree, is among `handed` from that worktree. */
const among = (handed: ReadonlyArray<{ readonly path: string; readonly worktree: string | null }>) => (worktree: string, file: string) =>
  handed.some((row) => row.path === file && (row.worktree === null || row.worktree === worktree))

/**
 * The pictures a task's lead handed as evidence, by their paths in their
 * worktrees: not committed, they are left out of what the task changed and
 * of what it left uncommitted.
 */
export const evidencePaths = (taskId: string) => Effect.map(handedPictures(taskId), among)

/**
 * Of those, the pictures Althar keeps its own copy of: a finished task's folder can go without them
 * (workflow/tasks/folderCleanup.ts). One with no copy is still only in its folder.
 */
export const keptEvidencePaths = (taskId: string) => Effect.map(handedPictures(taskId), (handed) => among(handed.filter((one) => one.kept)))

/** The views the pictures handed name, as `keepEvidence` keeps them: known before any is kept. */
export const viewsHanded = (read: ReadonlyArray<{ readonly given: EvidenceGiven; readonly found: Found | null }>) =>
  read.flatMap(({ given, found }) => {
    const caption = given.caption.trim()
    if (found === null || caption === '') return []
    const view = pictureViewKey({ caption, ...(given.view === undefined ? {} : { view: given.view }), before: given.before === true })
    return view === null ? [] : [view]
  })

/** Keeps evidence read: its pictures in the artifact store, for the item they belong to; its texts to their ends. */
export const keepEvidence = (place: HandedPlace, read: ReadonlyArray<{ readonly given: EvidenceGiven; readonly found: Found | null }>) =>
  Effect.forEach(read, ({ given, found }) =>
    Effect.gen(function* () {
      const said = given.output ?? given.text
      const kept = said === undefined || said.trim() === '' ? null : textKept(said)
      const picture =
        found === null
          ? null
          : found.bytes === null
            ? ({
                artifactId: null,
                sha256: null,
                mediaType: '',
                bytes: found.size,
                width: null,
                height: null,
                name: found.name,
                why: 'too_large',
              } satisfies KeptPicture)
            : yield* keepPicture(place, found.bytes, '', found.name)
      return {
        kind: given.kind,
        caption: given.caption.trim(),
        picture,
        path: found?.file ?? null,
        worktree: found?.worktree ?? null,
        command: given.command?.trim() || null,
        exit: given.exit_code ?? null,
        text: kept?.text ?? null,
        dropped: kept?.dropped ?? 0,
        ...(found !== null && given.view?.trim() ? { view: given.view.trim() } : {}),
        ...(found !== null && given.option === true ? { option: true as const } : {}),
        ...(found !== null && given.before === true ? { before: true as const } : {}),
      } satisfies KeptEvidence
    }),
  )

/** What couldn't be shown, as the lead said it: each line once, none empty. */
export const unverifiedOf = (given: ReadonlyArray<string>) => [...new Set(given.map((line) => line.trim()).filter((line) => line !== ''))]

/* ---- As the contract has it ---- */

const recordIn = (value: unknown): Readonly<Record<string, unknown>> =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Readonly<Record<string, unknown>>) : {}
const stringOrNull = (value: unknown): string | null => (typeof value === 'string' && value !== '' ? value : null)

/** The evidence a step result keeps, as a screen shows it. */
export const evidenceOf = (value: unknown): ReadonlyArray<Evidence> =>
  (Array.isArray(value) ? value : []).flatMap((entry) => {
    const piece = recordIn(entry)
    const kind = EVIDENCE_KINDS.find((known) => known === piece.kind)
    const caption = stringOrNull(piece.caption)
    if (kind === undefined || caption === null) return []
    const [picture] = picturesOf(piece.picture === null || piece.picture === undefined ? [] : [piece.picture])
    return [
      {
        kind,
        caption,
        picture: picture ?? null,
        command: stringOrNull(piece.command),
        exit: typeof piece.exit === 'number' ? piece.exit : null,
        text: stringOrNull(piece.text),
        dropped: typeof piece.dropped === 'number' ? piece.dropped : 0,
        ...(stringOrNull(piece.view) === null ? {} : { view: stringOrNull(piece.view) ?? '' }),
        ...(piece.option === true ? { option: true } : {}),
        ...(piece.before === true ? { before: true } : {}),
      },
    ]
  })

/** The views from earlier a step result says still hold; nothing where it named none. */
export const keptViewsIn = (value: unknown): { readonly keptViews?: ReadonlyArray<string> } => {
  const views = Array.isArray(value)
    ? [...new Set(value.flatMap((view) => (typeof view === 'string' && view.trim() !== '' ? [view.trim()] : [])))]
    : []
  return views.length === 0 ? {} : { keptViews: views }
}

/** What a step result says couldn't be shown; null where it didn't say, so what an earlier step said stands. */
export const unverifiedIn = (value: unknown): ReadonlyArray<string> | null =>
  Array.isArray(value) ? value.flatMap((line) => (typeof line === 'string' && line !== '' ? [line] : [])) : null

/** What a step result says the task built, as it stood then; null where it didn't say, as a round that changed nothing needn't. */
export const builtIn = (value: unknown): string | null => (typeof value === 'string' && value.trim() !== '' ? value.trim() : null)

/** The descriptions a step result gave its pull requests, by the slug of the repository each is for; nothing where it gave none. */
export const descriptionsIn = (value: unknown): { readonly descriptions?: Readonly<Record<string, string>> } => {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return {}
  const given = Object.entries(value).filter((entry): entry is [string, string] => typeof entry[1] === 'string' && entry[1].trim() !== '')
  return given.length === 0 ? {} : { descriptions: Object.fromEntries(given) }
}

/** What the lead is told when it finishes without saying what the task built; or, settling, when its round changed the work. */
export const builtAsk = (changed: boolean) =>
  `${changed ? 'Settling changed the work, so say again' : 'Say'} what the task has built, as it stands now, in \`built\`: what it does for the person now, the main changes and where they are, anything left open or decided along the way, and what they should do next. A few lines or a short list, about where it ended, not how it got there. Then call finish_step again.`

/**
 * A task's finished view, from its lead's steps: what it last said the task
 * built, which a step that changed the work says again (finish_step refuses
 * it otherwise), so it is never older than the work; what it showed across
 * its steps, in order; and what it last said it couldn't show: a step that
 * says nothing of it leaves the last list standing, and one that says none
 * clears it.
 */
export const taskShown = (threadId: string, since: string | null = null) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    // Since a time, where only what came after counts: a task's next pull request is described from its own work (ADR-034).
    const rows = yield* sql<{ content: string }>`
      SELECT content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'step_result'
        AND step IN ('implement', 'settle') AND (${since} IS NULL OR created_at > ${since})
      ORDER BY sequence`
    const reported = rows.map((row) => recordIn(JSON.parse(row.content)))
    return {
      built: reported.map((report) => builtIn(report.built)).findLast((said) => said !== null) ?? null,
      evidence: reported.flatMap((report) => evidenceOf(report.evidence)),
      unverified: reported.map((report) => unverifiedIn(report.unverified)).findLast((list) => list !== null) ?? [],
    }
  })

const KIND_WORDS: Readonly<Record<Kind, string>> = {
  screenshot: 'screenshot',
  recording: 'recording',
  command: 'command',
  test_run: 'test run',
  response: 'response',
  log: 'log',
  note: 'note',
}

/** A file name from what a lead called a picture: its last part, in letters a file name takes. */
const fileName = (name: string) => basename(name).replace(/[^\w.-]+/g, '-') || 'picture'

/**
 * The lead's evidence for its reviewer, who reads a copy of the work where a
 * screenshot the lead left uncommitted, or kept out by git, isn't: each
 * picture from the store, and each output whole as it was kept, written to
 * `folder` (made again each time), and in words, with where each is.
 */
/** What of an output a brief says itself: its last lines, as many as fit. */
const clipped = (whole: string, most = 4_000) =>
  (whole.length <= most ? whole : `…${whole.slice(whole.length - most)}`).replaceAll('```', "'''")

export const evidenceForReview = (
  taskThreadId: string,
  folder: string,
  /** Where the reviewer may run on the task's worker, which can't open what is written here: each output said in the brief. */
  away = false,
) =>
  Effect.gen(function* () {
    const artifacts = yield* Artifacts
    const { evidence, unverified } = yield* taskShown(taskThreadId)
    // What an earlier review was given goes as best it can: what this one is given is written over it, and its words say what is.
    yield* cleanUp(folder, 'the evidence an earlier review was given')
    if (evidence.length > 0) yield* Effect.promise(() => mkdir(folder, { recursive: true }))
    const lines: Array<string> = []
    for (const [index, piece] of evidence.entries()) {
      const n = index + 1
      const ran = piece.command === null ? '' : ` (\`${piece.command}\`${piece.exit === null ? '' : `, exit ${piece.exit}`})`
      let at = ''
      const digest = piece.picture?.digest ?? null
      const bytes = digest === null ? null : yield* artifacts.read(digest)
      if (bytes !== null) {
        const path = join(folder, `${n}-${fileName(piece.picture?.name ?? 'screenshot.png')}`)
        yield* Effect.promise(() => writeFile(path, bytes))
        at = away ? `: ${path}, on the workspace (where you run on the task's worker, you can't open it)` : `: ${path}`
      } else if (piece.text !== null) {
        const path = join(folder, `${n}-${piece.kind}.txt`)
        const whole = [
          ...(piece.command === null ? [] : [`$ ${piece.command}`]),
          ...(piece.dropped === 0 ? [] : [`(${piece.dropped} earlier lines weren't kept)`]),
          piece.text,
          ...(piece.exit === null ? [] : [`(exit ${piece.exit})`]),
        ].join('\n')
        yield* Effect.promise(() => writeFile(path, whole))
        at = away ? `:\n\n\`\`\`\n${clipped(whole)}\n\`\`\`\n` : `: ${path}`
      } else if (piece.picture !== null) at = ' (not kept)'
      lines.push(`- ${KIND_WORDS[piece.kind]}: ${piece.caption}${ran}${at}`)
    }
    return [
      lines.length === 0
        ? 'The lead handed no evidence.'
        : `The lead's evidence, each picture and output where you can read it:\n${lines.join('\n')}`,
      unverified.length === 0
        ? "It lists nothing it couldn't show."
        : `What it says it couldn't show:\n${unverified.map((line) => `- ${line}`).join('\n')}`,
    ].join('\n\n')
  })
