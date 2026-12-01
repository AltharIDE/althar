import '@fontsource-variable/instrument-sans'
import '@fontsource/instrument-serif/400-italic.css'

import { Icon, Kbd, SearchDialog } from '@althar/ui'
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'

import { cx } from '../../lib/cx'
import { Bar } from '../../shared/Bar'
import { Nav, NavSpace } from '../../shared/Nav'
import { Out } from '../../shared/Out'
import { Blocks, Framed, Inline, numbering, shotSrc } from './bits'
import { GROUPS, groupOf, pageOf, PAGES, search, type Hit, type Page } from './library'
import s from './Docs.module.css'

/*
 * The docs, as a prototype on the real site: every page in a tree down the
 * left, always there; the page in the middle; what's on it down the right,
 * following the scroll; search over every page, section and word on Ctrl K
 * (⌘K on a Mac) or /. Breadcrumbs over each page, the next and previous
 * page under it. Narrower than a laptop, the tree takes the page's
 * sections in the right column's place; on a phone it opens from Contents.
 *
 * The address is the page and section (#tasks--plan), so any place in the
 * docs can be sent on. No sidebars is the site's rule (DESIGN.md); the docs
 * are an exception, as project settings are, since they can't be navigated
 * without one.
 */

interface Here {
  slug: string
  section?: string
}

const read = (): Here => {
  const [slug = '', section] = decodeURIComponent(window.location.hash.slice(1)).split('--')
  return pageOf(slug) ? { slug, section } : { slug: '' }
}

const ORDER = ['overview', ...PAGES.map((p) => p.slug)]
const titleOf = (slug: string) => pageOf(slug)?.title ?? 'Overview'

const onMac = () => /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent)

export function Docs() {
  const [here, setHere] = useState<Here>(read)
  const [searching, setSearching] = useState(false)
  const [contents, setContents] = useState(false)
  const [mac] = useState(onMac)

  /* the address is where the reader is: follow it, and scroll to its section or the top */
  useEffect(() => {
    const go = () => {
      const next = read()
      setHere(next)
      setContents(false)
      requestAnimationFrame(() => {
        /* the page being read stays in sight in the tree */
        document.querySelector(`.${s.side} a[aria-current]`)?.scrollIntoView({ block: 'nearest' })
        const el = next.section && document.getElementById(`${next.slug}--${next.section}`)
        /* at once: moving round the docs never waits on a scroll */
        if (el) el.scrollIntoView({ block: 'start', behavior: 'instant' })
        else window.scrollTo({ top: 0, behavior: 'instant' })
      })
    }
    window.addEventListener('hashchange', go)
    /* opened on a section: land on it once the page and its type have settled */
    if (read().section) {
      go()
      void document.fonts.ready.then(go)
    }
    return () => window.removeEventListener('hashchange', go)
  }, [])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement | null)?.closest('input, textarea, [contenteditable]')
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        setSearching(true)
      } else if (e.key === '/' && !typing) {
        e.preventDefault()
        setSearching(true)
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  const page = here.slug ? pageOf(here.slug) : undefined
  const shortcut = mac ? '⌘K' : 'Ctrl K'

  return (
    <div className={s.shell}>
      <Bar />
      <div className={s.narrow}>
        <Nav />
        <NavSpace />
      </div>

      <div className={s.phoneBar}>
        <button type="button" className={s.contentsButton} onClick={() => setContents(true)} aria-expanded={contents}>
          <Icon name="list" size={16} />
          <span>{titleOf(here.slug)}</span>
        </button>
        <button type="button" className={s.iconButton} onClick={() => setSearching(true)} aria-label="Search the docs">
          <Icon name="search" size={17} />
        </button>
      </div>

      <div className={s.layout}>
        <aside className={s.side}>
          <Tree here={here} page={page} shortcut={shortcut} onSearch={() => setSearching(true)} />
        </aside>

        <main id="main" tabIndex={-1} className={cx(s.main, !page && s.wide)}>
          {page ? <Article page={page} /> : <Overview shortcut={shortcut} onSearch={() => setSearching(true)} />}
          <Turn slug={here.slug} />
        </main>

        {page && <OnThisPage page={page} section={here.section} />}
      </div>

      {contents && (
        <div className={s.sheet} role="dialog" aria-modal="true" aria-label="Contents">
          <div className={s.sheetHead}>
            <b>Contents</b>
            <button type="button" className={s.iconButton} onClick={() => setContents(false)} aria-label="Close contents">
              <Icon name="close" size={16} />
            </button>
          </div>
          <Tree here={here} page={page} shortcut={shortcut} onSearch={() => (setContents(false), setSearching(true))} />
        </div>
      )}

      {searching && <Search onClose={() => setSearching(false)} />}
    </div>
  )
}

/** Every page, in groups, the one you're on marked; under it, its sections where the right column has no room for them. */
function Tree({ here, page, shortcut, onSearch }: { here: Here; page?: Page; shortcut: string; onSearch: () => void }) {
  return (
    <nav className={s.tree} aria-label="Docs">
      <button type="button" className={s.searchButton} onClick={onSearch}>
        <Icon name="search" size={15} />
        <span>Search</span>
        <Kbd>{shortcut}</Kbd>
      </button>
      <a href="#overview" className={s.item} aria-current={!here.slug ? 'page' : undefined}>
        Overview
      </a>
      {GROUPS.map((group) => (
        <div key={group.name} className={s.group}>
          <p className={s.groupName}>
            <Icon name={group.icon} size={14} />
            {group.name}
          </p>
          <ul>
            {group.pages.map((p) => (
              <li key={p.slug}>
                <a href={`#${p.slug}`} className={s.item} aria-current={p.slug === here.slug ? 'page' : undefined}>
                  {p.title}
                  {p.later && <span className={s.soon}>Later</span>}
                </a>
                {p.slug === page?.slug && (
                  <ul className={s.nested}>
                    {p.sections.map((sec) => (
                      <li key={sec.id}>
                        <a href={`#${p.slug}--${sec.id}`} className={cx(s.sub, sec.id === here.section && s.subOn)}>
                          {sec.title}
                        </a>
                      </li>
                    ))}
                  </ul>
                )}
              </li>
            ))}
            {group.out?.map((o) => (
              <li key={o.href}>
                <a href={o.href} className={s.item} target={o.href.startsWith('http') ? '_blank' : undefined} rel="noreferrer">
                  {o.name}
                  {o.href.startsWith('http') && <Out size={9} />}
                </a>
              </li>
            ))}
          </ul>
        </div>
      ))}
    </nav>
  )
}

function Article({ page }: { page: Page }) {
  const labels = useMemo(() => numbering(page.sections.flatMap((sec) => sec.blocks)), [page])
  return (
    <article>
      <p className={s.crumbs}>
        <a href="#overview">Docs</a>
        <span aria-hidden="true">›</span>
        <span className={s.crumbGroup}>
          <Icon name={groupOf(page.slug).icon} size={14} />
          {groupOf(page.slug).name}
        </span>
      </p>
      {page.later && (
        <p className={s.later}>
          <Icon name="cloud" size={14} />
          {page.later}
        </p>
      )}
      <h1 className={s.title}>{page.title}</h1>
      <p className={s.lede}>
        <Inline text={page.lede} />
      </p>
      {page.shot && <Framed name={page.shot.name} alt={page.shot.alt} className={s.hero} />}
      {page.sections.map((sec) => (
        <section key={sec.id} id={`${page.slug}--${sec.id}`} className={s.section}>
          <h2>
            <a href={`#${page.slug}--${sec.id}`} className={s.anchor}>
              {sec.title}
              <span aria-hidden="true">#</span>
            </a>
          </h2>
          <Blocks blocks={sec.blocks} labels={labels} />
        </section>
      ))}
    </article>
  )
}

const START = [
  { slug: 'agents', shot: 'first-run', title: 'Sign in your agents', line: 'The agents you already pay for, on your own plans.' },
  { slug: 'coordinator', shot: 'plan', title: 'Ask the coordinator', line: 'Say what you want; it plans who does the work.' },
  { slug: 'tasks', shot: 'board', title: 'Follow a task', line: 'From its plan to the moment it’s settled.' },
] as const

/** The docs' front page: the headline and search, three ways in, then every group and its pages. */
function Overview({ shortcut, onSearch }: { shortcut: string; onSearch: () => void }) {
  return (
    <article>
      <header className={s.front}>
        <h1 className={s.frontTitle}>
          Learn how Althar <em>works.</em>
        </h1>
        <p className={s.lede}>
          From signing in your agents to how the coordinator plans work, how tasks run and review each other, and what waits on you.
        </p>
        <button type="button" className={s.bigSearch} onClick={onSearch}>
          <Icon name="search" size={18} />
          <span>Search the docs</span>
          <Kbd>{shortcut}</Kbd>
        </button>
      </header>

      <section className={s.start} aria-label="Start here">
        {START.map((card) => (
          <a key={card.slug} href={`#${card.slug}`} className={s.startCard}>
            <img src={shotSrc(card.shot)} alt="" loading="lazy" />
            <b>{card.title}</b>
            <span>{card.line}</span>
          </a>
        ))}
      </section>

      <div className={s.index}>
        {GROUPS.filter((g) => g.pages.length).map((group) => (
          <section key={group.name} className={s.indexGroup}>
            <h2>
              <span className={s.groupIcon}>
                <Icon name={group.icon} size={16} />
              </span>
              {group.name}
            </h2>
            <ul>
              {group.pages.map((p) => (
                <li key={p.slug}>
                  <a href={`#${p.slug}`}>
                    <b>{p.title}</b>
                    <span>{firstSentence(p.lede)}</span>
                  </a>
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
    </article>
  )
}

const firstSentence = (text: string) => text.replace(/\[([^\]]+)\]\(#[\w-]+\)/g, '$1').match(/^[^.]+\./)?.[0] ?? text

/** The previous and next page, in the contents' order. */
function Turn({ slug }: { slug: string }) {
  const at = ORDER.indexOf(slug || 'overview')
  const before = ORDER[at - 1]
  const after = ORDER[at + 1]
  return (
    <nav className={s.turn} aria-label="Previous and next">
      {before !== undefined ? (
        <a href={`#${before}`}>
          <span>Previous</span>
          <b>{titleOf(before)}</b>
        </a>
      ) : (
        <span />
      )}
      {after !== undefined && (
        <a href={`#${after}`} className={s.next}>
          <span>Next</span>
          <b>{titleOf(after)}</b>
        </a>
      )}
    </nav>
  )
}

/** The page's sections, the one being read marked as the page scrolls. */
function OnThisPage({ page, section }: { page: Page; section?: string }) {
  const [reading, setReading] = useState(section ?? page.sections[0]?.id)
  /* a section jumped to stays the one marked, even where the page ends before it reaches the top, until the reader scrolls on */
  const jumped = useRef<{ id: string; y: number } | null>(null)
  useEffect(() => {
    if (!section) return
    const frame = requestAnimationFrame(() => {
      jumped.current = { id: section, y: window.scrollY }
      setReading(section)
    })
    return () => cancelAnimationFrame(frame)
  }, [page, section])
  useEffect(() => {
    let frame = 0
    const spy = () => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(() => {
        if (jumped.current && Math.abs(window.scrollY - jumped.current.y) < 24) return setReading(jumped.current.id)
        jumped.current = null
        let current = page.sections[0]?.id
        for (const sec of page.sections) {
          const el = document.getElementById(`${page.slug}--${sec.id}`)
          if (el && el.getBoundingClientRect().top < 140) current = sec.id
        }
        if (window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 4)
          current = page.sections[page.sections.length - 1]?.id
        setReading(current)
      })
    }
    spy()
    window.addEventListener('scroll', spy, { passive: true })
    return () => {
      cancelAnimationFrame(frame)
      window.removeEventListener('scroll', spy)
    }
  }, [page])
  return (
    <aside className={s.toc} aria-label="On this page">
      <p className={s.tocHead}>On this page</p>
      <ul>
        {page.sections.map((sec) => (
          <li key={sec.id}>
            <a href={`#${page.slug}--${sec.id}`} aria-current={sec.id === reading ? 'location' : undefined}>
              {sec.title}
            </a>
          </li>
        ))}
      </ul>
    </aside>
  )
}

/** Search over every page, section and word: the kit's search dialog, its rows by kind, the keys to move and open. */
function Search({ onClose }: { onClose: () => void }) {
  const box = useRef<HTMLDivElement>(null)
  const scrim = useRef<HTMLDivElement>(null)
  const field = useCallback((el: HTMLInputElement | null) => el?.focus({ preventScroll: true }), [])
  const list = useRef<HTMLDivElement>(null)
  const [query, setQuery] = useState('')
  const [at, setAt] = useState(0)
  const hits: Hit[] = useMemo(
    () =>
      query.trim() ? search(query) : PAGES.map((p) => ({ kind: 'Page' as const, title: p.title, in: groupOf(p.slug).name, to: p.slug })),
    [query],
  )
  useEffect(() => list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' }), [at])

  const open = useCallback(
    (hit: Hit) => {
      onClose()
      window.location.hash = hit.to
    },
    [onClose],
  )

  let row = -1
  const groups = (['Page', 'Section', 'Word'] as const)
    .map((kind) => ({ kind, hits: hits.filter((h) => h.kind === kind) }))
    .filter((g) => g.hits.length)
  const NAMES: Record<Hit['kind'], string> = { Page: query ? 'Pages' : 'Every page', Section: 'Sections', Word: 'Words' }
  const ordered = groups.flatMap((g) => g.hits)

  return (
    <SearchDialog
      title="Search the docs"
      onClose={onClose}
      box={box}
      scrim={scrim}
      className={s.search ?? ''}
      overlayClassName={s.scrim ?? ''}
      style={{}}
    >
      <label className={s.searchField}>
        <Icon name="search" size={17} />
        <input
          ref={field}
          id="docs-search"
          type="search"
          value={query}
          placeholder="Search the docs"
          aria-label="Search the docs"
          autoComplete="off"
          onChange={(e) => {
            setQuery(e.target.value)
            setAt(0)
          }}
          onKeyDown={(e) => {
            if (e.key === 'ArrowDown') {
              e.preventDefault()
              setAt((a) => Math.min(a + 1, ordered.length - 1))
            } else if (e.key === 'ArrowUp') {
              e.preventDefault()
              setAt((a) => Math.max(a - 1, 0))
            } else if (e.key === 'Enter' && ordered[at]) {
              e.preventDefault()
              open(ordered[at])
            } else if (e.key === 'Escape') {
              e.preventDefault()
              if (query) setQuery('')
              else onClose()
            }
          }}
        />
      </label>
      <div ref={list} className={s.results} role="listbox" aria-label="Results">
        {groups.map((g) => (
          <div key={g.kind}>
            <p className={s.resultsHead}>{NAMES[g.kind]}</p>
            {g.hits.map((hit) => {
              row += 1
              const i = row
              return (
                <button
                  key={`${hit.kind}-${hit.to}-${hit.title}`}
                  type="button"
                  role="option"
                  aria-selected={i === at}
                  className={cx(s.result, i === at && s.resultOn)}
                  onMouseMove={() => setAt(i)}
                  onClick={() => open(hit)}
                >
                  <Icon name={hit.kind === 'Page' ? 'file' : hit.kind === 'Section' ? 'list' : 'quote'} size={15} />
                  <span className={s.resultText}>
                    <b>
                      <Mark text={hit.title} query={query} />
                    </b>
                    {hit.says && hit.kind === 'Word' ? <span>{hit.says}</span> : <span>{hit.in}</span>}
                  </span>
                </button>
              )
            })}
          </div>
        ))}
        {!hits.length && (
          <p className={s.none}>
            Nothing in the docs says “{query}”. <a href="https://github.com/AltharIDE/althar/issues">Ask in Issues</a>, and it’ll be
            written.
          </p>
        )}
      </div>
    </SearchDialog>
  )
}

function Mark({ text, query }: { text: string; query: string }): ReactNode {
  const q = query.trim().toLowerCase().split(/\s+/)[0]
  const i = q ? text.toLowerCase().indexOf(q) : -1
  if (!q || i < 0) return text
  return (
    <>
      {text.slice(0, i)}
      <mark>{text.slice(i, i + q.length)}</mark>
      {text.slice(i + q.length)}
    </>
  )
}
