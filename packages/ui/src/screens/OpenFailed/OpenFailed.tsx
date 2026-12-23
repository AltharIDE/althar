import { type Words, words } from '@althar/words'

import { TitleBar, type TitleBarWindow } from '../../chrome/TitleBar/TitleBar'
import type { WindowControls } from '../../chrome/WindowButtons/WindowButtons'
import { Logo } from '../../foundations/Logo/Logo'
import { Button } from '../../primitives/Button/Button'
import s from './OpenFailed.module.css'

/*
 * What shows in the launch's place when the window couldn't open: the
 * runtime never sent its port, or connecting or the first reads failed.
 * It says so, with what went wrong, and offers to try again; the launch
 * never plays on as if still loading.
 */

export type OpenFailedText = Words['kit']['screens']['openFailed']

export const openFailedText: OpenFailedText = words.kit.screens.openFailed

export interface OpenFailedProps {
  /** What went wrong, as it was said. */
  reason: string
  onRetry: () => void
  /** Off a Mac, the window's own buttons in the bar; on macOS the system draws its lights. */
  lights?: 'space' | 'drawn' | 'none'
  window?: TitleBarWindow
  /** With lights='drawn': which buttons, whose manner, at which end (the desktop's). */
  controls?: WindowControls
  text?: Partial<OpenFailedText>
}

export function OpenFailed({ reason, onRetry, lights = 'space', window, controls, text }: OpenFailedProps) {
  const t = { ...openFailedText, ...text }
  return (
    <div className={s.screen}>
      <TitleBar lights={lights} {...(window === undefined ? {} : { window })} {...(controls === undefined ? {} : { controls })}>
        {null}
      </TitleBar>
      <main className={s.body}>
        <div className={s.box} role="alert">
          <Logo size={28} className={s.mark} />
          <h1 className={s.title}>{t.title}</h1>
          <p className={s.reason}>{reason}</p>
          <Button onClick={onRetry}>{t.retry}</Button>
        </div>
      </main>
    </div>
  )
}
