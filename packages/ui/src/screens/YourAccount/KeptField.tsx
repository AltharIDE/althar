import { type KeyboardEvent, useId, useRef, useState } from 'react'

import { cx } from '../../lib/dom/cx'
import { Field, FieldError } from '../../primitives/Field/Field'
import s from './YourAccount.module.css'

export interface KeptFieldProps {
  value: string
  /** What was typed, kept as the field is left or Enter is pressed, where it changed and nothing is wrong with it. */
  onKeep: (value: string) => void
  /** What is wrong with what is typed, said under it as it is typed; null where nothing is. */
  problemOf?: (draft: string) => string | null
  /** What was refused of the last one kept, said under it until it is typed again. */
  refused?: string | undefined
  /** Before what is typed, as part of it: @ for a handle. */
  prefix?: string
  /** What is typed, as it is taken: a handle in lowercase, say. */
  shapeOf?: (typed: string) => string
  labelledBy: string
  describedBy?: string
}

/** A field kept as it is left or Enter is pressed; Escape puts back what was kept. Its problem is said under it. */
export function KeptField({ value, onKeep, problemOf, refused, prefix, shapeOf, labelledBy, describedBy }: KeptFieldProps) {
  const [draft, setDraft] = useState(value)
  const [was, setWas] = useState(value)
  const [typed, setTyped] = useState(false)
  // Kept elsewhere, or put back: the field shows it, but never over what is being typed, which is kept as it is left.
  if (was !== value) {
    setWas(value)
    if (!typed) setDraft(value)
  }
  const problem = problemOf?.(draft) ?? (typed ? null : (refused ?? null))
  const errorId = useId()
  // Escape leaves the field as it was: the blur that follows keeps nothing.
  const leaving = useRef(false)
  const keep = () => {
    if (!leaving.current && problem === null && draft !== value) onKeep(draft)
    leaving.current = false
    setTyped(false)
  }
  const onKey = (event: KeyboardEvent<HTMLInputElement>) => {
    // Enter leaves the field, which keeps it: one way to keep, so it is kept once.
    if (event.key === 'Enter') event.currentTarget.blur()
    if (event.key === 'Escape') {
      leaving.current = true
      setDraft(value)
      event.currentTarget.blur()
    }
  }
  return (
    <span className={s.kept}>
      <span className={s.fieldBox}>
        {prefix !== undefined && (
          <span className={s.prefix} aria-hidden="true">
            {prefix}
          </span>
        )}
        <Field
          value={draft}
          onChange={(event) => {
            setTyped(true)
            setDraft(shapeOf === undefined ? event.target.value : shapeOf(event.target.value))
          }}
          onBlur={keep}
          onKeyDown={onKey}
          invalid={problem !== null}
          spellCheck={false}
          aria-labelledby={labelledBy}
          aria-describedby={problem === null ? describedBy : errorId}
          className={cx(prefix !== undefined && s.prefixed)}
        />
      </span>
      {problem !== null && <FieldError id={errorId}>{problem}</FieldError>}
    </span>
  )
}
