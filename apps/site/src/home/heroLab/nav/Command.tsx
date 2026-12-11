import { Brand, BrandMark, Icon, type IconName, Logo } from '@althar/ui/foundations'
import { type ReactNode, useEffect, useId, useMemo, useRef, useState } from 'react'

import { LINKS } from '../../../content/facts'
import { cx } from '../../../lib/cx'
import { useDownload } from '../../../lib/download'
import { DiscordMark } from '../../../shared/DiscordMark'
import { GROUPS } from '../../../shared/footer/Links'
import { PAGES } from '../../../shared/Nav'
import { Glass, ICONS, toned, useTone } from './Glass'
import c from './Command.module.css'

/*
 * PROTOTYPE (heroLab): the nav as one field. A capsule of the lens's glass
 * under the top edge: the mark, a field to find anything on the site by its
 * name, GitHub and the download. Pressed, or ⌘K or / from anywhere on the
 * page, it opens the whole site under it, as the footer has it, in groups,
 * and narrows as you type; the arrows move through it, Enter goes, Escape
 * or a press anywhere else closes it. No pages across the top: everything
 * is a word away.
 */

interface Entry {
  group: string
  name: string
  href: string
  mark: ReactNode
}

/** Every place on the site the footer lists, the pages first, each once, the download as the reader's own. */
function useEntries(): Entry[] {
  const download = useDownload()
  return useMemo(() => {
    const pages = PAGES.map((p) => ({
      group: 'Pages',
      name: p.name,
      href: p.href,
      mark: <Icon name={ICONS[p.href] ?? 'file'} size={15} />,
    }))
    const seen = new Set(PAGES.map((p) => p.href))
    const ICON: Record<string, IconName> = { Read: 'file', Docs: 'knowledge', Compare: 'beside' }
    const rest = GROUPS.flatMap((g) =>
      g.links
        .filter((l) => !seen.has(l.href))
        .map((l) => ({
          group: g.name === 'Read' ? 'Pages' : g.name,
          name: l.href === LINKS.releases ? download.label : l.name,
          href: l.href === LINKS.releases ? download.href : l.href,
          mark:
            l.href === LINKS.repo ? (
              <BrandMark brand={Brand.GitHub} size={15} />
            ) : l.href === LINKS.releases ? (
              <Icon name="download" size={15} />
            ) : l.href === LINKS.issues ? (
              <Icon name="issues" size={15} />
            ) : (
              <Icon name={ICON[g.name] ?? 'file'} size={15} />
            ),
        })),
    )
    const discord = { group: 'Althar', name: 'Discord', href: LINKS.discord, mark: <DiscordMark size={15} /> }
    return [...pages, ...rest, discord]
  }, [download.href, download.label])
}

export function Command() {
  const box = useRef<HTMLDivElement>(null)
  const capsule = useRef<HTMLDivElement>(null)
  const field = useRef<HTMLInputElement>(null)
  const listEl = useRef<HTMLElement>(null)
  const tone = useTone(capsule)
  const download = useDownload()
  const entries = useEntries()
  const list = useId()
  const [open, setOpen] = useState(false)
  const [words, setWords] = useState('')
  // Which one Enter takes: the first while you type, the one the arrows are on once in the list.
  const [at, setAt] = useState(0)

  const asked = words.trim().toLowerCase()
  const shown = asked ? entries.filter((e) => `${e.name} ${e.group}`.toLowerCase().includes(asked)) : entries
  const groups = [...new Set(shown.map((e) => e.group))]

  // ⌘K, or / where nothing is being typed, opens it from anywhere on the page.
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement | null)?.closest('input, textarea, [contenteditable]')
      if (((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') || (e.key === '/' && !typing)) {
        e.preventDefault()
        field.current?.focus()
        setOpen(true)
      }
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [])

  // A press anywhere else closes it.
  useEffect(() => {
    if (!open) return
    const away = (e: PointerEvent) => {
      if (!box.current?.contains(e.target as Node)) setOpen(false)
    }
    document.addEventListener('pointerdown', away)
    return () => document.removeEventListener('pointerdown', away)
  }, [open])

  /** To the `n`th in the list, or above its first, back to the field. */
  const move = (n: number) => {
    if (n < 0) return field.current?.focus()
    const all = listEl.current?.querySelectorAll('a')
    if (all?.length) all[Math.min(n, all.length - 1)]!.focus()
  }

  return (
    <div
      ref={box}
      className={cx(c.wrap, open && c.open)}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget)) setOpen(false)
      }}
    >
      <div ref={capsule} className={cx(toned, c.capsule)} data-tone={open ? undefined : tone}>
        <Glass />
        <a className={c.mark} href="/" aria-label="Althar">
          <Logo size={18} />
          <span>Althar</span>
        </a>
        <label className={c.field}>
          <Icon name="search" size={15} />
          <input
            ref={field}
            type="search"
            aria-label="Search the site"
            aria-controls={list}
            placeholder="Search the site"
            autoComplete="off"
            spellCheck={false}
            value={words}
            onClick={() => setOpen(true)}
            onFocus={() => setAt(0)}
            onChange={(e) => {
              setWords(e.target.value)
              setOpen(true)
            }}
            onKeyDown={(e) => {
              if (e.key === 'ArrowDown') {
                e.preventDefault()
                setOpen(true)
                requestAnimationFrame(() => move(0))
              } else if (e.key === 'Enter' && shown[0]) {
                e.preventDefault()
                window.location.assign(shown[0].href)
              } else if (e.key === 'Escape') {
                e.preventDefault()
                if (open) setOpen(false)
                else e.currentTarget.blur()
              }
            }}
          />
          <kbd className={c.key} aria-hidden="true">
            ⌘K
          </kbd>
        </label>
        <a className={c.github} href={LINKS.repo} aria-label="GitHub">
          <BrandMark brand={Brand.GitHub} size={16} />
        </a>
        <a className={c.way} href={download.href} title={download.os ? download.label : undefined}>
          Download
        </a>
      </div>
      <div className={c.sheet} inert={!open}>
        <nav id={list} ref={listEl} aria-label="Everything on the site" className={c.list}>
          {groups.map((g) => (
            <div key={g} className={c.group}>
              <p className={c.head}>{g}</p>
              {shown
                .filter((e) => e.group === g)
                .map((e) => {
                  const n = shown.indexOf(e)
                  return (
                    <a
                      key={e.href + e.name}
                      href={e.href}
                      className={c.option}
                      data-at={n === at || undefined}
                      onFocus={() => setAt(n)}
                      onKeyDown={(k) => {
                        if (k.key === 'ArrowDown' || k.key === 'ArrowUp') {
                          k.preventDefault()
                          move(n + (k.key === 'ArrowDown' ? 1 : -1))
                        } else if (k.key === 'Escape') {
                          k.preventDefault()
                          setOpen(false)
                          field.current?.focus()
                        } else if (k.key.length === 1 && !k.metaKey && !k.ctrlKey && !k.altKey) {
                          // Typing again: back to the field, at the end of its words, the key with it, and the lab's bar doesn't take it.
                          k.stopPropagation()
                          const f = field.current
                          f?.focus()
                          f?.setSelectionRange(f.value.length, f.value.length)
                        }
                      }}
                    >
                      <span className={c.icon}>{e.mark}</span>
                      {e.name}
                      <kbd className={c.enter} aria-hidden="true">
                        ↵
                      </kbd>
                    </a>
                  )
                })}
            </div>
          ))}
          {!shown.length && <p className={c.none}>Nothing on the site goes by “{words.trim()}”.</p>}
        </nav>
      </div>
    </div>
  )
}
