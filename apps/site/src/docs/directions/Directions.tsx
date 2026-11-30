import { Segmented } from '@althar/ui'
import { useEffect, useState, type ComponentType } from 'react'

import { useMedia } from '../../lib/browser'
import { Concepts } from './Concepts'
import { Manual } from './Manual'
import { Model } from './Model'
import s from './Directions.module.css'

/*
 * Three directions for Althar's docs, on the real site: documentation to
 * learn the harder parts of Althar systematically. The same chapters and
 * one chapter written out (How a task runs) in each, structured three ways.
 * The bar along the bottom swaps them in place (A to C), and each shows its
 * front door and that chapter (F and P). The address keeps both (#b-page).
 *
 * Each also answers the site's rule against sidebars differently
 * (DESIGN.md, Layout and components): the thesis's contents column, tabs
 * along the top, or the model's map.
 */

export type View = 'front' | 'page'

export interface DirectionProps {
  view: View
  go: (view: View) => void
}

const DIRECTIONS = [
  { key: 'a', name: 'Manual', line: 'One book, read in order: numbered chapters, sections, tables and figures.', Page: Manual },
  { key: 'b', name: 'Concepts and reference', line: 'Pages of four kinds, and one anatomy for every concept.', Page: Concepts },
  { key: 'c', name: 'Model', line: 'The model as the map; each concept set out like a specification.', Page: Model },
] as const satisfies readonly { key: string; name: string; line: string; Page: ComponentType<DirectionProps> }[]

type Key = (typeof DIRECTIONS)[number]['key']

const read = (): { key: Key; view: View } => {
  const [k, v] = window.location.hash.slice(1).split('-')
  const key = DIRECTIONS.find((d) => d.key === k)?.key ?? 'a'
  return { key, view: v === 'page' ? 'page' : 'front' }
}

export function Directions() {
  const [{ key, view }, set] = useState<{ key: Key; view: View }>(read)
  useEffect(() => {
    const back = () => {
      set(read())
      window.scrollTo({ top: 0 })
    }
    window.addEventListener('hashchange', back)
    return () => window.removeEventListener('hashchange', back)
  }, [])

  const go = (next: { key?: Key; view?: View }) => {
    const to = { key: next.key ?? key, view: next.view ?? view }
    set(to)
    window.history.replaceState(null, '', `#${to.key}${to.view === 'page' ? '-page' : ''}`)
    window.scrollTo({ top: 0 })
  }

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const t = e.target as HTMLElement | null
      if (t && (t.closest('input, textarea, [contenteditable]') || t.isContentEditable)) return
      const k = e.key.toLowerCase()
      const d = DIRECTIONS.find((x) => x.key === k)
      if (d) go({ key: d.key })
      else if (k === 'f') go({ view: 'front' })
      else if (k === 'p') go({ view: 'page' })
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  const narrow = useMedia('(max-width: 640px)')
  const current = DIRECTIONS.find((d) => d.key === key)!
  const Page = current.Page
  return (
    <>
      <Page key={`${key}-${view}`} view={view} go={(v) => go({ view: v })} />
      <div className={s.switch} role="toolbar" aria-label="Docs directions">
        <div className={s.row}>
          <Segmented
            label="Direction"
            className={s.directions}
            value={key}
            onChange={(k) => go({ key: k })}
            options={DIRECTIONS.map((d) => ({
              value: d.key,
              label: narrow ? d.key.toUpperCase() : `${d.key.toUpperCase()} · ${d.name}`,
              tooltip: { label: d.line, kbd: d.key.toUpperCase() },
            }))}
          />
          <Segmented
            label="View"
            value={view}
            onChange={(v) => go({ view: v })}
            options={[
              { value: 'front', label: 'Front', tooltip: { label: 'The docs’ front door', kbd: 'F' } },
              { value: 'page', label: 'Page', tooltip: { label: 'A chapter: How a task runs', kbd: 'P' } },
            ]}
          />
        </div>
        <p className={s.line}>{current.line}</p>
      </div>
    </>
  )
}
