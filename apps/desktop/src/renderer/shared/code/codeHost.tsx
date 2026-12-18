import { useQuery } from '@tanstack/react-query'
import { createContext, type KeyboardEvent, type ReactNode, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'

import type { CodePlace, DiffLine as ApiDiffLine } from '@althar/contracts'
import { DiffLineKind } from '@althar/ui/foundations'
import { Menu, MenuItem, SplitButton, Button } from '@althar/ui/primitives'
import {
  codeKey,
  type CodeMode,
  CodePanel,
  CodePeek,
  type CodeShell,
  type CodeWhere,
  type DiffLine,
  firstMode,
  modesOf,
  nextWay,
  type FoundCode,
  isMarkdown,
  isWritten,
  lineToOpen,
  markOf,
  panelMode,
} from '@althar/ui/thread'

import { type Services, useServices } from '../../data/Services'
import { openOnWorkspace, text as openInText, useEditorList } from './OpenIn'
import { ago } from '../words/time'
import { usePreferences } from '../window/usePreferences'
import { CODE_FRESH, codeKeys, foundRead, placeRead, useImagesFollow } from './finds'
import { filePanelText, FileViewer, isShownFormat } from '@althar/ui/files'
import { useOwnApp, viewedIn } from '../files/ownApp'
import { showsFile, viewedFile } from '../files/shown'
import { pictureOf } from './FilePicture'

/*
 * The code a thread's agent names, as the thread's screen offers it to the
 * kit (ThreadShell's code): what each name names, found where the agent
 * works; a peek at its lines while it is pointed at; the file beside the
 * thread on a press, in the panel on the conversation's workbench, read as
 * it is now and, for the coordinator's, as it was when said; and in the
 * person's editor, the one Settings says, on ⌘-press or from the panel.
 * ⌥↓ and ⌥↑ step through the thread's names, wherever focus is but where
 * something is typed.
 */

/** The item a message is, around what it says: its names are read as they were when it was said. */
export const SaidIn = createContext<string | null>(null)

/** A file open beside the thread: what it names, the name it was opened from, and whether it went on top of the lead's document. */
export interface CodeOpen {
  readonly found: FoundCode
  readonly from: HTMLElement | null
  readonly onTop: boolean
}

/** Where a file was read from, for the words that say it: its repository's branch, and when the message was said. */
export const whereOf = (place: CodePlace | undefined, found: FoundCode): CodeWhere | undefined => {
  if (place === undefined) return undefined
  const path = found.kind === 'several' ? '' : found.path
  const repository =
    place.repositories.length > 1 ? place.repositories.find((one) => path.startsWith(`${one.slug}/`)) : place.repositories[0]
  const said = found.kind === 'file' && found.since !== null ? ago(found.since.said) : undefined
  return { kind: place.kind, branch: repository?.branch ?? '', ...(said === undefined ? {} : { said }) }
}

/**
 * Opens a thread's file in an editor here at a line: by this computer's own runtime, or, on another computer's workspace, where
 * the workspace says it is, over SSH. Whether it opened.
 */
export const openCodeIn = (
  services: Pick<Services, 'client' | 'host'>,
  at: { readonly threadId: string; readonly editor: string; readonly path: string; readonly line?: number },
): Promise<boolean> =>
  services.client.connection === undefined
    ? services.client.openCode(at)
    : services.client
        .placeOfCode({ threadId: at.threadId, path: at.path })
        .then((place) => openOnWorkspace(services, at.editor, place, at.line))
        .catch(() => false)

/** The editors here, the one files open in, and opening a thread's file in one, which then becomes the one. */
export const useCodeEditors = (threadId: string) => {
  const services = useServices()
  const { preferences, set } = usePreferences()
  const editors = useEditorList()
  const main = editors.find((editor) => editor.id === preferences.editor) ?? editors[0]
  const open = (editor: string, found: FoundCode) => {
    if (found.kind === 'several') return
    if (editor !== preferences.editor) set('editor', editor)
    const line = found.kind === 'file' ? lineToOpen(found) : undefined
    void openCodeIn(services, { threadId, editor, path: found.path, ...(line === undefined ? {} : { line }) })
  }
  return { editors, main, open }
}

/** A file's lines, in a way it is shown: undefined while read, null where they couldn't be; nothing to read for what isn't text. */
const useCodeRead = (threadId: string, found: FoundCode, mode: CodeMode, fresh: boolean) => {
  const { client } = useServices()
  const file = found.kind === 'file' && found.content === 'text' ? found : null
  const commit = file !== null && mode === 'then' ? (file.since?.commit ?? null) : null
  // Around the lines marked in the way it is shown: as they were, read as it was; else where they are now.
  const line = file === null ? null : (markOf(file, mode)?.line ?? lineToOpen(file) ?? file.line ?? null)
  const read = useQuery({
    queryKey: codeKeys.text(threadId, file?.path ?? '', commit, line),
    queryFn: () =>
      client.readCode({ threadId, path: file?.path ?? '', ...(commit === null ? {} : { commit }), ...(line === null ? {} : { line }) }),
    // A markdown file's Changes is drawn from its diff, but is the page as it is where that can't be read: its lines are read too.
    enabled: file !== null && (mode !== 'change' || isMarkdown(file)),
    staleTime: CODE_FRESH,
    gcTime: 5 * 60_000,
    // The panel reads the file again as it opens: it shows the file as it is now.
    ...(fresh ? { refetchOnMount: 'always' as const } : {}),
  })
  useImagesFollow(read.dataUpdatedAt)
  return read.isError ? null : read.data
}

const KINDS: Readonly<Record<ApiDiffLine['kind'], DiffLineKind>> = {
  hunk: DiffLineKind.Hunk,
  context: DiffLineKind.Context,
  added: DiffLineKind.Added,
  removed: DiffLineKind.Removed,
}

/**
 * What the task changed in a file, as the diff of it: read as it is asked for, and again each time; undefined while read, null
 * where it couldn't be. `whole` says the lines are the file's every one, as a page marks its change from; `again` reads it again
 * as what it follows changes.
 */
export const useChangedFile = (
  taskId: string | null,
  path: string,
  on: boolean,
  again = '',
):
  | {
      readonly lines: readonly DiffLine[]
      readonly whole: boolean
      /** Where the file was before the change, for one that was there; null for one it added. */
      readonly before: string | null
    }
  | null
  | undefined => {
  const { client } = useServices()
  const read = useQuery({
    queryKey: [...codeKeys.change(taskId ?? '', path), again],
    queryFn: async () => {
      const diff = await client.getFileDiff({ taskId: taskId ?? '', path })
      // Whole only where the runtime says so: a diff in hunks starts at line one too, and ends before the file does.
      return {
        lines: diff.lines.map((line) => ({ ...line, kind: KINDS[line.kind] }) as DiffLine),
        whole: diff.whole === true && !diff.truncated,
        before: diff.file.status === 'added' ? null : (diff.file.from ?? diff.file.path),
      }
    },
    enabled: on && taskId !== null && path !== '',
    refetchOnMount: 'always',
  })
  useImagesFollow(read.dataUpdatedAt)
  return read.isError ? null : read.data
}

const useCodeChange = (taskId: string | null, found: FoundCode, on: boolean) =>
  useChangedFile(taskId, found.kind === 'file' ? found.path : '', on)

/** The peek over a name: its lines as it first shows, where they were read from, and the ways on. */
function CodePeekOf({
  found,
  threadId,
  onBeside,
  onGo,
}: {
  found: FoundCode
  threadId: string
  onBeside: (() => void) | undefined
  onGo: (name: string) => void
}) {
  const { client } = useServices()
  const place = useQuery(placeRead(client, threadId)).data
  const read = useCodeRead(threadId, found, firstMode(found), false)
  const { main, open } = useCodeEditors(threadId)
  return (
    <CodePeek
      found={found}
      {...(place === undefined ? {} : { where: whereOf(place, found) })}
      {...(read === undefined ? {} : { read })}
      {...(onBeside === undefined ? {} : { onBeside })}
      onGo={onGo}
      {...(main === undefined || found.kind !== 'file' ? {} : { editor: { name: main.name, onOpen: () => open(main.id, found) } })}
      text={{ inEditor: openInText.in }}
    />
  )
}

/** Open it in the editor files open in, or another from its menu; narrow, the editor's name alone. */
function OpenCodeIn({ found, threadId, compact }: { found: FoundCode; threadId: string; compact: boolean }) {
  const { editors, main, open } = useCodeEditors(threadId)
  if (main === undefined || found.kind === 'several') return null
  const label = compact ? main.name : openInText.in(main.name)
  const others = editors.filter((editor) => editor.id !== main.id)
  if (others.length === 0)
    return (
      <Button size="small" onClick={() => open(main.id, found)}>
        {label}
      </Button>
    )
  return (
    <SplitButton
      size="small"
      onClick={() => open(main.id, found)}
      moreLabel={openInText.more}
      menu={(trigger) => (
        <Menu trigger={trigger} label={openInText.more} align="end">
          {others.map((editor) => (
            <MenuItem key={editor.id} onSelect={() => open(editor.id, found)}>
              {openInText.in(editor.name)}
            </MenuItem>
          ))}
        </Menu>
      )}
    >
      {label}
    </SplitButton>
  )
}

/**
 * The names in the thread that open code, in the order they read: not those in what is open beside it, nor those hidden,
 * as a screen the window keeps while another shows is (`KeptScreens`).
 */
const namesInThread = (): HTMLElement[] =>
  [...document.querySelectorAll<HTMLElement>('[data-code-ref]')].filter(
    (chip) => chip.closest('[data-workbench]') === null && chip.closest('[hidden], [inert], [style*="display: none"]') === null,
  )

/** Where the name a file was opened from is among the thread's: the chip itself while it is there, else the first naming the same. */
const placeAmong = (names: readonly HTMLElement[], open: CodeOpen | null) => {
  if (open === null) return -1
  const at = open.from === null ? -1 : names.indexOf(open.from)
  const key = codeKey(open.found)
  return at >= 0 ? at : names.findIndex((chip) => chip.dataset.codeRef === key)
}

/**
 * The thread's next or last name that names other code than the one open,
 * pressed: it opens beside the thread, as a press on it does. With none
 * open, the first or the last.
 */
const stepFrom = (open: CodeOpen | null, by: -1 | 1) => {
  const names = namesInThread()
  let at = placeAmong(names, open)
  if (at < 0) at = by === 1 ? -1 : names.length
  const key = open === null ? null : codeKey(open.found)
  for (let next = at + by; next >= 0 && next < names.length; next += by) {
    const chip = names[next]
    if (chip === undefined || chip.dataset.codeRef === key) continue
    chip.scrollIntoView?.({ block: 'center' })
    chip.click()
    return
  }
}

/** The panel beside the thread, for the file open: the way it shows it kept per file, its place among the thread's names. */
function CodePanelOf({
  open,
  threadId,
  taskId,
  away,
  version,
  width,
  onGo,
  onBack,
  onClose,
}: {
  open: CodeOpen
  threadId: string
  taskId: string | null
  away: boolean
  /** What the file was last changed by, as far as the thread says: a new one reads it again where it shows as what it is. */
  version: string
  /** The workbench's: narrow, the head keeps its room for the file's name. */
  width: number
  onGo: (name: string) => void
  onBack?: () => void
  onClose: () => void
}) {
  const { client } = useServices()
  const { found } = open
  const [kept, setKept] = useState<{ readonly key: string; readonly mode: CodeMode } | null>(null)
  const mode = kept !== null && kept.key === codeKey(found) ? kept.mode : panelMode(found)
  const read = useCodeRead(threadId, found, mode, true)
  const shows = found.kind === 'file' && showsFile(found.path)
  // What the task changed, for Change, for a markdown file's Changes, which marks it on the page, and for its Source, the diff;
  // and for a file shown as what it is, to show it as it was too.
  const change = useCodeChange(
    taskId,
    found,
    mode === 'change' || mode === 'source' || (shows && found.kind === 'file' && found.changed !== null),
  )
  const place = useQuery(placeRead(client, threadId)).data
  const { main, open: inEditor } = useCodeEditors(threadId)
  // Where it is among the thread's names, as the thread is drawn: they are drawn before what they open.
  const names = namesInThread()
  const at = placeAmong(names, open)
  const nav = at < 0 ? null : { at: at + 1, of: names.length }
  const keys = (event: KeyboardEvent<HTMLElement>) => {
    // M: through a markdown file's ways, as a page, with what the task changed marked, and as its source; and through a
    // drawing's, a table's or a notebook's, as it looks and as its source.
    if (event.key === 'm' && !event.metaKey && !event.ctrlKey && !event.altKey && (isMarkdown(found) || isWritten(found))) {
      event.preventDefault()
      setKept({
        key: codeKey(found),
        mode: nextWay(
          modesOf(found).map((one) => one.value),
          mode,
        ),
      })
      return
    }
    if (event.key !== 'Enter' || !(event.metaKey || event.ctrlKey) || main === undefined || found.kind === 'several') return
    event.preventDefault()
    inEditor(main.id, found)
  }
  const inApp = useOwnApp(threadId, away)
  const ownApp = found.kind === 'file' ? inApp?.opens(found.path) : undefined
  return (
    <CodePanel
      found={found}
      {...(place === undefined ? {} : { where: whereOf(place, found) })}
      mode={mode}
      onMode={(next) => setKept({ key: codeKey(found), mode: next })}
      {...(read === undefined ? {} : { read })}
      {...(change === undefined ? {} : { change: change === null ? null : change.lines, changeWhole: change?.whole ?? false })}
      markdown={{ image: pictureOf(threadId) }}
      {...(found.kind !== 'file' || !shows
        ? {}
        : {
            viewer: (
              <FileViewer
                file={viewedFile({ threadId, path: found.path, version })}
                {...(found.changed === null || change == null || change.before === null
                  ? {}
                  : { before: viewedFile({ threadId, path: change.before, side: 'before' }) })}
                {...viewedIn(inApp, found.path)}
              />
            ),
          })}
      actions={
        // A PDF opens in the app its kind has; a drawing or a table is text too, and opens in an editor.
        found.kind === 'file' && isShownFormat(found.path) ? (
          ownApp === undefined ? null : (
            <Button size="small" onClick={ownApp}>
              {filePanelText.openApp}
            </Button>
          )
        ) : (
          <OpenCodeIn found={found} threadId={threadId} compact={width < 400} />
        )
      }
      {...(nav === null ? {} : { nav: { ...nav, onStep: (by: -1 | 1) => stepFrom(open, by) } })}
      onGo={onGo}
      {...(onBack === undefined ? {} : { onBack })}
      onClose={onClose}
      onKeyDown={keys}
      compact={width < 540}
    />
  )
}

export interface CodeHost {
  /** What the kit's parts are given: none until the thread is known. */
  readonly shell: CodeShell | undefined
  /** The panel for the file open, at the workbench's width, or null. */
  readonly panel: (width: number, version?: string) => ReactNode
}

/**
 * A thread's code, for its screen: `open` is the file open beside it, which
 * the screen keeps, as it keeps the document open there. `onOpen` opens one;
 * `onClose` closes it, back to what it went on top of where it did; and
 * `onCloseAll` closes it and that too, as its panel's Close does.
 */
export const useCodeHost = ({
  threadId,
  taskId,
  away = false,
  open,
  onOpen,
  onClose,
  onCloseAll,
}: {
  readonly threadId: string | null
  readonly taskId: string | null
  /** Its files are on a worker, where no app here opens them. */
  readonly away?: boolean
  readonly open: CodeOpen | null
  readonly onOpen: (found: FoundCode, from: HTMLElement | null) => void
  readonly onClose: () => void
  readonly onCloseAll: () => void
}): CodeHost => {
  const { client, cache } = useServices()
  const editors = useCodeEditors(threadId ?? '')
  const main = editors.main

  // A name that wasn't a chip, as one of several of a name or one of nearly a missing one's: found, then opened in the same place.
  const go = (name: string, onTop: boolean) => {
    if (threadId === null) return
    void cache.fetchQuery(foundRead(client, cache, threadId, null, [name])).then((found) => {
      const named = found.get(name)
      if (named !== undefined) onOpen(named, onTop ? (open?.from ?? null) : null)
    })
  }

  // ⌥↓ and ⌥↑: the thread's next and last names, as long as nothing is being typed.
  useEffect(() => {
    if (threadId === null) return
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (!event.altKey || event.metaKey || event.ctrlKey || (event.key !== 'ArrowDown' && event.key !== 'ArrowUp')) return
      const target = event.target
      if (
        target instanceof HTMLElement &&
        (target.isContentEditable || target.closest('input, textarea, select, [role="textbox"], [role="menu"]') !== null)
      )
        return
      event.preventDefault()
      stepFrom(open, event.key === 'ArrowDown' ? 1 : -1)
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [threadId, open])

  // The latest of what the kit's parts call, so what they are given changes only with what they show.
  const latest = useRef({ onOpen, onClose, go, inEditor: editors.open, taskId })
  useLayoutEffect(() => {
    latest.current = { onOpen, onClose, go, inEditor: editors.open, taskId }
  })
  const opened = open === null ? null : codeKey(open.found)
  const mainId = main?.id
  const shell = useMemo<CodeShell | undefined>(() => {
    if (threadId === null) return undefined
    return {
      useFound: function useFound(names) {
        const itemId = useContext(SaidIn)
        return useQuery(foundRead(client, cache, threadId, itemId, names)).data
      },
      peek: (found, from) => (
        <CodePeekOf
          found={found}
          threadId={threadId}
          // Not from the coordinator's, which has no task: there a press on the name is the one way beside.
          onBeside={latest.current.taskId === null ? undefined : () => latest.current.onOpen(found, from)}
          onGo={(name) => latest.current.go(name, false)}
        />
      ),
      open: (found, from) => latest.current.onOpen(found, from),
      openByName: (name, from) => {
        void cache.fetchQuery(foundRead(client, cache, threadId, null, [name])).then((found) => {
          const named = found.get(name)
          if (named !== undefined) latest.current.onOpen(named, from)
        })
      },
      ...(mainId === undefined ? {} : { openInEditor: (found: FoundCode) => latest.current.inEditor(mainId, found) }),
      opened,
      close: () => latest.current.onClose(),
    }
  }, [threadId, opened, mainId, client, cache])

  return {
    shell,
    panel: (width, version = '') =>
      threadId === null || open === null ? null : (
        <CodePanelOf
          key={codeKey(open.found)}
          open={open}
          threadId={threadId}
          taskId={taskId}
          away={away}
          version={version}
          width={width}
          // oxlint-disable-next-line althar/press-at-once -- Opening what only the answer names: where the name is defined, which the read finds.
          onGo={(name) => go(name, open.onTop)}
          {...(open.onTop ? { onBack: onClose } : {})}
          onClose={onCloseAll}
        />
      ),
  }
}
