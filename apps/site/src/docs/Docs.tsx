import { Icon } from '@althar/ui/foundations'
import { useContext, useEffect, useRef, useState } from 'react'

import { DOC_GROUPS, DOC_PAGES, docPage, groupOf, type DocPage } from '../content/docs'
import { pathOf } from '../content/pages'
import { cx } from '../lib/cx'
import { Pathname } from '../lib/pathname'
import { Bar } from '../shared/Bar'
import { Footer } from '../shared/footer/Footer'
import { Nav, NavSpace } from '../shared/Nav'
import { Out } from '../shared/Out'
import { Blocks } from './Blocks'
import s from './Docs.module.css'

/*
 * The docs: every page in a contents column down the left, the page in the
 * middle, and its sections down the right, the one being read marked as it
 * scrolls. Narrower than a laptop the sections go under the page in the
 * contents; narrower than a tablet the contents open from a bar under the
 * site's own nav. The site has no side columns elsewhere (DESIGN.md): the
 * docs are the exception, since they can't be found round without one.
 *
 * Each page is at its own address, prerendered (/docs, /docs/agents), and
 * this is every one of them, showing the page its address names; the
 * contents also hold the repository's own docs, under Building Althar.
 */

export function Docs() {
  const page = docPage(pathOf(useContext(Pathname)))
  const [contents, setContents] = useState(false)
  return (
    <div className={s.page}>
      <Bar />
      <div className={s.narrow}>
        <Nav />
        <NavSpace />
      </div>

      <div className={s.phoneBar}>
        <button type="button" className={s.contentsButton} onClick={() => setContents(true)} aria-haspopup="dialog">
          <Icon name="list" size={16} />
          <span>{page.title}</span>
        </button>
      </div>

      <div className={s.layout}>
        <aside className={s.side}>
          <div className={s.sideInner}>
            <Contents here={page} />
          </div>
        </aside>
        <main id="main" tabIndex={-1} className={s.main}>
          <Article page={page} />
          <Turn page={page} />
        </main>
        <OnThisPage page={page} />
      </div>

      <ContentsSheet open={contents} onClose={() => setContents(false)} here={page} />
      <Footer />
    </div>
  )
}

/** Every page, in groups, the one being read marked; under it, its sections, where the right column has no room for them. */
function Contents({ here }: { here: DocPage }) {
  return (
    <nav className={s.contents} aria-label="Docs">
      {DOC_GROUPS.map((group) => (
        <div key={group.name} className={s.group}>
          <p className={s.groupName}>
            <Icon name={group.icon} size={14} />
            {group.name}
          </p>
          <ul>
            {group.pages.map((p) => (
              <li key={p.path}>
                <a href={p.path} className={s.item} aria-current={p === here ? 'page' : undefined}>
                  {p.title}
                </a>
                {p === here && (
                  <ul className={s.nested}>
                    {p.sections.map((section) => (
                      <li key={section.id}>
                        <a href={`#${section.id}`} className={s.sub}>
                          {section.title}
                        </a>
                      </li>
                    ))}
                  </ul>
                )}
              </li>
            ))}
            {group.out.map((doc) => {
              const out = /^https?:/.test(doc.href)
              return (
                <li key={doc.href}>
                  <a href={doc.href} className={s.item} {...(out ? { target: '_blank', rel: 'noreferrer' } : {})}>
                    {doc.name}
                    {out && <Out size={9} />}
                  </a>
                </li>
              )
            })}
          </ul>
        </div>
      ))}
    </nav>
  )
}

/** The contents on a phone: a sheet over the page, closed by a page or a section picked, its close button or Escape. */
function ContentsSheet({ open, onClose, here }: { open: boolean; onClose: () => void; here: DocPage }) {
  const sheet = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const dialog = sheet.current
    if (!dialog) return
    if (open && !dialog.open) dialog.showModal()
    if (!open && dialog.open) dialog.close()
  }, [open])
  return (
    <dialog
      ref={sheet}
      className={s.sheet}
      aria-label="Contents"
      onClose={onClose}
      onClick={(e) => (e.target as HTMLElement).closest('a') && onClose()}
    >
      <div className={s.sheetHead}>
        <b>Contents</b>
        <button type="button" className={s.close} onClick={onClose} aria-label="Close the contents">
          <Icon name="close" size={16} />
        </button>
      </div>
      <Contents here={here} />
    </dialog>
  )
}

function Article({ page }: { page: DocPage }) {
  const group = groupOf(page)
  return (
    <article>
      <p className={s.eyebrow}>
        <Icon name={group.icon} size={14} />
        {group.name}
      </p>
      <h1 className={s.title}>{page.title}</h1>
      <p className={s.lede}>{page.lede}</p>
      {page.sections.map((section) => (
        <section key={section.id} id={section.id} className={s.section}>
          <h2>
            <a href={`#${section.id}`} className={s.anchor}>
              {section.title}
              <span aria-hidden="true">#</span>
            </a>
          </h2>
          <Blocks blocks={section.blocks} />
        </section>
      ))}
    </article>
  )
}

/** The page before and the page after, in the contents' order. */
function Turn({ page }: { page: DocPage }) {
  const at = DOC_PAGES.indexOf(page)
  const before = DOC_PAGES[at - 1]
  const after = DOC_PAGES[at + 1]
  if (!before && !after) return null
  return (
    <nav className={s.turn} aria-label="Previous and next pages">
      {before ? (
        <a href={before.path}>
          <span>Previous</span>
          <b>{before.title}</b>
        </a>
      ) : (
        <span />
      )}
      {after && (
        <a href={after.path} className={s.next}>
          <span>Next</span>
          <b>{after.title}</b>
        </a>
      )}
    </nav>
  )
}

/** The page's sections, the one being read marked as the page scrolls: the last whose heading has passed under the bar, or the last of all at the foot. */
function OnThisPage({ page }: { page: DocPage }) {
  const [reading, setReading] = useState(page.sections[0]?.id)
  useEffect(() => {
    let frame = 0
    const spy = () => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(() => {
        let current = page.sections[0]?.id
        for (const section of page.sections) {
          const top = document.getElementById(section.id)?.getBoundingClientRect().top
          if (top !== undefined && top < 140) current = section.id
        }
        if (window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 4) current = page.sections.at(-1)?.id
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
    <aside className={s.onThisPage} aria-label="On this page">
      <p className={s.onThisPageHead}>On this page</p>
      <ul>
        {page.sections.map((section) => (
          <li key={section.id}>
            <a
              href={`#${section.id}`}
              className={cx(section.id === reading && s.reading)}
              aria-current={section.id === reading ? 'location' : undefined}
            >
              {section.title}
            </a>
          </li>
        ))}
      </ul>
    </aside>
  )
}
