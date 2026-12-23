import type { ReactElement, ReactNode, Ref } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import { Button, type ButtonProps } from '../Button/Button'
import s from './SplitButton.module.css'

/*
 * One action with its alternatives beside it: the button does the likely
 * thing, and the chevron opens a menu of the others. The consumer builds the
 * menu; SplitButton hands it the chevron to use as its trigger. The two sit
 * in a group, named by the main action.
 */

export interface SplitButtonProps extends Omit<ButtonProps, 'variant'> {
  /** Signal for the one way on an ask offers first; both halves take it. */
  variant?: 'default' | 'signal' | 'quiet'
  mainClassName?: string
  moreClassName?: string
  /** The chevron's accessible name: what choosing does, such as "Choose another model". */
  moreLabel: string
  /** The chevron, to give focus back to it from what its menu opened. */
  moreRef?: Ref<HTMLButtonElement>
  /** Renders the menu of alternatives around the given trigger, usually a Menu. */
  menu: (trigger: ReactElement) => ReactNode
  /** Renders the main button inside something of the consumer's, such as a HoverCard that says what it does. */
  around?: (main: ReactElement) => ReactNode
}

export function SplitButton({
  moreLabel,
  moreRef,
  menu,
  variant = 'default',
  size = 'medium',
  className,
  style,
  mainClassName,
  moreClassName,
  around,
  ...main
}: SplitButtonProps) {
  const button = <Button {...main} variant={variant} size={size} className={cx(s.main, mainClassName)} />
  return (
    <span role="group" style={style} className={cx(s.split, size === 'small' && s.small, variant === 'signal' && s.signal, className)}>
      {around === undefined ? button : around(button)}
      {menu(
        /* while the main action works, its alternatives wait too */
        <Button
          ref={moreRef}
          variant={variant}
          size={size}
          className={cx(s.more, moreClassName)}
          aria-label={moreLabel}
          disabled={main.disabled || main.busy}
          onClick={(event) => event.stopPropagation()}
        >
          <Icon name="chevronD" size={10} />
        </Button>,
      )}
    </span>
  )
}
