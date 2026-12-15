import { createPortal } from 'react-dom'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import {
  type ComponentProps,
  type CSSProperties,
  createContext,
  useContext,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react'

import {
  type CanvasRef,
  DocPanel,
  type DocRef,
  type ShownFile,
  type FoundCode,
  type ImageRef,
  Lightbox,
  type PictureSaved,
  type ThreadShell,
  isMarkdownPath,
  TaskFace,
  ThreadShellProvider,
  useThreadShell,
  Workbench,
} from '@althar/ui/thread'
import { isShownFormat } from '@althar/ui/files'

import { messageOf } from '../../data/client'
import { reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { linkOpensBeside, type PageOpener } from '../../features/browser/opener'
import { pages, usePage } from '../../features/browser/pages'
import { PageView } from '../../features/browser/PageView'
import { CanvasHost, type OpenCanvas } from '../../features/canvases/CanvasHost'
import { type BenchWidth, PAGE_BENCH, useBenchWidth } from '../code/bench'
import { pictureOf } from '../code/FilePicture'
import { useImagesFollow } from '../code/finds'
import { foundRead } from '../code/finds'
import { isTable, wholePath } from '../items/handed'
import { type CodeOpen, useChangedFile, useCodeHost } from '../code/codeHost'
import { FileBeside } from '../files/FileBeside'
import { TableDocument } from './TableDocument'

/*
 * What a thread's screen offers the parts in it (the kit's ThreadShell): a
 * picture opens in the lightbox, with the rest of its set a key away; a
 * document, and a file an agent names, on the conversation's workbench
 * beside the thread, one at a time, as wide as the person drags it. A
 * document is read again as the agent edits it (DocumentPanel), and so is a
 * file shown as what it is, a PDF or a workbook (FileBeside). Opening
 * another from the thread replaces what is there; a file opened from inside
 * the document goes on top of it, with Back. Escape or Close gives focus
 * back to what opened it. Where the conversation has pages (ADR-100), its
 * page goes there too, in place of a document, as wide as half the window
 * to start; a link in a message opens there, or in the person's browser,
 * as the person keeps links.
 */

/** A conversation's page beside it: whose it is, the draft its comments go to, where its links open, and its way to a tab of its own. */
export interface ThreadPage {
  readonly owner: string
  readonly kind: 'task' | 'project'
  readonly draft: string
  readonly opener: PageOpener
  readonly onDock: () => void
}

interface WorkbenchOverlay {
  readonly room: number
  readonly keep: number
  /** Its draggable edge, on the far side from the conversation. */
  readonly edge?: 'start' | 'end'
  readonly className?: string
  readonly style?: CSSProperties
}

export interface ThreadHost {
  readonly shell: ThreadShell
  /** The lightbox, while a picture is open. */
  readonly lightbox: ReactNode
  /** The document open in the side panel, if one is. */
  readonly doc: DocRef | null
  readonly closeDoc: () => void
  /** The file open beside the thread, if one is. */
  readonly code: CodeOpen | null
  /** The canvas open beside the thread, if one is (ADR-104). */
  readonly canvas: OpenCanvas | null
  /** Opens a canvas beside the thread: at a version, or the latest; following the latest, as one its agent opens. */
  readonly openCanvas: (canvasId: string, version: number | null, follow: boolean) => void
  /** The workbench's width, as the person drags it. */
  readonly bench: BenchWidth
  /**
   * The workbench, with what is open on it: the document `docPanel` draws,
   * or the file shown as what it is, read again at each new version
   * `versionOf` says, and the code open, on top of the document where it was opened from it;
   * nothing where neither is open. Where it opens over something to the
   * conversation's right, as the board beside it, it is dragged by its end
   * (by its start, `edge`, where what it opens over is on the conversation's
   * left), within the `room` there, leaving `keep` of it; where it would leave less,
   * as in a small window, it takes the whole room, to the window's edge.
   */
  readonly workbench: (docPanel: ReactNode, over?: WorkbenchOverlay, versionOf?: (whole: string) => string) => ReactNode | undefined
}

/** Where the project can lay the active conversation’s workbench over the board. */
export const BoardWorkbench = createContext<{
  readonly target: HTMLElement
  readonly over: WorkbenchOverlay
} | null>(null)

/** Tasks, coordinator conversations and asides all draw the workbench belonging to the thread on screen. */
export function ConversationFace({
  host,
  documentPanel = null,
  versionOf,
  ...props
}: Omit<ComponentProps<typeof TaskFace>, 'panel' | 'panelWidth'> & {
  host: ThreadHost
  documentPanel?: ReactNode
  /** What each file of the thread's was last changed by, so one open follows its edits (documentVersions). */
  versionOf?: (whole: string) => string
}) {
  const board = useContext(BoardWorkbench)
  if (board === null)
    return <TaskFace {...props} panel={host.workbench(documentPanel, undefined, versionOf)} panelWidth={host.bench.width} />
  return (
    <>
      <TaskFace {...props} />
      {createPortal(host.workbench(documentPanel, board.over, versionOf), board.target)}
    </>
  )
}

/**
 * A thread's host; `documents` false where there is no panel to open one
 * in. With `code`, the thread whose agent's names open the code they name.
 * With `conversation` false, the thread is off screen (a task's outputs or
 * graph), so its page steps aside, kept where it is for when it shows again.
 */
export const useThreadHost = (
  documents = true,
  code: {
    readonly threadId: string | null
    readonly taskId: string | null
    /** Its files are on a worker, where no app here opens them. */
    readonly away?: boolean
  } | null = null,
  page: ThreadPage | null = null,
  conversation = true,
): ThreadHost => {
  const [pictures, setPictures] = useState<{ readonly set: readonly ImageRef[]; readonly at: number } | null>(null)
  const [doc, setDoc] = useState<DocRef | null>(null)
  const [filed, setFile] = useState<{ readonly file: ShownFile; readonly threadId: string } | null>(null)
  const [opened, setOpen] = useState<(CodeOpen & { readonly threadId: string | null }) | null>(null)
  const [canvas, setCanvas] = useState<(OpenCanvas & { readonly threadId: string | null }) | null>(null)
  const owner = page?.owner ?? null
  const { host } = useServices()
  const beside = usePage(owner, host.pages).where === 'beside' && conversation
  // A picture's original saved on this computer, by Althar's address for it: what the window drew it from where that is its own copy.
  const save = host.savePicture
  const savePicture = useMemo(
    () =>
      save === undefined
        ? undefined
        : (image: ImageRef): Promise<PictureSaved> => {
            const address = image.original ?? image.src
            return address === undefined ? Promise.resolve({ kind: 'failed', why: text.unsaved }) : save(address, image.name)
          },
    [save],
  )
  // A page opened beside the conversation takes the workbench from a document or a file; one of those opened takes it back.
  useEffect(() => {
    if (!beside) return
    setDoc(null)
    setFile(null)
    setOpen(null)
    setCanvas(null)
  }, [beside])
  const hidePage = () => {
    if (owner !== null && pages.where(owner) === 'beside') pages.hide(owner)
  }
  const docBench = useBenchWidth()
  const pageBench = useBenchWidth(undefined, PAGE_BENCH)
  const threadId = code?.threadId ?? null
  // The canvas open is the thread's: another conversation opens its own.
  const file = filed !== null && filed.threadId === threadId ? filed.file : null
  const shownCanvas = canvas !== null && canvas.threadId === threadId ? canvas : null
  // A canvas is as wide as a page: it is often one, as a file's pages and sheets are.
  const bench =
    beside || shownCanvas !== null || (opened === null ? file !== null : opened.found.kind === 'file' && isShownFormat(opened.found.path))
      ? pageBench
      : docBench
  const openCanvas = useCallback(
    (canvasId: string, version: number | null, follow: boolean) => {
      setDoc(null)
      setFile(null)
      setOpen(null)
      if (owner !== null && pages.where(owner) === 'beside') pages.hide(owner)
      setCanvas({ canvasId, version, follow, threadId })
    },
    [owner, threadId],
  )
  // The file open is the thread's: another thread's names name other files.
  const open = opened !== null && opened.threadId === threadId ? opened : null
  // A file opened from the thread takes the workbench; one opened from what is on it goes on top of it.
  const openCode = (found: FoundCode, from: HTMLElement | null) => {
    const onTop = from?.closest('[data-workbench]') != null
    if (!onTop) setDoc(null)
    if (!onTop) setFile(null)
    if (!onTop) setCanvas(null)
    hidePage()
    setOpen({ found, from, onTop, threadId })
  }
  const coded = useCodeHost({
    threadId,
    taskId: code?.taskId ?? null,
    away: code?.away === true,
    open,
    onOpen: openCode,
    onClose: () => setOpen(null),
    onCloseAll: () => {
      setOpen(null)
      setDoc(null)
      setFile(null)
    },
  })
  const shell = useMemo<ThreadShell>(
    () => ({
      openImage: (image, set = [image]) => setPictures({ set, at: Math.max(set.indexOf(image), 0) }),
      ...(savePicture === undefined ? {} : { savePicture }),
      ...(documents
        ? {
            openDoc: (opened: DocRef) => {
              setOpen(null)
              setCanvas(null)
              setFile(null)
              setDoc(opened)
              if (owner !== null && pages.where(owner) === 'beside') pages.hide(owner)
            },
          }
        : {}),
      ...(coded.shell === undefined ? {} : { code: coded.shell }),
      ...(page === null
        ? {}
        : {
            openLink: page.opener.link,
            ...(page.opener.links === 'outside'
              ? {}
              : { linkNote: (href: string) => (linkOpensBeside(page.opener.links, href) ? text.beside : text.outside) }),
          }),
      ...(threadId === null
        ? {}
        : {
            openFile: (opened: ShownFile) => {
              setOpen(null)
              setCanvas(null)
              setDoc(null)
              setFile({ file: opened, threadId })
              if (owner !== null && pages.where(owner) === 'beside') pages.hide(owner)
            },
            openCanvas: (ref: CanvasRef) => {
              setDoc(null)
              setFile(null)
              setOpen(null)
              if (owner !== null && pages.where(owner) === 'beside') pages.hide(owner)
              setCanvas({ canvasId: ref.canvasId, version: ref.version, follow: false, threadId })
            },
            openedCanvas: shownCanvas?.canvasId ?? null,
          }),
    }),
    [documents, coded.shell, page, owner, threadId, shownCanvas?.canvasId, savePicture],
  )
  const workbench: ThreadHost['workbench'] = (given, over, versionOf) => {
    // Over something, a sliver of it beside the panel is of no use: the panel takes it all, as wide as it can be.
    const whole = over !== undefined && bench.width > over.room - over.keep
    const max = over === undefined ? bench.max : whole ? over.room : over.room - over.keep
    const width = whole ? max : Math.min(bench.width, max)
    const open = coded.panel(width, versionOf?.('') ?? '')
    const docPanel =
      file !== null && threadId !== null ? (
        <FileBeside
          key={`${file.source ?? file.path}`}
          threadId={threadId}
          file={file}
          version={versionOf?.(file.source ?? file.path) ?? ''}
          away={code?.away === true}
          onClose={() => setFile(null)}
        />
      ) : (
        given
      )
    const shown =
      beside && page !== null ? (
        <PageView owner={page.owner} kind={page.kind} draft={page.draft} where="beside" onDock={page.onDock} />
      ) : shownCanvas !== null && threadId !== null ? (
        <CanvasHost
          key={shownCanvas.canvasId}
          threadId={threadId}
          open={shownCanvas}
          draft={page?.draft ?? null}
          onVersion={(version) => setCanvas({ ...shownCanvas, version, follow: false })}
          onClose={() => setCanvas(null)}
        />
      ) : null
    if ((docPanel === null || docPanel === undefined || docPanel === false) && open === null && shown === null) return undefined
    return (
      <Workbench
        width={width}
        min={whole ? max : bench.min}
        max={max}
        onWidth={bench.set}
        onCommit={bench.keep}
        onReset={bench.reset}
        edge={over === undefined ? 'start' : (over.edge ?? 'end')}
        {...(over?.className === undefined ? {} : { className: over.className })}
        {...(over?.style === undefined ? {} : { style: { ...over.style, width } })}
      >
        {/* What opens from inside it opens here too: a file the lead's document names. */}
        <ThreadShellProvider value={shell}>
          {shown ?? (
            <>
              {docPanel !== null && docPanel !== undefined && docPanel !== false && <div hidden={open !== null}>{docPanel}</div>}
              {open}
            </>
          )}
        </ThreadShellProvider>
      </Workbench>
    )
  }
  return {
    shell,
    lightbox: pictures && (
      <Lightbox
        images={pictures.set}
        defaultIndex={pictures.at}
        onClose={() => setPictures(null)}
        {...(savePicture === undefined ? {} : { onSave: savePicture })}
      />
    ),
    doc,
    closeDoc: () => setDoc(null),
    code: open,
    canvas: shownCanvas,
    openCanvas,
    bench,
    workbench,
  }
}

const text = {
  beside: '(opens beside the conversation)',
  outside: '(opens in your browser)',
  unsaved: 'This picture can’t be saved.',
} as const

export interface DocumentPanelProps {
  threadId: string
  /** The task whose folder the document is in, for what it changed there; null for none. */
  taskId?: string | null
  /** The task's first worktree, which a path a card shows is from; null where it has none. */
  worktree?: string | null
  doc: DocRef
  /** What the document was last changed by in the thread: a new one reads it again. */
  version: string
  onClose: () => void
  /** Opens it in the person's editor; without it, there is no such button. */
  onOpen?: () => void
}

/** A document in the side panel: as it was when it opened, then as it is now, read again at each `version`. A CSV or TSV reads as a table. */
export function DocumentPanel(props: DocumentPanelProps) {
  const source = props.doc.source ?? props.doc.path
  return source !== undefined && isTable(source) ? <TableDocument {...props} /> : <MarkdownPanel {...props} />
}

function MarkdownPanel({ threadId, taskId, worktree = null, doc, version, onClose, onOpen }: DocumentPanelProps) {
  const { client } = useServices()
  // Read by which file it is, where the card said; otherwise by its path.
  const source = doc.source ?? doc.path
  // Read again as it opens, whatever was read before: the panel shows the file as it is now.
  const read = useQuery({
    ...reads(client).document(threadId, source ?? '', version),
    enabled: source !== undefined,
    refetchOnMount: 'always',
  })
  // Which file it is where the thread's agent works, by its whole path: a task of several repositories names its files by their
  // repository's name, and a card shows a path from the first one's worktree (or whole, for another's), so neither is the path read by.
  const cache = useQueryClient()
  const whole = source === undefined ? null : wholePath(source, worktree)
  const markdown = whole !== null && isMarkdownPath(whole)
  const located = useQuery({
    ...foundRead(client, cache, threadId, null, [whole ?? '']),
    enabled: markdown,
  }).data?.get(whole ?? '')
  const file = located?.kind === 'file' ? located : null
  // A markdown file the task changed shows what changed, read as the document is, again as it is edited.
  const change = useChangedFile(taskId ?? null, file?.path ?? '', file !== null && file.changed !== null && taskId != null, version)
  useImagesFollow(read.dataUpdatedAt)
  const code = useThreadShell().code
  const box = useRef<HTMLDivElement>(null)
  // Its pictures and links are beside it, where it is.
  const where = file?.path ?? (doc.path === undefined || doc.path.startsWith('/') ? undefined : doc.path)
  const folder = where === undefined ? null : where.slice(0, Math.max(0, where.lastIndexOf('/')))
  return (
    <div ref={box} style={{ display: 'contents' }}>
      <DocPanel
        doc={{ ...doc, body: read.data?.body ?? doc.body }}
        {...(change == null ? {} : change.whole ? { change: change.lines } : {})}
        onClose={onClose}
        {...(onOpen === undefined ? {} : { onOpen })}
        {...(read.isError ? { error: messageOf(read.error) } : {})}
        // Its pictures are beside it, in the task's folder.
        {...(folder === null
          ? {}
          : {
              file: {
                folder,
                image: pictureOf(threadId),
                // A file it links to opens on top of it, with Back, as one named in the document's words does.
                ...(code?.openByName === undefined ? {} : { open: (path: string) => code.openByName?.(path, box.current) }),
              },
            })}
      />
    </div>
  )
}
