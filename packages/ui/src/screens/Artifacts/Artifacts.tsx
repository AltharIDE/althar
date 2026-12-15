import { Fragment, type ReactNode, useEffect, useId, useMemo, useRef, useState } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import type { IconName } from '../../foundations/Icon/icons'
import { keys, modKey, primaryDown } from '../../foundations/keys'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { Button } from '../../primitives/Button/Button'
import { Dialog } from '../../primitives/Dialog/Dialog'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { LiveDot } from '../../primitives/LiveDot/LiveDot'
import { Heading, type HeadingLevel } from '../../primitives/Heading/Heading'
import { Kbd } from '../../primitives/Kbd/Kbd'
import { Menu, MenuCheckboxItem, MenuItem, MenuRadioGroup, MenuRadioItem, MenuSeparator } from '../../primitives/Menu/Menu'
import { Segmented } from '../../primitives/Segmented/Segmented'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import { type CanvasKind, canvasKindWords } from '../../thread/Canvas/canvas'
import s from './Artifacts.module.css'
import { fuzzy, hitsIn } from './fuzzy'

/*
 * A project's Artifacts view (ADR-104): what its agents made to keep, every
 * lead's and the coordinator's together, as cards with a picture of each, or
 * as one table. Canvases are its first kind; more join later. Its header is
 * one row: the title, then a field that finds fuzzily as you type, dropping
 * the best matches under it to open by key, the cards behind narrowing too;
 * the kind, where there is more than one; View, the cards' order and Filter
 * (saved to a repository, with open comments); and cards or the table. The
 * table's columns sort it, by when each was last updated unless the person
 * says, and while something is typed the cards put the best match first. One pressed opens where its host opens it; ⋯, on a card pointed at
 * or pressed with the other button, offers what else it can be asked: open,
 * save to a repository, download, mark as seen. Every card is the same size:
 * its picture, its title and one row of facts, comments and git quiet at its
 * end. One that finished something you haven't opened says so in violet,
 * where its versions are ("v2 new"), until you open it; back here, the words
 * morph back to its versions. Empty, a wall of faint
 * drawings of what agents draw stands where they will be and fades out, with
 * what will be here where it thins.
 */

export interface ArtifactsText {
  title: string
  table: string
  kind: string
  /** The kind menu's choice of every kind. */
  all: string
  /** Each kind, as the kind menu names those of it. */
  kindsOf: Readonly<Record<CanvasKind, string>>
  search: string
  /** The field's ×. */
  clear: string
  /** The best matches dropped under the field as you type. */
  found: string
  /** The order while something is typed: the best match first. */
  best: string
  /** The menu of the order and Filter, and how many filters are on. */
  view: string
  filters: (n: number) => string
  columns: Readonly<Record<SortKey, string>>
  none: string
  noMatch: (words: string) => string
  emptyTitle: string
  empty: string
  kinds: Readonly<Record<CanvasKind, string>>
  layout: string
  cards: string
  list: string
  filter: string
  saved: string
  commented: string
  sort: string
  sorts: Readonly<Record<'updated' | 'title' | 'comments', string>>
  versions: (n: number) => string
  openComments: (n: number) => string
  inGit: (path: string) => string
  savingTo: (path: string) => string
  saveFailed: string
  /** An artifact its own chat is still drawing the first version of. */
  drawing: string
  /** One whose chat stopped before publishing a first version. */
  undrawn: string
  /** Its latest version is new to you: its number, or 1 for a first. */
  fresh: (version: number) => string
  /** ⋯ and what it offers. */
  more: string
  open: string
  saveTo: string
  download: string
  markSeen: string
  /** ⋯'s Delete, and what it asks first. */
  delete: string
  deleteTitle: (title: string) => string
  deleteWords: string
  deleteDrawing: string
  deleteInGit: (path: string) => string
  cancel: string
  confirmDelete: string
}

export const artifactsText: ArtifactsText = {
  title: 'Artifacts',
  table: 'The project’s artifacts',
  kind: 'Kind',
  all: 'All kinds',
  kindsOf: {
    boards: 'Boards',
    html: 'Pages',
    markdown: 'Documents',
    mermaid: 'Diagrams',
    svg: 'Drawings',
    picture: 'Pictures',
    file: 'Files',
  },
  search: 'Find an artifact',
  clear: 'Clear',
  found: 'Best matches',
  best: 'Best match',
  view: 'View',
  filters: (n) => (n === 1 ? '1 filter' : `${n} filters`),
  columns: { title: 'Name', kind: 'Kind', versions: 'Versions', comments: 'Comments', by: 'Made by', updated: 'Updated' },
  none: 'none',
  noMatch: (words) => `Nothing matches “${words}”.`,
  emptyTitle: 'No artifacts yet',
  empty: 'Mockups, diagrams and charts your agents draw are kept here.',
  kinds: canvasKindWords,
  layout: 'Show as',
  cards: 'Cards',
  list: 'List',
  filter: 'Filter',
  saved: 'Saved to a repository',
  commented: 'With open comments',
  sort: 'Sort',
  sorts: { updated: 'Updated', title: 'Name', comments: 'Open comments' },
  versions: (n) => (n === 1 ? '1 version' : `${n} versions`),
  openComments: (n) => (n === 1 ? '1 open comment' : `${n} open comments`),
  inGit: (path) => `In git at ${path}`,
  savingTo: (path) => `Saving to ${path}`,
  saveFailed: 'Saving failed',
  drawing: 'Drawing the first version',
  undrawn: 'Not drawn yet',
  fresh: (version) => (version > 1 ? `v${version} new` : 'New'),
  more: 'More',
  open: 'Open',
  saveTo: 'Save to repo…',
  download: 'Download…',
  markSeen: 'Mark as seen',
  delete: 'Delete…',
  deleteTitle: (title) => `Delete “${title}”?`,
  deleteWords: 'Its versions and comments go with it. This can’t be undone.',
  deleteDrawing: 'Its chat stops. This can’t be undone.',
  deleteInGit: (path) => `The copy in ${path} stays in git.`,
  cancel: 'Cancel',
  confirmDelete: 'Delete',
}

/** An artifact as its row shows it. Today every one is a canvas. */
export interface ArtifactRow {
  readonly id: string
  readonly name: string
  readonly title: string
  /** How a canvas is drawn: a document, a diagram, a drawing, a picture or a page. */
  readonly kind: CanvasKind
  /** Its latest version, which is how many it has. */
  readonly version: number
  /** Who made its latest version: “Lead of Redesign sign-in”, “Coordinator”; empty where that goes without saying, and its card has no line for it. */
  readonly by: string
  /** When, in a few words: “4m ago”; and as a time, to sort by. */
  readonly when: string
  readonly at: string
  readonly openComments: number
  /** A picture of it as drawn, where there is one: its card shows it, else a drawing of its kind. */
  readonly picture?: string | null
  /** Where it is saved in git, where it is: the folder in its repository, and how its last save went. */
  readonly saved?: { readonly repository: string; readonly path: string; readonly state: 'saving' | 'saved' | 'failed' } | null
  /** Its own chat is drawing its first version: it has no version, picture or kind of its own yet. */
  readonly drawing?: boolean
  /** With drawing: its chat isn't at it, having stopped or failed before publishing. */
  readonly stalled?: boolean
  /** Its latest version came after you last opened it: new to you. */
  readonly fresh?: boolean
}

/** What the table sorts by: a column. */
export type SortKey = 'title' | 'kind' | 'versions' | 'comments' | 'by' | 'updated'

interface Sort {
  readonly key: SortKey
  readonly descending: boolean
}

/** Each kind's glyph, so a column of them is read at a glance. */
const GLYPHS: Readonly<Record<CanvasKind, IconName>> = {
  markdown: 'file',
  mermaid: 'canvas',
  svg: 'canvas',
  picture: 'image',
  file: 'file',
  html: 'globe',
  boards: 'boards',
}

/* ——— None yet: what agents draw, small and faint, a wall of them ——— */

const Mockup = () => (
  <svg viewBox="0 0 120 84">
    <rect x="10" y="10" width="100" height="8" rx="2" className={s.ink2} />
    <rect x="10" y="26" width="46" height="48" rx="3" className={s.ink1} />
    <rect x="64" y="26" width="46" height="6" rx="2" className={s.ink2} />
    <rect x="64" y="38" width="38" height="6" rx="2" className={s.ink2} />
    <rect x="64" y="60" width="28" height="12" rx="3" className={s.ink3} />
  </svg>
)
const Diagram = () => (
  <svg viewBox="0 0 120 84">
    <rect x="8" y="14" width="32" height="18" rx="4" className={s.ink1} />
    <rect x="80" y="14" width="32" height="18" rx="4" className={s.ink1} />
    <rect x="44" y="54" width="32" height="18" rx="4" className={s.ink3} />
    <path d="M40 23 H80 M24 32 L52 54 M96 32 L68 54" className={s.stroke} />
  </svg>
)
const Chart = () => (
  <svg viewBox="0 0 120 84">
    <path d="M12 74 H108" className={s.stroke} />
    <rect x="18" y="46" width="12" height="28" rx="2" className={s.ink1} />
    <rect x="38" y="34" width="12" height="40" rx="2" className={s.ink1} />
    <rect x="58" y="50" width="12" height="24" rx="2" className={s.ink1} />
    <rect x="78" y="22" width="12" height="52" rx="2" className={s.ink3} />
    <rect x="96" y="30" width="12" height="44" rx="2" className={s.ink1} />
  </svg>
)
const Document = () => (
  <svg viewBox="0 0 120 84">
    <rect x="14" y="12" width="56" height="8" rx="2" className={s.ink3} />
    <rect x="14" y="28" width="92" height="5" rx="2" className={s.ink2} />
    <rect x="14" y="38" width="84" height="5" rx="2" className={s.ink2} />
    <rect x="14" y="48" width="90" height="5" rx="2" className={s.ink2} />
    <rect x="14" y="62" width="60" height="5" rx="2" className={s.ink2} />
  </svg>
)
const Picture = () => (
  <svg viewBox="0 0 120 84">
    <rect x="10" y="10" width="100" height="64" rx="4" className={s.ink1} />
    <circle cx="86" cy="28" r="7" className={s.ink3} />
    <path d="M10 74 L44 40 L66 60 L80 48 L110 74 Z" className={s.ink2} />
  </svg>
)
const Sequence = () => (
  <svg viewBox="0 0 120 84">
    <path d="M30 12 V72 M90 12 V72" className={s.stroke} />
    <path d="M30 26 H88 M90 44 H32 M30 60 H88" className={s.stroke} />
    <rect x="20" y="8" width="20" height="8" rx="2" className={s.ink3} />
    <rect x="80" y="8" width="20" height="8" rx="2" className={s.ink1} />
  </svg>
)

const DRAWINGS = [Mockup, Diagram, Chart, Document, Picture, Sequence]

/** What a card shows of a kind with no picture of its own yet. */
const DRAWING_OF: Readonly<Record<CanvasKind, () => ReactNode>> = {
  boards: Mockup,
  html: Mockup,
  markdown: Document,
  mermaid: Diagram,
  svg: Chart,
  picture: Picture,
  file: Document,
}

/** Three rows of six, each row shifted two along, so no column repeats down the wall. */
const WALL = Array.from({ length: 18 }, (_, i) => DRAWINGS[(i * 5 + Math.floor(i / 6) * 2) % DRAWINGS.length]!)

/** The order the kinds are offered in, where the project has them. */
const KINDS: ReadonlyArray<CanvasKind> = ['boards', 'html', 'markdown', 'mermaid', 'svg', 'picture', 'file']

/** Numbers and times start newest or largest first; words start at A. */
const FIRST_DESCENDING: ReadonlySet<SortKey> = new Set(['versions', 'comments', 'updated'])

/**
 * The rows shown: of the kind chosen, matching the words fuzzily, in the order asked; or, with `best`, while something
 * is typed, the best match first (the cards, and the matches under the field; the table keeps its columns' order).
 */
export const shownRows = (
  rows: ReadonlyArray<ArtifactRow>,
  kind: CanvasKind | 'all',
  words: string,
  sort: Sort,
  kinds: Readonly<Record<CanvasKind, string>> = canvasKindWords,
  best = false,
): ReadonlyArray<ArtifactRow> => {
  const value = (row: ArtifactRow): string | number => {
    switch (sort.key) {
      case 'title':
        return row.title.toLowerCase()
      case 'kind':
        return kinds[row.kind]
      case 'versions':
        return row.version
      case 'comments':
        return row.openComments
      case 'by':
        return row.by.toLowerCase()
      case 'updated':
        return row.at
    }
  }
  const asked = words.trim() !== ''
  return rows
    .filter((row) => kind === 'all' || row.kind === kind)
    .flatMap((row) => {
      const found = asked ? fuzzy(words, row) : null
      return asked && found === null ? [] : [{ row, score: found?.score ?? 0 }]
    })
    .toSorted((a, b) => {
      if (best && asked && a.score !== b.score) return b.score - a.score
      const x = value(a.row)
      const y = value(b.row)
      const order = x < y ? -1 : x > y ? 1 : 0
      return sort.descending ? -order : order
    })
    .map((one) => one.row)
}

/** A title, the letters typed in it marked: runs of them, cut where they are, so a letter of two code units stays whole. */
function Marked({ title, words }: { title: string; words: string }) {
  const hits = hitsIn(words, title)
  if (hits.size === 0) return <>{title}</>
  // By code points, as the hits are counted, so a title with an emoji is marked where it matched.
  const points = [...title]
  const runs: Array<{ at: number; text: string; hit: boolean }> = []
  for (let at = 0; at < points.length; at++) {
    const hit = hits.has(at)
    const last = runs.at(-1)
    if (last !== undefined && last.hit === hit) last.text += points[at]
    else runs.push({ at, text: points[at] ?? '', hit })
  }
  return (
    <>
      {runs.map((run) =>
        run.hit ? (
          <mark key={run.at} className={s.hit}>
            {run.text}
          </mark>
        ) : (
          <Fragment key={run.at}>{run.text}</Fragment>
        ),
      )}
    </>
  )
}

/** How the artifacts show: as cards, each with its picture, or as the table. */
export type ArtifactsLayout = 'cards' | 'list'

/** What Filter keeps: those saved to a repository, those with open comments. */
export interface ArtifactsFilter {
  readonly saved: boolean
  readonly commented: boolean
}

export const filtered = (rows: ReadonlyArray<ArtifactRow>, filter: ArtifactsFilter) =>
  rows.filter((row) => (!filter.saved || (row.saved ?? null) !== null) && (!filter.commented || row.openComments > 0))

const NO_FILTER: ArtifactsFilter = { saved: false, commented: false }

export type ArtifactsProps = RootProps<
  'div',
  {
    canvases: ReadonlyArray<ArtifactRow>
    onOpen: (artifact: ArtifactRow) => void
    /** ⋯'s other asks, each offered where the host takes it: open it to save to a repository, or to download. */
    onSaveTo?: (artifact: ArtifactRow) => void
    onDownload?: (artifact: ArtifactRow) => void
    /** Marks one new to you seen, without opening it. */
    onSeen?: (artifact: ArtifactRow) => void
    /** Deletes one, once the person has said so in the warning. */
    onDelete?: (artifact: ArtifactRow) => void
    /** Cards or the table: as it starts, or held by the host where it says when it changes. */
    layout?: ArtifactsLayout
    onLayout?: (layout: ArtifactsLayout) => void
    /** What Filter keeps: as it starts, or held by the host where it says when it changes. */
    filter?: ArtifactsFilter
    onFilter?: (filter: ArtifactsFilter) => void
    /** The artifact open, drawn by the host: it takes the view. */
    open?: ReactNode
    error?: string
    headingLevel?: HeadingLevel
    text?: Partial<ArtifactsText>
  }
>

export function Artifacts({
  canvases,
  onOpen,
  onSaveTo,
  onDownload,
  onSeen,
  onDelete,
  layout: givenLayout,
  onLayout,
  filter: givenFilter,
  onFilter,
  open,
  error,
  headingLevel = 1,
  text,
  className,
  ...rest
}: ArtifactsProps) {
  const t = { ...artifactsText, ...text }
  const [kind, setKind] = useState<CanvasKind | 'all'>('all')
  const [words, setWords] = useState('')
  const [sort, setSort] = useState<Sort>({ key: 'updated', descending: true })
  // While something is typed, the cards put the best match first, until another order is picked in View.
  const [bestFirst, setBestFirst] = useState(true)
  const [ownLayout, setLayout] = useState<ArtifactsLayout>(givenLayout ?? 'cards')
  const [ownFilter, setFilter] = useState<ArtifactsFilter>(givenFilter ?? NO_FILTER)
  const layout = onLayout !== undefined && givenLayout !== undefined ? givenLayout : ownLayout
  const filter = onFilter !== undefined && givenFilter !== undefined ? givenFilter : ownFilter
  const present = useMemo(() => KINDS.filter((one) => canvases.some((row) => row.kind === one)), [canvases])
  // A kind no artifact has any longer shows nothing: back to all of them.
  const chosen = kind === 'all' || present.includes(kind) ? kind : 'all'
  // The best match first, for the cards and the matches under the field; the table keeps its columns' order.
  const ranked = useMemo(
    () => filtered(shownRows(canvases, chosen, words, sort, t.kinds, true), filter),
    [canvases, chosen, words, sort, t.kinds, filter],
  )
  const ordered = useMemo(
    () => filtered(shownRows(canvases, chosen, words, sort, t.kinds), filter),
    [canvases, chosen, words, sort, t.kinds, filter],
  )
  const rows = layout === 'cards' && bestFirst ? ranked : ordered
  const lay = (next: ArtifactsLayout) => {
    setLayout(next)
    onLayout?.(next)
  }
  const narrow = (next: ArtifactsFilter) => {
    setFilter(next)
    onFilter?.(next)
  }
  // One new to you, opened: back here, its card shows what was new a beat longer, then morphs back to its versions.
  const [settling, setSettling] = useState<ReadonlySet<string>>(new Set())
  const openRow = (row: ArtifactRow) => {
    if (row.fresh === true) setSettling((was) => new Set([...was, row.id]))
    onOpen(row)
  }
  const settled = (id: string) => setSettling((was) => (was.has(id) ? new Set([...was].filter((one) => one !== id)) : was))
  // The one a person asked to delete, while the warning asks whether they mean it.
  const [doomed, setDoomed] = useState<ArtifactRow | null>(null)
  const asks: CardAsks = {
    onOpen: openRow,
    ...(onSaveTo === undefined ? {} : { onSaveTo }),
    ...(onDownload === undefined ? {} : { onDownload }),
    ...(onSeen === undefined ? {} : { onSeen }),
    ...(onDelete === undefined ? {} : { onDelete: setDoomed }),
  }

  if (open !== undefined && open !== null && open !== false)
    return (
      <div className={cx(s.view, s.opened, className)} {...rest}>
        {open}
      </div>
    )
  const none = canvases.length === 0
  const sortBy = (key: SortKey) =>
    setSort((was) => (was.key === key ? { key, descending: !was.descending } : { key, descending: FIRST_DESCENDING.has(key) }))
  const header = (key: SortKey, numeric = false, className?: string) => (
    <th
      scope="col"
      className={cx(numeric && s.num, className)}
      aria-sort={sort.key === key ? (sort.descending ? 'descending' : 'ascending') : 'none'}
    >
      <button type="button" className={cx(s.sort, sort.key === key && s.sorted)} onClick={() => sortBy(key)}>
        {t.columns[key]}
        <span className={s.arrow} aria-hidden="true">
          {sort.key === key ? (sort.descending ? '↓' : '↑') : ''}
        </span>
      </button>
    </th>
  )
  return (
    <div className={cx(s.view, className)} {...rest}>
      {doomed !== null && (
        <Dialog
          title={t.deleteTitle(doomed.title)}
          description={[
            doomed.drawing === true ? t.deleteDrawing : t.deleteWords,
            ...((doomed.saved ?? null) === null ? [] : [t.deleteInGit(`${doomed.saved?.repository}/${doomed.saved?.path}`)]),
          ].join(' ')}
          width={440}
          onClose={() => setDoomed(null)}
          actions={
            <>
              <Button onClick={() => setDoomed(null)}>{t.cancel}</Button>
              <Button
                variant="danger"
                onClick={() => {
                  setDoomed(null)
                  onDelete?.(doomed)
                }}
              >
                {t.confirmDelete}
              </Button>
            </>
          }
        />
      )}
      <div className={s.column}>
        <header className={s.head}>
          <Heading level={headingLevel} className={s.title}>
            {t.title}
          </Heading>
          {!none && (
            <span className={s.headEnd}>
              <Spotlight
                t={t}
                words={words}
                onWords={(next) => {
                  setWords(next)
                  // A search started afresh puts the best match first again.
                  if (next.trim() === '') setBestFirst(true)
                }}
                found={ranked.slice(0, 6)}
                onOpen={openRow}
              />
              {present.length > 1 && (
                <Menu
                  label={t.kind}
                  align="end"
                  trigger={
                    <Button variant="quiet" size="small" trailingIcon="chevronD">
                      {chosen === 'all' ? t.all : t.kindsOf[chosen]}
                    </Button>
                  }
                >
                  <MenuRadioGroup label={t.kind} value={chosen} onChange={(one) => setKind(one as CanvasKind | 'all')}>
                    {(['all', ...present] as const).map((one) => (
                      <MenuRadioItem
                        key={one}
                        value={one}
                        hint={one === 'all' ? canvases.length : canvases.filter((row) => row.kind === one).length}
                      >
                        {one === 'all' ? t.all : t.kindsOf[one]}
                      </MenuRadioItem>
                    ))}
                  </MenuRadioGroup>
                </Menu>
              )}
              <ViewMenu
                t={t}
                layout={layout}
                typing={words.trim() !== ''}
                best={bestFirst}
                onBest={() => setBestFirst(true)}
                sort={sort}
                onSort={(next) => {
                  setBestFirst(false)
                  setSort(next)
                }}
                filter={filter}
                onFilter={narrow}
              />
              <Segmented
                label={t.layout}
                value={layout}
                onChange={lay}
                options={[
                  { value: 'cards', label: t.cards, icon: 'boards', tooltip: { label: t.cards } },
                  { value: 'list', label: t.list, icon: 'list', tooltip: { label: t.list } },
                ]}
              />
            </span>
          )}
        </header>
        {error !== undefined && <p className={s.error}>{error}</p>}
        {none ? (
          <div className={s.empty}>
            <div className={s.wall} aria-hidden="true">
              {WALL.map((Drawing, i) => (
                <span key={i} className={s.tile}>
                  <Drawing />
                </span>
              ))}
            </div>
            <p className={s.emptyWords}>
              <span className={s.emptyTitle}>{t.emptyTitle}</span>
              {t.empty}
            </p>
          </div>
        ) : (
          <>
            {layout === 'cards' ? (
              rows.length === 0 ? (
                <p className={s.noMatchLine}>{t.noMatch(words.trim())}</p>
              ) : (
                <ul className={s.cards} aria-label={t.table}>
                  {rows.map((row) => (
                    <li key={row.id} className={s.cardPlace}>
                      <Card row={row} t={t} words={words} asks={asks} settling={settling.has(row.id)} onSettled={() => settled(row.id)} />
                    </li>
                  ))}
                </ul>
              )
            ) : (
              <table className={s.table} aria-label={t.table}>
                <thead>
                  <tr>
                    {header('title')}
                    {header('kind', false, s.wide)}
                    {header('versions', true, s.wide)}
                    {header('comments', true)}
                    {header('by', false, s.wide)}
                    {header('updated', true)}
                  </tr>
                </thead>
                <tbody>
                  {rows.length === 0 ? (
                    <tr>
                      <td colSpan={6} className={s.noMatch}>
                        {t.noMatch(words.trim())}
                      </td>
                    </tr>
                  ) : (
                    rows.map((row) => (
                      <tr key={row.id} className={s.row} onClick={() => openRow(row)}>
                        <td>
                          <span className={s.name}>
                            <span className={s.glyph} aria-hidden="true">
                              <Icon name={GLYPHS[row.kind]} size={14} />
                              {row.fresh === true && <span className={s.glyphFresh} />}
                            </span>
                            <span className={s.words}>
                              {/* The row opens it; this is its way in from the keyboard, and its name to assistive technology. */}
                              <button type="button" className={s.open} onClick={(e) => (e.stopPropagation(), openRow(row))}>
                                <Marked title={row.title} words={words} />
                                {row.fresh === true && <VisuallyHidden>, {t.fresh(row.version)}</VisuallyHidden>}
                              </button>
                              <span className={s.slug}>{row.name}</span>
                            </span>
                          </span>
                        </td>
                        <td className={s.wide}>
                          {row.drawing === true ? (row.stalled === true ? t.undrawn : t.drawing) : t.kinds[row.kind]}
                        </td>
                        <td className={cx(s.num, s.wide)}>{row.drawing === true ? '' : row.version}</td>
                        <td className={s.num}>
                          {row.openComments === 0 ? (
                            <span className={s.zero} aria-label={t.none}>
                              —
                            </span>
                          ) : (
                            <span className={s.comments}>{row.openComments}</span>
                          )}
                        </td>
                        <td className={cx(s.by, s.wide)}>{row.by}</td>
                        <td className={cx(s.num, s.when)}>{row.when}</td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            )}
          </>
        )}
      </div>
    </div>
  )
}

/**
 * The field, and as you type, the best matches dropped under it: ↑ and ↓ move through them, Return opens the one lit,
 * Escape puts them away (and, with them away, clears the words). The cards behind narrow as it is typed in too. ⌘F,
 * Ctrl+F elsewhere, comes to it from anywhere on the view.
 */
function Spotlight({
  t,
  words,
  onWords,
  found,
  onOpen,
}: {
  t: ArtifactsText
  words: string
  onWords: (words: string) => void
  /** The best matches, the best first. */
  found: ReadonlyArray<ArtifactRow>
  onOpen: (row: ArtifactRow) => void
}) {
  const input = useRef<HTMLInputElement>(null)
  const list = useId()
  const [focused, setFocused] = useState(false)
  const [away, setAway] = useState(false)
  const [at, setAt] = useState(0)
  const typing = words.trim() !== ''
  // Nothing found drops nothing: the cards say so, once.
  const open = focused && typing && !away && found.length > 0
  const lit = Math.min(at, Math.max(found.length - 1, 0))
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const field = input.current
      // Only while the view shows: a view kept behind another has no box.
      if (event.defaultPrevented || field === null || field.offsetParent === null) return
      if (!primaryDown(event) || event.altKey || event.shiftKey || event.key.toLowerCase() !== 'f') return
      event.preventDefault()
      field.focus()
      field.select()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
  const type = (next: string) => {
    onWords(next)
    setAway(false)
    setAt(0)
  }
  return (
    <span
      className={s.spot}
      onFocus={() => setFocused(true)}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setFocused(false)
      }}
    >
      <label className={s.search}>
        <Icon name="search" size={13} />
        <input
          ref={input}
          type="search"
          role="combobox"
          aria-expanded={open}
          aria-controls={list}
          aria-autocomplete="list"
          {...(open && found[lit] !== undefined ? { 'aria-activedescendant': `${list}-${lit}` } : {})}
          value={words}
          onChange={(event) => type(event.target.value)}
          onKeyDown={(event) => {
            // Mid-composition (an input method's candidates), the keys are the input method's: Return confirms a word.
            if (event.nativeEvent.isComposing) return
            if (event.key === 'Escape') {
              if (open) setAway(true)
              else if (words !== '') type('')
              else return
              event.preventDefault()
              event.stopPropagation()
            } else if (!open) {
              if (event.key === 'ArrowDown' && typing) {
                event.preventDefault()
                setAway(false)
              }
            } else if (event.key === 'ArrowDown') {
              event.preventDefault()
              setAt(Math.min(lit + 1, found.length - 1))
            } else if (event.key === 'ArrowUp') {
              event.preventDefault()
              setAt(Math.max(lit - 1, 0))
            } else if (event.key === 'Enter' && found[lit] !== undefined) {
              event.preventDefault()
              onOpen(found[lit])
            }
          }}
          placeholder={t.search}
          aria-label={t.search}
          autoComplete="off"
          spellCheck={false}
        />
        {words !== '' ? (
          <button type="button" className={s.clear} aria-label={t.clear} onClick={() => (type(''), input.current?.focus())}>
            <Icon name="close" size={11} />
          </button>
        ) : (
          !focused && <Kbd className={s.searchKey}>{modKey('F')}</Kbd>
        )}
      </label>
      {open && (
        <div className={s.found} id={list} role="listbox" aria-label={t.found}>
          {found.map((row, i) => (
            // A press opens; focus stays in the field, which owns the keys.
            <div
              key={row.id}
              id={`${list}-${i}`}
              role="option"
              aria-selected={i === lit}
              className={s.foundRow}
              onMouseMove={() => setAt(i)}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => onOpen(row)}
            >
              <span className={s.foundGlyph} aria-hidden="true">
                <Icon name={GLYPHS[row.kind]} size={13} />
              </span>
              <span className={s.foundTitle}>
                <Marked title={row.title} words={words} />
              </span>
              <span className={s.foundFacts}>
                {row.by !== '' && <span className={s.foundBy}>{row.by}</span>}
                <span className={s.foundWhen}>{row.when}</span>
              </span>
              <Kbd className={s.foundKey} aria-hidden="true">
                {keys.enter}
              </Kbd>
            </div>
          ))}
        </div>
      )}
    </span>
  )
}

/** The order the cards are in, and Filter, in one menu; the table orders itself by its columns, so it holds only Filter there. */
function ViewMenu({
  t,
  layout,
  typing,
  best,
  onBest,
  sort,
  onSort,
  filter,
  onFilter,
}: {
  t: ArtifactsText
  layout: ArtifactsLayout
  typing: boolean
  /** While something is typed, the best match first: a choice of its own, beside the orders. */
  best: boolean
  onBest: () => void
  sort: Sort
  onSort: (sort: Sort) => void
  filter: ArtifactsFilter
  onFilter: (filter: ArtifactsFilter) => void
}) {
  const filters = Number(filter.saved) + Number(filter.commented)
  const order = sort.key === 'title' || sort.key === 'comments' ? sort.key : 'updated'
  const cards = layout === 'cards'
  const ranked = typing && best
  const says = cards ? (ranked ? t.best : t.sorts[order]) : t.filter
  return (
    <Menu
      label={cards ? t.view : t.filter}
      align="end"
      trigger={
        <Button variant="quiet" size="small" trailingIcon="chevronD" aria-pressed={filters > 0}>
          {filters === 0 ? says : `${says} · ${cards ? t.filters(filters) : filters}`}
        </Button>
      }
    >
      {cards && (
        <>
          <MenuRadioGroup
            label={t.sort}
            value={ranked ? 'best' : order}
            onChange={(key) =>
              key === 'best' ? onBest() : onSort({ key: key as SortKey, descending: FIRST_DESCENDING.has(key as SortKey) })
            }
          >
            {typing && <MenuRadioItem value="best">{t.best}</MenuRadioItem>}
            {(['updated', 'title', 'comments'] as const).map((key) => (
              <MenuRadioItem key={key} value={key}>
                {t.sorts[key]}
              </MenuRadioItem>
            ))}
          </MenuRadioGroup>
          <MenuSeparator />
        </>
      )}
      <MenuCheckboxItem checked={filter.saved} onCheckedChange={(saved) => onFilter({ ...filter, saved })} keepOpen>
        {t.saved}
      </MenuCheckboxItem>
      <MenuCheckboxItem checked={filter.commented} onCheckedChange={(commented) => onFilter({ ...filter, commented })} keepOpen>
        {t.commented}
      </MenuCheckboxItem>
    </Menu>
  )
}

/** What a card's ⋯ offers, each where the host takes it. */
interface CardAsks {
  readonly onOpen: (row: ArtifactRow) => void
  readonly onSaveTo?: (row: ArtifactRow) => void
  readonly onDownload?: (row: ArtifactRow) => void
  readonly onSeen?: (row: ArtifactRow) => void
  readonly onDelete?: (row: ArtifactRow) => void
}

/**
 * An artifact as a card, every one the same size: a picture of it (or a
 * drawing of its kind), its title, and one row of facts: its kind and its
 * versions, or what is new to you, in violet; then, quiet at the row's end,
 * its open comments, a commit glyph where it is in git (where, in its
 * tooltip), and when. ⋯ shows over its picture while it is pointed at or
 * focused, and pressing it with the other button opens it too.
 */
function Card({
  row,
  t,
  words,
  asks,
  settling,
  onSettled,
}: {
  row: ArtifactRow
  t: ArtifactsText
  /** What is typed in the field, its letters marked in the title. */
  words: string
  asks: CardAsks
  /** Opened while new: shows what was new a beat longer, then morphs back to its versions. */
  settling: boolean
  onSettled: () => void
}) {
  const Drawing = DRAWING_OF[row.kind]
  const saved = row.saved ?? null
  const fresh = row.fresh === true
  const [marked, setMarked] = useState(fresh || settling)
  useEffect(() => {
    if (fresh) return setMarked(true)
    if (!marked) return
    const going = window.setTimeout(() => setMarked(false), 450)
    return () => window.clearTimeout(going)
  }, [fresh, marked])
  const [menu, setMenu] = useState(false)
  const where = saved === null ? '' : `${saved.repository}/${saved.path}`
  const gitSays =
    saved === null ? '' : saved.state === 'failed' ? t.saveFailed : saved.state === 'saving' ? t.savingTo(where) : t.inGit(where)
  return (
    <>
      <button
        type="button"
        className={s.card}
        onClick={() => asks.onOpen(row)}
        onContextMenu={(event) => {
          event.preventDefault()
          setMenu(true)
        }}
      >
        <span className={cx(s.cardPicture, row.drawing === true && row.stalled !== true && s.cardDrawn)} aria-hidden="true">
          {row.picture !== undefined && row.picture !== null ? (
            <img src={row.picture} alt="" draggable={false} />
          ) : (
            <span className={s.cardDrawing}>
              <Drawing />
            </span>
          )}
        </span>
        <span className={s.cardWords}>
          <span className={s.cardTitle}>
            <Marked title={row.title} words={words} />
          </span>
          <span className={s.cardFacts}>
            {row.drawing === true ? (
              row.stalled === true ? (
                <span>{t.undrawn}</span>
              ) : (
                <span className={s.cardLive}>
                  <LiveDot />
                  {t.drawing}
                </span>
              )
            ) : (
              <>
                <span className={s.cardKind}>
                  <Icon name={GLYPHS[row.kind]} size={12} />
                  {t.kinds[row.kind]}
                </span>
                {/* Its versions, or which is new to you: the two in one place, one showing. */}
                <span className={cx(s.cardVersions, marked && s.cardMarked)}>
                  <span
                    className={s.cardFresh}
                    aria-hidden={!marked}
                    onTransitionEnd={(event) => {
                      if (!marked && settling && event.propertyName === 'opacity' && event.target === event.currentTarget) onSettled()
                    }}
                  >
                    <span className={s.cardFreshDot} aria-hidden="true" />
                    {t.fresh(row.version)}
                  </span>
                  <span className={s.cardUsual} aria-hidden={marked}>
                    {t.versions(row.version)}
                  </span>
                </span>
              </>
            )}
            <span className={s.cardEnd}>
              {row.openComments > 0 && (
                <span className={s.cardComments} aria-label={t.openComments(row.openComments)}>
                  <Icon name="comment" size={12} />
                  {row.openComments}
                </span>
              )}
              {saved !== null && (
                <span
                  className={cx(s.cardGit, saved.state === 'saving' && s.cardGitSaving, saved.state === 'failed' && s.cardFailed)}
                  title={gitSays}
                >
                  <Icon name="commit" size={12} />
                  <VisuallyHidden>{gitSays}</VisuallyHidden>
                </span>
              )}
              <span className={s.cardWhen}>{row.when}</span>
            </span>
          </span>
        </span>
      </button>
      <span className={cx(s.cardMore, menu && s.cardMoreOpen)}>
        <Menu
          label={t.more}
          align="end"
          open={menu}
          onOpenChange={setMenu}
          trigger={<IconButton icon="more" label={t.more} size="small" />}
        >
          <MenuItem icon="expand" onSelect={() => asks.onOpen(row)}>
            {t.open}
          </MenuItem>
          {asks.onSaveTo !== undefined && row.drawing !== true && (
            <MenuItem icon="branch" onSelect={() => asks.onSaveTo?.(row)}>
              {t.saveTo}
            </MenuItem>
          )}
          {asks.onDownload !== undefined && row.drawing !== true && (
            <MenuItem icon="download" onSelect={() => asks.onDownload?.(row)}>
              {t.download}
            </MenuItem>
          )}
          {asks.onSeen !== undefined && fresh && (
            <>
              <MenuSeparator />
              <MenuItem icon="check" onSelect={() => asks.onSeen?.(row)}>
                {t.markSeen}
              </MenuItem>
            </>
          )}
          {asks.onDelete !== undefined && (
            <>
              <MenuSeparator />
              <MenuItem icon="remove" tone="danger" onSelect={() => asks.onDelete?.(row)}>
                {t.delete}
              </MenuItem>
            </>
          )}
        </Menu>
      </span>
    </>
  )
}
