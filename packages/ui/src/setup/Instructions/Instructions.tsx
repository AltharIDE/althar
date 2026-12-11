import { useId, useLayoutEffect, useRef } from 'react'

import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { Button } from '../../primitives/Button/Button'
import { FieldArea, FieldError } from '../../primitives/Field/Field'
import { useInSettingsPage } from '../SettingParts/inSettingsPage'
import s from './Instructions.module.css'

/*
 * The person's own instructions, in Settings for every project and in a
 * project's settings for that one: what the coordinator and every task's
 * lead follow, in their words. One field, as tall as what is in it, with how
 * long they may be under it, and, once they differ from what is kept, Save
 * and Cancel beside that; Escape puts them back, and Ctrl or ⌘ with Enter
 * saves. What isn't saved yet is the consumer's to hold, so a look at
 * another section loses nothing. Close to how long they may be, it says how
 * many characters are left, in the same place. Where they are only to be
 * read, as a project's settings show those for every project, the words
 * stand as they were written, in a quiet panel (`InstructionsShown`).
 * On a settings page, the field is the section's white panel, as its rows'
 * are, with how long they may be, quiet, and Save and Cancel at its foot.
 */

export interface InstructionsText {
  /** The field's name. */
  field: string
  /** What goes in it, while it's empty. */
  placeholder: string
  /** How long they may be, in characters, as a number says it. */
  most: (n: string) => string
  /** Close to how long they may be: how many characters are left. */
  left: (n: number) => string
  save: string
  cancel: string
}

export const instructionsText: InstructionsText = {
  field: 'Instructions',
  placeholder: 'How you like agents to work and talk with you: the language to write in, how to run the tests, what to ask you first.',
  most: (n) => `Up to ${n} characters`,
  left: (n) => (n === 1 ? '1 character left' : `${n.toLocaleString('en')} characters left`),
  save: 'Save',
  cancel: 'Cancel',
}

export type InstructionsProps = RootProps<
  'div',
  {
    /** What is in the field: what was kept, or what the person is writing. */
    value: string
    /** It differs from what is kept: Save and Cancel show. */
    changed: boolean
    onChange: (value: string) => void
    /** Keeps what is in the field. */
    onSave: () => void
    /** Puts back what is kept. */
    onCancel: () => void
    /** How long they may be, in characters. */
    limit: number
    /** Why the last save didn't hold. */
    error?: string
    text?: Partial<InstructionsText>
  }
>

/** How close to the limit the characters left are said. */
const NEAR = 200

/** The person's instructions, in a field to write them in, with how long they may be and, once changed, Save and Cancel. */
export function Instructions({ value, changed, onChange, onSave, onCancel, limit, error, text, className, ...rest }: InstructionsProps) {
  const t = { ...instructionsText, ...text }
  const errorId = useId()
  const lengthId = useId()
  const field = useRef<HTMLTextAreaElement>(null)
  const page = useInSettingsPage()
  const left = limit - value.length
  // As tall as what is in it, from a few lines.
  useLayoutEffect(() => {
    const at = field.current
    if (at === null) return
    at.style.height = 'auto'
    at.style.height = `${at.scrollHeight + 2}px`
  }, [value])
  const area = (
    <FieldArea
      ref={field}
      aria-label={t.field}
      aria-describedby={error === undefined ? lengthId : `${lengthId} ${errorId}`}
      invalid={error !== undefined}
      value={value}
      rows={5}
      maxLength={limit}
      placeholder={t.placeholder}
      spellCheck
      data-own-escape={changed ? '' : undefined}
      className={s.field}
      onChange={(event) => onChange(event.target.value)}
      onKeyDown={(event) => {
        if (event.nativeEvent.isComposing) return
        if (event.key === 'Enter' && (event.metaKey || event.ctrlKey) && changed) {
          event.preventDefault()
          onSave()
        } else if (event.key === 'Escape' && changed) {
          event.preventDefault()
          onCancel()
        }
      }}
    />
  )
  const foot = (
    <div className={s.foot}>
      <span id={lengthId} className={s.length}>
        {left <= NEAR ? t.left(Math.max(left, 0)) : t.most(limit.toLocaleString('en'))}
      </span>
      {changed && (
        <span className={s.buttons}>
          <Button size="small" variant="quiet" onClick={onCancel}>
            {t.cancel}
          </Button>
          <Button size="small" variant="ink" onClick={onSave}>
            {t.save}
          </Button>
        </span>
      )}
    </div>
  )
  const failed = error !== undefined && <FieldError id={errorId}>{error}</FieldError>
  if (page)
    return (
      <div className={cx(s.instructions, className)} {...rest}>
        <div className={s.panel} data-invalid={error !== undefined || undefined}>
          {area}
          {foot}
        </div>
        {failed}
      </div>
    )
  return (
    <div className={cx(s.instructions, className)} {...rest}>
      {area}
      {failed}
      {foot}
    </div>
  )
}

export type InstructionsShownProps = RootProps<'div', { body: string }>

/** Instructions only to be read here, as they were written: those for every project, in a project's settings. */
export function InstructionsShown({ body, className, ...rest }: InstructionsShownProps) {
  return (
    <div className={cx(s.shown, className)} {...rest}>
      {body}
    </div>
  )
}
