import { type ReactNode, useState } from 'react'

import { Icon } from '@althar/ui/foundations'
import { Button, Dialog, Spinner } from '@althar/ui/primitives'
import { PairPhone, PhoneList } from '@althar/ui/setup'

import { CodePanel } from './RelayRow'
import { PHONE, type RelayModel } from './relay'
import s from './parts.module.css'
import { words } from './words'

/*
 * Pair a phone…, as the app's dialog has it (the kit's PairPhone and PhoneList), with one line at its foot that offers
 * the relay where it isn't on: signed out, sign in (the code then waits in that line); signed in, turn it on there and
 * then. It never stands in the way of pairing, and once the relay is on it says nothing more: the line of where phones
 * reach it says so.
 */

/** A code as a home makes one, carrying the home's id and key pin its print is drawn from. */
const BODY = {
  protocol: 1,
  homeId: 'home_7d2e19b4c05a4f3e9b61a2c8d3e4f5a6',
  apiVersion: 1,
  origin: 'https://mara-mbp.local:6769',
  tlsKeyPin: '9c4d1e8b7a6f5c4d3e2f1a0b9c8d7e6f5a4b3c2d1e0f9a8b7c6d5e4f3a2b3f2a',
  tlsCertificate: 'MIIB'.padEnd(560, 'q'),
  token: 'A'.repeat(43),
  expiresAt: 1_800_000_000_000,
}
const PAIRING = `althar-pairing1.${btoa(JSON.stringify(BODY)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')}`
const LINK = `https://althar.ai/pair#${PAIRING.slice('althar-pairing'.length)}`

export function PairDialog({ model, onClose }: { model: RelayModel; onClose: () => void }) {
  const { account, relay, tried, reachedAway } = model.state
  const anywhere = account === 'in' && relay === 'on'
  return (
    <Dialog title={words.pairTitle} onClose={onClose} width={660}>
      <PairPhone
        home="This Mac"
        state={{ kind: 'waiting', code: PAIRING, link: LINK, left: 252_000 }}
        reach={anywhere ? words.reachAnywhere : words.reachHere}
        onNewCode={() => {}}
        onDone={onClose}
        onPairAnother={() => {}}
      />
      <Offer model={model} />
      <section className={s.paired}>
        <span className={s.pairedHead}>Paired with a code</span>
        <PhoneList
          home="This Mac"
          phones={[{ id: 'iphone', name: PHONE.name, paired: words.phonePaired(tried && relay !== 'on', reachedAway) }]}
        />
      </section>
    </Dialog>
  )
}

/** The one line: what more an account or the switch gives, and the press that gives it, in place. */
function Offer({ model }: { model: RelayModel }) {
  const { account, why, relay } = model.state
  // Turned on from this line: it says so once, rather than vanishing under the press.
  const [pressed, setPressed] = useState(false)
  const line = (icon: ReactNode, text: ReactNode, action?: ReactNode, tone?: 'done' | 'problem') => (
    <div className={[s.offer, tone === 'done' && s.offerDone, tone === 'problem' && s.offerProblem].filter(Boolean).join(' ')}>
      <span className={s.offerIcon}>{icon}</span>
      <span className={s.offerWords}>{text}</span>
      {action}
    </div>
  )
  const globe = <Icon name="globe" size={14} />
  if (account === 'code' || account === 'ranOut')
    return (
      <div className={s.offer}>
        <CodePanel model={model} title />
      </div>
    )
  if (account === 'out')
    return line(
      globe,
      why === 'chose' ? words.pairOut : words.pairAgain,
      <Button
        size="small"
        icon="external"
        onClick={() => {
          setPressed(true)
          model.signIn()
        }}
      >
        {why === 'chose' ? words.signIn : words.signInAgain}
      </Button>,
    )
  if (relay === 'off')
    return line(
      globe,
      words.pairOff,
      <Button
        size="small"
        onClick={() => {
          setPressed(true)
          model.setRelay(true)
        }}
      >
        {words.pairTurnOn}
      </Button>,
    )
  if (relay === 'copied')
    return line(
      <Icon name="problem" size={14} />,
      words.pairCopied,
      <Button size="small" onClick={model.newKey}>
        {words.newKey}
      </Button>,
      'problem',
    )
  if (!pressed) return null
  if (relay === 'connecting') return line(<Spinner size="small" />, words.connecting)
  return line(<Icon name="check" size={14} />, words.pairOn, undefined, 'done')
}
