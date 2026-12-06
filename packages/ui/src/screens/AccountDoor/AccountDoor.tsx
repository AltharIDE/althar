import { useEffect, useId, useRef } from 'react'

import { device } from '../../foundations/device'
import { HalftoneMark } from '../../foundations/HalftoneMark/HalftoneMark'
import { Icon } from '../../foundations/Icon/Icon'
import { Light } from '../../foundations/Light/Light'
import { cx } from '../../lib/dom/cx'
import { Button } from '../../primitives/Button/Button'
import { Problem } from '../../primitives/Problem/Problem'
import w from '../Welcome/Welcome.module.css'
import s from './AccountDoor.module.css'
import { CloudBenefits, type CloudBenefit } from './CloudBenefits'
import { SignInCode, type SignInCodeText } from './SignInCode'

/*
 * The first thing Althar shows on its first run, before the welcome: the two ways in, side by side and neither the
 * lesser, using Althar on this computer with no account or signing in to the person's Althar account, and beside them
 * what an account brings, drawn. Staying here is free and whole; signing in uploads nothing, and either way the
 * projects stay on this computer.
 *
 * Signing in, the app leads (the cloud's direction C): the card turns at once to the code the cloud gave, which the
 * browser, opened on its page, only confirms. Signed in, it greets the person by name, and the welcome goes on. On the
 * welcome's own light, so it reads as its first page. Escape leaves a code for the door.
 */

/** Where the door stands. */
export type AccountDoorStep =
  | { readonly kind: 'door' }
  /** Signing in: the cloud is asked for a code. */
  | { readonly kind: 'starting' }
  /** The code shown, waiting on the browser, with how long it still works (9:41). */
  | { readonly kind: 'code'; readonly code: string; readonly left: string }
  | { readonly kind: 'ranOut'; readonly code: string }
  /** The person said in the browser that the code didn't match. */
  | { readonly kind: 'stopped' }
  /** Why it stopped, in a line. */
  | { readonly kind: 'failed'; readonly said: string }
  | { readonly kind: 'signedIn'; readonly name: string; readonly email: string }

export interface AccountDoorText {
  welcome: string
  line: string
  local: string
  localNote: string
  signIn: string
  signInNote: string
  stays: string
  why: string
  finish: string
  finishLine: string
  stopped: string
  stoppedLine: string
  failed: string
  tryAgain: string
  localInstead: string
  greet: (first: string) => string
  signedInLine: (email: string) => string
  go: string
  code?: Partial<SignInCodeText>
}

export const accountDoorText: AccountDoorText = {
  welcome: 'Welcome to Althar',
  line: `Use it on ${device.this}, free and with no account. Or sign in for more.`,
  local: `Use Althar on ${device.this}`,
  localNote: 'Free, with no account. You can sign in later, in Settings.',
  signIn: 'Sign in to Althar',
  signInNote: 'Or make an account, free. Be first to get what’s next.',
  stays: `Your projects stay on ${device.this} either way.`,
  why: 'With an Althar account',
  finish: 'Finish in your browser',
  finishLine: 'Sign in there, then check that the page shows this code.',
  stopped: 'Nothing was signed in',
  stoppedLine: 'The code didn’t match in your browser, so the sign-in stopped.',
  failed: 'Couldn’t sign in',
  tryAgain: 'Try again',
  localInstead: `Use Althar on ${device.this} instead`,
  greet: (first) => `Welcome, ${first}`,
  signedInLine: (email) => `Signed in as ${email}. Nothing on ${device.this} was uploaded.`,
  go: 'Continue',
}

export interface AccountDoorProps {
  step: AccountDoorStep
  /** Uses Althar on this computer, with no account: the welcome goes on. */
  onLocal: () => void
  /** Signs in, or asks for a new code. */
  onSignIn: () => void
  /** Opens the code's page in the browser again. */
  onOpenPage: () => void
  /** Leaves the code for the door. */
  onCancel: () => void
  /** Signed in: the welcome goes on. */
  onContinue: () => void
  benefits?: readonly CloudBenefit[]
  className?: string
  text?: Partial<AccountDoorText>
}

/** Two letters of a name, for where a picture of the person would be. */
export const initialsOf = (name: string) =>
  name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((part) => part.charAt(0).toUpperCase())
    .join('')

export function AccountDoor({ step, onLocal, onSignIn, onOpenPage, onCancel, onContinue, benefits, className, text }: AccountDoorProps) {
  const t = { ...accountDoorText, ...text }
  const titleId = useId()
  const main = useRef<HTMLButtonElement>(null)
  const waiting = step.kind === 'starting' || step.kind === 'code' || step.kind === 'ranOut'
  // Signed in, Continue takes the focus, so Return goes on.
  useEffect(() => {
    if (step.kind === 'signedIn') main.current?.focus({ preventScroll: true })
  }, [step.kind])
  // Escape leaves a code for the door, while one is shown.
  useEffect(() => {
    if (!waiting) return
    const key = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) return
      event.preventDefault()
      onCancel()
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [waiting, onCancel])

  return (
    <div className={cx(w.welcome, s.page, className)}>
      <div className={w.field} aria-hidden="true">
        <Light height={0.5} motion="drift" />
      </div>
      {step.kind === 'door' ? (
        <section className={cx(s.card, s.wide)} aria-labelledby={titleId}>
          <div className={s.door}>
            <HalftoneMark size={40} rise={false} />
            <div className={s.words}>
              <h1 id={titleId} className={s.title}>
                {t.welcome}
              </h1>
              <p className={s.line}>{t.line}</p>
            </div>
            <div className={s.tiles}>
              <button type="button" className={s.tile} onClick={onLocal}>
                <span className={s.tileIcon} aria-hidden="true">
                  <Icon name="computer" size={18} />
                </span>
                <span className={s.tileName}>{t.local}</span>
                <span className={s.tileNote}>{t.localNote}</span>
              </button>
              <button type="button" className={s.tile} onClick={onSignIn}>
                <span className={s.tileIcon} aria-hidden="true">
                  <HalftoneMark size={20} rise={false} />
                </span>
                <span className={s.tileName}>{t.signIn}</span>
                <span className={s.tileNote}>{t.signInNote}</span>
              </button>
            </div>
            <p className={s.stays}>{t.stays}</p>
          </div>
          <div className={s.why}>
            <p className={s.whyTitle}>{t.why}</p>
            <CloudBenefits layout="grid" {...(benefits === undefined ? {} : { benefits })} />
          </div>
        </section>
      ) : (
        <section className={cx(s.card, s.narrow)} aria-labelledby={titleId}>
          {step.kind === 'signedIn' ? (
            <span className={s.face} aria-hidden="true">
              {initialsOf(step.name)}
            </span>
          ) : (
            <HalftoneMark size={40} rise={false} />
          )}
          <div key={step.kind} className={s.body}>
            <div className={cx(s.words, s.centred)}>
              <h1 id={titleId} className={s.title}>
                {step.kind === 'signedIn'
                  ? t.greet(step.name.split(/\s+/)[0] ?? step.name)
                  : step.kind === 'stopped'
                    ? t.stopped
                    : step.kind === 'failed'
                      ? t.failed
                      : t.finish}
              </h1>
              {step.kind !== 'failed' && (
                <p className={s.line}>
                  {step.kind === 'signedIn' ? t.signedInLine(step.email) : step.kind === 'stopped' ? t.stoppedLine : t.finishLine}
                </p>
              )}
            </div>
            {waiting && (
              <SignInCode
                code={step.kind === 'starting' ? null : step.code}
                {...(step.kind === 'code' ? { left: step.left } : {})}
                ranOut={step.kind === 'ranOut'}
                onOpenPage={onOpenPage}
                onCancel={onCancel}
                onNewCode={onSignIn}
                {...(t.code === undefined ? {} : { text: t.code })}
              />
            )}
            {step.kind === 'failed' && <Problem as="div">{step.said}</Problem>}
            {(step.kind === 'stopped' || step.kind === 'failed') && (
              <div className={s.again}>
                <Button variant="signal" onClick={onSignIn}>
                  {t.tryAgain}
                </Button>
                <Button variant="quiet" onClick={onLocal}>
                  {t.localInstead}
                </Button>
              </div>
            )}
            {step.kind === 'signedIn' && (
              <Button ref={main} variant="signal" className={s.go} onClick={onContinue}>
                {t.go}
              </Button>
            )}
          </div>
        </section>
      )}
    </div>
  )
}
