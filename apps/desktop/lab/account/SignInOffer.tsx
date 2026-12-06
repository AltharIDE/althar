import { HalftoneMark, Icon } from '@althar/ui/foundations'
import { Button, CopyButton, LinkButton, Problem, Spinner } from '@althar/ui/primitives'
import { EmptyState } from '@althar/ui/setup'

import { type AccountModel, ELSEWHERE, minutes, unchosen } from './account'
import { Avatar } from './Avatar'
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

/**
 * What the signed-out page says: after the person's own Sign out, that their projects are as they were; signed out
 * without choosing to, why, calmly (from where and when, as the cloud says), that the projects here still work, and
 * Sign in again; otherwise the offer.
 */
const outWords = (model: AccountModel) => {
  const { outReason } = model.state
  if (unchosen(outReason))
    return {
      title: words.why[outReason],
      line: outReason === 'expired' ? words.stillWork : `${words.from(ELSEWHERE.from, ELSEWHERE.at)} ${words.stillWork}`,
      press: words.signInAgain,
    }
  return { title: words.offerTitle, line: outReason === 'chose' ? words.offerAfter : words.offerLine, press: words.signIn }
}

/** Signed out: the offer, as a designed empty state; pressed, the code in its place. */
export function SignInOffer({ model }: { model: AccountModel }) {
  const { phase } = model.state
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
  const out = outWords(model)
  return (
    <EmptyState
      mark={<HalftoneMark size={22} rise={false} />}
      title={out.title}
      line={out.line}
      actions={
        <Button icon="external" onClick={model.signIn}>
          {out.press}
        </Button>
      }
      className={s.offer}
    />
  )
}

/**
 * B, signed out: the account's page in the same shape as signed in, so nothing jumps as you sign in or out: the large
 * circle where your picture will be, with Althar's mark, and beside it the way in, then the code in its place. Signed
 * out without choosing to, the circle keeps your picture, so it is plain whose account to sign in to again.
 */
export function SignInHero({ model }: { model: AccountModel }) {
  const { phase, person, outReason } = model.state
  const code = phase === 'code' || phase === 'ranOut'
  const out = outWords(model)
  return (
    <div className={s.hero}>
      {unchosen(outReason) ? (
        <Avatar person={person} size={80} className={s.heroWas} />
      ) : (
        <span className={s.heroMark} aria-hidden="true">
          <HalftoneMark size={34} rise={false} />
        </span>
      )}
      <div className={s.heroOffer}>
        <h2 className={s.heroTitle}>{code ? words.finish : out.title}</h2>
        <p className={s.heroLine}>{code ? words.finishLine : out.line}</p>
        {code ? (
          <CodePanel model={model} />
        ) : (
          <span>
            <Button icon="external" onClick={model.signIn}>
              {out.press}
            </Button>
          </span>
        )}
      </div>
    </div>
  )
}
