import { type KeyboardEvent, useEffect, useId, useRef, useState } from 'react'

import { Icon, type IconName } from '../../foundations/Icon/Icon'
import { Button } from '../../primitives/Button/Button'
import { Field } from '../../primitives/Field/Field'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { Problem } from '../../primitives/Problem/Problem'
import s from './SetupTimeline.module.css'

/*
 * A repository's setup (ADR-080), opened: a task's folder through its life, top to bottom on one wire. What is copied in
 * from the person's checkout, then the commands run in order, then the lead starts and the task works; and what runs as
 * its folder goes, its teardown. Each line is changed where it is: pressed, it is a field (Enter or leaving it keeps it,
 * Escape leaves it as it was, emptied it goes); on hover a command moves up or goes; each step adds one at its foot, in
 * a field that stays open for the next. Under the wire, whose it is (an agent asks before changing the person's), why
 * the last change didn't hold, and a way to hand it back for an agent to record again. It stands on the page's canvas,
 * each step's lines on a panel of their own: never a card in a card.
 */

export interface FolderSetup {
  readonly copy: ReadonlyArray<string>
  readonly commands: ReadonlyArray<string>
  /** What undoes what the commands started outside the folder, run in it just before it goes; absent from an older home. */
  readonly teardown?: ReadonlyArray<string> | undefined
  /** Who has it as it is: an agent that recorded it, or the person who changed it. */
  readonly by?: 'agent' | 'person'
}

/** A step of a folder's life that has lines. */
export type SetupPart = 'copy' | 'commands' | 'teardown'

export const setupTimelineText = {
  steps: {
    copy: 'Copied in from your checkout',
    commands: 'Then it runs, in order',
    teardown: 'As its folder goes',
  } satisfies Record<SetupPart, string>,
  lead: 'The lead starts, and the task works',
  add: { copy: 'Add a file', commands: 'Add a command', teardown: 'Add a command' } satisfies Record<SetupPart, string>,
  none: { copy: 'Nothing copied', commands: 'Nothing run', teardown: 'Nothing undone' } satisfies Record<SetupPart, string>,
  count: (part: SetupPart, n: number) => (part === 'copy' ? (n === 1 ? '1 file' : `${n} files`) : n === 1 ? '1 command' : `${n} commands`),
  placeholder: { copy: '.env.local', commands: 'bun install', teardown: 'docker compose down' } satisfies Record<SetupPart, string>,
  /** A line's field, as a screen reader names it. */
  field: { copy: 'The file', commands: 'The command', teardown: 'The command' } satisfies Record<SetupPart, string>,
  change: 'Change it',
  earlier: (line: string) => `Run ${line} earlier`,
  drop: { copy: (line: string) => `Copy ${line} no more`, run: (line: string) => `Run ${line} no more` },
  byAgent: 'Recorded by an agent as it set a task up; yours once you change it',
  byPerson: 'Yours: an agent asks before it changes it',
  unrecorded: 'An agent records one as it first sets a task up',
  again: 'Let an agent record it again',
  /** Asked before it is handed back: every line goes with it, with nothing to undo. */
  sure: 'Clear this setup? The next task’s agent records it again.',
  clear: 'Clear it',
  keep: 'Keep it',
}

export type SetupTimelineText = typeof setupTimelineText

export interface SetupTimelineProps {
  /** Null until an agent records it. */
  setup: FolderSetup | null
  /** The setup as the person changed it: the whole of it, its empty lines gone. */
  onChange: (setup: { copy: ReadonlyArray<string>; commands: ReadonlyArray<string>; teardown: ReadonlyArray<string> }) => void
  /** Hands it back, kept no more, for an agent to record again. */
  onClear: () => void
  /** Why the last change didn't hold. */
  error?: string | undefined
  text?: Partial<SetupTimelineText>
}

/** Each step's mark on the wire. */
const ICONS: Record<SetupPart, IconName> = { copy: 'copy', commands: 'terminal', teardown: 'remove' }

/** A line of a step: its words, pressed to change them; on hover, up and out. */
function Line({
  value,
  n,
  file,
  label,
  t,
  onChange,
  onUp,
  onRemove,
}: {
  value: string
  n: number
  file: boolean
  label: string
  t: SetupTimelineText
  onChange: (value: string) => void
  /** Moves it up one; null for the first, and for a file, whose order doesn't matter. */
  onUp: (() => void) | null
  onRemove: () => void
}) {
  const [editing, setEditing] = useState<string | null>(null)
  const field = useRef<HTMLInputElement>(null)
  // Set once it is kept or left, so the blur as the field goes neither keeps it again nor keeps what Escape left.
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
  const mark = <span className={s.mark}>{file ? <Icon name="file" size={12} /> : n}</span>
  if (editing !== null)
    return (
      <form
        className={s.line}
        data-editing=""
        onSubmit={(event) => {
          event.preventDefault()
          finish(true)
        }}
      >
        {mark}
        <Field
          ref={field}
          value={editing}
          onChange={(event) => setEditing(event.target.value)}
          onBlur={() => finish(true)}
          onKeyDown={(event) => {
            if (event.key !== 'Escape') return
            // Leaving the line, not what it is on.
            event.stopPropagation()
            finish(false)
          }}
          aria-label={label}
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          className={s.edit}
        />
      </form>
    )
  return (
    <div className={s.line}>
      {mark}
      <button type="button" className={s.words} data-line="" onClick={() => setEditing(value)} title={t.change}>
        <code>{value}</code>
      </button>
      <span className={s.actions}>
        {onUp !== null && <IconButton icon="up" size="small" label={t.earlier(value)} onClick={onUp} />}
        <IconButton icon="close" size="small" label={file ? t.drop.copy(value) : t.drop.run(value)} onClick={onRemove} />
      </span>
    </div>
  )
}

/** A step's foot: a line to add one, open until it is left, so several go in one after another. */
function Adding({ part, t, onAdd }: { part: SetupPart; t: SetupTimelineText; onAdd: (value: string) => void }) {
  const [typed, setTyped] = useState<string | null>(null)
  const field = useRef<HTMLInputElement>(null)
  // Set once it is left, so the blur as the field goes doesn't add what Escape left.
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
  const mark = (
    <span className={s.mark}>
      <Icon name="plus" size={12} />
    </span>
  )
  if (typed === null)
    return (
      <button
        type="button"
        className={s.adding}
        onClick={() => {
          left.current = false
          setTyped('')
        }}
      >
        {mark}
        {t.add[part]}
      </button>
    )
  return (
    <form
      className={s.line}
      data-editing=""
      onSubmit={(event) => {
        event.preventDefault()
        if (typed.trim() !== '') onAdd(typed.trim())
        setTyped('')
      }}
    >
      {mark}
      <Field
        ref={field}
        value={typed}
        onChange={(event) => setTyped(event.target.value)}
        onBlur={() => leave(true)}
        onKeyDown={(event) => {
          if (event.key !== 'Escape') return
          event.stopPropagation()
          leave(false)
        }}
        placeholder={t.placeholder[part]}
        aria-label={t.add[part]}
        spellCheck={false}
        autoCapitalize="off"
        autoCorrect="off"
        className={s.edit}
      />
    </form>
  )
}

/** A repository's setup, as a task's folder lives it: each line changed where it is. */
export function SetupTimeline({ setup, onChange, onClear, error, text }: SetupTimelineProps) {
  const t = { ...setupTimelineText, ...text }
  const ids = useId()
  // Handing it back takes every line with it, so it asks first, where the button was.
  const [asking, setAsking] = useState(false)
  const clearing = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    if (asking) clearing.current?.focus()
  }, [asking])
  // Escape, from either of its buttons, keeps it.
  const stay = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (event.key !== 'Escape') return
    event.preventDefault()
    setAsking(false)
  }
  const parts = { copy: setup?.copy ?? [], commands: setup?.commands ?? [], teardown: setup?.teardown ?? [] }
  const set = (part: SetupPart, lines: ReadonlyArray<string>) => onChange({ ...parts, [part]: lines.filter((one) => one !== '') })
  const step = (part: SetupPart) => {
    const lines = parts[part]
    const file = part === 'copy'
    return (
      <section key={part} className={s.step} data-part={part} aria-labelledby={`${ids}-${part}`}>
        <span className={s.node} aria-hidden="true">
          <Icon name={ICONS[part]} size={13} />
        </span>
        <div className={s.stepHead}>
          <span id={`${ids}-${part}`} className={s.stepName}>
            {t.steps[part]}
          </span>
          <span className={s.stepCount}>{lines.length === 0 ? t.none[part] : t.count(part, lines.length)}</span>
        </div>
        <div className={s.lines}>
          {lines.map((one, index) => (
            <Line
              key={`${index}:${one}`}
              value={one}
              n={index + 1}
              file={file}
              label={t.field[part]}
              t={t}
              onChange={(value) =>
                set(
                  part,
                  lines.map((line, at) => (at === index ? value : line)),
                )
              }
              onUp={file || index === 0 ? null : () => set(part, lines.toSpliced(index - 1, 2, one, lines[index - 1]!))}
              onRemove={() => set(part, lines.toSpliced(index, 1))}
            />
          ))}
          <Adding part={part} t={t} onAdd={(value) => set(part, [...lines, value])} />
        </div>
      </section>
    )
  }
  return (
    <div className={s.setup}>
      {step('copy')}
      {step('commands')}
      <div className={s.lead}>
        <span className={s.node} data-lead="" aria-hidden="true">
          <Icon name="agents" size={13} />
        </span>
        <span className={s.leadWords}>{t.lead}</span>
      </div>
      {step('teardown')}
      <div className={s.foot}>
        <span className={s.by}>{setup === null ? t.unrecorded : setup.by === 'agent' ? t.byAgent : t.byPerson}</span>
        {error !== undefined && (
          <Problem size="small" as="span">
            {error}
          </Problem>
        )}
        {setup !== null &&
          (asking ? (
            <span className={s.sure}>
              <span className={s.sureWords}>{t.sure}</span>
              <Button
                ref={clearing}
                variant="danger"
                size="small"
                onKeyDown={stay}
                onClick={() => {
                  setAsking(false)
                  onClear()
                }}
              >
                {t.clear}
              </Button>
              <Button variant="quiet" size="small" onKeyDown={stay} onClick={() => setAsking(false)}>
                {t.keep}
              </Button>
            </span>
          ) : (
            <Button variant="quiet" size="small" icon="reload" onClick={() => setAsking(true)}>
              {t.again}
            </Button>
          ))}
      </div>
    </div>
  )
}
