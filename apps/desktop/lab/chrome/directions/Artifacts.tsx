import { Fragment, useEffect, useRef, useState, useSyncExternalStore } from 'react'

import { Icon, type IconName } from '@althar/ui/foundations'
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
 * D · Spotlight: one row, the title and a field at its end; typing drops the best matches under it to pick with the
 *     keys (↑ ↓ and Return opens), the cards behind narrowing too. The kinds are one menu beside it.
 * E · Rail: what narrows them is a column at the left, read down: the field, the kinds with their counts, what to
 *     show, who made them. The cards take the rest. Nothing above them but the title.
 * F · Sentence: under the title, the page says what it shows, and each part of it is what changes it: “Showing all
 *     12 artifacts, newest first.” Typing makes it “3 of 12 that match ‘lpop’, best first.”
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
  /** Opens one: D's list. */
  readonly onOpen?: (row: ArtifactRow) => void
  /** Its rows as the cards show them. */
  readonly rows?: ReadonlyArray<ArtifactRow>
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

  if (p.pick === 'd') return <Spotlight p={p} kinds={kinds} />
  if (p.pick === 'e') return <Rail p={p} kinds={kinds} />
  if (p.pick === 'f') return <SentenceHead p={p} kinds={kinds} />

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

const GLYPH: Readonly<Record<string, IconName>> = {
  markdown: 'file',
  mermaid: 'canvas',
  svg: 'canvas',
  picture: 'image',
  html: 'globe',
  boards: 'boards',
}
const kindWord = (p: LabHeadProps, one: Kind) => (one === 'all' ? p.t.all : (PLURAL[one] ?? p.t.kinds[one]))

/* ---------- D · Spotlight ---------- */

function KindMenu({ p, kinds }: { p: LabHeadProps; kinds: ReadonlyArray<Kind> }) {
  return (
    <Menu
      label={p.t.kind}
      align="end"
      width={200}
      trigger={
        <Button variant="quiet" size="small" trailingIcon="chevronD">
          {p.chosen === 'all' ? 'All kinds' : kindWord(p, p.chosen)}
        </Button>
      }
    >
      <MenuRadioGroup label={p.t.kind} value={p.chosen} onChange={(one) => p.setKind(one as never)}>
        {kinds.map((one) => (
          <MenuRadioItem key={one} value={one}>
            {one === 'all' ? 'All kinds' : kindWord(p, one)} <span className={s.menuCount}>{countOf(p, one)}</span>
          </MenuRadioItem>
        ))}
      </MenuRadioGroup>
    </Menu>
  )
}

function Spotlight({ p, kinds }: { p: LabHeadProps; kinds: ReadonlyArray<Kind> }) {
  const [focused, setFocused] = useState(false)
  const [at, setAt] = useState(0)
  const typing = p.words.trim() !== ''
  const found = (p.rows ?? []).slice(0, 6)
  const open = typing && (focused || new URLSearchParams(window.location.search).has('q'))
  useEffect(() => setAt(0), [p.words])
  return (
    <div className={s.d}>
      <header className={s.headRow}>
        <h1 className={s.title}>
          {p.t.title}
          <span className={s.count}>{p.canvases.length}</span>
        </h1>
        <span className={s.end}>
          <span
            className={s.spot}
            onFocus={() => setFocused(true)}
            onBlur={(event) => {
              if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setFocused(false)
            }}
            onKeyDown={(event) => {
              if (!open) return
              if (event.key === 'ArrowDown') {
                event.preventDefault()
                setAt((n) => Math.min(n + 1, found.length - 1))
              } else if (event.key === 'ArrowUp') {
                event.preventDefault()
                setAt((n) => Math.max(n - 1, 0))
              } else if (event.key === 'Enter' && found[at] !== undefined) {
                event.preventDefault()
                p.onOpen?.(found[at])
              }
            }}
          >
            <Field p={p} />
            {open && (
              <span className={s.spotList} role="listbox" aria-label="Best matches">
                {found.length === 0 ? (
                  <span className={s.spotNone}>Nothing matches “{p.words.trim()}”</span>
                ) : (
                  found.map((row, i) => (
                    <button
                      key={row.id}
                      type="button"
                      role="option"
                      aria-selected={i === at}
                      className={s.spotRow}
                      onMouseEnter={() => setAt(i)}
                      onMouseDown={(event) => event.preventDefault()}
                      onClick={() => p.onOpen?.(row)}
                    >
                      <span className={s.spotGlyph}>
                        <Icon name={GLYPH[row.kind] ?? 'file'} size={13} />
                      </span>
                      <span className={s.spotTitle}>
                        <LabMarked text={row.title} />
                      </span>
                      <span className={s.spotMeta}>
                        {row.by === '' ? '' : `${row.by.replace(/^Lead of /, '')} · `}
                        {row.when}
                      </span>
                      {i === at && <Kbd>↵</Kbd>}
                    </button>
                  ))
                )}
                {found.length > 0 && (
                  <span className={s.spotFoot}>
                    <span>
                      <Kbd>↑</Kbd>
                      <Kbd>↓</Kbd> to move, <Kbd>↵</Kbd> to open
                    </span>
                    <span>
                      {p.shown} of {p.canvases.length}
                    </span>
                  </span>
                )}
              </span>
            )}
          </span>
          {p.present.length > 1 && <KindMenu p={p} kinds={kinds} />}
          <ViewMenu p={p} />
          <Layout p={p} />
        </span>
      </header>
    </div>
  )
}

/* ---------- E · Rail ---------- */

function Rail({ p, kinds }: { p: LabHeadProps; kinds: ReadonlyArray<Kind> }) {
  const makers = new Map<string, number>()
  for (const one of p.canvases) {
    const who = one.by === '' ? 'Coordinator' : one.by.replace(/^Lead of /, '')
    makers.set(who, (makers.get(who) ?? 0) + 1)
  }
  const top = [...makers].sort((a, b) => b[1] - a[1]).slice(0, 5)
  return (
    <div className={s.e} data-lab-rail="">
      <header className={s.eHead}>
        <h1 className={s.title}>{p.t.title}</h1>
        <span className={s.end}>
          <SortMenu p={p} />
          <Layout p={p} />
        </span>
      </header>
      <nav className={s.rail} aria-label="Narrow">
        <Field p={p} />
        {p.words.trim() !== '' && (
          <p className={s.railTally}>{p.shown === 0 ? 'Nothing matches' : `${p.shown} of ${p.canvases.length}, best first`}</p>
        )}
        <span className={s.railGroup} role="radiogroup" aria-label={p.t.kind}>
          <span className={s.railHead}>Kind</span>
          {kinds.map((one) => (
            <button
              key={one}
              type="button"
              role="radio"
              aria-checked={p.chosen === one}
              className={s.railItem}
              onClick={() => p.setKind(one as never)}
            >
              {one === 'all' ? <Icon name="list" size={13} /> : <Icon name={GLYPH[one] ?? 'file'} size={13} />}
              <span>{one === 'all' ? 'Everything' : kindWord(p, one)}</span>
              <span className={s.railCount}>{countOf(p, one)}</span>
            </button>
          ))}
        </span>
        <span className={s.railGroup}>
          <span className={s.railHead}>Show</span>
          <button
            type="button"
            role="checkbox"
            aria-checked={p.filter.saved}
            className={s.railItem}
            onClick={() => p.narrow({ ...p.filter, saved: !p.filter.saved })}
          >
            <Icon name="check" size={13} />
            <span>{p.t.saved}</span>
          </button>
          <button
            type="button"
            role="checkbox"
            aria-checked={p.filter.commented}
            className={s.railItem}
            onClick={() => p.narrow({ ...p.filter, commented: !p.filter.commented })}
          >
            <Icon name="comment" size={13} />
            <span>{p.t.commented}</span>
          </button>
        </span>
        <span className={s.railGroup}>
          <span className={s.railHead}>Made by</span>
          {top.map(([who, count]) => (
            <button
              key={who}
              type="button"
              className={s.railItem}
              onClick={() => p.setWords(who.split(/[\s:]+/)[who.startsWith('Prototype') ? 1 : 0] ?? who)}
            >
              <span className={s.railDot} aria-hidden="true">
                {who[0]}
              </span>
              <span className={s.railWho}>{who}</span>
              <span className={s.railCount}>{count}</span>
            </button>
          ))}
        </span>
      </nav>
    </div>
  )
}

/* ---------- F · Sentence ---------- */

function SentenceHead({ p, kinds }: { p: LabHeadProps; kinds: ReadonlyArray<Kind> }) {
  const typing = p.words.trim() !== ''
  const order = p.sort.key === 'title' || p.sort.key === 'comments' ? p.sort.key : 'updated'
  const ORDER: Record<string, string> = { updated: 'newest first', title: 'by name', comments: 'most talked about first' }
  const noun = p.chosen === 'all' ? 'artifacts' : kindWord(p, p.chosen).toLowerCase()
  const counted = typing
    ? `${p.shown} of ${p.chosen === 'all' ? p.canvases.length : countOf(p, p.chosen)}`
    : `all ${p.chosen === 'all' ? p.canvases.length : countOf(p, p.chosen)}`
  const extra = [p.filter.saved && 'saved in git', p.filter.commented && 'with open comments'].filter(Boolean) as string[]
  return (
    <div className={s.f}>
      <header className={s.headRow}>
        <h1 className={s.title}>{p.t.title}</h1>
        <span className={s.end}>
          <Field p={p} />
          <Layout p={p} />
        </span>
      </header>
      <p className={s.sentence} aria-live="polite">
        Showing {counted}{' '}
        <Menu
          label={p.t.kind}
          width={200}
          trigger={
            <button type="button" className={s.word}>
              {noun}
            </button>
          }
        >
          <MenuRadioGroup label={p.t.kind} value={p.chosen} onChange={(one) => p.setKind(one as never)}>
            {kinds.map((one) => (
              <MenuRadioItem key={one} value={one}>
                {one === 'all' ? 'Every kind' : kindWord(p, one)} <span className={s.menuCount}>{countOf(p, one)}</span>
              </MenuRadioItem>
            ))}
          </MenuRadioGroup>
        </Menu>
        {extra.length > 0 && <> {extra.join(' and ')}</>}
        {typing && (
          <>
            {' '}
            that match <b className={s.matched}>“{p.words.trim()}”</b>
          </>
        )}
        ,{' '}
        {typing ? (
          <span className={s.fixed}>best first</span>
        ) : (
          <Menu
            label={p.t.sort}
            width={220}
            trigger={
              <button type="button" className={s.word}>
                {ORDER[order]}
              </button>
            }
          >
            <MenuRadioGroup label={p.t.sort} value={order} onChange={(key) => p.setSort({ key, descending: key !== 'title' } as never)}>
              {(['updated', 'title', 'comments'] as const).map((key) => (
                <MenuRadioItem key={key} value={key}>
                  {ORDER[key]}
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
          </Menu>
        )}
        .{' '}
        <Menu
          label={p.t.filter}
          width={220}
          trigger={
            <button type="button" className={s.narrowMore}>
              <Icon name="plus" size={11} />
              {extra.length > 0 ? 'Change' : 'Narrow'}
            </button>
          }
        >
          <MenuCheckboxItem checked={p.filter.saved} onCheckedChange={(saved) => p.narrow({ ...p.filter, saved })} keepOpen>
            Only those saved in git
          </MenuCheckboxItem>
          <MenuCheckboxItem checked={p.filter.commented} onCheckedChange={(commented) => p.narrow({ ...p.filter, commented })} keepOpen>
            Only those with open comments
          </MenuCheckboxItem>
        </Menu>
      </p>
    </div>
  )
}
