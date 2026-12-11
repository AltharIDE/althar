import { type KeyboardEvent, useId, useRef, useState } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { Button } from '../../primitives/Button/Button'
import { Dialog } from '../../primitives/Dialog/Dialog'
import { Problem } from '../../primitives/Problem/Problem'
import { Skeleton } from '../../primitives/Skeleton/Skeleton'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import type { CatalogAgent } from './AgentCatalog'
import s from './CatalogPicker.module.css'

/*
 * Browse agents: the ACP registry's agents to connect, found by a field over them. Each is a module, as a settings page
 * draws one, flat on the dialog's paper: its initial on a round, its name and version, what it is in a line or two, and,
 * where it can't run here, why. The whole module connects it, its maker's guide on hover beside the way in. The list
 * keeps its height as it is filtered, read or found empty, so the dialog never jumps. Its own command and reading the
 * registry again are the dialog's quiet ways at its foot. Arrow keys go from the field down the agents and back.
 */

export const catalogPickerText = {
  title: 'Connect an agent',
  find: 'Search agents',
  label: 'Agent catalog',
  connect: (name: string) => `Connect ${name}`,
  guide: 'Setup',
  noBuild: 'No distribution for this device',
  refreshing: 'Refreshing the agent registry…',
  empty: 'No agents in the registry yet',
  emptyLine: 'Refresh it, or connect one by its own command.',
  noMatch: (query: string) => `No agents match “${query}”`,
  noMatchLine: 'Connect it by its own command instead.',
  refresh: 'Refresh registry',
  custom: 'Use a custom command',
}

const matches = (item: CatalogAgent, query: string) => `${item.name} ${item.description}`.toLowerCase().includes(query.toLowerCase())

export function CatalogPicker({
  items,
  refreshing,
  problem,
  onClose,
  onConnect,
  onCustom,
  onRefresh,
  onGuide,
}: {
  items: ReadonlyArray<CatalogAgent>
  refreshing: boolean
  problem: string | null | undefined
  onClose: () => void
  onConnect: (item: CatalogAgent) => void
  onCustom: () => void
  onRefresh: () => void
  onGuide: (url: string) => void
}) {
  const t = catalogPickerText
  const id = useId()
  const field = useRef<HTMLInputElement>(null)
  const list = useRef<HTMLUListElement>(null)
  const [query, setQuery] = useState('')
  const typed = query.trim()
  const shown = items.filter((item) => matches(item, typed))
  // From the field down the agents that can be connected, and back up to it; a letter typed on one goes to the field.
  const heads = () => [...(list.current?.querySelectorAll<HTMLButtonElement>('button[data-head]:not(:disabled)') ?? [])]
  const onField = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'ArrowDown') {
      event.preventDefault()
      heads()[0]?.focus()
    }
  }
  const onHead = (event: KeyboardEvent<HTMLButtonElement>) => {
    const all = heads()
    const at = all.indexOf(event.currentTarget)
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault()
      const to = event.key === 'ArrowDown' ? all[at + 1] : at <= 0 ? field.current : all[at - 1]
      to?.focus()
    } else if (event.key.length === 1 && event.key !== ' ' && !event.metaKey && !event.ctrlKey && !event.altKey) {
      field.current?.focus()
    }
  }

  // What stands in the list's place: the agents' shapes while the registry is first read, else why there are none.
  const empty =
    shown.length > 0 ? null : items.length === 0 && refreshing ? (
      <ul className={s.list} aria-hidden="true">
        {[0.42, 0.3, 0.36, 0.26].map((width) => (
          <li key={width} className={s.placeholder}>
            <Skeleton shape="block" className={s.placeholderMark} />
            <span className={s.placeholderWords}>
              <Skeleton width={`${Math.round(width * 100)}%`} />
              <Skeleton width={`${Math.round((width + 0.4) * 100)}%`} />
            </span>
          </li>
        ))}
      </ul>
    ) : items.length === 0 && problem != null ? null : (
      <div className={s.empty}>
        <span className={s.emptyMark} aria-hidden="true">
          <Icon name={items.length === 0 ? 'agents' : 'search'} size={16} />
        </span>
        <p className={s.emptyTitle}>{items.length === 0 ? t.empty : t.noMatch(typed)}</p>
        <p className={s.emptyLine}>{items.length === 0 ? t.emptyLine : t.noMatchLine}</p>
      </div>
    )

  return (
    <Dialog
      title={t.title}
      width={580}
      tall
      onClose={onClose}
      // Escape in the field empties it first; again, it closes the dialog.
      onEscapeKeyDown={(event) => {
        if (query === '' || document.activeElement !== field.current) return
        event.preventDefault()
        setQuery('')
      }}
      className={s.dialog}
      actions={
        <div className={s.foot}>
          <Button variant="quiet" size="small" icon="reload" busy={refreshing} onClick={onRefresh}>
            {t.refresh}
          </Button>
          <Button variant="quiet" size="small" icon="terminal" onClick={onCustom}>
            {t.custom}
          </Button>
        </div>
      }
    >
      <label className={s.find}>
        <Icon name="search" size={14} />
        <input
          ref={field}
          type="search"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={onField}
          aria-label={t.find}
          aria-controls={`${id}-list`}
          placeholder={t.find}
          spellCheck={false}
          autoComplete="off"
        />
      </label>
      {problem != null && (
        <Problem size="small" className={s.problem}>
          {problem}
        </Problem>
      )}
      <div className={s.results}>
        <output>{refreshing && <VisuallyHidden>{t.refreshing}</VisuallyHidden>}</output>
        <ul ref={list} id={`${id}-list`} className={s.list} aria-label={t.label} hidden={shown.length === 0}>
          {shown.map((item) => {
            const unavailable = item.command === null
            const about = `${id}-${item.id}`
            return (
              <li key={item.id} className={s.agent} data-unavailable={unavailable || undefined}>
                <button
                  type="button"
                  data-head
                  className={s.head}
                  aria-label={t.connect(item.name)}
                  aria-describedby={about}
                  disabled={unavailable}
                  onClick={() => onConnect(item)}
                  onKeyDown={onHead}
                >
                  <span className={s.mark} aria-hidden="true">
                    {item.name.trim().charAt(0).toUpperCase()}
                  </span>
                  <span className={s.words}>
                    <span className={s.name}>
                      {item.name}
                      {item.version !== null && <span className={s.version}>{item.version}</span>}
                    </span>
                    <span id={about} className={s.about}>
                      <span className={s.description}>{item.description}</span>
                      {unavailable && <span className={s.why}>{item.problem ?? t.noBuild}</span>}
                    </span>
                  </span>
                </button>
                <span className={s.end}>
                  {item.guide !== null && (
                    <Button variant="quiet" size="small" trailingIcon="external" className={s.guide} onClick={() => onGuide(item.guide!)}>
                      {t.guide}
                    </Button>
                  )}
                  {!unavailable && <Icon name="chevron" size={12} className={s.chevron} />}
                </span>
              </li>
            )
          })}
        </ul>
        {empty}
      </div>
    </Dialog>
  )
}
