import { useEffect, useId, useRef, useState } from 'react'

import { type Words, words } from '@althar/words'

import { cx } from '../../lib/dom/cx'
import { focusIsIdle } from '../../lib/dom/focusQuietly'
import { Button } from '../Button/Button'
import { Field, FieldError } from '../Field/Field'
import s from './NoteForm.module.css'

/*
 * A one-line note sent with an action: sending a change back, saying why.
 * It takes focus when it appears; given back what didn't go through
 * (`unsent`), only while nothing else has it. Enter or the button sends it; sent empty,
 * it says what is missing rather than greying the button out. Escape or
 * Cancel, from anywhere in the form, puts it away.
 */

export type NoteFormText = Words['kit']['primitives']['noteForm']

export const noteFormText: NoteFormText = words.kit.primitives.noteForm

export interface NoteFormProps {
  onSubmit: (note: string) => void
  onCancel: () => void
  /** What the field starts with. */
  defaultValue?: string
  /** What was written and didn't go through: there again to send, taking no focus from where the person went on to. */
  unsent?: string
  /** Sending: the button says so and ignores presses. */
  pending?: boolean
  className?: string
  text?: Partial<NoteFormText>
}

export function NoteForm({ onSubmit, onCancel, defaultValue = '', unsent, pending = false, className, text }: NoteFormProps) {
  const t = { ...noteFormText, ...text }
  const [draft, setDraft] = useState(unsent ?? defaultValue)
  const [missing, setMissing] = useState(false)
  const field = useRef<HTMLInputElement>(null)
  const errorId = useId()
  const givenBack = useRef(unsent !== undefined)
  useEffect(() => {
    if (!givenBack.current || focusIsIdle()) field.current?.focus()
  }, [])
  return (
    <form
      className={cx(s.form, className)}
      onSubmit={(e) => {
        e.preventDefault()
        const said = draft.trim()
        if (said) onSubmit(said)
        else {
          setMissing(true)
          field.current?.focus()
        }
      }}
      onKeyDown={(e) => {
        if (e.key !== 'Escape') return
        /* the form's Escape, not the panel's around it */
        e.preventDefault()
        e.stopPropagation()
        onCancel()
      }}
    >
      {/* what is missing says so under the field, so the buttons beside it stay put */}
      <span className={s.entry}>
        <Field
          ref={field}
          value={draft}
          aria-label={t.placeholder}
          placeholder={t.placeholder}
          invalid={missing}
          aria-describedby={missing ? errorId : undefined}
          onChange={(e) => {
            setDraft(e.target.value)
            if (e.target.value.trim()) setMissing(false)
          }}
        />
        {missing && <FieldError id={errorId}>{t.empty}</FieldError>}
      </span>
      {/* the two buttons go together: where the line is short they move under the field as a pair, at its end */}
      <span className={s.actions}>
        <Button variant="quiet" onClick={onCancel}>
          {t.cancel}
        </Button>
        <Button type="submit" busy={pending}>
          {t.submit}
        </Button>
      </span>
    </form>
  )
}
