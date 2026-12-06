import { cx } from '../../src/lib/dom/cx'
import { Button } from '../../src/primitives/Button/Button'
import { CopyButton } from '../../src/primitives/CopyButton/CopyButton'
import { LinkButton } from '../../src/primitives/LinkButton/LinkButton'
import { Problem } from '../../src/primitives/Problem/Problem'
import { Spinner } from '../../src/primitives/Spinner/Spinner'
import { VisuallyHidden } from '../../src/primitives/VisuallyHidden/VisuallyHidden'
import s from './lab.module.css'
import { minutes, type SignIn, words } from './signIn'

/**
 * The code as it waits on the browser, or once it ran out: its letters a cell each, large and in mono, so they read
 * against the browser's at a glance; under them, where it stands, then the quiet ways on. Centred where it is the
 * screen's one thing; set at the start inside a row of settings.
 */
export function CodePanel({
  state,
  onReopen,
  onCancel,
  onNew,
  compact = false,
  centred = false,
}: {
  state: Extract<SignIn, { kind: 'code' | 'ranOut' }>
  onReopen: () => void
  onCancel: () => void
  onNew: () => void
  /** Inside a row of settings: smaller cells. */
  compact?: boolean
  /** The screen's one thing: centred under its title. */
  centred?: boolean
}) {
  const out = state.kind === 'ranOut'
  return (
    <div className={cx(s.codePanel, compact && s.codeCompact, centred && s.codeCentred)}>
      <div className={cx(s.codeCells, out && s.codeOut)}>
        <VisuallyHidden>{`Code ${state.code.split('').join(' ')}`}</VisuallyHidden>
        {state.code.split('').map((letter, i) =>
          letter === '-' ? (
            <span key={i} className={s.codeDash} aria-hidden="true" />
          ) : (
            <span key={i} className={s.codeCell} aria-hidden="true">
              {letter}
            </span>
          ),
        )}
      </div>
      {out ? (
        <div className={s.codeStatus}>
          <Problem>{words.ranOut}</Problem>
          <Button size="small" onClick={onNew}>
            {words.newCode}
          </Button>
        </div>
      ) : (
        <p className={s.codeStatus} aria-live="polite">
          <Spinner size="small" />
          <span>{words.waiting}</span>
          <span className={s.left}>{minutes(state.left)} left</span>
        </p>
      )}
      <p className={s.codeWays}>
        {!out && <CopyButton value={state.code} text={{ copy: words.copy }} />}
        {!out && (
          <Button size="small" variant="quiet" icon="external" onClick={onReopen}>
            {words.openAgain}
          </Button>
        )}
        <LinkButton onClick={onCancel}>{words.cancel}</LinkButton>
      </p>
    </div>
  )
}
