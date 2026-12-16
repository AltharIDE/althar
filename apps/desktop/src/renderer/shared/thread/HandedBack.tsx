import { useQuery } from '@tanstack/react-query'

import { filePanelText } from '@althar/ui/files'
import { FileArtifact, Shots } from '@althar/ui/thread'

import { refusedAs } from '@althar/contracts'

import { messageOf } from '../../data/client'
import { reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { useOwnApp, viewedIn } from '../files/ownApp'
import { showsFile } from '../files/shown'
import { bytesText, type Handed, type HandedFile, isTable } from '../items/handed'

/*
 * What a turn handed back, standing under its words: its pictures as one set
 * of screenshots, which open in the lightbox; each markdown document it
 * wrote, read from the task's worktree as it is now, as a card whose preview
 * opens in the side panel; each CSV or TSV it pointed at there, as a card of
 * its first rows, which opens in the side panel as a table; each other file
 * Althar shows, a PDF, a workbook, a film, as a card that opens it there as
 * what it is; and any other file it pointed at, as a card.
 */

export interface HandedBackProps {
  readonly handed: Handed
  readonly threadId: string
  /** What each document was last changed by, so it is read again after an edit (documentVersions). */
  readonly versionOf: (whole: string) => string
  /** Opens a file of the task's in the person's editor, by its whole path; without it, there is no such button. */
  readonly openFile?: (path: string) => void
}

export function HandedBack({ handed, threadId, versionOf, openFile }: HandedBackProps) {
  // A file whose kind has an app of its own opens there, not in an editor; neither opens one that isn't on this computer.
  const inApp = useOwnApp(threadId, openFile === undefined)
  /** How a file Althar shows is opened elsewhere: in its own app, or, a drawing, in the editor. */
  const openedBy = (file: HandedFile) => {
    const own = viewedIn(inApp, file.whole)
    if (own.onOpen !== undefined)
      return {
        onOpen: own.onOpen,
        text: { open: filePanelText.openApp },
        ...(own.unopened === true ? { error: filePanelText.unopened } : {}),
      }
    const { local } = file
    return openFile === undefined || local === null ? {} : { onOpen: () => openFile(local) }
  }
  return (
    <>
      {handed.pictures.length > 0 && <Shots items={handed.pictures} />}
      {handed.documents.map((file) => (
        <DocumentCard key={file.id} file={file} threadId={threadId} version={versionOf(file.whole)} openFile={openFile} />
      ))}
      {handed.files.map((file) =>
        isTable(file.shown) && file.local !== null ? (
          <TableCard key={file.id} file={file} threadId={threadId} version={versionOf(file.whole)} openFile={openFile} />
        ) : file.local !== null && showsFile(file.shown) ? (
          <FileArtifact
            key={file.id}
            path={file.shown}
            source={file.whole}
            kind={file.kind}
            shows
            {...(file.size === null ? {} : { size: file.size })}
            {...openedBy(file)}
          />
        ) : (
          <FileArtifact
            key={file.id}
            path={file.shown}
            kind={file.kind}
            {...(file.size === null ? {} : { size: file.size })}
            {...(openFile === undefined || file.local === null ? {} : { onOpen: () => openFile(file.local ?? '') })}
          />
        ),
      )}
    </>
  )
}

/** A markdown document the agent wrote, read from where it is now. */
function DocumentCard({
  file,
  threadId,
  version,
  openFile,
}: {
  file: HandedFile
  threadId: string
  version: string
  openFile: ((path: string) => void) | undefined
}) {
  const { client } = useServices()
  // Read by which file it is, so one gone is gone, not another of the same name.
  const read = useQuery(reads(client).document(threadId, file.whole, version))
  // One that can't be read (gone, or not in a worktree) is a plain file line, never a card with an error; only a too large one says so.
  if (read.isError && !refusedAs(read.error, 'DocumentRefused', 'too_large'))
    return (
      <FileArtifact
        path={file.shown}
        kind={file.kind}
        {...(openFile === undefined || file.local === null ? {} : { onOpen: () => openFile(file.local ?? '') })}
      />
    )
  return (
    <FileArtifact
      path={file.shown}
      source={file.whole}
      kind={file.kind}
      loading={read.isPending}
      {...(read.data === undefined ? {} : { body: read.data.body, size: bytesText(read.data.bytes), lines: read.data.lines })}
      {...(read.isError ? { error: messageOf(read.error) } : {})}
      {...(openFile === undefined || file.local === null ? {} : { onOpen: () => openFile(file.local ?? '') })}
    />
  )
}

/**
 * A CSV or TSV the agent pointed at, read from where it is now: its first page's first rows as a small table, and how
 * many there are, from that page where it is the whole file, otherwise counted to its end apart, so the rows show first.
 */
function TableCard({
  file,
  threadId,
  version,
  openFile,
}: {
  file: HandedFile
  threadId: string
  version: string
  openFile: ((path: string) => void) | undefined
}) {
  const { client } = useServices()
  const first = useQuery(reads(client).table(threadId, file.whole, version))
  const counted = useQuery({ ...reads(client).tableRows(threadId, file.whole, version), enabled: first.data?.next != null })
  const opens = openFile === undefined || file.local === null ? {} : { onOpen: () => openFile(file.local ?? '') }
  // One that can't be read (gone, or not in a worktree) is a plain file line; one that doesn't read as a table, or is too large to, says so.
  if (first.isError && !refusedAs(first.error, 'TableRefused', 'broken', 'too_large'))
    return <FileArtifact path={file.shown} kind={file.kind} {...(file.size === null ? {} : { size: file.size })} {...opens} />
  // Its first rows may read while a later one doesn't, which counting them finds.
  const refused = first.isError ? first.error : counted.isError && refusedAs(counted.error, 'TableRefused', 'broken') ? counted.error : null
  const page = first.data
  const total = page === undefined ? undefined : page.next === null ? page.rows.length : counted.data?.rows
  return (
    <FileArtifact
      path={file.shown}
      source={file.whole}
      kind={file.kind}
      loading={first.isPending}
      // Rows that couldn't be counted (gone since, or grown too large) never will be: their line keeps no place for them.
      counting={total === undefined && !counted.isError}
      {...(page === undefined ? (file.size === null ? {} : { size: file.size }) : { size: bytesText(page.bytes) })}
      {...(refused !== null
        ? // One that doesn't read as a table opens all the same, to its source under what is wrong.
          { error: messageOf(refused), table: UNREAD }
        : page === undefined
          ? {}
          : { table: { head: page.head, rows: page.rows, ...(total === undefined ? {} : { total }) } })}
      {...opens}
    />
  )
}

/** A table not read: what a card that doesn't read as one opens with. */
const UNREAD = { head: [], rows: [] } as const
