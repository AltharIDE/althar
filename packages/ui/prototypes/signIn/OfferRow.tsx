import { HalftoneMark } from '../../src/foundations/HalftoneMark/HalftoneMark'
import { Button } from '../../src/primitives/Button/Button'
import { BrowserPeek } from './BrowserPeek'
import { CodePanel } from './CodePanel'
import s from './lab.module.css'
import { PersonRow } from './PersonRow'
import { type SignIn, words } from './signIn'

/** The offer as a row of its own, the mark, its name and Sign in at its end; it opens out into the code in place. */
export function OfferRow({
  state,
  onSignIn,
  onReopen,
  onCancel,
  onNew,
  onSignOut,
}: {
  state: SignIn
  onSignIn: () => void
  onReopen: () => void
  onCancel: () => void
  onNew: () => void
  onSignOut?: () => void
}) {
  if (state.kind === 'signedIn')
    return (
      <div className={s.offer}>
        <PersonRow
          {...(onSignOut === undefined
            ? {}
            : {
                end: (
                  <Button size="small" variant="quiet" onClick={onSignOut}>
                    {words.signOut}
                  </Button>
                ),
              })}
        />
      </div>
    )
  return (
    <div className={s.offer}>
      <div className={s.offerHead}>
        <span className={s.offerMark} aria-hidden="true">
          <HalftoneMark size={22} rise={false} />
        </span>
        <span className={s.offerWords}>
          <span className={s.offerName}>{state.kind === 'offer' ? words.signIn : words.finish}</span>
          <span className={s.offerNote}>{state.kind === 'offer' ? words.signInNote : words.finishLine}</span>
        </span>
        {state.kind === 'offer' && (
          <Button size="small" icon="external" onClick={onSignIn}>
            {words.signInShort}
          </Button>
        )}
      </div>
      {state.kind !== 'offer' && (
        <div className={`${s.offerUnder} ${s.codeWithPeek}`}>
          <CodePanel state={state} onReopen={onReopen} onCancel={onCancel} onNew={onNew} compact />
          {state.kind === 'code' && <BrowserPeek code={state.code} />}
        </div>
      )}
    </div>
  )
}
