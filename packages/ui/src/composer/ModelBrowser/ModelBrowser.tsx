import { Dialog, RadioGroup, Toggle } from 'radix-ui'
import { useId, useMemo, useRef, useState, type KeyboardEvent, type ReactElement } from 'react'

import { modKey, commandDown } from '../../foundations/keys'
import { unreachable } from '../../foundations/vocabulary'
import { Icon, type IconName } from '../../foundations/Icon/Icon'
import type { Brand } from '../../foundations/brands/brands'
import { BrandMark } from '../../foundations/Marks/Marks'
import { Model, type ModelInfo } from '../../primitives/Model/Model'
import { cx } from '../../lib/dom/cx'
import { useModalExit } from '../../lib/motion/leaveBehind'
import { SCALE } from '../../lib/motion/motion'
import { Tooltip } from '../../primitives/HoverCard/HoverCard'
import { Kbd } from '../../primitives/Kbd/Kbd'
import { Select } from '../../primitives/Select/Select'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import s from './ModelBrowser.module.css'

/** An agent runtime on this machine. Its name is what a row shows; `how` only where something is off. */
export interface RuntimeInfo {
  id: string
  name: string
  /** Where it isn't in its normal state: signed out, out of usage. Left out when all is well, so a row says only the agent's name. */
  how?: string
  /** Its mark. Without one, a generic plug. */
  brand?: Brand
}

export interface ModelBrowserText {
  title: string
  search: string
  filters: string
  all: string
  pinned: string
  connected: string
  connect: string
  columns: { model: string; runtime: string; context: string; effort: string }
  /** The list's name, and what a screen reader hears as the search narrows it. */
  count: (n: number) => string
  use: (model: string, inUse: boolean) => string
  defaultEffort: (model: string) => string
  pin: (model: string) => string
  pinTitle: (pinned: boolean) => string
  block: (model: string) => string
  blockTitle: (blocked: boolean) => string
  /** A context window, in thousands of tokens. */
  context: (k: number) => string
  /** A model whose runtime doesn't say its context window. */
  noContext: string
  empty: (query: string) => string
  keys: { escape: string; up: string; down: string; enter: string; pin: string }
  move: string
  choose: string
  pinVerb: string
  foot: string
  /** Offered beside a change that didn't go through. */
  retry: string
}

export const modelBrowserText: ModelBrowserText = {
  title: 'Models',
  search: 'Search models',
  filters: 'Filter models',
  all: 'All models',
  pinned: 'Pinned',
  connected: 'Connected',
  connect: 'Connect a runtime',
  columns: { model: 'Model', runtime: 'Runtime', context: 'Context', effort: 'Default effort' },
  count: (n) => `${n} models`,
  use: (model, inUse) => `Use ${model}${inUse ? ', in use' : ''}`,
  defaultEffort: (model) => `Default effort for ${model}`,
  pin: (model) => `Pin ${model}`,
  pinTitle: (pinned) => (pinned ? 'Unpin' : 'Pin'),
  block: (model) => `Don’t use ${model}`,
  blockTitle: (blocked) => (blocked ? 'Use again' : 'Don’t use'),
  context: (k) => (k >= 1000 ? `${k / 1000}M` : `${k}k`),
  noContext: '—',
  empty: (q) => `No model matches “${q}”.`,
  keys: { escape: 'esc', up: '↑', down: '↓', enter: '↵', pin: modKey('P') },
  move: 'move',
  choose: 'use',
  pinVerb: 'pin',
  foot: 'Pinned models show in every picker',
  retry: 'Try again',
}

export interface ModelBrowserProps {
  models: readonly ModelInfo[]
  runtimes: readonly RuntimeInfo[]
  /** The model in use, by id. */
  value: string
  /** Your pinned models, by id. */
  pins: readonly string[]
  /** A model's default effort, as you have set it or the runtime has it. */
  defaultEffort: (model: ModelInfo) => string | null
  onPick: (id: string) => void
  onClose: () => void
  onTogglePin: (id: string) => void
  /** The models switched off, by id: no plan picks them, and choosing one here waits until it is switched on again. */
  blocked?: readonly string[]
  /** Switches a model off, or on again. Without it, there is no such control. */
  onToggleBlocked?: (id: string) => void
  onSetDefaultEffort: (id: string, level: string) => void
  /** Add a runtime. Without it, there is no such row. */
  onConnect?: () => void
  /** A change that didn't go through and was taken back, said in the foot until the next; `retry` makes it again. */
  failed?: { readonly text: string; readonly retry?: () => void } | null
  text?: Partial<ModelBrowserText>
}

/**
 * A model's full name on hover or focus, where its row has to cut it short:
 * the title attribute never shows for the keyboard.
 */
function FullName({ name, children }: { name: string; children: ReactElement }) {
  const [open, setOpen] = useState(false)
  const cell = useRef<HTMLSpanElement>(null)
  const cut = () => [...(cell.current?.querySelectorAll('span') ?? [])].some((n) => n.scrollWidth > n.clientWidth)
  return (
    <Tooltip label={name} open={open} onOpenChange={(next) => setOpen(next && cut())}>
      {/* the cell, not the button: a switched-off model's button is disabled and takes neither hover nor a tooltip */}
      <span ref={cell} className={s.name}>
        {children}
      </span>
    </Tooltip>
  )
}

/** All, pinned, or one runtime by id. */
type Filter = { kind: 'all' } | { kind: 'pinned' } | { kind: 'runtime'; id: string }

/* a filter as the rail's radio value */
function keyOf(f: Filter): string {
  switch (f.kind) {
    case 'all':
    case 'pinned':
      return f.kind
    case 'runtime':
      return `runtime:${f.id}`
    default:
      return unreachable(f)
  }
}

/**
 * Every model every connected runtime offers, searchable, with pins. Laid
 * out like a command palette with a filter rail: you arrive typing. It is a
 * modal dialog; the arrows move from the search into the list and along
 * it, Enter uses a model, ⌘P pins the one you are on.
 */
export function ModelBrowser({
  models,
  runtimes,
  value,
  pins,
  defaultEffort,
  onPick,
  onClose,
  onTogglePin,
  blocked = [],
  onToggleBlocked,
  onSetDefaultEffort,
  onConnect,
  failed = null,
  text,
}: ModelBrowserProps) {
  const t = { ...modelBrowserText, ...text }
  const [q, setQ] = useState('')
  const [filter, setFilter] = useState<Filter>({ kind: 'all' })
  const list = useRef<HTMLUListElement>(null)
  const search = useRef<HTMLInputElement>(null)
  const ids = useId()

  const rows = useMemo(() => {
    const needle = q.trim().toLowerCase()
    const runtimeName = (id: string) => runtimes.find((r) => r.id === id)?.name ?? id
    const shown = (m: ModelInfo) => {
      switch (filter.kind) {
        case 'all':
          return true
        case 'pinned':
          return pins.includes(m.id)
        case 'runtime':
          return m.runtime === filter.id
        default:
          return unreachable(filter)
      }
    }
    return (
      models
        .filter(shown)
        .filter((m) => !needle || `${m.name} ${m.id} ${runtimeName(m.runtime)}`.toLowerCase().includes(needle))
        // Usable before switched off, pinned first within each; the sort is stable, so the rest keep their order.
        .toSorted(
          (a, b) =>
            Number(blocked.includes(a.id)) - Number(blocked.includes(b.id)) || Number(pins.includes(b.id)) - Number(pins.includes(a.id)),
        )
    )
  }, [q, filter, pins, blocked, models, runtimes])

  /* where some models have a mark, one without keeps its name in line with theirs */
  const marked = rows.some((m) => m.mark !== undefined)
  /* a column shows only where a row has something in it */
  const hasContext = rows.some((m) => m.context !== undefined)

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    /* a select in a row handles its own arrows, and they bubble here through its portal */
    if (e.defaultPrevented) return
    // A model switched off can't be used: the arrows pass over it.
    const uses = [...(list.current?.querySelectorAll<HTMLButtonElement>('[data-use]:not(:disabled)') ?? [])]
    const focused = document.activeElement
    const at = focused instanceof HTMLButtonElement ? uses.indexOf(focused) : -1
    switch (e.key) {
      case 'ArrowDown':
        e.preventDefault()
        uses[Math.min(uses.length - 1, at + 1)]?.focus()
        break
      case 'ArrowUp':
        e.preventDefault()
        if (at <= 0) search.current?.focus()
        else uses[at - 1]?.focus()
        break
      case 'Enter': {
        // The first that can be used: one switched off is never picked, by a press or a key.
        const first = rows.find((row) => !blocked.includes(row.id))
        if (focused === search.current && first) {
          e.preventDefault()
          onPick(first.id)
        }
        break
      }
      case 'p': {
        if (!commandDown(e) || !(focused instanceof HTMLElement)) break
        const id = focused.closest<HTMLElement>('[data-id]')?.dataset.id
        if (id) {
          e.preventDefault()
          onTogglePin(id)
        }
        break
      }
    }
  }

  // As it unmounts it goes back to its middle, quicker than it came, with nothing to grow with less motion.
  const { scrim, box } = useModalExit((reduced) => [
    { opacity: 1, transform: 'translateX(-50%) scale(1)' },
    { opacity: 0, transform: `translateX(-50%) scale(${reduced ? 1 : SCALE.pop})` },
  ])
  const rail: { filter: Filter; name: string; n: number; icon: IconName }[] = [
    { filter: { kind: 'all' }, name: t.all, n: models.length, icon: 'work' },
    { filter: { kind: 'pinned' }, name: t.pinned, n: pins.length, icon: 'pin' },
  ]
  const filters = new Map<string, Filter>(
    [...rail.map((r) => r.filter), ...runtimes.map((c): Filter => ({ kind: 'runtime', id: c.id }))].map((f) => [keyOf(f), f]),
  )

  return (
    <Dialog.Root
      open
      onOpenChange={(open) => {
        if (!open) onClose()
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay ref={scrim} className={s.overlay} data-fade="" />
        {/* the ch-root class carries type into the portal */}
        <Dialog.Content
          ref={box}
          data-fade=""
          className={cx('ch-root', s.dialog)}
          aria-describedby={undefined}
          onOpenAutoFocus={(e) => {
            e.preventDefault()
            search.current?.focus()
          }}
          onKeyDown={onKeyDown}
        >
          <VisuallyHidden>
            <Dialog.Title>{t.title}</Dialog.Title>
          </VisuallyHidden>
          <div className={s.search}>
            <Icon name="search" size={14} />
            <input
              ref={search}
              type="search"
              value={q}
              onChange={(e) => setQ(e.target.value)}
              placeholder={t.search}
              aria-label={t.search}
            />
            <Kbd>{t.keys.escape}</Kbd>
          </div>
          <div className={s.body}>
            <div className={s.rail}>
              {/* one filter at a time: a radio group, so arrows move along it and the one in force is announced */}
              <RadioGroup.Root
                className={s.railGroup}
                aria-label={t.filters}
                orientation="vertical"
                value={keyOf(filter)}
                onValueChange={(k) => {
                  const f = filters.get(k)
                  if (f) setFilter(f)
                }}
              >
                {rail.map((r) => (
                  <RadioGroup.Item key={r.filter.kind} value={keyOf(r.filter)} className={s.railButton}>
                    <Icon name={r.icon} size={12} />
                    <span>{r.name}</span>
                    <span className={s.railN}>{r.n}</span>
                  </RadioGroup.Item>
                ))}
                <span className={s.railKey}>{t.connected}</span>
                {runtimes.map((c) => (
                  <RadioGroup.Item key={c.id} value={keyOf({ kind: 'runtime', id: c.id })} className={s.railButton}>
                    {c.brand ? <BrandMark brand={c.brand} size={12} /> : <Icon name="plug" size={12} />}
                    <span>{c.name}</span>
                    <span className={s.railN}>{models.filter((m) => m.runtime === c.id).length}</span>
                  </RadioGroup.Item>
                ))}
              </RadioGroup.Root>
              {onConnect && (
                <button type="button" className={cx(s.railButton, s.add)} onClick={onConnect}>
                  <Icon name="plus" size={12} />
                  <span>{t.connect}</span>
                </button>
              )}
            </div>

            <div className={s.results} data-context={hasContext || undefined}>
              <div className={s.cols} aria-hidden="true">
                <span>{t.columns.model}</span>
                <span className={s.colAgent}>{t.columns.runtime}</span>
                {hasContext && <span className={s.colContext}>{t.columns.context}</span>}
                <span>{t.columns.effort}</span>
                <span />
              </div>
              {/* the count, said as the search narrows the list */}
              <span aria-live="polite">{q.trim() && <VisuallyHidden>{t.count(rows.length)}</VisuallyHidden>}</span>
              <ul ref={list} className={s.list} aria-label={t.count(rows.length)}>
                {rows.map((m) => {
                  const c = runtimes.find((x) => x.id === m.runtime)
                  const pinned = pins.includes(m.id)
                  const off = blocked.includes(m.id)
                  const inUse = m.id === value
                  const level = defaultEffort(m)
                  const via = `${ids}-${m.id}-via`
                  const ctx = `${ids}-${m.id}-ctx`
                  return (
                    <li key={m.id} data-id={m.id} className={cx(s.row, off && s.off, inUse && s.current)}>
                      <FullName name={m.name}>
                        <button
                          type="button"
                          data-use
                          className={cx(s.use, marked && m.mark === undefined && s.unmarked)}
                          disabled={off}
                          onClick={() => onPick(m.id)}
                          aria-label={t.use(m.name, inUse)}
                          aria-current={inUse || undefined}
                          aria-describedby={hasContext ? `${via} ${ctx}` : via}
                        >
                          {/* how it is reached is the agent column's to say */}
                          <Model model={{ ...m, via: undefined }} />
                        </button>
                      </FullName>
                      <span className={s.via} id={via}>
                        {c ? (
                          <>
                            {c.name}
                            {c.how && <span>{c.how}</span>}
                          </>
                        ) : (
                          m.runtime
                        )}
                      </span>
                      {hasContext && (
                        <span className={s.ctx} id={ctx}>
                          {m.context === undefined ? t.noContext : t.context(m.context)}
                        </span>
                      )}
                      {m.efforts.length > 0 ? (
                        <Select
                          label={t.defaultEffort(m.name)}
                          options={m.efforts.map((l) => ({ value: l, label: l }))}
                          value={level ?? m.efforts[0] ?? ''}
                          onChange={(l) => onSetDefaultEffort(m.id, l)}
                          width={104}
                        />
                      ) : (
                        <span className={s.none}>—</span>
                      )}
                      <span className={s.actions}>
                        {onToggleBlocked && (
                          <Tooltip label={t.blockTitle(off)} align="end">
                            <Toggle.Root
                              className={cx(s.pin, s.block)}
                              pressed={off}
                              onPressedChange={() => onToggleBlocked(m.id)}
                              aria-label={t.block(m.name)}
                            >
                              <Icon name="stop" size={13} />
                            </Toggle.Root>
                          </Tooltip>
                        )}
                        <Tooltip label={t.pinTitle(pinned)} kbd={t.keys.pin} align="end">
                          <Toggle.Root
                            className={s.pin}
                            pressed={pinned}
                            onPressedChange={() => onTogglePin(m.id)}
                            aria-label={t.pin(m.name)}
                          >
                            <Icon name="pin" size={13} />
                          </Toggle.Root>
                        </Tooltip>
                      </span>
                    </li>
                  )
                })}
              </ul>
              {!rows.length && <p className={s.empty}>{t.empty(q)}</p>}
            </div>
          </div>
          <div className={s.foot}>
            <span aria-hidden="true">
              <Kbd>{t.keys.up}</Kbd>
              <Kbd>{t.keys.down}</Kbd> {t.move}
            </span>
            <span aria-hidden="true">
              <Kbd>{t.keys.enter}</Kbd> {t.choose}
            </span>
            <span aria-hidden="true">
              <Kbd>{t.keys.pin}</Kbd> {t.pinVerb}
            </span>
            {/* a change that didn't go through is said here, in the room the foot's hint keeps, so nothing moves */}
            <span className={cx(s.footRight, failed && s.failed)} role="status">
              {failed ? (
                <>
                  {failed.text}
                  {failed.retry && (
                    <button type="button" className={s.retry} onClick={failed.retry}>
                      {t.retry}
                    </button>
                  )}
                </>
              ) : (
                <span aria-hidden="true">{t.foot}</span>
              )}
            </span>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  )
}
