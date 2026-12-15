import { useQueries, useQuery, useQueryClient } from '@tanstack/react-query'
import { useCallback, useState } from 'react'

import { type DocRef, TablePanel, type TableRef, type TableWay } from '@althar/ui/thread'

import { refusedAs, TABLE_PAGE, type TablePage, type TablePlace } from '@althar/contracts'

import { messageOf } from '../../data/client'
import { reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { codeKeys, CODE_FRESH, foundRead } from '../code/finds'
import { wholePath } from '../items/handed'

/*
 * A CSV or TSV in the side panel, as a table: its first page as it opens, as
 * it is now, and each page after it as the person scrolls near the end of
 * those read, never the whole file at once; how many rows it has, counted
 * apart; and its source, read only once it is asked for, or where it doesn't
 * read as a table, under what is wrong. Each is read again at a new version,
 * as the agent changes it, what it showed standing until the new one is read.
 */

/** How many cells the panel holds, in so many rows at most: past them it says how many rows there are, and the editor has the rest. */
const HELD_CELLS = 150_000
const HELD_ROWS = 5_000

/** How many rows of a table so many columns wide the panel holds: as many as HELD_CELLS make, up to HELD_ROWS, and a page at least. */
const heldOf = (columns: number) => Math.min(HELD_ROWS, Math.max(TABLE_PAGE, Math.floor(HELD_CELLS / Math.max(1, columns))))

export function TableDocument({
  threadId,
  worktree = null,
  doc,
  version,
  onClose,
  onOpen,
}: {
  threadId: string
  /** The task's first worktree, which a path a card shows is from; null where it has none. */
  worktree?: string | null
  doc: DocRef
  /** What the file was last changed by in the thread: a new one reads it again, from its first page. */
  version: string
  onClose: () => void
  /** Opens it in the person's editor; without it, there is no such button. */
  onOpen?: () => void
}) {
  const { client } = useServices()
  const cache = useQueryClient()
  // Read by which file it is, where the card said; otherwise by its path.
  const source = doc.source ?? doc.path ?? ''
  // Where each page after the first starts, as the person asked for them; none again at a new version.
  const [asked, setAsked] = useState<{ readonly version: string; readonly after: readonly TablePlace[] }>({ version, after: [] })
  const after = asked.version === version ? asked.after : []
  const pages = useQueries({
    queries: [null, ...after].map((at) => ({
      ...reads(client).table(threadId, source, version, at),
      // Its first page is read again as it opens, whatever was read before: the panel shows the file as it is now.
      ...(at === null ? { refetchOnMount: 'always' as const } : {}),
    })),
  })
  const read: TablePage[] = []
  for (const page of pages) {
    if (page.data === undefined) break
    read.push(page.data)
  }
  const first = read[0]
  const next = read.length === pages.length ? (read.at(-1)?.next ?? null) : null
  const rows = read.flatMap((page) => page.rows)
  const held = heldOf(first?.head.length ?? 0)
  const counted = useQuery({ ...reads(client).tableRows(threadId, source, version), enabled: first?.next != null })
  // Read to its end, it has the rows read; otherwise as many as were counted.
  const total = first === undefined ? undefined : read.length === pages.length && next === null ? rows.length : counted.data?.rows
  // What it showed last stands while a new version's first page and count are read, so nothing it showed goes blank or
  // loses its place: at first, what its card read; then each table it draws, kept as it draws it.
  const [shown, setShown] = useState<TableRef | undefined>(doc.table)
  const fresh: TableRef | undefined =
    first === undefined
      ? undefined
      : {
          head: first.head,
          rows: rows.length > held ? rows.slice(0, held) : rows,
          ...(total !== undefined ? { total } : counted.isPending && shown?.total !== undefined ? { total: shown.total } : {}),
        }
  if (fresh !== undefined && !drawn(shown, fresh)) setShown(fresh)
  const table = fresh ?? shown
  // Its first rows may read while a later one doesn't, which a later page or counting them finds.
  const failed =
    pages.find((page) => page.isError)?.error ??
    (counted.isError && refusedAs(counted.error, 'TableRefused', 'broken') ? counted.error : null)
  // A page still being read is more to come: nothing says the rows stop there while it is.
  const more = (next !== null || pages.some((page) => page.isPending)) && rows.length < held
  const nextByte = next?.byte
  const nextLine = next?.line
  const onMore = useCallback(() => {
    if (nextByte === undefined || nextLine === undefined) return
    setAsked((was) => {
      const list = was.version === version ? was.after : []
      return list.some((at) => at.byte === nextByte) ? was : { version, after: [...list, { byte: nextByte, line: nextLine }] }
    })
  }, [nextByte, nextLine, version])
  const [way, setWay] = useState<TableWay>('table')
  // Its source, as written, only once it is asked for: found where the thread's agent works, by its whole path, then read.
  const sourced = way === 'source' || failed !== null
  const whole = wholePath(source, worktree)
  const finding = useQuery({ ...foundRead(client, cache, threadId, null, [whole]), enabled: sourced })
  const located = finding.data?.get(whole)
  const file = located?.kind === 'file' && located.content === 'text' ? located : null
  const text = useQuery({
    queryKey: [...codeKeys.text(threadId, file?.path ?? '', null, null), version],
    queryFn: () => client.readCode({ threadId, path: file?.path ?? '' }),
    enabled: sourced && file !== null,
    staleTime: CODE_FRESH,
    gcTime: 5 * 60_000,
  })
  // Found as no file it can read (too large to show as written, or gone), or not read, it has no source to show.
  const unread = finding.isError || text.isError || (finding.data !== undefined && file === null)
  return (
    <TablePanel
      path={doc.path ?? source}
      {...(table === undefined ? {} : { table })}
      more={more}
      onMore={onMore}
      {...(failed === null ? {} : { error: messageOf(failed) })}
      {...(unread ? { source: null } : text.data === undefined ? {} : { source: text.data })}
      way={way}
      onWayChange={setWay}
      onClose={onClose}
      {...(onOpen === undefined ? {} : { onOpen })}
    />
  )
}

/** Whether a table kept is one drawn now: the same head, as many rows, the same last one, and the same count. */
const drawn = (kept: TableRef | undefined, now: TableRef) =>
  kept !== undefined &&
  kept.head === now.head &&
  kept.rows.length === now.rows.length &&
  kept.rows.at(-1) === now.rows.at(-1) &&
  kept.total === now.total
