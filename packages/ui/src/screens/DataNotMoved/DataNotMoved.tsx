import { useId } from 'react'

import { type Words, words } from '@althar/words'

import { TitleBar, type TitleBarWindow } from '../../chrome/TitleBar/TitleBar'
import type { WindowControls } from '../../chrome/WindowButtons/WindowButtons'
import { Logo } from '../../foundations/Logo/Logo'
import { Button } from '../../primitives/Button/Button'
import s from './DataNotMoved.module.css'

/*
 * What the window shows instead of opening when an update couldn't move the
 * person's data to its new shape: their data is safe, where the copy from
 * before the update is, what stopped it, and a way to report it. Nothing else
 * of Althar runs behind it, so there is nothing to go back to. The same where a
 * newer Althar moved it on already: which one to install, and the way to it.
 */

export type DataNotMovedText = Words['kit']['screens']['dataNotMoved']

export const dataNotMovedText: DataNotMovedText = words.kit.screens.dataNotMoved

export interface DataNotMovedProps {
  /** What stopped: a migration (`moving`), or the copy before it (`copying`), so nothing was moved; or the data is a newer Althar’s (`newer`). */
  stopped: 'moving' | 'copying' | 'newer'
  /** Where the copy from before the update is, as the person knows the place; null where none was made. */
  backup: string | null
  /** What went wrong, as it was said. */
  reason: string
  /** With `newer`, the version that opened the data last; null where that isn’t known. */
  version?: string | null
  /** With `newer`, goes to where that version is downloaded from. */
  onGet?: () => void
  /** Shows the copy in the system's file manager. Without it, the page only says where it is. */
  onShowBackup?: () => void
  /** Reports the problem. Without it, nothing offers to. */
  onReport?: () => void
  /** Off a Mac, draw the window's own controls; on macOS the system draws its lights. */
  lights?: 'space' | 'drawn' | 'none'
  window?: TitleBarWindow
  /** With lights='drawn': which buttons, whose manner, at which end (the desktop's). */
  controls?: WindowControls
  text?: Partial<DataNotMovedText>
}

export function DataNotMoved({
  stopped,
  backup,
  reason,
  version = null,
  onGet,
  onShowBackup,
  onReport,
  lights = 'space',
  window,
  controls,
  text,
}: DataNotMovedProps) {
  const t = { ...dataNotMovedText, ...text }
  const titleId = useId()
  const copyId = useId()
  const reasonId = useId()
  const newer = stopped === 'newer'
  const safe = newer ? t.older.said(version) : stopped === 'copying' ? t.notCopied : backup === null ? t.untouched : t.copied
  return (
    <div className={s.screen}>
      <TitleBar lights={lights} {...(window === undefined ? {} : { window })} {...(controls === undefined ? {} : { controls })}>
        {null}
      </TitleBar>
      <main className={s.body} aria-labelledby={titleId}>
        <div className={s.page}>
          <Logo size={28} className={s.mark} />
          <div className={s.said} role="alert">
            <h1 id={titleId} className={s.title}>
              {newer ? t.older.title : t.title}
            </h1>
            <p className={s.safe}>{safe}</p>
          </div>
          {backup !== null && (
            <section className={s.part} aria-labelledby={copyId}>
              <h2 id={copyId} className={s.label}>
                {t.copy}
              </h2>
              <p className={s.path}>{backup}</p>
              {onShowBackup && (
                <Button size="small" icon="folder" className={s.show} onClick={onShowBackup}>
                  {t.show}
                </Button>
              )}
            </section>
          )}
          {!newer && (
            <section className={s.part} aria-labelledby={reasonId}>
              <h2 id={reasonId} className={s.label}>
                {t.stoppedBy}
              </h2>
              <p className={s.reason}>{reason}</p>
            </section>
          )}
          {newer && onGet && (
            <Button className={s.report} onClick={onGet}>
              {t.older.get(version)}
            </Button>
          )}
          {!newer && onReport && (
            <Button className={s.report} onClick={onReport}>
              {t.report}
            </Button>
          )}
        </div>
      </main>
    </div>
  )
}
