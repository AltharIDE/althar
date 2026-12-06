import { HalftoneMark, Icon } from '@althar/ui/foundations'
import { Button, CopyButton, LinkButton, Problem, Spinner } from '@althar/ui/primitives'
import { EmptyState } from '@althar/ui/setup'

import { type AccountModel, minutes } from './account'
import s from './parts.module.css'
import { words } from './words'

/* ---- signed out: the offer, and the code ------------------------------------------- */

/** The code as it waits, or once it ran out: large and in mono, to read against the browser's. */
export function CodePanel({ model, compact = false }: { model: AccountModel; compact?: boolean }) {
  const out = model.state.phase === 'ranOut'
  return (
    <div className={[s.codePanel, compact && s.codeCompact].filter(Boolean).join(' ')}>
      <div className={[s.codeTile, out && s.codeOut].filter(Boolean).join(' ')}>
        <span className={s.code} aria-label={`Code ${model.code.split('').join(' ')}`}>
          {model.code}
        </span>
        {!out && <CopyButton value={model.code} ghost text={{ copy: words.copy }} />}
      </div>
      {out ? (
        <Problem
          as="div"
          size="small"
          action={
            <Button size="small" onClick={model.signIn}>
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
            <span className={s.left}>{minutes(model.left)}</span>
          </p>
          <p className={s.codeWays}>
            <LinkButton onClick={() => {}}>
              <Icon name="external" size={12} /> {words.openAgain}
            </LinkButton>
            <LinkButton onClick={model.cancelSignIn}>{words.cancel}</LinkButton>
          </p>
        </>
      )}
    </div>
  )
}

/** Signed out: the offer, as a designed empty state; pressed, the code in its place. */
export function SignInOffer({ model }: { model: AccountModel }) {
  const { phase, signedOut } = model.state
  if (phase === 'code' || phase === 'ranOut')
    return (
      <EmptyState
        mark={<HalftoneMark size={22} rise={false} />}
        title={words.finish}
        line={words.finishLine}
        actions={<CodePanel model={model} />}
        className={s.offer}
      />
    )
  return (
    <EmptyState
      mark={<HalftoneMark size={22} rise={false} />}
      title={words.offerTitle}
      line={signedOut ? words.offerAfter : words.offerLine}
      actions={
        <Button icon="external" onClick={model.signIn}>
          {words.signIn}
        </Button>
      }
      className={s.offer}
    />
  )
}
