import { useEffect, useRef, useState } from 'react'

import type { KeptSetup, RepositorySetup } from '@althar/contracts'
import { Icon, type IconName } from '@althar/ui/foundations'
import { Field, IconButton } from '@althar/ui/primitives'

import { Quiet } from '../../system/Page'
import u from './setup.module.css'

/*
 * A repository's setup, opened: a task's folder through its life, top to bottom on one wire. What's copied in from the
 * person's checkout, then the commands run in order, then the lead starts; and what's run as its folder goes. Each
 * line is changed where it is: pressed, it's a field (Enter keeps it, Escape leaves it, emptied it goes); on hover it
 * moves up or goes; each step adds one at its foot. Who set it says at the end, and that a change makes it the
 * person's. In B it stands on its own over the page; in A and C, opened under its row, flat, never a card in a card.
 */

type Part = 'copy' | 'commands' | 'teardown'

const STEPS: ReadonlyArray<{ part: Part; name: string; icon: IconName; add: string; empty: string; unit: readonly [string, string] }> = [
  { part: 'copy', name: 'Copied in from your checkout', icon: 'copy', add: 'Add a file', empty: 'Nothing copied', unit: ['file', 'files'] },
  {
    part: 'commands',
    name: 'Then it runs, in order',
    icon: 'terminal',
    add: 'Add a command',
    empty: 'Nothing run',
    unit: ['command', 'commands'],
  },
  {
    part: 'teardown',
    name: 'As its folder goes',
    icon: 'remove',
    add: 'Add a command',
    empty: 'Nothing undone',
    unit: ['command', 'commands'],
  },
]

const partsOf = (setup: KeptSetup | null): RepositorySetup => ({
  copy: setup?.copy ?? [],
  commands: setup?.commands ?? [],
  teardown: setup?.teardown ?? [],
})

/** A line of a step: its words, pressed to change them. */
function Line({
  value,
  n,
  file,
  first,
  onChange,
  onUp,
  onRemove,
}: {
  value: string
  n: number | null
  file: boolean
  first: boolean
  onChange: (value: string) => void
  onUp: (() => void) | null
  onRemove: () => void
}) {
  const [editing, setEditing] = useState<string | null>(null)
  const field = useRef<HTMLInputElement>(null)
  // Set once it's kept or left, so the blur as the field goes neither keeps it again nor keeps what Escape left.
  const settled = useRef(false)
  const open = editing !== null
  useEffect(() => {
    if (!open) return
    settled.current = false
    field.current?.focus()
    field.current?.select()
  }, [open])
  const finish = (keep: boolean) => {
    if (settled.current || editing === null) return
    settled.current = true
    if (keep && editing.trim() !== value) onChange(editing.trim())
    setEditing(null)
  }
  if (editing !== null)
    return (
      <form
        className={u.line}
        data-editing=""
        onSubmit={(event) => {
          event.preventDefault()
          finish(true)
        }}
      >
        <span className={u.mark}>{file ? <Icon name="file" size={12} /> : n}</span>
        <Field
          ref={field}
          value={editing}
          onChange={(event) => setEditing(event.target.value)}
          onBlur={() => finish(true)}
          onKeyDown={(event) => {
            if (event.key === 'Escape') finish(false)
          }}
          aria-label={file ? 'The file' : 'The command'}
          spellCheck={false}
          className={u.edit}
        />
      </form>
    )
  return (
    <div className={u.line}>
      <span className={u.mark}>{file ? <Icon name="file" size={12} /> : n}</span>
      <button type="button" className={u.words} onClick={() => setEditing(value)} title="Change it">
        <code>{value}</code>
      </button>
      <span className={u.actions}>
        {onUp !== null && !first && <IconButton icon="up" size="small" label="Run it earlier" onClick={onUp} />}
        <IconButton icon="close" size="small" label={file ? 'Copy it no more' : 'Run it no more'} onClick={onRemove} />
      </span>
    </div>
  )
}

/** A step's foot: a line to add one, open until Escape, so several go in one after another. */
function Adding({ add, file, onAdd }: { add: string; file: boolean; onAdd: (value: string) => void }) {
  const [typed, setTyped] = useState<string | null>(null)
  const field = useRef<HTMLInputElement>(null)
  // Set once it's left, so the blur as the field goes doesn't add what Escape left.
  const left = useRef(false)
  useEffect(() => {
    if (typed === '') field.current?.focus()
  }, [typed])
  const leave = (keep: boolean) => {
    if (left.current || typed === null) return
    left.current = true
    if (keep && typed.trim() !== '') onAdd(typed.trim())
    setTyped(null)
  }
  if (typed === null)
    return (
      <button
        type="button"
        className={u.adding}
        onClick={() => {
          left.current = false
          setTyped('')
        }}
      >
        <span className={u.mark}>
          <Icon name="plus" size={12} />
        </span>
        {add}
      </button>
    )
  return (
    <form
      className={u.line}
      data-editing=""
      onSubmit={(event) => {
        event.preventDefault()
        if (typed.trim() !== '') onAdd(typed.trim())
        setTyped('')
      }}
    >
      <span className={u.mark}>
        <Icon name="plus" size={12} />
      </span>
      <Field
        ref={field}
        value={typed}
        onChange={(event) => setTyped(event.target.value)}
        onBlur={() => leave(true)}
        onKeyDown={(event) => {
          if (event.key === 'Escape') leave(false)
        }}
        placeholder={file ? '.env.local' : 'bun install'}
        aria-label={add}
        spellCheck={false}
        className={u.edit}
      />
    </form>
  )
}

export function Setup({
  setup,
  flat = false,
  onChange,
  onClear,
  failed,
}: {
  setup: KeptSetup | null
  /** Under its row, in A and C: no panels of its own. */
  flat?: boolean
  onChange: (setup: RepositorySetup) => void
  onClear: () => void
  failed: string | null
}) {
  const parts = partsOf(setup)
  const set = (part: Part, lines: ReadonlyArray<string>) => onChange({ ...parts, [part]: lines.filter((one) => one !== '') })
  const step = (part: Part) => {
    const meta = STEPS.find((one) => one.part === part)!
    const lines = parts[part] ?? []
    const file = part === 'copy'
    return (
      <section key={part} className={u.step} data-part={part}>
        <span className={u.node} aria-hidden="true">
          <Icon name={meta.icon} size={13} />
        </span>
        <div className={u.stepHead}>
          <span className={u.stepName}>{meta.name}</span>
          <span className={u.stepCount}>
            {lines.length === 0 ? meta.empty : `${lines.length} ${meta.unit[lines.length === 1 ? 0 : 1]}`}
          </span>
        </div>
        <div className={u.lines}>
          {lines.map((one, index) => (
            <Line
              key={`${index}:${one}`}
              value={one}
              n={index + 1}
              file={file}
              first={index === 0}
              onChange={(value) =>
                set(
                  part,
                  lines.map((line, at) => (at === index ? value : line)),
                )
              }
              onUp={file ? null : () => set(part, lines.toSpliced(index - 1, 2, one, lines[index - 1]!))}
              onRemove={() => set(part, lines.toSpliced(index, 1))}
            />
          ))}
          <Adding add={meta.add} file={file} onAdd={(value) => set(part, [...lines, value])} />
        </div>
      </section>
    )
  }
  return (
    <div className={u.setup} data-flat={flat || undefined}>
      {step('copy')}
      {step('commands')}
      <div className={u.lead}>
        <span className={u.node} data-lead="" aria-hidden="true">
          <Icon name="agents" size={13} />
        </span>
        <span className={u.leadWords}>The lead starts, and the task works</span>
      </div>
      {step('teardown')}
      <footer className={u.foot}>
        <span className={u.by}>
          {setup === null
            ? 'An agent records one as it first sets a task up'
            : setup.by === 'agent'
              ? 'Recorded by an agent as it set a task up; yours once you change it'
              : 'Yours: an agent asks before it changes it'}
        </span>
        {failed !== null && <span className={u.failed}>{failed}</span>}
        {setup !== null && (
          <Quiet icon="reload" onClick={onClear}>
            Let an agent record it again
          </Quiet>
        )}
      </footer>
    </div>
  )
}
