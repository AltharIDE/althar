import { cx } from '../../lib/dom/cx'
import { Button } from '../../primitives/Button/Button'
import { CopyButton } from '../../primitives/CopyButton/CopyButton'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { Problem } from '../../primitives/Problem/Problem'
import { Skeleton } from '../../primitives/Skeleton/Skeleton'
import { Spinner } from '../../primitives/Spinner/Spinner'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import s from './AccountDoor.module.css'

/*
 * The code Althar shows while the browser confirms it: its letters a cell each, large and in mono, so they read back
 * against the browser's at a glance; under them where it stands, then the quiet ways on. While the cloud is asked for
 * one, its cells hold their place. Run out, they dim, and a new one is a press away. Centred where it is the screen's
 * one thing; set at the start inside a row of settings.
 */

export interface SignInCodeText {
  /** The code, read out a letter at a time. */
  code: (code: string) => string
  asking: string
  waiting: string
  left: (time: string) => string
  copy: string
  openPage: string
  cancel: string
  ranOut: string
  newCode: string
}

export const signInCodeText: SignInCodeText = {
  code: (code) => `Code ${code.replace(/-/g, '').split('').join(' ')}`,
  asking: 'Asking Althar Cloud for a code',
  waiting: 'Waiting for your browser',
  left: (time) => `${time} left`,
  copy: 'Copy',
  openPage: 'Open the page again',
  cancel: 'Cancel',
  ranOut: 'That code ran out.',
  newCode: 'Get a new code',
}

export interface SignInCodeProps {
  /** The code, as the cloud gave it (KX4-27Q); null while it is asked for. */
  code: string | null
  /** How long it still works, as the person reads it (9:41). */
  left?: string
  /** It ran out before the browser confirmed it. */
  ranOut?: boolean
  onOpenPage: () => void
  onCancel: () => void
  onNewCode: () => void
  /** Inside a row of settings: smaller cells, set at the start. */
  compact?: boolean
  className?: string
  text?: Partial<SignInCodeText>
}

/** Six cells, as a code from the cloud has, while it is asked for. */
const HOLDING = 'XXX-XXX'

export function SignInCode({
  code,
  left,
  ranOut = false,
  onOpenPage,
  onCancel,
  onNewCode,
  compact = false,
  className,
  text,
}: SignInCodeProps) {
  const t = { ...signInCodeText, ...text }
  const shown = code ?? HOLDING
  return (
    <div className={cx(s.code, compact ? s.codeCompact : s.codeCentred, className)}>
      <div className={cx(s.cells, ranOut && s.cellsOut)} aria-busy={code === null || undefined}>
        {code !== null && <VisuallyHidden>{t.code(code)}</VisuallyHidden>}
        {shown.split('').map((letter, i) =>
          letter === '-' ? (
            <span key={i} className={s.dash} aria-hidden="true" />
          ) : code === null ? (
            <Skeleton key={i} className={s.cell} aria-hidden="true" />
          ) : (
            <span key={i} className={s.cell} aria-hidden="true">
              {letter}
            </span>
          ),
        )}
      </div>
      {ranOut ? (
        <div className={s.status}>
          <Problem>{t.ranOut}</Problem>
          <Button size="small" onClick={onNewCode}>
            {t.newCode}
          </Button>
        </div>
      ) : (
        <p className={s.status} aria-live="polite">
          <Spinner size="small" />
          <span>{code === null ? t.asking : t.waiting}</span>
          {code !== null && left !== undefined && <span className={s.left}>{t.left(left)}</span>}
        </p>
      )}
      <p className={s.ways}>
        {code !== null && !ranOut && <CopyButton value={code} text={{ copy: t.copy }} />}
        {code !== null && !ranOut && (
          <Button size="small" variant="quiet" icon="external" onClick={onOpenPage}>
            {t.openPage}
          </Button>
        )}
        <LinkButton onClick={onCancel}>{t.cancel}</LinkButton>
      </p>
    </div>
  )
}
