import { Dialog } from 'radix-ui'
import { type KeyboardEvent, type ReactNode, useEffect, useMemo, useRef, useState } from 'react'

import { type Words, words } from '@althar/words'

import { Icon } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import { halfWritten, useHalfWritten } from '../../lib/dom/halfWritten'
import { formatOf, isShownFormat, isWrittenFormat } from '../../lib/files/formats'
import { Path } from '../../primitives/Path/Path'
import { ActionButton } from '../../primitives/ActionButton/ActionButton'
import { Button } from '../../primitives/Button/Button'
import { Delta } from '../../primitives/FileChanges/FileChanges'
import { Problem } from '../../primitives/Problem/Problem'
import { Segmented } from '../../primitives/Segmented/Segmented'
import { Spinner } from '../../primitives/Spinner/Spinner'
import { Diff, type DiffLine, type DiffNote, type DiffPick } from '../../thread/Diff/Diff'
import {
  folderOfPath,
  hasMarks,
  isMarkdownPath,
  markChanges,
  type MarkedMarkdown,
  nextWay,
  type PageWay,
  unmarked,
} from '../../thread/Markdown/changes'
import { Markdown } from '../../thread/Markdown/Markdown'
import { FindingNote, heavyWeight, type NotedFinding } from '../../thread/Reviewer/FindingNote'
import type { FindingWeight } from '../../thread/Reviewer/Reviewer'
import {
  type CommentedLines,
  LineCommentBox,
  LineCommentNote,
  type LineCommentsText,
  lineCommentsText,
  pickedAgain,
  pickedLines,
  type ViewedComment,
  writtenNote,
} from '../LineComments/LineComments'
import { ChangeRange, type ChangeRangeProps, SINCE_BASE } from './ChangeRange'
import s from './ChangeView.module.css'

/*
 * What a task changed, file by file, over the whole window: the files on the
 * left, with how each changed and how much, and the one you're on as a diff
 * beside them. What isn't committed yet says so, since only commits are
 * pushed. Escape closes it; j and k, or the arrows, go through the files.
 *
 * A markdown file opens as a page with what the change added tinted and what
 * it took out drawn where it was (Changes); Rendered is the page as it is now,
 * with nothing marked, and Source is its diff, as any file's. M goes through
 * them. A finding's line is in the source, so the file a finding is
 * jumped to opens there.
 *
 * A file the host shows itself (a picture, a PDF, a workbook) is shown as it was
 * and as it is, in place of a line that says it isn't text; one kept as text too,
 * a drawing, a table or a notebook, has its diff beside that.
 *
 * With a review's findings, each is a note under the line it is about, and
 * the files they name come first, worst finding first, each saying how many
 * it has; one the change left alone is listed too, as is what isn't about a
 * file at all. [ and ] go from finding to finding, worst first.
 *
 * Where the person can comment (DEV-175), a line's number picks it, Shift
 * with it a range, and a box under the lines takes what they say. Those
 * waiting to go are notes under their lines, numbered as the composer's
 * chips are, until Send takes them to the lead in one message; sent ones
 * stay there, stepping back once a commit addresses them.
 *
 * The line that says how much it holds says what from: the base, the whole
 * change, unless the person picks since they looked or since a round
 * (ChangeRange). Then the list holds only what changed since, with a row for
 * how many more changed only before that opens the whole change. A comment
 * made there is on lines of the file as it is now, as on the whole change;
 * lines only taken out aren't picked, as their numbers are of the file then,
 * not the base, and one made on the whole change sits above the file.
 */

/** A comment the person wrote on lines of a file, to gather. */
export interface NewComment extends CommentedLines {
  readonly path: string
  readonly note: string
}

/** How a file changed. */
export type ChangedFileStatus = 'added' | 'modified' | 'deleted' | 'renamed'

export interface ViewedFile {
  path: string
  /** Where it was, for a file that moved. */
  from?: string | null
  status: ChangedFileStatus
  add: number
  del: number
  binary?: boolean
  /** Some of its change isn't committed yet. */
  uncommitted?: boolean
  /** Made by a tool, not written: a lockfile, a snapshot, a build's output. It goes last, its diff folded until asked for. */
  generated?: boolean
  /** Left as it was by the change: listed because a finding names it. */
  untouched?: boolean
}

/** What the diff is measured from, and the choice of it (ChangeRange), where there is one. */
export interface ChangeViewRange extends Omit<ChangeRangeProps, 'text'> {
  /** When what it is measured from was: `Tuesday 14:02`; none for the base. */
  when?: string | null
  /** How many files of the whole change changed only before it: not in the list. */
  earlier?: number
  /** Its files are being read. */
  reading?: boolean
  /** Why the point last picked couldn't be read, where it couldn't: the diff went back to what it was. */
  failed?: string | null
}

/** A review's finding, where it is in the change now. */
export interface ViewedFinding extends NotedFinding {
  /** The file it is about, as the list names it; null for one about no file of the change. */
  path: string | null
  /** The line of that file it is about now; null where it names the file alone. */
  line: number | null
}

/** The file you're on: its diff while it's read, once it's read, or why it couldn't be. */
export type FileView =
  | { state: 'loading' }
  | { state: 'failed'; message?: string }
  | {
      state: 'ready'
      lines: readonly DiffLine[]
      truncated?: boolean
      /** The lines are the whole file, every one of it and the unchanged ones too, as a page needs; one read in hunks, or cut short, is not. */
      whole?: boolean
    }

/** The view's words, with the slots a consumer fills. */
export type ChangeViewText = Words['kit']['outputs']['changeView'] & {
  comments: Partial<LineCommentsText>
  /** The key between a markdown file's ways to show. */
  showKey: string
}

export const changeViewText: ChangeViewText = { ...words.kit.outputs.changeView, comments: {}, showKey: 'm' }

/** What the host gives a markdown file's images and links: the files it names beside it, by their paths as the list names them. */
export interface ChangeViewMarkdown {
  /** Draws an image the file names. Without it, an image's words stand in. */
  image?: (image: { readonly path: string; readonly alt: string; readonly title?: string }) => ReactNode
  /** Opens a file the file links to that the change doesn't hold (one it does is picked here). Without it, a link is only its words. */
  open?: (path: string) => void
}

export interface ChangeViewProps {
  /** The task's branch, and the branch it goes into. */
  branch: string
  base?: string
  files: readonly ViewedFile[]
  /** The file you're on; with none, the first. */
  selected: string | null
  onSelect: (path: string) => void
  /** The selected file's diff. */
  view: FileView
  onRetry?: () => void
  onClose: () => void
  /** A review's findings, each under its line. */
  findings?: readonly ViewedFinding[]
  /** The finding you're on: its file is the one selected, unless it is about none. */
  finding?: string | null
  /** Goes to a finding: [ and ], or a note picked. */
  onFinding?: (id: string) => void
  /** The person's comments on its lines (DEV-175): those waiting to go, those sent, and those addressed since. */
  comments?: readonly ViewedComment[]
  /** The comment opened from the thread: its file is the one selected. */
  comment?: string | null
  /** Takes a comment written on lines picked. Without it, lines can't be picked. */
  onComment?: (comment: NewComment) => void
  /** Next number in the thread’s composer, which can also have page or canvas comments. */
  nextCommentNumber?: number
  /** Changes what one waiting to go says. */
  onEditComment?: (id: string, note: string) => void
  /** Takes one waiting to go off. */
  onRemoveComment?: (id: string) => void
  /** Sends those waiting to go to the lead, in one message. */
  onSendComments?: () => void
  /** They are on their way. */
  sendingComments?: boolean
  /** What else opens it, beside Close: an editor, at the file. */
  actions?: ReactNode
  /** What it is measured from, and the choice of it; without it, the base, with no choice. */
  range?: ChangeViewRange
  /** What a markdown file's images and links need of the host. */
  markdown?: ChangeViewMarkdown
  /** Draws a file of a kind the host shows itself, as it was and as it is; null for one it doesn't. Without it, a binary file is only named. */
  viewer?: (file: ViewedFile) => ReactNode
  /**
   * space: the system draws its lights over the window's top row, as on
   * macOS, so the view stays below that row; none: it may reach the top.
   */
  lights?: 'space' | 'none'
  /** What is being written on its lines is kept under this name while it is closed, its own among every view's. */
  memory?: string
  text?: Partial<ChangeViewText>
}

/** Lines added and removed, each only when there are some: a moved or binary file shows none. */
const counts = (add: number, del: number) => ({ ...(add > 0 ? { add } : {}), ...(del > 0 ? { del } : {}) })

const WEIGHTS: readonly FindingWeight[] = ['blocking', 'major', 'minor', 'nit']

/** Worst first; within a weight, as the reviewer gave them. */
export const worstFirst = <T extends { readonly weight: FindingWeight }>(findings: readonly T[]): T[] =>
  findings.toSorted((a, b) => WEIGHTS.indexOf(a.weight) - WEIGHTS.indexOf(b.weight))

/** A task's change over the whole window. A modal dialog: mount it to open it. */
export function ChangeView({
  branch,
  base,
  files: given,
  selected,
  onSelect,
  view,
  onRetry,
  onClose,
  findings: raised = [],
  finding = null,
  onFinding,
  comments = [],
  comment = null,
  onComment,
  nextCommentNumber,
  onEditComment,
  onRemoveComment,
  onSendComments,
  sendingComments = false,
  actions,
  range,
  markdown,
  viewer,
  lights = 'none',
  memory,
  text,
}: ChangeViewProps) {
  const t = { ...changeViewText, ...text }
  // Measured from a point other than the base: only what changed since is listed.
  const since = range !== undefined && range.value !== SINCE_BASE
  const choosing = range !== undefined && (range.seen != null || (range.rounds?.length ?? 0) > 0)
  const reading = since && range.reading === true
  const waiting = comments.filter((one) => one.state === 'draft')
  const findings = worstFirst(raised)
  const loose = findings.filter((one) => one.path === null)
  // The files the findings name first, worst finding first; then what was written, then what a tool made: the eye starts on the work.
  const named = [...new Set(findings.flatMap((one) => (one.path === null ? [] : [one.path])))].flatMap((path) =>
    given.filter((file) => file.path === path),
  )
  const rest = given.filter((file) => !named.includes(file))
  const written = rest.filter((file) => file.generated !== true)
  const made = rest.filter((file) => file.generated === true)
  const files = [...named, ...written, ...made]
  const madeFrom = named.length + written.length
  const detached = waiting.filter((one) => !files.some((file) => file.path === one.path)).map((one) => ({ ...one, line: null }))
  const detachedNotes = <EarlierLineNotes comments={detached} current={comment} text={t.comments} onRemove={onRemoveComment} showPath />
  const current = files.find((file) => file.path === selected) ?? files[0]
  const on = findings.find((one) => one.id === finding)
  // How each markdown file is shown, where the person chose: a page, a page with its change marked, or its diff.
  // What is being written on each file's lines, so going to another file and back finds it, and closing it too.
  const [writings] = useState(() => halfWritten<FileWritings>(memory) ?? fileWritings())
  useHalfWritten(memory, writings)
  const [chosen, setChosen] = useState<ReadonlyMap<string, PageWay>>(new Map())
  // On what isn't about a file: where the finding you're on is about none, until a file is picked.
  const [apart, setApart] = useState(on !== undefined && on.path === null)
  const [goneTo, setGoneTo] = useState(finding)
  if (goneTo !== finding) {
    setGoneTo(finding)
    if (on !== undefined) setApart(on.path === null)
    // A finding's note sits under a line of the file's source: going to one opens it there, whatever way the file was shown.
    if (on?.path != null) setChosen((now) => new Map(now).set(on.path ?? '', 'source'))
  }
  // With no file to be on, what isn't about one is all there is to show.
  const showingLoose = loose.length > 0 && (apart || current === undefined)
  const notes: readonly DiffNote[] = findings
    .filter((one) => one.path !== null && one.path === current?.path)
    .map((one) => ({
      key: one.id,
      line: one.line ?? 1,
      node: <FindingNote finding={one} current={one.id === finding} {...(onFinding === undefined ? {} : { onPick: onFinding })} />,
    }))
  const open = findings.filter((one) => one.state === 'open').length
  const fixed = findings.filter((one) => one.state === 'fixed').length
  const add = files.reduce((sum, file) => sum + file.add, 0)
  const del = files.reduce((sum, file) => sum + file.del, 0)
  // A markdown file as a page, unless asked for as its diff (or a finding's note is in it, which sits under a diff's line).
  const markdownFile = current !== undefined && isMarkdownPath(current.path) && current.binary !== true && current.generated !== true
  const marked =
    markdownFile && view.state === 'ready' && view.whole === true && view.truncated !== true && view.lines.length > 0
      ? markChanges(view.lines)
      : null
  // A drawing, a table or a notebook, as the host shows it: a file that is text, so its diff is a press away.
  const shownFile =
    current !== undefined && isWrittenFormat(current.path) && current.binary !== true && current.untouched !== true
      ? (viewer?.(current) ?? null)
      : null
  const looks = shownFile !== null
  // Its change marked, where it has one to mark: a file that is new is only a page, and one that is gone only what it took out.
  const ways: readonly PageWay[] =
    looks || !hasMarks(marked)
      ? ['rendered', 'source']
      : current?.status === 'deleted'
        ? ['changes', 'source']
        : ['rendered', 'changes', 'source']
  const commentedPath = comments.find((one) => one.id === comment)?.path
  const [openedComment, setOpenedComment] = useState(comment)
  if (openedComment !== comment) {
    setOpenedComment(comment)
    if (commentedPath !== undefined) setChosen((now) => new Map(now).set(commentedPath, 'source'))
  }
  const wanted =
    current === undefined
      ? undefined
      : (chosen.get(current.path) ??
        (current.path === commentedPath || notes.some((note) => note.key === finding) || (looks && formatOf(current.path) === 'table')
          ? // What changed in a table is in its lines: its diff says which, the table doesn't.
            'source'
          : 'changes'))
  const way = wanted === undefined ? undefined : ways.includes(wanted) ? wanted : ways[0]
  const page = marked === null || way === 'source' ? null : way === 'changes' ? marked : unmarked(marked)
  const show = (next: PageWay) => {
    if (current !== undefined) setChosen(new Map(chosen).set(current.path, next))
  }
  const code = useRef<HTMLDivElement>(null)
  const dialog = useRef<HTMLDivElement>(null)
  // A new file starts at its top.
  useEffect(() => {
    if (code.current !== null) code.current.scrollTop = 0
  }, [current?.path])

  const step = (by: number) => {
    if (current === undefined) return
    const next = files[files.indexOf(current) + by]
    if (next !== undefined) pick(next.path)
  }
  const pick = (path: string) => {
    setApart(false)
    onSelect(path)
  }
  // From finding to finding, worst first: to its file, or to what isn't about one.
  const goFinding = (by: number) => {
    const at = findings.findIndex((one) => one.id === finding)
    const next = findings[at === -1 ? (by > 0 ? 0 : findings.length - 1) : at + by]
    if (next === undefined) return
    onFinding?.(next.id)
    if (next.path === null) setApart(true)
    else {
      setApart(false)
      if (next.path !== current?.path) onSelect(next.path)
    }
  }
  const keys = (event: KeyboardEvent) => {
    const target = event.target as HTMLElement
    // Keys a menu opened from it handled, bubbling here through its portal, aren't the view's.
    if (event.defaultPrevented || !(dialog.current?.contains(target) ?? false)) return
    if (
      event.metaKey ||
      event.ctrlKey ||
      event.altKey ||
      target.isContentEditable ||
      target.tagName === 'INPUT' ||
      target.tagName === 'TEXTAREA'
    )
      return
    if (event.key === 'j' || event.key === 'ArrowDown') step(1)
    else if (event.key === 'k' || event.key === 'ArrowUp') step(-1)
    else if (event.key === ']' && findings.length > 0) goFinding(1)
    else if (event.key === '[' && findings.length > 0) goFinding(-1)
    else if (event.key === t.showKey && (marked !== null || looks) && way !== undefined) show(nextWay(ways, way))
    else return
    event.preventDefault()
  }

  return (
    <Dialog.Root
      open
      onOpenChange={(open) => {
        if (!open) onClose()
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay className={s.overlay} />
        <Dialog.Content
          ref={dialog}
          className={cx('ch-root', s.dialog, lights === 'space' && s.underLights)}
          aria-describedby={undefined}
          onKeyDown={keys}
          // Escape in a comment's box leaves the box, not the view.
          onEscapeKeyDown={(event) => {
            if (event.target instanceof Element && event.target.closest('[data-own-escape]') !== null) event.preventDefault()
          }}
          // The view itself takes focus, where j and k work, rather than its close button.
          onOpenAutoFocus={(event) => {
            event.preventDefault()
            dialog.current?.focus()
          }}
        >
          <header className={s.head}>
            <Dialog.Title className={s.title}>{t.title}</Dialog.Title>
            <span className={s.branch}>{base ? t.into(branch, base) : branch}</span>
            <span className={s.sum}>
              {since ? (
                !reading && t.measured(add + del, files.filter((file) => file.untouched !== true).length)
              ) : (
                <>
                  {t.files(files.filter((file) => file.untouched !== true).length)}
                  <Delta {...counts(add, del)} />
                </>
              )}
              {range !== undefined && choosing && (
                <span className={s.range}>
                  <ChangeRange {...range} />
                  {since && range.when != null && <span>{`, ${range.when}`}</span>}
                </span>
              )}
            </span>
            {range !== undefined && !choosing && range.missing != null && <span className={s.why}>{range.missing}</span>}
            {range?.failed != null && (
              <span className={s.why} role="status">
                {range.failed}
              </span>
            )}
            {findings.length > 0 && <span className={s.sum}>{t.findingsSum(open, fixed, findings.length - open - fixed)}</span>}
            {(actions !== undefined || (waiting.length > 0 && onSendComments !== undefined)) && (
              <span className={s.actions}>
                {waiting.length > 0 && onSendComments !== undefined && (
                  <Button variant="signal" size="small" busy={sendingComments} onClick={onSendComments}>
                    {t.send(waiting.length)}
                  </Button>
                )}
                {actions}
              </span>
            )}
            <Dialog.Close asChild>
              <ActionButton
                icon="close"
                kbd={t.closeKey}
                className={cx(s.close, (actions !== undefined || (waiting.length > 0 && onSendComments !== undefined)) && s.closeAfter)}
              >
                {t.close}
              </ActionButton>
            </Dialog.Close>
          </header>
          {reading ? (
            <p className={cx(s.quiet, s.empty)}>
              <Spinner size="small" />
              {t.reading}
            </p>
          ) : current === undefined && loose.length === 0 ? (
            detached.length > 0 ? (
              detachedNotes
            ) : (
              <div className={s.empty}>
                <p>{since ? t.emptySince : t.empty}</p>
                {since && (range.earlier ?? 0) > 0 && (
                  <Button size="small" variant="quiet" onClick={() => range.onChange(SINCE_BASE)}>
                    {t.earlier(range.earlier ?? 0)}
                  </Button>
                )}
              </div>
            )
          ) : (
            <div className={s.body}>
              <nav className={s.files} aria-label={t.list}>
                <ul>
                  {loose.length > 0 && (
                    <li>
                      <button
                        type="button"
                        className={cx(s.file, showingLoose && s.on)}
                        aria-current={showingLoose ? 'true' : undefined}
                        onClick={() => setApart(true)}
                      >
                        <span className={s.path}>{t.loose}</span>
                        <FindingMark here={loose} t={t} />
                      </button>
                    </li>
                  )}
                  {files.map((file, index) => {
                    const on = !showingLoose && file.path === current?.path
                    const status = file.untouched === true ? t.untouched : file.status === 'modified' ? null : t.status[file.status]
                    const here = findings.filter((one) => one.path === file.path)
                    const said = comments.filter((one) => one.path === file.path && one.state !== 'addressed').length
                    return (
                      <li key={file.path}>
                        {index === madeFrom && madeFrom > 0 && <p className={s.group}>{t.generatedList}</p>}
                        <button
                          type="button"
                          className={cx(s.file, on && s.on, file.generated === true && s.made)}
                          aria-current={on ? 'true' : undefined}
                          onClick={() => pick(file.path)}
                        >
                          <Path path={file.path} className={s.path} dirClassName={s.dir} />
                          <Delta {...counts(file.add, file.del)} className={s.delta} />
                          {(status !== null || file.uncommitted) && (
                            <span className={s.meta}>
                              {t.meta([status, file.uncommitted ? t.uncommitted : null].filter((part) => part !== null))}
                            </span>
                          )}
                          {here.length > 0 && <FindingMark here={here} t={t} />}
                          {said > 0 && <span className={s.mark}>{t.commentCount(said)}</span>}
                        </button>
                      </li>
                    )
                  })}
                </ul>
                {/* What the whole change has besides: one press opens it. */}
                {since && (range.earlier ?? 0) > 0 && (
                  <button type="button" className={s.earlier} onClick={() => range.onChange(SINCE_BASE)}>
                    {t.earlier(range.earlier ?? 0)}
                  </button>
                )}
              </nav>
              {showingLoose || current === undefined ? (
                <section className={s.code} ref={code} aria-label={t.loose}>
                  <div className={s.fileHead}>
                    <span className={s.filePath}>{t.loose}</span>
                  </div>
                  {detachedNotes}
                  <div className={s.apart}>
                    {loose.map((one) => (
                      <FindingNote
                        key={one.id}
                        finding={one}
                        current={one.id === finding}
                        {...(onFinding === undefined ? {} : { onPick: onFinding })}
                      />
                    ))}
                  </div>
                </section>
              ) : (
                <section className={s.code} ref={code} aria-label={current.path}>
                  <div className={s.fileHead}>
                    <span className={s.filePath}>{current.path}</span>
                    {current.from && <span className={s.from}>{t.movedFrom(current.from)}</span>}
                    {(marked !== null || looks) && (
                      <Segmented<PageWay>
                        label={t.show}
                        value={way ?? 'rendered'}
                        onChange={show}
                        className={s.ways}
                        options={ways.map((one) => ({
                          value: one,
                          label: t[one],
                          tooltip: {
                            label:
                              one === 'rendered' ? (looks ? t.shownTip : t.renderedTip) : one === 'changes' ? t.changesTip : t.sourceTip,
                            kbd: t.showKey,
                          },
                        }))}
                      />
                    )}
                  </div>
                  {detachedNotes}
                  {current.uncommitted && <p className={s.note}>{t.uncommittedNote}</p>}
                  <FileBody
                    key={current.path}
                    since={since}
                    writing={writings.of(current.path)}
                    file={current}
                    view={view}
                    notes={notes}
                    comments={comments.filter((one) => one.path === current.path)}
                    comment={comment}
                    next={nextCommentNumber ?? waiting.length + 1}
                    page={page}
                    shown={
                      looks && way !== 'source'
                        ? shownFile
                        : current.binary === true || isShownFormat(current.path)
                          ? (viewer?.(current) ?? null)
                          : null
                    }
                    {...(markdown === undefined ? {} : { markdown })}
                    onOpen={pick}
                    has={(path) => files.some((file) => file.path === path && file.untouched !== true)}
                    t={t}
                    {...(onRetry === undefined ? {} : { onRetry })}
                    {...(onComment === undefined ? {} : { onComment })}
                    {...(onEditComment === undefined ? {} : { onEditComment })}
                    {...(onRemoveComment === undefined ? {} : { onRemoveComment })}
                  />
                </section>
              )}
            </div>
          )}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  )
}

/** Under a file's name in the list: how many findings it has, warm while a heavy one is open, ticked once all are settled. */
function FindingMark({ here, t }: { here: readonly ViewedFinding[]; t: ChangeViewText }) {
  const open = here.filter((one) => one.state === 'open')
  return (
    <span className={open.some((one) => heavyWeight(one.weight)) ? s.markHeavy : s.mark}>
      {t.findingCount(here.length)}
      {open.length === 0 && <Icon name="check" size={11} />}
    </span>
  )
}

/** The lines of a file not read yet: the same each time it is drawn. */
const NO_LINES: readonly DiffLine[] = []
/** The lines picked to comment on, in the lines they were picked in. */
interface Picking {
  readonly lines: readonly DiffLine[]
  readonly anchor: number
  readonly focus: number
}

/** What is being written on a file's lines, kept while another file is on show. */
const fileWriting = () => {
  const written = writtenNote()
  let picking: Picking | null = null
  let editing: string | null = null
  return {
    written,
    hold: (now: { readonly picking: Picking | null; readonly editing: string | null }) => {
      picking = now.picking
      editing = now.editing
    },
    /** The box as it was left, where something is written in it. */
    left: () => ({
      picking: (written.read(NEW)?.note.trim() ?? '') === '' ? null : picking,
      editing: editing === null || written.read(editing) === undefined ? null : editing,
    }),
  }
}
type FileWriting = ReturnType<typeof fileWriting>

/** Each file's, by its path. */
const fileWritings = () => {
  const files = new Map<string, FileWriting>()
  return {
    of: (path: string): FileWriting => {
      const has = files.get(path) ?? fileWriting()
      files.set(path, has)
      return has
    },
  }
}

type FileWritings = ReturnType<typeof fileWritings>

/** A comment not gathered yet, among those being written. */
const NEW = 'new'

function FileBody({
  since,
  writing,
  file,
  view,
  notes: raised,
  comments,
  comment,
  next,
  page,
  shown: viewed,
  markdown,
  onOpen,
  has,
  t,
  onRetry,
  onComment,
  onEditComment,
  onRemoveComment,
}: {
  /** Measured from a point other than the base: its old lines are numbered as the file was then. */
  since: boolean
  /** What was being written on its lines, and is as it is left. */
  writing: FileWriting
  file: ViewedFile
  view: FileView
  notes: readonly DiffNote[]
  comments: readonly ViewedComment[]
  comment: string | null
  /** The number a new comment gets. */
  next: number
  /** A markdown file as a page, with what of its change is marked; null where it shows as its diff. */
  page: MarkedMarkdown | null
  /** The file as the host shows it; null where it shows as its diff, or is only named. */
  shown: ReactNode
  markdown?: ChangeViewMarkdown
  /** Picks a file of the change, where a markdown page links to it. */
  onOpen: (path: string) => void
  /** Whether a path is a file of the change. */
  has: (path: string) => boolean
  t: ChangeViewText
  onRetry?: () => void
  onComment?: (comment: NewComment) => void
  onEditComment?: (id: string, note: string) => void
  onRemoveComment?: (id: string) => void
}) {
  // The lines picked to comment on, by their place in the lines they were picked in: from the line first picked to the
  // one last picked, Shift moving the last. Lines read again, as the change moves, have the same ones picked where they
  // are now, and where they aren't there any more the box stands over the file: a comment is never made on lines other
  // than those it showed, and what is being written stays. And the comment waiting to go that is open again in its box.
  const lines = view.state === 'ready' ? view.lines : NO_LINES
  const { written } = writing
  const [picking, pickAt] = useState(() => writing.left().picking)
  const [editing, edit] = useState(() => writing.left().editing)
  useEffect(() => writing.hold({ picking, editing }), [writing, picking, editing])
  const setPicking = (next: null) => {
    written.clear(NEW)
    pickAt(next)
  }
  const setEditing = (next: string | null) => {
    if (editing !== null) written.clear(editing)
    edit(next)
  }
  const first = useMemo(
    () => (picking === null ? null : { from: Math.min(picking.anchor, picking.focus), to: Math.max(picking.anchor, picking.focus) }),
    [picking],
  )
  const found = useMemo(
    () => (picking === null || first === null ? null : picking.lines === lines ? first : pickedAgain(picking.lines, first, lines)),
    [picking, first, lines],
  )
  // Lines only taken out, in a diff since a point, are numbered as the file was then, not as the base: none is picked there,
  // and a comment begun on such lines of the whole change stands over the file, by the numbers they have in the base.
  const takesOut = (now: readonly DiffLine[], at: DiffPick) => since && pickedLines(now, at)?.side === 'old'
  const pick = found !== null && takesOut(lines, found) ? null : found
  const picked = picking === null || first === null ? null : pick === null ? pickedLines(picking.lines, first) : pickedLines(lines, pick)
  const onPick =
    onComment === undefined
      ? undefined
      : (at: number, extend: boolean) => {
          if (!extend && takesOut(lines, { from: at, to: at })) return
          if (editing !== null) setEditing(null)
          if (!extend && pick?.from === at && pick.to === at) return setPicking(null)
          // Taken to another line, the box goes there with what is written in it, and the focus.
          written.press(NEW)
          pickAt((now) => {
            const anchored = () => {
              if (!extend || now === null) return at
              if (now.lines === lines) return now.anchor
              const here = pickedAgain(now.lines, { from: Math.min(now.anchor, now.focus), to: Math.max(now.anchor, now.focus) }, lines)
              return here === null ? at : now.anchor <= now.focus ? here.from : here.to
            }
            const anchor = anchored()
            return takesOut(lines, { from: Math.min(anchor, at), to: Math.max(anchor, at) }) ? now : { lines, anchor, focus: at }
          })
        }
  const ct = { ...lineCommentsText, ...t.comments }
  // One on lines the whole change took out sits above a diff since a point, whose old lines are numbered otherwise.
  const takenOut = since ? comments.filter((one) => one.line !== null && one.side === 'old') : []
  const said: DiffNote[] = comments.flatMap((one) =>
    (one.line === null || takenOut.includes(one)) && editing !== one.id
      ? []
      : [
          {
            key: `comment-${one.id}`,
            line: one.line ?? 0,
            old: one.side === 'old',
            node:
              editing === one.id && onEditComment !== undefined ? (
                <LineCommentBox
                  lines={ct.lines(one.side, one.start, one.end)}
                  n={one.n ?? next}
                  of={one.id}
                  written={written}
                  defaultValue={one.note}
                  existing
                  text={t.comments}
                  onSubmit={(note) => {
                    onEditComment(one.id, note)
                    setEditing(null)
                  }}
                  onCancel={() => setEditing(null)}
                  {...(onRemoveComment === undefined
                    ? {}
                    : {
                        onRemove: () => {
                          onRemoveComment(one.id)
                          setEditing(null)
                        },
                      })}
                />
              ) : (
                <LineCommentNote
                  comment={one}
                  current={one.id === comment}
                  text={t.comments}
                  {...(one.state === 'draft' && onEditComment !== undefined ? { onEdit: () => setEditing(one.id) } : {})}
                  {...(one.state === 'draft' && onRemoveComment !== undefined ? { onRemove: () => onRemoveComment(one.id) } : {})}
                />
              ),
          },
        ],
  )
  const box: DiffNote[] =
    picked === null || onComment === undefined
      ? []
      : [
          {
            key: 'comment-new',
            line: 0,
            ...(pick === null ? {} : { at: pick.to }),
            node: (
              <LineCommentBox
                lines={ct.lines(picked.side, picked.start, picked.end)}
                n={next}
                text={t.comments}
                of={NEW}
                written={written}
                onSubmit={(note) => {
                  onComment({ path: file.path, ...picked, note })
                  setPicking(null)
                }}
                onCancel={() => setPicking(null)}
              />
            ),
          },
        ]
  // What is written on lines that aren't among those shown, or are being read again, stands over the file until they are.
  const edited = editing === null ? undefined : comments.find((one) => one.id === editing)
  const over = [
    ...(pick === null ? box : []),
    ...(edited !== undefined && (edited.line === null || view.state === 'loading' || takenOut.includes(edited))
      ? said.filter((one) => one.key === `comment-${edited.id}`)
      : []),
  ]
  const notes = [...raised, ...said, ...box]
  // Comments whose lines are gone from the file's change: above it, saying so; and, since a point, those on lines taken out.
  const gone = (
    <>
      <EarlierLineNotes
        comments={comments.filter((one) => one.line === null && one.id !== editing)}
        current={comment}
        text={t.comments}
        onRemove={onRemoveComment}
        caption={t.commentsGone}
      />
      <EarlierLineNotes
        comments={takenOut.filter((one) => one.id !== editing).map((one) => ({ ...one, line: null }))}
        current={comment}
        text={t.comments}
        onRemove={onRemoveComment}
        caption={t.commentsTakenOut}
      />
    </>
  )
  // A generated file's diff stays folded until asked for: its lines are a tool's, not the work's.
  const [shown, setShown] = useState(file.generated !== true || notes.length > 0 || comments.length > 0)
  // Where there are no lines to put them under, the notes go first.
  const alone = notes.length > 0 && (
    <div className={s.apart}>
      {notes.map((note) => (
        <div key={note.key}>{note.node}</div>
      ))}
    </div>
  )
  const writes = over.length > 0 && (
    <div className={s.apart}>
      {over.map((note) => (
        <div key={note.key}>{note.node}</div>
      ))}
    </div>
  )
  if (viewed !== null && viewed !== undefined)
    return (
      <>
        {gone}
        {alone}
        <div className={s.viewer}>{viewed}</div>
      </>
    )
  if (file.binary)
    return (
      <>
        {gone}
        {alone}
        <p className={s.quiet}>{t.binary}</p>
      </>
    )
  if (!shown)
    return (
      <div className={s.made}>
        <p className={s.quiet}>{t.generated(file.add, file.del)}</p>
        <Button size="small" onClick={() => setShown(true)}>
          {t.showGenerated}
        </Button>
      </div>
    )
  switch (view.state) {
    case 'loading':
      return (
        <>
          {gone}
          {writes}
          <p className={s.quiet}>
            <Spinner size="small" />
            {t.loading}
          </p>
        </>
      )
    case 'failed':
      return (
        <>
          {gone}
          {alone}
          <div className={s.failed}>
            <Problem
              as="div"
              banner
              {...(onRetry === undefined
                ? {}
                : {
                    action: (
                      <Button size="small" onClick={onRetry}>
                        {t.tryAgain}
                      </Button>
                    ),
                  })}
            >
              {view.message ?? t.failed}
            </Problem>
          </div>
        </>
      )
    case 'ready':
      if (view.lines.length === 0)
        return (
          <>
            {gone}
            {alone}
            <p className={s.quiet}>{file.from ? t.moved(file.from) : t.empty}</p>
          </>
        )
      if (page !== null)
        return (
          <>
            {gone}
            {alone}
            <Markdown
              source={page.source}
              marks={page.marks}
              size="panel"
              className={s.page}
              file={{
                folder: folderOfPath(file.path),
                ...(markdown?.image === undefined ? {} : { image: markdown.image }),
                ...(markdown?.open === undefined ? {} : { open: (path: string) => (has(path) ? onOpen(path) : markdown.open?.(path)) }),
              }}
            />
          </>
        )
      return (
        <>
          {gone}
          {writes}
          <Diff
            lines={view.lines}
            label={file.path}
            path={file.path}
            oldNumbers
            fold={3}
            notes={notes.filter((one) => !over.includes(one))}
            className={s.diff}
            {...(onPick === undefined ? {} : { onPick, picked: pick })}
          />
          {view.truncated && <p className={s.quiet}>{t.truncated}</p>}
        </>
      )
  }
}

function EarlierLineNotes({
  comments,
  current,
  text,
  onRemove,
  showPath,
  caption,
}: {
  comments: readonly ViewedComment[]
  current: string | null
  text: Partial<LineCommentsText>
  onRemove: ((id: string) => void) | undefined
  showPath?: boolean
  caption?: string
}) {
  if (comments.length === 0) return null
  return (
    <div className={s.apart}>
      {caption !== undefined && <p className={s.note}>{caption}</p>}
      {comments.map((one) => (
        <LineCommentNote
          key={one.id}
          comment={one}
          current={one.id === current}
          text={text}
          {...(showPath === true ? { showPath: true } : {})}
          {...(one.state === 'draft' && onRemove !== undefined ? { onRemove: () => onRemove(one.id) } : {})}
        />
      ))}
    </div>
  )
}
