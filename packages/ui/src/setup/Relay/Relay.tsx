import { type ReactNode, useState } from 'react'

import { cx } from '../../lib/dom/cx'
import { device } from '../../foundations/device'
import { Icon } from '../../foundations/Icon/Icon'
import { Button } from '../../primitives/Button/Button'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { Problem } from '../../primitives/Problem/Problem'
import { Spinner } from '../../primitives/Spinner/Spinner'
import { Switch } from '../../primitives/Switch/Switch'
import { RelayWire, type RelayWireText, type WireSize, type WireStage } from './RelayWire'
import s from './Relay.module.css'

/*
 * Reach this computer from anywhere, wherever the person meets it, each drawn as the wire: its setting, a card on their
 * account's page (RelayCard); a band at the head of Computers while this computer is reached only on its Wi-Fi, or
 * stopped (RelayBand); and one line at the foot of Pair a phone (RelayOffer). Each press acts in place: the switch, Reach
 * it from anywhere, Sign in (whose code the app puts under it), Make a new key. What went wrong says what still works,
 * its own network, and the one way on. Nothing nags: the band and the line say nothing more once it's on, but where.
 */

/** How the relay stands, as these show it. */
export type RelayStage =
  /** Signed out, and never on here. */
  | { readonly kind: 'out' }
  /** It was on; it stopped as the sign-in here ran out, or as this computer was unlinked from the account elsewhere. */
  | { readonly kind: 'lapsed' }
  | { readonly kind: 'removed' }
  | { readonly kind: 'off' }
  | { readonly kind: 'connecting'; readonly problem?: string }
  | { readonly kind: 'on' }
  /** Another computer linked with a copy of this one's relay key and took its place. */
  | { readonly kind: 'copied' }
  /** Refused for another reason, in its words. */
  | { readonly kind: 'stopped'; readonly problem: string }

/** A paired phone that couldn't reach this computer away from its Wi-Fi: its name, and when, as the person reads it. */
export interface RelayMissedView {
  readonly name: string
  readonly when: string
}

export interface RelayText extends RelayWireText {
  title: string
  note: string
  noteOn: string
  free: string
  connecting: string
  lapsed: string
  removed: string
  copied: string
  copiedSafe: string
  newKey: string
  missed: (name: string, when: string) => string
  signIn: string
  signInAgain: string
  turnOn: string
  bandTitle: string
  bandOff: string
  bandOut: string
  bandOn: string
  bandOnLine: string
  bandStopped: string
  bandLapsed: string
  bandRemoved: string
  bandCopied: string
  bandCopiedLine: string
  inYourAccount: string
  offerOut: string
  offerAgain: string
  offerOff: string
  offerCopied: string
  offerOn: string
  workerOut: string
  workerAgain: string
  workerOff: string
  workerOn: string
}

export const relayText: RelayText = {
  title: `Reach ${device.this} from anywhere`,
  note: 'Your phone and other computers reach it away from its Wi-Fi, through Althar’s relay, encrypted end to end.',
  noteOn: 'Your phone and other computers reach it from anywhere, through Althar’s relay. Encrypted end to end.',
  free: 'Comes with your Althar account, free.',
  connecting: 'Connecting to the relay…',
  lapsed: 'Stopped when your sign-in here ran out. Phones on its Wi-Fi still reach it.',
  removed: `Stopped: ${device.this} was unlinked from your account. Phones on its Wi-Fi still reach it.`,
  copied: `Another computer is using ${device.this}’s relay key, so phones away can’t reach it.`,
  copiedSafe: `Nobody got in with it: phones still check ${device.this}’s own key.`,
  newKey: 'Make a new key',
  missed: (name, when) => `${name} couldn’t reach it away from its Wi-Fi, ${when}.`,
  signIn: 'Sign in',
  signInAgain: 'Sign in again',
  turnOn: 'Reach it from anywhere',
  bandTitle: `Phones reach ${device.This} only on its Wi-Fi`,
  bandOff: 'Reach it from anywhere, free with your account.',
  bandOut: 'Sign in, and they reach it from anywhere, through Althar’s relay. Free.',
  bandOn: `${device.This} is reachable from anywhere`,
  bandOnLine: 'Through Althar’s relay, encrypted end to end.',
  bandStopped: `${device.This} is no longer reachable from anywhere`,
  bandLapsed: 'Your sign-in here ran out. Phones on its Wi-Fi still reach it.',
  bandRemoved: 'It was unlinked from your account. Phones on its Wi-Fi still reach it.',
  bandCopied: `Phones can’t reach ${device.This} from away`,
  bandCopiedLine: 'Another computer is using its relay key. Nobody got in with it.',
  inYourAccount: 'In your account',
  offerOut: `Sign in, and your phone reaches ${device.this} away from its Wi-Fi too. Free.`,
  offerAgain: `Your phone reaches ${device.this} only on its Wi-Fi until you sign in again.`,
  offerOff: `Your phone reaches ${device.this} only on its Wi-Fi.`,
  offerCopied: `Phones can’t reach ${device.this} from away: another computer is using its relay key.`,
  offerOn: 'Reachable from anywhere',
  workerOut: `Sign in, and a worker away from ${device.this}’s network reaches it through Althar’s relay. Free.`,
  workerAgain: `A worker away from ${device.this}’s network reaches it again once you sign in.`,
  workerOff: `Only a worker on ${device.this}’s network reaches it.`,
  workerOn: `A worker away from ${device.this}’s network reaches it now.`,
  relay: 'Althar’s relay',
  linking: 'linking',
  displaced: 'displaced',
  endToEnd: 'end to end',
  anywhere: 'Anywhere',
  wifiOnly: 'On its Wi-Fi only',
  linked: 'Linked',
  yourPhone: 'Your phone',
  yourWorker: 'Your worker',
  networkOnly: 'On its network only',
}

const wireOf = (stage: RelayStage): WireStage =>
  stage.kind === 'on'
    ? 'on'
    : stage.kind === 'connecting'
      ? 'connecting'
      : stage.kind === 'copied'
        ? 'copied'
        : stage.kind === 'stopped' || stage.kind === 'lapsed' || stage.kind === 'removed'
          ? 'stopped'
          : 'off'

/** Signed in here: the relay has a switch. */
const signedIn = (stage: RelayStage) => stage.kind !== 'out' && stage.kind !== 'lapsed' && stage.kind !== 'removed'

interface Common {
  readonly stage: RelayStage
  /** This computer, as the drawing names it. */
  readonly here: { readonly name: string; readonly where?: string }
  /** The phone paired with it, where one is. */
  readonly phone?: string | undefined
  readonly text?: Partial<RelayText>
  readonly className?: string
}

function Drawing({
  stage,
  size,
  here,
  phone,
  far,
  text,
}: Pick<Common, 'stage' | 'here' | 'phone'> & { size: WireSize; far?: 'phone' | 'worker'; text: RelayText }) {
  return <RelayWire stage={wireOf(stage)} size={size} here={here} phone={phone} {...(far === undefined ? {} : { far })} text={text} />
}

/* ---- the setting, on the account's page ---------------------------------------------- */

export interface RelayCardProps extends Common {
  readonly onChange: (on: boolean) => void
  readonly onNewKey: () => void
  /** A paired phone's try from away, said under the switch while it's off. */
  readonly missed?: RelayMissedView | undefined
  /** Lit for a moment, where another place sent the person here. */
  readonly lit?: boolean
}

export function RelayCard({ stage, here, phone, missed, onChange, onNewKey, lit = false, text, className }: RelayCardProps) {
  const t = { ...relayText, ...text }
  const line =
    stage.kind === 'out'
      ? t.free
      : stage.kind === 'lapsed'
        ? t.lapsed
        : stage.kind === 'removed'
          ? t.removed
          : stage.kind === 'on'
            ? t.noteOn
            : stage.kind === 'off'
              ? t.note
              : null
  return (
    <section className={cx(s.card, className)} data-lit={lit || undefined} aria-label={t.title}>
      <Drawing stage={stage} size="card" here={here} phone={phone} text={t} />
      <div className={s.body}>
        <span className={s.words}>
          <span className={s.title}>{t.title}</span>
          {line !== null && <span className={s.line}>{line}</span>}
          {stage.kind === 'connecting' && (
            <span className={s.connecting} aria-live="polite">
              <Spinner size="small" />
              {t.connecting}
            </span>
          )}
          {stage.kind === 'connecting' && stage.problem !== undefined && <span className={s.line}>{stage.problem}</span>}
          {stage.kind === 'off' && missed !== undefined && (
            <span className={s.missed}>
              <Icon name="phone" size={12} />
              {t.missed(missed.name, missed.when)}
            </span>
          )}
        </span>
        {signedIn(stage) && <Switch checked={stage.kind !== 'off'} onChange={onChange} label={t.title} />}
      </div>
      {stage.kind === 'copied' && (
        <div className={s.under}>
          <Problem
            as="div"
            size="small"
            action={
              <Button size="small" onClick={onNewKey}>
                {t.newKey}
              </Button>
            }
          >
            {t.copied} <span className={s.quiet}>{t.copiedSafe}</span>
          </Problem>
        </div>
      )}
      {stage.kind === 'stopped' && (
        <div className={s.under}>
          <Problem as="div" size="small">
            {stage.problem}
          </Problem>
        </div>
      )}
    </section>
  )
}

/* ---- Computers: a band at its head ---------------------------------------------------- */

export interface RelayBandProps extends Common {
  readonly onTurnOn: () => void
  readonly onSignIn: () => void
  readonly onNewKey: () => void
  /** Opens the account, where the setting is: offered once it's on. */
  readonly onAccount?: () => void
  readonly missed?: RelayMissedView | undefined
  /** Under it, across it: the sign-in's code while it waits, as the app draws it. */
  readonly under?: ReactNode
}

export function RelayBand({ stage, here, phone, missed, onTurnOn, onSignIn, onNewKey, onAccount, under, text, className }: RelayBandProps) {
  const t = { ...relayText, ...text }
  const said: { title: string; line: string | null; action: ReactNode } =
    stage.kind === 'on'
      ? {
          title: t.bandOn,
          line: t.bandOnLine,
          action: onAccount === undefined ? null : <LinkButton onClick={onAccount}>{t.inYourAccount}</LinkButton>,
        }
      : stage.kind === 'connecting'
        ? { title: t.connecting, line: stage.problem ?? null, action: null }
        : stage.kind === 'copied'
          ? {
              title: t.bandCopied,
              line: t.bandCopiedLine,
              action: (
                <Button size="small" onClick={onNewKey}>
                  {t.newKey}
                </Button>
              ),
            }
          : stage.kind === 'lapsed' || stage.kind === 'removed'
            ? {
                title: t.bandStopped,
                line: stage.kind === 'lapsed' ? t.bandLapsed : t.bandRemoved,
                action:
                  under === undefined ? (
                    <Button size="small" icon="external" onClick={onSignIn}>
                      {t.signInAgain}
                    </Button>
                  ) : null,
              }
            : stage.kind === 'stopped'
              ? { title: t.bandStopped, line: stage.problem, action: null }
              : stage.kind === 'out'
                ? {
                    title: t.bandTitle,
                    line: t.bandOut,
                    action:
                      under === undefined ? (
                        <Button size="small" icon="external" onClick={onSignIn}>
                          {t.signIn}
                        </Button>
                      ) : null,
                  }
                : {
                    title: t.bandTitle,
                    line: missed === undefined ? t.bandOff : t.missed(missed.name, missed.when),
                    action: (
                      <Button size="small" variant="signal" onClick={onTurnOn}>
                        {t.turnOn}
                      </Button>
                    ),
                  }
  const slim = stage.kind === 'on' || stage.kind === 'connecting'
  return (
    <div className={cx(s.bandFrame, className)}>
      <section className={s.band} data-slim={slim || undefined} data-stage={stage.kind} aria-label={t.title}>
        <div className={s.bandDrawing}>
          <Drawing stage={stage} size="band" here={here} phone={phone} text={t} />
        </div>
        <div className={s.bandBody}>
          <span className={s.words}>
            <span className={s.bandTitle}>
              {stage.kind === 'connecting' && <Spinner size="small" />}
              {said.title}
            </span>
            {said.line !== null && <span className={s.line}>{said.line}</span>}
          </span>
          {said.action}
          {under !== undefined && <div className={s.bandUnder}>{under}</div>}
        </div>
      </section>
    </div>
  )
}

/* ---- the line at the foot of Pair a phone -------------------------------------------------- */

export interface RelayOfferProps extends Omit<Common, 'here' | 'phone'> {
  /** Whose dialog's foot it's at: Pair a phone's, or Add a worker's. */
  readonly at?: 'phone' | 'worker'
  readonly onTurnOn: () => void
  readonly onSignIn: () => void
  readonly onNewKey: () => void
  /** Under it: the sign-in's code while it waits, as the app draws it. */
  readonly under?: ReactNode
}

export function RelayOffer({ stage, at = 'phone', onTurnOn, onSignIn, onNewKey, under, text, className }: RelayOfferProps) {
  const base = { ...relayText, ...text }
  // A worker's words where it's Add a worker's foot; the rest as Pair a phone's.
  const t =
    at === 'worker'
      ? { ...base, offerOut: base.workerOut, offerAgain: base.workerAgain, offerOff: base.workerOff, offerOn: base.workerOn }
      : base
  // Turned on from this line: it says so once, rather than vanishing under the press.
  const [pressed, setPressed] = useState(false)
  const press = (act: () => void) => () => {
    setPressed(true)
    act()
  }
  const line = (words: ReactNode, action?: ReactNode, tone?: 'done' | 'problem') => (
    <div className={cx(s.offer, className)} data-tone={tone}>
      <Drawing stage={stage} size="mini" here={{ name: device.This }} far={at} text={t} />
      <span className={s.offerWords}>{words}</span>
      {action}
      {under !== undefined && <div className={s.offerUnder}>{under}</div>}
    </div>
  )
  if (stage.kind === 'out' || stage.kind === 'lapsed' || stage.kind === 'removed') {
    const again = stage.kind !== 'out'
    return line(
      again ? t.offerAgain : t.offerOut,
      under === undefined ? (
        <Button size="small" icon="external" onClick={press(onSignIn)}>
          {again ? t.signInAgain : t.signIn}
        </Button>
      ) : undefined,
    )
  }
  if (stage.kind === 'off')
    return line(
      t.offerOff,
      <Button size="small" variant="signal" onClick={press(onTurnOn)}>
        {t.turnOn}
      </Button>,
    )
  if (stage.kind === 'copied')
    return line(
      t.offerCopied,
      <Button size="small" onClick={onNewKey}>
        {t.newKey}
      </Button>,
      'problem',
    )
  if (!pressed) return null
  if (stage.kind === 'connecting') return line(t.connecting)
  if (stage.kind === 'stopped') return line(stage.problem, undefined, 'problem')
  return line(
    <span className={s.done}>
      <Icon name="check" size={13} />
      {t.offerOn}
    </span>,
    undefined,
    'done',
  )
}
