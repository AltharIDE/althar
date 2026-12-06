import { Dialog } from '@althar/ui/primitives'
import { PairPhone, PhoneList } from '@althar/ui/setup'

import type { Style } from './Art'
import { DialogOffer } from './RelayCard'
import { PHONE, type RelayModel } from './relay'
import s from './parts.module.css'
import { words } from './words'

/*
 * Pair a phone…, as the app's dialog has it (the kit's PairPhone and PhoneList), with the relay offered at its foot,
 * drawn in the direction's art, where it isn't on: signed out, sign in (the code then waits there); signed in, turn it
 * on there and then. It never stands in the way of pairing, and once the relay is on it says nothing more: the line of
 * where phones reach it says so.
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

export function PairDialog({ style, model, onClose }: { style: Style; model: RelayModel; onClose: () => void }) {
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
      <DialogOffer style={style} model={model} at="phone" />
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
