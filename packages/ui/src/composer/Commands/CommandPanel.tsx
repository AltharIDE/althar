import { useLayoutEffect, useRef } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import type { CommandDetail, CommandOption, CommandState, ComposerCommand } from './commands'
import type { ComposerPick, PickState } from './picks'
import s from './CommandPanel.module.css'

/*
 * The composer's commands, on its top edge as dictation's tray is, while a
 * slash starts what is written. Finding one, each command with what it does
 * and where it stands now; one picked opens into what it acts on (the goal
 * itself), then what it takes, or what Enter will do. A sign at the start of
 * any word opens what it picks into the words (picks.ts), the agent's skills
 * and commands after a slash, each list under its heading, below Althar's own
 * where the word is the message's first. The field keeps the focus and the
 * keys (a combobox over this list): the rows only answer the pointer. It opens
 * by key many times a day, so it is there at once.
 */

/** A row of the panel: a command to pick, one of what it takes, what Enter does with what is written, or a pick for the words. */
export type CommandRow =
  | { readonly kind: 'command'; readonly command: ComposerCommand }
  | { readonly kind: 'option'; readonly option: CommandOption }
  | { readonly kind: 'action'; readonly label: string }
  | { readonly kind: 'pick'; readonly pick: ComposerPick; readonly sign: string }

/**
 * The rows for what is written: the commands it could be, or of the one picked what it takes, or else what Enter does;
 * then, where the word at the caret starts with a sign, the picks it could be (picks.ts).
 */
export const commandRows = (state: CommandState, picking: PickState = { kind: 'none' }): readonly CommandRow[] => {
  const picks: readonly CommandRow[] =
    picking.kind === 'picking' ? picking.matches.map((pick) => ({ kind: 'pick', pick, sign: picking.source.sign })) : []
  if (state.kind === 'finding') return [...state.matches.map((command) => ({ kind: 'command' as const, command })), ...picks]
  if (state.kind !== 'picked') return picks
  if (state.command.unavailable !== undefined) return []
  if (state.options.length > 0) return state.options.map((option) => ({ kind: 'option', option }))
  return state.action === null ? [] : [{ kind: 'action', label: state.action }]
}

export interface CommandPanelProps {
  state: CommandState
  rows: readonly CommandRow[]
  /** A line at its foot, about the picks listed: that the agent hasn't started yet, so these are what was found. */
  note?: string | undefined
  /** The row the keys are on. */
  active: number
  /** The list's id, which the field points at; each row's is it and its place. */
  id: string
  label: string
  onPick: (row: CommandRow) => void
  onActive: (index: number) => void
}

export function CommandPanel({ state, rows, note, active, id, label, onPick, onActive }: CommandPanelProps) {
  const picked = state.kind === 'picked' ? state.command : null
  /* The rows in runs under one heading: Althar's commands and what they take under none, each list of picks under its own. */
  const runs = runsOf(rows)
  /* The row the keys are on stays in sight as they move it past the list's edge, the first row's up to the last too. */
  const list = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    list.current?.querySelector(`[id="${id}-${active}"]`)?.scrollIntoView?.({ block: 'nearest' })
  }, [id, active, rows.length])
  return (
    <div className={s.panel} data-commands="">
      {picked !== null && (picked.detail !== undefined ? <Detail detail={picked.detail} icon={picked} /> : <Head command={picked} />)}
      {rows.length > 0 && (
        <div ref={list} id={id} role="listbox" aria-label={label} className={cx(s.list, picked !== null && s.under)}>
          {runs.map((run) => {
            const options = run.rows.map(({ row, index }) => (
              // A press picks it; the field keeps the focus and the keys.
              <div
                key={keyOf(row, index)}
                id={`${id}-${index}`}
                role="option"
                aria-selected={index === active}
                aria-disabled={(row.kind === 'command' && row.command.unavailable !== undefined) || undefined}
                className={s.row}
                onMouseDown={(event) => event.preventDefault()}
                onMouseMove={() => {
                  if (index !== active) onActive(index)
                }}
                onClick={() => onPick(row)}
              >
                <Row row={row} />
              </div>
            ))
            if (run.heading === null) return options
            const headingId = `${id}-group-${run.first}`
            return (
              <div key={headingId} role="group" aria-labelledby={headingId} className={cx(s.group, run.first > 0 && s.later)}>
                <div id={headingId} role="presentation" className={s.heading}>
                  {run.heading}
                </div>
                {options}
              </div>
            )
          })}
        </div>
      )}
      {note !== undefined && rows.some((row) => row.kind === 'pick') && <p className={s.foot}>{note}</p>}
    </div>
  )
}

/** The rows in runs, each under the heading its picks share, or none, each row with its place in the list. */
const runsOf = (rows: readonly CommandRow[]) => {
  const runs: { heading: string | null; first: number; rows: { row: CommandRow; index: number }[] }[] = []
  rows.forEach((row, index) => {
    const heading = row.kind === 'pick' ? row.pick.group : null
    const last = runs.at(-1)
    if (last !== undefined && last.heading === heading) last.rows.push({ row, index })
    else runs.push({ heading, first: index, rows: [{ row, index }] })
  })
  return runs
}

const keyOf = (row: CommandRow, index: number) =>
  row.kind === 'command'
    ? `/${row.command.name}:${index}`
    : row.kind === 'option'
      ? `option:${row.option.name}`
      : row.kind === 'pick'
        ? `pick:${row.pick.group}:${row.pick.name}`
        : 'action'

function Row({ row }: { row: CommandRow }) {
  if (row.kind === 'pick') {
    const { pick } = row
    return (
      <>
        <span className={s.tile}>
          <Icon name={pick.icon ?? 'tool'} size={13} />
        </span>
        {/* a long name is cut, as a long line is: whole on hover */}
        <span className={cx(s.name, s.pickName)} title={`${row.sign}${pick.name}`}>
          {row.sign}
          {pick.name}
        </span>
        <span className={s.does} title={pick.does}>
          {pick.does}
        </span>
      </>
    )
  }
  if (row.kind === 'action')
    return (
      <>
        <span className={s.tile}>
          <Icon name="up" size={13} />
        </span>
        <span className={s.act}>{row.label}</span>
      </>
    )
  if (row.kind === 'option') {
    const { option } = row
    return (
      <>
        {/* without a mark of its own, its place is kept, so its name lines up with the others' */}
        {option.icon === undefined ? <span /> : <span className={s.tile}>{<Icon name={option.icon} size={13} />}</span>}
        <span className={option.label === undefined ? s.name : s.label}>{option.label ?? option.name}</span>
        <span className={s.does}>{option.does}</span>
        {option.now !== undefined && <span className={s.now}>{option.now}</span>}
      </>
    )
  }
  const { command } = row
  return (
    <>
      <span className={s.tile}>
        <Icon name={command.icon} size={13} />
      </span>
      <span className={s.name}>/{command.name}</span>
      <span className={s.does}>{command.does}</span>
      {(command.unavailable ?? command.now) !== undefined && <span className={s.now}>{command.unavailable ?? command.now}</span>}
    </>
  )
}

/** A command picked that has nothing to show of what it acts on: itself, and why it can't be done here where it can't. */
function Head({ command }: { command: ComposerCommand }) {
  return (
    <div className={s.head}>
      <span className={s.title}>
        <Icon name={command.icon} size={13} />/{command.name}
      </span>
      <span className={s.does}>{command.does}</span>
      {(command.unavailable ?? command.now) !== undefined && <span className={s.now}>{command.unavailable ?? command.now}</span>}
    </div>
  )
}

/** What a command acts on, as it stands: the goal, its objective, its turns and last progress. */
function Detail({ detail, icon }: { detail: CommandDetail; icon: ComposerCommand }) {
  return (
    <div className={s.detail}>
      <div className={s.top}>
        <span className={s.title}>
          <Icon name={icon.icon} size={13} />
          {detail.title}
        </span>
        {(icon.unavailable ?? detail.now) !== undefined && <span className={s.now}>{icon.unavailable ?? detail.now}</span>}
      </div>
      {detail.body !== undefined && <p className={s.body}>{detail.body}</p>}
      {detail.note !== undefined && <p className={s.note}>{detail.note}</p>}
    </div>
  )
}
