import type { ComponentProps } from 'react'

import { cx } from '../../lib/dom/cx'
import { Problem } from '../Problem/Problem'
import s from './Field.module.css'

export interface FieldProps extends Omit<ComponentProps<'input'>, 'size'> {
  /** large: a name you are giving something, set like a title. */
  size?: 'default' | 'large'
  /** What is in it will not do. Point aria-describedby at the words that say why. */
  invalid?: boolean
}

/**
 * One line of text to type: a note, a URL, a name. Paper with a hairline,
 * and violet while you type in it. It needs a name: a label pointing at
 * it, or an aria-label.
 */
export function Field({ size = 'default', invalid = false, className, type = 'text', ...rest }: FieldProps) {
  return (
    <input type={type} aria-invalid={invalid || undefined} className={cx(s.field, s[size], invalid && s.invalid, className)} {...rest} />
  )
}

export interface FieldAreaProps extends ComponentProps<'textarea'> {
  /** What is in it will not do. Point aria-describedby at the words that say why. */
  invalid?: boolean
}

/**
 * Several lines of text to type: a description, a body. A Field that runs
 * down the page, and can be pulled longer. It needs a name, as a Field does.
 */
export function FieldArea({ invalid = false, rows = 5, className, ...rest }: FieldAreaProps) {
  return (
    <textarea rows={rows} aria-invalid={invalid || undefined} className={cx(s.field, s.area, invalid && s.invalid, className)} {...rest} />
  )
}

/** Why a Field's value will not do, under it: a small Problem. Give it an id and point the field's aria-describedby at it. */
export function FieldError({ id, children }: { id: string; children: ComponentProps<'span'>['children'] }) {
  return (
    <Problem as="span" size="small" id={id} className={s.error}>
      {children}
    </Problem>
  )
}
