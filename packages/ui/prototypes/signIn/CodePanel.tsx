import { cx } from '../../src/lib/dom/cx'
import { Button } from '../../src/primitives/Button/Button'
import { CopyButton } from '../../src/primitives/CopyButton/CopyButton'
import { LinkButton } from '../../src/primitives/LinkButton/LinkButton'
import { Problem } from '../../src/primitives/Problem/Problem'
import { Spinner } from '../../src/primitives/Spinner/Spinner'
import s from './lab.module.css'
import { minutes, type SignIn, words } from './signIn'

/** The code as it waits, or once it ran out: large and set in mono, to read against the browser's; then what to do. */
export function CodePanel({
  state,
  onReopen,
  onCancel,
  onNew,
  compact = false,
}: {
  state: Extract<SignIn, { kind: 'code' | 'ranOut' }>
  onReopen: () => void
  onCancel: () => void
  onNew: () => void
  /** Inside a row of settings or an offer: smaller, with its own line. */
  compact?: boolean
}) {
  const out = state.kind === 'ranOut'
  return (
    <div className={cx(s.codePanel, compact && s.codeCompact)}>
      <div className={cx(s.codeTile, out && s.codeOut)}>
        <span className={s.code} aria-label={`Code ${state.code.split('').join(' ')}`}>
          {state.code}
        </span>
        {!out && <CopyButton value={state.code} ghost text={{ copy: words.copy }} />}
      </div>
      {out ? (
        <Problem
          as="div"
          action={
            <Button size="small" onClick={onNew}>
              {words.newCode}
            </Button>
          }
        >
          {words.ranOut}
        </Problem>
      ) : (
        <>
          <p className={s.waiting} aria-live="polite">
            <Spinner size="small" />
            <span>{words.waiting}</span>
            <span className={s.left}>{minutes(state.left)}</span>
          </p>
          <p className={s.codeWays}>
            <Button size="small" icon="external" onClick={onReopen}>
              {words.openAgain}
            </Button>
            <LinkButton onClick={onCancel}>{words.cancel}</LinkButton>
          </p>
        </>
      )}
    </div>
  )
}
