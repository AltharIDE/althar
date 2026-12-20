import { ChangeView, type ChangeViewProps } from '@althar/ui/outputs'
import { ActionButton } from '@althar/ui/primitives'
import { Delta } from '@althar/ui/primitives'
// radix-ui is the kit's own dependency, not the app's: from its folder.
import { Dialog } from '../../../../packages/ui/node_modules/radix-ui'
import { type KeyboardEvent, type ReactNode, useRef } from 'react'

import { TOTAL } from './change.ts'
import { useLab } from './state.ts'
import { Chapters } from './directions/Chapters.tsx'
import { Calls } from './directions/Calls.tsx'
import { Flow } from './directions/Flow.tsx'
import { MapView } from './directions/Map.tsx'
import { Made } from './directions/Made.tsx'
import s from './LabReview.module.css'

/*
 * Where the task's change view opens (⌘D, or its files on the Outputs
 * card): today's view, as it is, or a direction's guided review over the
 * whole window, in the same frame: what it is, how big, where you are in it,
 * and Close.
 */

/** What a direction draws in the frame: its body, and what it says in the frame's head. */
export interface DirectionProps {
  /** Sets what the head says of where you are in it. */
  readonly keys: React.MutableRefObject<((event: KeyboardEvent) => boolean) | null>
}

export function LabReview(props: ChangeViewProps) {
  const { direction } = useLab()
  if (direction === 'today') return <ChangeView {...props} />
  return (
    <Frame onClose={props.onClose} lights={props.lights ?? 'none'} actions={props.actions} direction={direction}>
      {(keys) =>
        direction === 'a' ? (
          <Chapters keys={keys} />
        ) : direction === 'b' ? (
          <MapView keys={keys} />
        ) : direction === 'c' ? (
          <Flow keys={keys} />
        ) : direction === 'd' ? (
          <Calls keys={keys} />
        ) : (
          <Made keys={keys} />
        )
      }
    </Frame>
  )
}

function Frame({
  onClose,
  lights,
  actions,
  direction,
  children,
}: {
  onClose: () => void
  lights: 'space' | 'none'
  actions: ReactNode
  direction: string
  children: (keys: DirectionProps['keys']) => ReactNode
}) {
  const dialog = useRef<HTMLDivElement>(null)
  const keys = useRef<((event: KeyboardEvent) => boolean) | null>(null)
  const onKeyDown = (event: KeyboardEvent) => {
    const target = event.target as HTMLElement
    if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey) return
    if (target.isContentEditable || target.tagName === 'INPUT' || target.tagName === 'TEXTAREA') return
    if (keys.current?.(event) === true) event.preventDefault()
  }
  return (
    <Dialog.Root
      open
      onOpenChange={(open: boolean) => {
        if (!open) onClose()
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay className={s.overlay} />
        <Dialog.Content
          ref={dialog}
          className={['ch-root', s.dialog, lights === 'space' ? s.underLights : ''].join(' ')}
          aria-describedby={undefined}
          onKeyDown={onKeyDown}
          data-direction={direction}
          onEscapeKeyDown={(event: globalThis.KeyboardEvent) => {
            if (event.target instanceof Element && event.target.closest('[data-own-escape]') !== null) event.preventDefault()
          }}
          onOpenAutoFocus={(event: Event) => {
            event.preventDefault()
            dialog.current?.focus()
          }}
        >
          <header className={s.head}>
            <Dialog.Title className={s.title}>Watch pull request checks once per host</Dialog.Title>
            <span className={s.pr}>PR #1612</span>
            <span className={s.sum}>
              {TOTAL.files} files
              <Delta add={TOTAL.add} del={TOTAL.del} />
            </span>
            <span className={s.actions}>{actions}</span>
            <Dialog.Close asChild>
              <ActionButton icon="close" kbd="Esc">
                Close
              </ActionButton>
            </Dialog.Close>
          </header>
          <div className={s.body}>{children(keys)}</div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  )
}
