import { type ReactNode, useState } from 'react'

import { Icon } from '@althar/ui/foundations'
import { Button, LinkButton, Problem, Spinner, Switch } from '@althar/ui/primitives'

import { Art, type ArtState, type Style } from './Art'
import { CodePanel } from './CodePanel'
import type { RelayModel } from './relay'
import r from './relayParts.module.css'
import { offerWords, words } from './words'

/*
 * The relay where the person meets it, each drawn in the direction's art: its setting, a card on your account's page;
 * a band at the head of Computers while this Mac is reached only on its Wi-Fi (or not at all from away); and an offer
 * at the foot of the dialogs that join something to this Mac: Pair a phone, Add a worker, Connect a home.
 */

export const artStateOf = (model: RelayModel): ArtState => {
  const { account, why, relay } = model.state
  if (account !== 'in') return why === 'chose' ? 'out' : 'stopped'
  return relay === 'off' ? 'off' : relay
}

/* ---- the setting, on your account's page ---------------------------------------------- */

export function AccountRelay({ style, model, lit }: { style: Style; model: RelayModel; lit: boolean }) {
  const { account, why, relay, tried } = model.state
  const state = artStateOf(model)
  const signedIn = account === 'in'
  const line =
    state === 'out'
      ? words.cardFree
      : state === 'stopped'
        ? why === 'lapsed'
          ? words.lapsed
          : words.removed
        : state === 'connecting'
          ? null
          : state === 'on'
            ? words.cardOn
            : state === 'copied'
              ? null
              : words.note
  return (
    <section className={r.card} data-lit={lit || undefined} data-style={style} aria-label={words.title} id="relay-card">
      <Art style={style} state={state} size="card" />
      <div className={r.cardBody}>
        <span className={r.words}>
          <span className={r.title}>{words.title}</span>
          {line !== null && <span className={r.line}>{line}</span>}
          {state === 'connecting' && (
            <span className={r.connecting}>
              <Spinner size="small" />
              {words.connecting}
            </span>
          )}
          {state === 'off' && tried && (
            <span className={r.tried}>
              <Icon name="phone" size={12} />
              {words.tried}
            </span>
          )}
        </span>
        {signedIn && <Switch checked={relay !== 'off'} onChange={model.setRelay} label={words.title} />}
      </div>
      {state === 'copied' && (
        <div className={r.cardUnder}>
          <Problem
            as="div"
            size="small"
            action={
              <Button size="small" onClick={model.newKey}>
                {words.newKey}
              </Button>
            }
          >
            {words.copied} <span className={r.safe}>{words.copiedSafe}</span>
          </Problem>
        </div>
      )}
    </section>
  )
}

/* ---- Computers: a band at its head ---------------------------------------------------- */

/**
 * `inPlace`: its press does what it says there (turn on, sign in with the code under it, a new key); without, it takes
 * the person to their account, the relay's card lit, and starts the sign-in there where it's one.
 */
export function ComputersBand({
  style,
  model,
  inPlace,
  onAccount,
}: {
  style: Style
  model: RelayModel
  inPlace: boolean
  onAccount: () => void
}) {
  const { account, why, tried } = model.state
  const state = artStateOf(model)
  const waiting = account === 'code' || account === 'ranOut'
  const go = (act: () => void) => () => {
    if (inPlace) return act()
    onAccount()
    act()
  }
  const said: { title: string; line: string | null; action: ReactNode } =
    state === 'on'
      ? {
          title: words.bandOnTitle,
          line: words.bandOnLine,
          action: inPlace ? null : <LinkButton onClick={onAccount}>{words.inYourAccount}</LinkButton>,
        }
      : state === 'connecting'
        ? { title: words.connecting, line: null, action: null }
        : state === 'copied'
          ? {
              title: words.bandCopiedTitle,
              line: words.bandCopiedLine,
              action: (
                <Button size="small" onClick={go(model.newKey)}>
                  {words.newKey}
                </Button>
              ),
            }
          : state === 'stopped'
            ? {
                title: words.bandStoppedTitle,
                line: why === 'lapsed' ? words.bandLapsed : words.bandRemoved,
                action: waiting ? null : (
                  <Button size="small" icon="external" onClick={go(model.signIn)}>
                    {words.signInAgain}
                  </Button>
                ),
              }
            : state === 'out'
              ? {
                  title: words.bandTitle,
                  line: words.bandOut,
                  action: waiting ? null : (
                    <Button size="small" icon="external" onClick={go(model.signIn)}>
                      {words.signIn}
                    </Button>
                  ),
                }
              : {
                  title: words.bandTitle,
                  line: tried ? words.tried : words.bandOff,
                  action: inPlace ? (
                    <Button size="small" variant="signal" onClick={() => model.setRelay(true)}>
                      {words.pairTurnOn}
                    </Button>
                  ) : (
                    <Button size="small" variant="signal" onClick={onAccount}>
                      {words.turnOnInAccount}
                      <Icon name="chevron" size={11} />
                    </Button>
                  ),
                }
  return (
    <section className={r.band} data-state={state} data-style={style} aria-label={words.title}>
      <div className={r.bandArt}>
        <Art style={style} state={state} size="band" />
      </div>
      <div className={r.bandBody}>
        <span className={r.words}>
          <span className={r.title}>{said.title}</span>
          {said.line !== null && <span className={r.line}>{said.line}</span>}
        </span>
        {said.action}
        {waiting && inPlace && (
          <div className={r.bandCode}>
            <CodePanel model={model} title />
          </div>
        )}
      </div>
    </section>
  )
}

/* ---- the offer at a dialog's foot -------------------------------------------------- */

export type OfferAt = 'phone' | 'worker' | 'home'

export function DialogOffer({ style, model, at }: { style: Style; model: RelayModel; at: OfferAt }) {
  if (at === 'home') return <HomeOffer style={style} model={model} />
  return <MacOffer style={style} model={model} at={at} />
}

/**
 * Connecting a home: the relay is that home's, not this Mac's. Signed in, it's on for the home as it's set up, as
 * signing in gives every computer of yours the relay; signed out, Sign in.
 */
function HomeOffer({ style, model }: { style: Style; model: RelayModel }) {
  const { account, why } = model.state
  const [on, setOn] = useState(true)
  if (account === 'code' || account === 'ranOut')
    return (
      <div className={r.offer} data-style={style}>
        <Art style={style} state="off" size="mini" />
        <CodePanel model={model} title />
      </div>
    )
  if (account === 'out')
    return (
      <div className={r.offer} data-style={style}>
        <Art style={style} state="out" size="mini" />
        <span className={r.offerWords}>{why === 'chose' ? offerWords.home.out : offerWords.home.again}</span>
        <Button size="small" icon="external" onClick={model.signIn}>
          {why === 'chose' ? words.signIn : words.signInAgain}
        </Button>
      </div>
    )
  return (
    <div className={r.offer} data-style={style}>
      <Art style={style} state={on ? 'on' : 'off'} size="mini" />
      <span className={r.offerWords}>{offerWords.home.on}</span>
      <Switch checked={on} onChange={setOn} label={offerWords.home.on} />
    </div>
  )
}

function MacOffer({ style, model, at }: { style: Style; model: RelayModel; at: 'phone' | 'worker' }) {
  const { account, why, relay } = model.state
  const state = artStateOf(model)
  // Turned on from here: it says so once, rather than vanishing under the press.
  const [pressed, setPressed] = useState(false)
  const said = offerWords[at]
  if (account === 'code' || account === 'ranOut')
    return (
      <div className={r.offer} data-style={style}>
        <Art style={style} state="off" size="mini" />
        <CodePanel model={model} title />
      </div>
    )
  const press = (act: () => void) => () => {
    setPressed(true)
    act()
  }
  const line = (text: ReactNode, action?: ReactNode, tone?: 'done' | 'problem') => (
    <div className={r.offer} data-style={style} data-tone={tone}>
      <Art style={style} state={state} size="mini" />
      <span className={r.offerWords}>{text}</span>
      {action}
    </div>
  )
  if (account === 'out')
    return line(
      why === 'chose' ? said.out : said.again,
      <Button size="small" icon="external" onClick={press(model.signIn)}>
        {why === 'chose' ? words.signIn : words.signInAgain}
      </Button>,
    )
  if (relay === 'off')
    return line(
      said.off,
      <Button size="small" variant="signal" onClick={press(() => model.setRelay(true))}>
        {words.pairTurnOn}
      </Button>,
    )
  if (relay === 'copied')
    return line(
      words.pairCopied,
      <Button size="small" onClick={model.newKey}>
        {words.newKey}
      </Button>,
      'problem',
    )
  if (!pressed) return null
  if (relay === 'connecting') return line(words.connecting)
  return line(
    <span className={r.done}>
      <Icon name="check" size={13} />
      {said.on}
    </span>,
    undefined,
    'done',
  )
}
