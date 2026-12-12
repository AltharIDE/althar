import { Dialog as D } from 'radix-ui'
import { type FormEvent, type ReactNode, useLayoutEffect, useRef, useState } from 'react'

import { cx } from '../../lib/dom/cx'
import { leaveBehind } from '../../lib/motion/leaveBehind'
import { reducedMotion, SCALE } from '../../lib/motion/motion'
import { IconButton } from '../IconButton/IconButton'
import s from './Dialog.module.css'

/*
 * A short modal question over the window: a title, a line or two on what
 * happens, what it needs, and its buttons, the one that does it last. Built
 * on Radix's dialog, which keeps focus inside and closes on Escape or a
 * click outside. Mount it to open it, and unmount it to close it: it goes
 * quicker than it came, a still picture of it fading as focus moves on.
 * Closing gives focus back to what had it
 * as it opened, where that is still on the page, else to `returnFocus`. With `onSubmit` it is a
 * form: Enter in a field submits it. One that steps through pages of its
 * own, as a walk in to a service does, has a way back before its title,
 * which Escape takes first, and its pages bring their own buttons.
 */

export interface DialogText {
  back: string
}

export const dialogText: DialogText = { back: 'Back' }

export interface DialogProps {
  title: string
  /** What happens, under the title; the dialog's description. */
  description?: ReactNode
  children?: ReactNode
  /** Its buttons, the one that does it last. Without them, what is in it brings its own. */
  actions?: ReactNode
  /** Escape, a click outside, or the person's Cancel. */
  onClose: () => void
  /** A step back, for a dialog that steps through pages of its own: a round chevron before its title, and what Escape does instead of closing it. */
  onBack?: () => void
  /** A field or module may consume Escape before it closes the dialog or takes its step back. */
  onEscapeKeyDown?: (event: KeyboardEvent) => void
  /** Something in it is under way: a press outside doesn't close it. Escape still does, or steps back. */
  holding?: boolean
  /** Where focus goes as it closes when what had it as it opened is gone by then, such as a button in a popover that closed. */
  returnFocus?: () => HTMLElement | null
  /** Makes it a form, submitted by Enter in a field or a submit button. */
  onSubmit?: () => void
  width?: number
  /** A form longer than a question, such as Report a problem: it sits higher, and may take more of the window. */
  tall?: boolean
  className?: string
  text?: Partial<DialogText>
}

export function Dialog({
  title,
  description,
  children,
  actions,
  onClose,
  onBack,
  onEscapeKeyDown,
  holding = false,
  returnFocus,
  onSubmit,
  width = 420,
  tall = false,
  className,
  text,
}: DialogProps) {
  const t = { ...dialogText, ...text }
  // What had focus as it opened: it has no trigger of Radix's to give focus back to, so it gives it back here.
  const [opener] = useState(() => (typeof document === 'undefined' ? null : document.activeElement))
  // The scrim and the box as last on the page: the portal draws them a render after the dialog mounts, and lets go of them as it unmounts.
  const scrim = useRef<HTMLDivElement | null>(null)
  const box = useRef<HTMLDivElement | null>(null)
  const keep = (into: { current: HTMLDivElement | null }) => (element: HTMLDivElement | null) => {
    if (element !== null) into.current = element
  }
  const [keepScrim] = useState(() => keep(scrim))
  const [keepBox] = useState(() => keep(box))
  // As it unmounts: the scrim fades, and the dialog goes back to where it grew from, with nothing to grow with less motion.
  useLayoutEffect(
    () => () => {
      const [under, over] = [scrim.current, box.current]
      leaveBehind(under, [{ opacity: 1 }, { opacity: 0 }])
      const shrink = reducedMotion() ? 1 : SCALE.pop
      leaveBehind(over, [
        { opacity: 1, transform: 'translateX(-50%) scale(1)' },
        { opacity: 0, transform: `translateX(-50%) scale(${shrink})` },
      ])
    },
    [],
  )
  const heading = <D.Title className={s.title}>{title}</D.Title>
  const body = (
    <>
      {onBack === undefined ? (
        heading
      ) : (
        <div className={s.head}>
          <IconButton icon="chevronL" label={t.back} size="small" className={s.back} onClick={onBack} />
          {heading}
        </div>
      )}
      {description != null && <D.Description className={s.description}>{description}</D.Description>}
      {children != null && <div className={s.body}>{children}</div>}
      {actions != null && <div className={s.actions}>{actions}</div>}
    </>
  )
  return (
    <D.Root
      open
      onOpenChange={(open) => {
        if (!open) onClose()
      }}
    >
      <D.Portal>
        <D.Overlay ref={keepScrim} className={s.overlay} data-fade="" />
        <D.Content
          ref={keepBox}
          data-fade=""
          className={cx('ch-root', s.dialog, tall && s.tall, className)}
          style={{ width: `min(${width}px, calc(100vw - 32px))` }}
          {...(description == null ? { 'aria-describedby': undefined } : {})}
          onEscapeKeyDown={(event) => {
            if (event.defaultPrevented) return
            onEscapeKeyDown?.(event)
            // A step back before it closes.
            if (event.defaultPrevented || onBack === undefined) return
            event.preventDefault()
            onBack()
          }}
          onInteractOutside={holding ? (event) => event.preventDefault() : undefined}
          onCloseAutoFocus={(event) => {
            event.preventDefault()
            if (opener instanceof HTMLElement && opener.isConnected) opener.focus()
            else returnFocus?.()?.focus()
          }}
          asChild={onSubmit !== undefined}
        >
          {onSubmit === undefined ? (
            body
          ) : (
            <form
              onSubmit={(event: FormEvent) => {
                event.preventDefault()
                onSubmit()
              }}
            >
              {body}
            </form>
          )}
        </D.Content>
      </D.Portal>
    </D.Root>
  )
}
