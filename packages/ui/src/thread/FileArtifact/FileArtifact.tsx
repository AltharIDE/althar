import { useId, type ReactNode } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { ActionButton } from '../../primitives/ActionButton/ActionButton'
import { Path } from '../../primitives/Path/Path'
import { CopyButton, type CopyButtonText } from '../../primitives/CopyButton/CopyButton'
import { Problem } from '../../primitives/Problem/Problem'
import { Skeleton } from '../../primitives/Skeleton/Skeleton'
import { Markdown } from '../Markdown/Markdown'
import { useThreadShell, type TableRef } from '../Shell/Shell'
import { columnsOf } from '../Table/columns'
import { Table } from '../Table/Table'
import s from './FileArtifact.module.css'

export interface FileArtifactText {
  lines: (n: number) => string
  open: string
  readMore: string
  /** Opens one shown in the side panel with no preview here: a PDF, a workbook, a film. */
  view: string
  /** A file with nothing in it. */
  empty: string
  /** A table's rows and columns past those its preview shows. */
  moreRows: (n: number) => string
  moreColumns: (n: number) => string
  /** The preview's table, for assistive technology. */
  firstRows: string
  copy?: Partial<CopyButtonText>
}

export const fileArtifactText: FileArtifactText = {
  lines: (n) => (n === 1 ? '1 line' : `${n.toLocaleString('en')} lines`),
  open: 'Open in editor',
  readMore: 'Read in the panel',
  view: 'View',
  empty: 'Empty file',
  moreRows: (n) => (n === 1 ? '1 more row' : `${n.toLocaleString('en')} more rows`),
  moreColumns: (n) => (n === 1 ? '1 more column' : `${n.toLocaleString('en')} more columns`),
  firstRows: 'First rows',
}

/** How much of a table its preview shows: its first rows, and its first columns. */
const PREVIEW_ROWS = 5
const PREVIEW_COLUMNS = 6

export type FileArtifactProps = RootProps<
  'article',
  {
    path: string
    /** Where the host reads it from, where that isn't its path as shown: handed to the side panel with it. */
    source?: string
    /** What kind of file: Markdown, CSV. */
    kind: string
    size?: string
    lines?: number
    /** Its contents, as markdown: the preview, and what the panel shows. Without it, there is no preview. */
    body?: string
    /**
     * Its rows, for a CSV or TSV, as far as they were read: its first few show as a small table in place of a
     * document's preview, with how many more there are, and the panel shows them all. Given with `error`, it is one
     * that doesn't read as a table: what is wrong opens it in the panel, to its source.
     */
    table?: TableRef
    /**
     * A table's rows are still being counted: the line under its preview keeps its place until they are, so nothing
     * moves as the count comes. On while its `total` is undefined, unless they can't be counted.
     */
    counting?: boolean
    /** Its contents are still being read: the preview's place shows, without words. */
    loading?: boolean
    /** Its contents couldn't be read, in words: shown where the preview would be. */
    error?: string
    /** Its kind shows in the side panel and has no preview here, as a PDF or a film: the whole card opens it there. */
    shows?: boolean
    /** How many blocks the preview shows. */
    preview?: number
    /** Open it in the editor. Without it, there is no Open. */
    onOpen?: () => void
    text?: Partial<FileArtifactText>
  }
>

/**
 * A file it wrote: what it is, where it lives, how big, and a way in. A
 * document's preview opens it in the side panel when the shell can open
 * documents; the whole preview is the button's target, though the button
 * holds only its words. A file with nothing to preview is its head alone.
 */
export function FileArtifact({
  path,
  source,
  kind,
  size,
  lines,
  body,
  table,
  counting = table?.total === undefined,
  loading = false,
  error,
  shows = false,
  preview = 4,
  onOpen,
  text,
  className,
  ...rest
}: FileArtifactProps) {
  const t = { ...fileArtifactText, ...text }
  const { openDoc, openFile } = useThreadShell()
  const titleId = useId()
  const name = path.split('/').pop() ?? path
  const tabled = table !== undefined && table.head.length > 0 && !loading && error === undefined
  // A table that doesn't read as one opens all the same, to its source under what is wrong.
  const unread = table !== undefined && !loading && error !== undefined
  const readable = unread || ((tabled || (body !== undefined && body.trim() !== '')) && !loading && error === undefined)
  const facts = [kind, size, lines === undefined ? undefined : t.lines(lines)].filter((fact) => fact !== undefined)
  let more: ReactNode = null
  if (openDoc && readable)
    more = (
      <button
        type="button"
        className={s.more}
        aria-describedby={titleId}
        onClick={() =>
          openDoc({
            path,
            ...(source === undefined ? {} : { source }),
            body: table === undefined ? (body ?? '') : '',
            ...(table === undefined ? {} : { table }),
          })
        }
      >
        <span className={s.pill}>
          {t.readMore}
          <Icon name="arrow" size={11} />
        </span>
      </button>
    )
  const viewed = shows && openFile !== undefined
  return (
    <article className={cx(s.art, viewed && s.viewed, className)} aria-labelledby={titleId} {...rest}>
      <div className={s.head}>
        <span className={s.icon}>
          <Icon name="file" size={14} />
        </span>
        <span className={s.main}>
          <span className={s.title} id={titleId}>
            {name}
          </span>
          <span className={s.meta}>
            {path.length > name.length && (
              <>
                <span className={s.dir}>
                  <Path path={path.slice(0, -name.length)} />
                </span>
                <span className={s.sep}> · </span>
              </>
            )}
            <span className={s.facts}>{facts.join(' · ')}</span>
          </span>
        </span>
        <span className={s.actions}>
          {viewed && (
            <button
              type="button"
              className={s.view}
              aria-describedby={titleId}
              onClick={() => openFile({ path, ...(source === undefined ? {} : { source }) })}
            >
              <span>{t.view}</span>
              <Icon name="arrow" size={11} />
            </button>
          )}
          {readable && table === undefined && body !== undefined && <CopyButton value={body} text={t.copy} />}
          {onOpen && (
            <ActionButton icon="external" onClick={onOpen}>
              {t.open}
            </ActionButton>
          )}
        </span>
      </div>
      {loading ? (
        <div className={cx(s.preview, s.reading)} aria-busy="true">
          <Skeleton width="48%" height={11} />
          <Skeleton width="92%" />
          <Skeleton width="86%" />
        </div>
      ) : error !== undefined ? (
        unread && openDoc ? (
          <div className={cx(s.preview, s.tabled, s.opens)}>
            <Problem size="small" className={s.failed}>
              {error}
            </Problem>
            {more}
          </div>
        ) : (
          <Problem size="small" className={s.failed}>
            {error}
          </Problem>
        )
      ) : table !== undefined ? (
        tabled ? (
          <div className={cx(s.preview, s.tabled, openDoc && s.opens)}>
            <TablePreview table={table} counting={counting} text={t} />
            {more}
          </div>
        ) : (
          <p className={s.said}>{t.empty}</p>
        )
      ) : body === undefined ? null : body.trim() === '' ? (
        <p className={s.said}>{t.empty}</p>
      ) : (
        <div className={cx(s.preview, openDoc && s.opens)}>
          <div className={s.fade}>
            <Markdown source={body} to={preview} headingLevel={4} />
          </div>
          {more}
        </div>
      )}
    </article>
  )
}

/** A table's first rows and columns, and a quiet line under them saying how many more there are, once they are counted. */
function TablePreview({ table, counting, text: t }: { table: TableRef; counting: boolean; text: FileArtifactText }) {
  const head = table.head.slice(0, PREVIEW_COLUMNS)
  const rows = table.rows.slice(0, PREVIEW_ROWS).map((row) => row.slice(0, PREVIEW_COLUMNS))
  const columns = columnsOf(head, rows, { least: 3, most: 24 })
  const wide = Math.max(table.head.length, ...table.rows.slice(0, PREVIEW_ROWS).map((row) => row.length))
  const left = [
    table.total === undefined || table.total <= rows.length ? undefined : t.moreRows(table.total - rows.length),
    wide <= head.length ? undefined : t.moreColumns(wide - head.length),
  ].filter((fact) => fact !== undefined)
  // Rows not yet counted keep the line's place, so nothing moves as the count comes.
  return (
    <>
      <Table
        head={head}
        rows={rows}
        rowHeaders={false}
        widths={columns.widths}
        align={columns.align}
        fit
        tabIndex={-1}
        className={s.table}
        text={{ label: t.firstRows }}
      />
      {(left.length > 0 || counting) && <p className={s.left}>{counting ? '\u00a0' : left.join(' · ')}</p>}
    </>
  )
}
