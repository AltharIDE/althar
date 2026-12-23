import { type ReactNode, useId } from 'react'

import { cx } from '../../lib/dom/cx'
import { Field, type FieldProps } from '../../primitives/Field/Field'
import { Problem } from '../../primitives/Problem/Problem'
import { Segmented, type SegmentedProps } from '../../primitives/Segmented/Segmented'
import s from './SetupWalk.module.css'

/*
 * What a setup walk asks for, under its drawing: the way it's made (SSH, a code), and its fields, each named above it
 * with a line under it that says what to give, or what's wrong with what was given.
 */

export interface SetupFieldProps extends FieldProps {
  label: string
  /** Under it: what to give. */
  help?: ReactNode
  /** Under it in its place: what's wrong with what was given. */
  problem?: ReactNode
  /** An address or a command, set as code. */
  mono?: boolean | undefined
}

export function SetupField({ label, help, problem, mono = false, id: given, className, ...field }: SetupFieldProps) {
  const made = useId()
  const id = given ?? made
  const wrong = problem !== undefined && problem !== null && problem !== false
  const under = wrong ? (
    <Problem size="small" id={`${id}-under`}>
      {problem}
    </Problem>
  ) : help !== undefined ? (
    <p className={s.help} id={`${id}-under`}>
      {help}
    </p>
  ) : null
  return (
    <div className={s.field}>
      <label className={s.label} htmlFor={id}>
        {label}
      </label>
      <Field
        id={id}
        invalid={wrong}
        aria-describedby={under === null ? undefined : `${id}-under`}
        className={cx(mono && s.mono, className)}
        {...field}
      />
      {under}
    </div>
  )
}

/** The ways it can be made, side by side, one of them on. */
export function SetupMethod<V extends string>({ className, ...rest }: SegmentedProps<V>) {
  return <Segmented {...rest} className={cx(s.method, className)} />
}
