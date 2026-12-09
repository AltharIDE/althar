import { Fragment, useEffect, useRef, useSyncExternalStore } from 'react'

import { Icon } from '@althar/ui/foundations'
import { Button, Kbd, Menu, MenuCheckboxItem, MenuRadioGroup, MenuRadioItem, MenuSeparator, Segmented } from '@althar/ui/primitives'
import type { ArtifactRow, ArtifactsFilter, ArtifactsLayout, ArtifactsText } from '@althar/ui/screens'

import { lab, usePick } from '../state.ts'
import s from './artifacts.module.css'

/*
 * 6 · The Artifacts header. Every direction finds as you type, fuzzily: the letters typed in order, anywhere in a name,
 * those starting words and running together counting most ("lpop" finds Load popover), what made it too ("usage"
 * finds the Usage lobby's lead's), the best first, the letters that matched darker on each card. One row of what
 * narrows them, never two.
 *
 * A · One row: the field, the kinds beside it, then Filter, the order and the layout at the end.
 * B · Search first: the field is the header's widest thing, the kinds inside its end, a count under it as you type.
 * C · Shelves: the kinds as tabs with how many each has, on the header's hairline; the field at the title's end.
 */

/* ---------- Finding fuzzily ---------- */

interface Found {
  readonly score: number
  /** Where in the title the letters typed are. */
  readonly hits: ReadonlyArray<number>
}

const startsWord = (text: string, at: number) => at === 0 || /[\s\-:/’'(]/.test(text[at - 1] ?? '')

/** The best place in `text` for `token`'s letters in order, from each place its first letter is; null where they aren't. */
const bestIn = (token: string, text: string): Found | null => {
  const lower = text.toLowerCase()
  let best: Found | null = null
  for (let from = lower.indexOf(token[0]!); from !== -1; from = lower.indexOf(token[0]!, from + 1)) {
    const hits = [from]
    let at = from
    for (const letter of token.slice(1)) {
      // A letter that starts a word soon after is worth reaching for; else the next one.
      const next = lower.indexOf(letter, at + 1)
      if (next === -1) {
        hits.length = 0
        break
      }
      let pick = next
      if (next !== at + 1)
        for (let k = next; k !== -1 && k < next + 12; k = lower.indexOf(letter, k + 1))
          if (startsWord(text, k)) {
            pick = k
            break
          }
      hits.push(pick)
      at = pick
    }
    if (hits.length !== token.length) continue
    let score = 0
    hits.forEach((hit, i) => {
      score += startsWord(text, hit) ? 10 : 1
      if (i > 0 && hit === hits[i - 1]! + 1) score += 6
      if (i > 0) score -= Math.min(hit - hits[i - 1]! - 1, 6) * 0.5
    })
    if (from === 0) score += 4
    if (best === null || score > best.score) best = { score, hits }
  }
  return best
}

/** A row's match for the words typed: every word's letters in its title, or else in its name or who made it. */
export const fuzzy = (words: string, row: Pick<ArtifactRow, 'title' | 'name' | 'by'>): Found | null => {
  const tokens = words.toLowerCase().split(/\s+/).filter(Boolean)
  let score = 0
  const hits: number[] = []
  for (const token of tokens) {
    const inTitle = bestIn(token, row.title)
    // Letters strewn far apart aren't a match: most of them start a word or follow the one before.
    if (inTitle !== null && inTitle.score >= token.length * 2.5) {
      score += inTitle.score
      hits.push(...inTitle.hits)
      continue
    }
    // Its name or who made it, by a word there that begins with what was typed.
    const elsewhere = `${row.name} ${row.by}`
      .toLowerCase()
      .split(/[\s\-:’']+/)
      .some((word) => word.startsWith(token))
    if (!elsewhere) return null
    score += 3
  }
  return { score, hits: [...new Set(hits)].sort((a, b) => a - b) }
}

/** The rows as each direction shows them: today's as they come; else matched fuzzily and the best first. */
export const labShownRows = <S,>(
  pick: string,
  shownRows: (rows: ReadonlyArray<ArtifactRow>, kind: never, words: string, sort: S, kinds: never) => ReadonlyArray<ArtifactRow>,
  rows: ReadonlyArray<ArtifactRow>,
  kind: never,
  words: string,
  sort: S,
  kinds: never,
): ReadonlyArray<ArtifactRow> => {
  if (pick === 'today') return shownRows(rows, kind, words, sort, kinds)
  const all = shownRows(rows, kind, '', sort, kinds)
  if (words.trim() === '') return all
  return all
    .map((row) => ({ row, found: fuzzy(words, row) }))
    .filter((one) => one.found !== null)
    .sort((a, b) => b.found!.score - a.found!.score)
    .map((one) => one.row)
}

/* ---------- The words typed, for the cards to mark ---------- */

let typed = ''
const heard = new Set<() => void>()
const typedStore = {
  get: () => typed,
  set: (words: string) => {
    if (words === typed) return
    typed = words
    for (const one of heard) one()
  },
  subscribe: (one: () => void) => {
    heard.add(one)
    return () => heard.delete(one)
  },
}

/** A card's title, the letters typed darker. */
export function LabMarked({ text }: { text: string }) {
  const pick = usePick('artifacts')
  const words = useSyncExternalStore(typedStore.subscribe, typedStore.get)
  if (pick === 'today' || words.trim() === '') return <>{text}</>
  const hits = new Set(fuzzy(words, { title: text, name: '', by: '' })?.hits ?? [])
  return (
    <>
      {[...text].map((letter, i) =>
        hits.has(i) ? (
          <mark key={i} className={s.hit}>
            {letter}
          </mark>
        ) : (
          <Fragment key={i}>{letter}</Fragment>
        ),
      )}
    </>
  )
}

/* ---------- The header ---------- */

type Sort = { readonly key: string; readonly descending: boolean }
type Kind = ArtifactRow['kind'] | 'all'

export interface LabHeadProps {
  readonly pick: string
  readonly t: ArtifactsText
  readonly present: ReadonlyArray<ArtifactRow['kind']>
  readonly chosen: Kind
  readonly setKind: (kind: never) => void
  readonly words: string
  readonly setWords: (words: string) => void
  readonly filter: ArtifactsFilter
  readonly narrow: (filter: ArtifactsFilter) => void
  readonly sort: Sort
  readonly setSort: (sort: never) => void
  readonly layout: ArtifactsLayout
  readonly lay: (layout: ArtifactsLayout) => void
  readonly canvases: ReadonlyArray<ArtifactRow>
  readonly shown: number
}

/** Plural words for a kind's tab, with its count beside it. */
const PLURAL: Readonly<Record<string, string>> = {
  boards: 'Boards',
  html: 'Pages',
  markdown: 'Documents',
  mermaid: 'Diagrams',
  svg: 'Drawings',
  picture: 'Pictures',
}

function Field({ p, big = false, kbd = true }: { p: LabHeadProps; big?: boolean; kbd?: boolean }) {
  const input = useRef<HTMLInputElement>(null)
  useEffect(() => {
    // ⌘F, Control-F off a Mac: the field.
    const onKey = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'f') {
        event.preventDefault()
        input.current?.focus()
        input.current?.select()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
  return (
    <label className={s.field} data-big={big || undefined}>
      <Icon name="search" size={big ? 15 : 13} />
      <input
        ref={input}
        type="search"
        value={p.words}
        onChange={(event) => p.setWords(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === 'Escape') p.setWords('')
        }}
        placeholder={big ? 'Find an artifact by its name, or who made it' : p.t.search}
        aria-label={p.t.search}
        autoComplete="off"
        spellCheck={false}
      />
      {p.words !== '' ? (
        <button type="button" className={s.clearWords} aria-label="Clear" onClick={() => p.setWords('')}>
          <Icon name="close" size={11} />
        </button>
      ) : (
        kbd && <Kbd>⌘F</Kbd>
      )}
    </label>
  )
}

/** Filter, the order and how they show, in one menu: what C and B keep at the end. */
function ViewMenu({ p }: { p: LabHeadProps }) {
  const filters = Number(p.filter.saved) + Number(p.filter.commented)
  const order = p.sort.key === 'title' || p.sort.key === 'comments' ? p.sort.key : 'updated'
  return (
    <Menu
      label="View"
      align="end"
      width={240}
      trigger={
        <Button variant="quiet" size="small" icon="sort" trailingIcon="chevronD" aria-pressed={filters > 0}>
          {p.t.sorts[order as 'updated']}
          {filters > 0 ? ` · ${filters} filter${filters === 1 ? '' : 's'}` : ''}
        </Button>
      }
    >
      <MenuRadioGroup label={p.t.sort} value={order} onChange={(key) => p.setSort({ key, descending: key !== 'title' } as never)}>
        {(['updated', 'title', 'comments'] as const).map((key) => (
          <MenuRadioItem key={key} value={key}>
            {p.t.sorts[key]}
          </MenuRadioItem>
        ))}
      </MenuRadioGroup>
      <MenuSeparator />
      <MenuCheckboxItem checked={p.filter.saved} onCheckedChange={(saved) => p.narrow({ ...p.filter, saved })} keepOpen>
        {p.t.saved}
      </MenuCheckboxItem>
      <MenuCheckboxItem checked={p.filter.commented} onCheckedChange={(commented) => p.narrow({ ...p.filter, commented })} keepOpen>
        {p.t.commented}
      </MenuCheckboxItem>
    </Menu>
  )
}

function Layout({ p }: { p: LabHeadProps }) {
  return (
    <Segmented
      label={p.t.layout}
      value={p.layout}
      onChange={p.lay}
      options={[
        { value: 'cards', label: p.t.cards, icon: 'boards', tooltip: { label: p.t.cards } },
        { value: 'list', label: p.t.list, icon: 'list', tooltip: { label: p.t.list } },
      ]}
    />
  )
}

function FilterMenu({ p }: { p: LabHeadProps }) {
  const filters = Number(p.filter.saved) + Number(p.filter.commented)
  return (
    <Menu
      label={p.t.filter}
      align="end"
      trigger={
        <Button variant="quiet" size="small" trailingIcon="chevronD" aria-pressed={filters > 0}>
          {filters === 0 ? p.t.filter : `${p.t.filter} · ${filters}`}
        </Button>
      }
    >
      <MenuCheckboxItem checked={p.filter.saved} onCheckedChange={(saved) => p.narrow({ ...p.filter, saved })} keepOpen>
        {p.t.saved}
      </MenuCheckboxItem>
      <MenuCheckboxItem checked={p.filter.commented} onCheckedChange={(commented) => p.narrow({ ...p.filter, commented })} keepOpen>
        {p.t.commented}
      </MenuCheckboxItem>
    </Menu>
  )
}

function SortMenu({ p }: { p: LabHeadProps }) {
  const order = p.sort.key === 'title' || p.sort.key === 'comments' ? p.sort.key : 'updated'
  return (
    <Menu
      label={p.t.sort}
      align="end"
      trigger={
        <Button variant="quiet" size="small" trailingIcon="chevronD">
          {p.words.trim() !== '' ? 'Best match' : p.t.sorts[order as 'updated']}
        </Button>
      }
    >
      <MenuRadioGroup label={p.t.sort} value={order} onChange={(key) => p.setSort({ key, descending: key !== 'title' } as never)}>
        {(['updated', 'title', 'comments'] as const).map((key) => (
          <MenuRadioItem key={key} value={key}>
            {p.t.sorts[key]}
          </MenuRadioItem>
        ))}
      </MenuRadioGroup>
    </Menu>
  )
}

const countOf = (p: LabHeadProps, kind: Kind) => (kind === 'all' ? p.canvases.length : p.canvases.filter((one) => one.kind === kind).length)

export function LabArtifactsHead(p: LabHeadProps) {
  useEffect(() => typedStore.set(p.words), [p.words])
  useEffect(() => () => typedStore.set(''), [])
  // For a screenshot, the words the address types: ?q=lpop.
  useEffect(() => {
    const asked = new URLSearchParams(window.location.search).get('q')
    if (asked !== null) p.setWords(asked)
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once, as it opens
  }, [])
  const kinds: ReadonlyArray<Kind> = ['all', ...p.present]
  const typing = p.words.trim() !== ''
  const tally = typing ? (
    <p className={s.tally} aria-live="polite">
      {p.shown === 0 ? `Nothing matches “${p.words.trim()}”` : `${p.shown} of ${p.canvases.length}`}
      {p.shown > 1 && <span> · best match first</span>}
    </p>
  ) : null

  if (p.pick === 'a')
    return (
      <div className={s.a}>
        <header className={s.head}>
          <h1 className={s.title}>{p.t.title}</h1>
          <p className={s.line}>{p.t.line}</p>
        </header>
        <div className={s.toolbar}>
          <Field p={p} />
          {p.present.length > 1 && (
            <Segmented
              label={p.t.kind}
              value={p.chosen}
              onChange={p.setKind as (kind: Kind) => void}
              options={kinds.map((one) => ({ value: one, label: one === 'all' ? p.t.all : (PLURAL[one] ?? p.t.kinds[one]) }))}
            />
          )}
          <span className={s.end}>
            <FilterMenu p={p} />
            <SortMenu p={p} />
            <Layout p={p} />
          </span>
        </div>
        {tally}
      </div>
    )

  if (p.pick === 'b')
    return (
      <div className={s.b}>
        <header className={s.headRow}>
          <h1 className={s.title}>
            {p.t.title}
            <span className={s.count}>{p.canvases.length}</span>
          </h1>
          <span className={s.end}>
            <ViewMenu p={p} />
            <Layout p={p} />
          </span>
        </header>
        <div className={s.bigField}>
          <Field p={p} big kbd={false} />
          <span className={s.inKinds} role="radiogroup" aria-label={p.t.kind}>
            {kinds.map((one) => (
              <button
                key={one}
                type="button"
                role="radio"
                aria-checked={p.chosen === one}
                className={s.kindToken}
                onClick={() => p.setKind(one as never)}
              >
                {one === 'all' ? p.t.all : (PLURAL[one] ?? p.t.kinds[one])}
              </button>
            ))}
          </span>
        </div>
        {tally}
      </div>
    )

  // C · Shelves
  return (
    <div className={s.c}>
      <header className={s.headRow}>
        <h1 className={s.title}>{p.t.title}</h1>
        <span className={s.end}>
          <Field p={p} />
        </span>
      </header>
      <div className={s.shelves}>
        <span className={s.tabs} role="tablist" aria-label={p.t.kind}>
          {kinds.map((one) => (
            <button
              key={one}
              type="button"
              role="tab"
              aria-selected={p.chosen === one}
              className={s.shelf}
              onClick={() => p.setKind(one as never)}
            >
              {one === 'all' ? p.t.all : (PLURAL[one] ?? p.t.kinds[one])}
              <span className={s.shelfCount}>{countOf(p, one)}</span>
            </button>
          ))}
        </span>
        <span className={s.end}>
          {typing ? tally : null}
          <ViewMenu p={p} />
          <Layout p={p} />
        </span>
      </div>
    </div>
  )
}

/** Today's header and tools, hidden where a direction draws its own. */
export const labHides = (pick: string) => (pick === 'today' ? undefined : { display: 'none' })

/** Read by the seam outside React's render, for the memo's key. */
export const labArtifactsPick = () => lab.get().picks.artifacts
