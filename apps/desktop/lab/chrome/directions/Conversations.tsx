import { type ComponentProps, type ComponentType, useLayoutEffect, useState } from 'react'
import { createPortal } from 'react-dom'

import type { BoardTask } from '@althar/contracts'
import { Icon } from '@althar/ui/foundations'
import { IconButton, LiveDot, Menu, MenuGroup, MenuItem, MenuSeparator } from '@althar/ui/primitives'
import { ThreadMeasure } from '@althar/ui/thread'

import { type AsidesBar, asidesOf } from '../../../src/renderer/features/project/Asides'
import { coordinatorSigned } from '../../../src/renderer/shared/thread/signed'
import { ago } from '../../../src/renderer/shared/words/time'
import { usePick } from '../state.ts'
import s from './conversations.module.css'

/*
 * 4 · The coordinator's bar. Today's is the app's own AsidesBar. Every direction here draws the same conversations from
 * the same board, picks and clears through the same calls, and never reorders them: the coordinator first, then the
 * asides in the order they were started, a new one at the end. Opening one only moves which is lit.
 *
 * A · Refined: today's band and type, each conversation where it was; the open one in ink, its weight's width kept
 *     at rest so nothing beside it moves; the rest a menu away at the end, with + after it.
 * B · One bar: the same row in the project's own header, where its name was (the window's tab already names the
 *     project); the conversation starts right under it. Two bars over the thread, not three.
 * C · At the composer: no bar over the thread at all; who you talk to is a row of tabs just over where you type.
 * D · Floating: no band; the open conversation's name floats over the thread's top edge, the rest in its menu.
 */

type Props = ComponentProps<typeof AsidesBar>

interface Conversation {
  readonly id: string | null
  readonly title: string
  readonly running: boolean
  readonly at: string | undefined
}

/** At most this many asides beside the coordinator; the others are in the menu. */
const SHOWN = 3

const conversationsOf = (props: Props) => {
  const open = props.open.kind === 'coordinator' ? null : props.open.taskId
  const { recent, older } = asidesOf(props.scratch, props.now, {
    open,
    first: props.first,
    ...(props.title === undefined ? {} : { title: props.title }),
  })
  const task = (id: string): BoardTask | undefined => props.scratch.find((one) => one.taskId === id)
  const started = (id: string) => Date.parse(task(id)?.createdAt ?? new Date(props.now).toISOString())
  // In the order they were started: what was there stays where it was.
  const byStart = [...recent].sort((a, b) => started(a.id) - started(b.id))
  const asides: Conversation[] = byStart.map((one) => ({
    id: one.id,
    title: one.title,
    running: one.running === true,
    at: task(one.id)?.latest?.at ?? task(one.id)?.createdAt,
  }))
  // The newest few beside the coordinator; one opened from the menu that isn't among them takes the last place.
  let shown = asides.slice(-SHOWN)
  if (open !== null && !shown.some((one) => one.id === open)) {
    const opened = asides.find((one) => one.id === open)
    if (opened !== undefined) shown = [...shown.slice(1), opened]
  }
  const hidden = [
    ...asides.filter((one) => !shown.includes(one)),
    ...older.map((one) => ({ id: one.id, title: one.title, running: false, at: task(one.id)?.createdAt })),
  ]
  return { open, asides, shown, hidden, olderCount: older.length }
}

const COORDINATOR: Conversation = { id: null, title: 'Coordinator', running: false, at: undefined }

/** One conversation's tab: its mark or live dot, its name, which keeps its lit weight's width at rest. */
function Tab({
  one,
  lit,
  onPick,
  onClear,
  look,
}: {
  one: Conversation
  lit: boolean
  onPick: () => void
  onClear?: (() => void) | undefined
  look: 'band' | 'header' | 'composer'
}) {
  const name = one.title || 'New aside'
  return (
    <span className={s.tabWrap} data-look={look} data-lit={lit || undefined}>
      <button
        type="button"
        role="tab"
        aria-selected={lit}
        className={s.tab}
        data-untitled={one.title === '' || undefined}
        title={name}
        onClick={onPick}
      >
        {one.id === null ? <span className={s.mark}>{coordinatorSigned.mark}</span> : one.running ? <LiveDot pulse /> : null}
        <span className={s.name} data-text={name}>
          <span>{name}</span>
        </span>
      </button>
      {onClear !== undefined && (
        <button type="button" className={s.clear} aria-label={`Clear ${name}`} onClick={onClear}>
          <Icon name="close" size={11} />
        </button>
      )}
    </span>
  )
}

/** Every conversation, the latest spoken in first, a menu away: the coordinator, the asides, the older ones, New aside. */
function AllMenu({ props, trigger, all }: { props: Props; trigger: React.ReactElement; all: ReturnType<typeof conversationsOf> }) {
  const when = (at: string | undefined) => (at === undefined ? undefined : ago(at, new Date(props.now)))
  const latest = [...all.asides].sort((a, b) => Date.parse(b.at ?? '') - Date.parse(a.at ?? ''))
  return (
    <Menu label="Conversations" trigger={trigger} align="end" width={300}>
      <MenuItem lead={<span className={s.menuMark}>{coordinatorSigned.mark}</span>} onSelect={() => props.onPick(null)}>
        Coordinator
      </MenuItem>
      <MenuGroup label="Asides">
        {latest.map((one) => (
          <MenuItem
            key={one.id}
            lead={one.running ? <LiveDot pulse /> : <span />}
            hint={when(one.at)}
            onSelect={() => props.onPick(one.id)}
          >
            {one.title || 'New aside'}
          </MenuItem>
        ))}
      </MenuGroup>
      <MenuSeparator />
      <MenuItem icon="plus" kbd="⌘J" onSelect={props.onNew}>
        New aside
      </MenuItem>
    </Menu>
  )
}

/** The row of conversations, as A, B and C draw it; only where it sits and its look differ. */
function Row({ props, look }: { props: Props; look: 'band' | 'header' | 'composer' }) {
  const all = conversationsOf(props)
  const more = all.hidden.length
  return (
    <div className={s.row} data-look={look} role="tablist" aria-label="Conversations">
      <Tab one={COORDINATOR} lit={all.open === null} onPick={() => props.onPick(null)} look={look} />
      {look !== 'composer' && all.shown.length > 0 && <span className={s.rule} aria-hidden />}
      {all.shown.map((one) => (
        <Tab
          key={one.id}
          one={one}
          lit={all.open === one.id}
          onPick={() => props.onPick(one.id)}
          onClear={() => props.onClear([one.id!])}
          look={look}
        />
      ))}
      <span className={s.end}>
        <AllMenu
          props={props}
          all={all}
          trigger={
            <button type="button" className={s.more} aria-label="Every conversation">
              {more > 0 && <span>{more} more</span>}
              <Icon name="chevronD" size={12} />
            </button>
          }
        />
        <IconButton icon="plus" size="small" label="New aside" kbd="⌘⇧J" tooltipAlign="end" onClick={props.onNew} />
      </span>
    </div>
  )
}

/** D: the open conversation's name, floating over the thread's top edge; the rest in its menu. */
function Floating({ props }: { props: Props }) {
  const all = conversationsOf(props)
  const open = all.open === null ? COORDINATOR : (all.asides.find((one) => one.id === all.open) ?? COORDINATOR)
  const atWork = all.asides.filter((one) => one.running && one.id !== all.open).length
  return (
    <div className={s.floating}>
      <AllMenu
        props={props}
        all={all}
        trigger={
          <button type="button" className={s.floatName}>
            {open.id === null ? <span className={s.mark}>{coordinatorSigned.mark}</span> : open.running ? <LiveDot pulse /> : null}
            <span className={s.floatTitle}>{open.title || 'New aside'}</span>
            <Icon name="chevronD" size={12} />
            {all.asides.length > 0 && (
              <span className={s.count} aria-label={`${all.asides.length} asides`}>
                {atWork > 0 && <LiveDot pulse />}
                {all.asides.length}
              </span>
            )}
          </button>
        }
      />
      {open.id !== null && (
        <button type="button" className={s.floatBack} onClick={() => props.onPick(null)}>
          <Icon name="chevronL" size={12} />
          Coordinator
        </button>
      )}
      <span className={s.floatGap} />
      <IconButton icon="plus" size="small" label="New aside" className={s.floatPlus} onClick={props.onNew} />
    </div>
  )
}

/** Where an element the app draws is, once it is drawn: a portal's target. */
const useTarget = (find: () => HTMLElement | null, key: string) => {
  const [target, setTarget] = useState<HTMLElement | null>(null)
  useLayoutEffect(() => {
    let frame = 0
    const look = () => {
      const found = find()
      if (found !== target) setTarget(found)
      if (found === null) frame = requestAnimationFrame(look)
    }
    look()
    return () => cancelAnimationFrame(frame)
  })
  // eslint-disable-next-line react-hooks/exhaustive-deps -- the key says when to look again
  return key === '' ? null : target
}

/** C's row: in the composer's own place, over it, in the thread's measure. */
function AtComposer({ props }: { props: Props }) {
  const key = props.open.kind === 'coordinator' ? 'coordinator' : props.open.taskId
  const target = useTarget(() => {
    const column = document.querySelector('[data-lab-talk]')
    const host = column?.querySelector<HTMLElement>('[class*="TaskFace-module__composer"]') ?? null
    host?.setAttribute('data-lab-composer-host', '')
    return host
  }, key)
  if (target === null) return null
  return createPortal(
    <div className={s.composerRow}>
      <ThreadMeasure>
        <Row props={props} look="composer" />
      </ThreadMeasure>
    </div>,
    target,
  )
}

/** B's row: in the project's header, where its name was. */
function InHeader({ props }: { props: Props }) {
  const target = useTarget(() => document.querySelector<HTMLElement>('[data-lab-slot]'), 'header')
  if (target === null) return null
  return createPortal(<Row props={props} look="header" />, target)
}

export function LabAsidesBar({ Real, ...props }: Props & { Real: ComponentType<Props> }) {
  const pick = usePick('bar')
  if (pick === 'a') return <Row props={props} look="band" />
  if (pick === 'b') return <InHeader props={props} />
  if (pick === 'c') return <AtComposer props={props} />
  if (pick === 'd') return <Floating props={props} />
  return <Real {...props} />
}

/** Where B's row goes in the project's header: before its name, which gives way while the row is there. */
export function LabHeaderSlot() {
  const pick = usePick('bar')
  return pick === 'b' ? <div className={s.slot} data-lab-slot="" /> : null
}
