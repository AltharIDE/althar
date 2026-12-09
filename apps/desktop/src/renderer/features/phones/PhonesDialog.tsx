import { Dialog, Notice } from '@althar/ui/primitives'
import { PairPhone, PhoneList } from '@althar/ui/setup'

import { useNow } from '../../shared/words/time'
import { phoneOf, usePairedPhones, usePairing } from './usePairing'
import { RelayOfferHere } from '../../shared/relay/RelayPlaces'
import { useRelay } from '../../shared/relay/useRelay'
import s from './Phones.module.css'

/*
 * Pair a phone… from the workspaces menu: one dialog that pairs a phone with the
 * window's workspace and lists what it has paired with a code, each with Remove:
 * phones, and computers that connected the same way, which the workspace doesn't
 * tell apart. Done
 * closes it; Pair another phone makes a new code in place. Over it, until
 * the phone app is out, that it isn't in the app stores yet.
 */

export const soonText = {
  title: 'The Althar phone app isn’t in the app stores yet',
  body: 'It’s coming very soon.',
}

export interface PhonesDialogProps {
  /** The window's workspace, as the window names it: This Mac, or the remote workspace's name. */
  readonly workspace: string
  readonly onClose: () => void
}

export function PhonesDialog({ workspace, onClose }: PhonesDialogProps) {
  const phones = usePairedPhones()
  const pairing = usePairing(phones.paired)
  const now = useNow(false)
  const list = phones.devices ?? []
  // Where phones reach it: on the Wi-Fi, and from anywhere where the relay is on.
  const relayOn = useRelay().view?.stage.kind === 'on'
  const reach =
    pairing.reach === null ? null : relayOn ? pairing.reach.replace(/\.$/, ', and from anywhere through Althar’s relay.') : pairing.reach
  return (
    <Dialog title={`Pair a phone with ${workspace}`} onClose={onClose} width={660}>
      <Notice icon="phone" title={soonText.title} className={s.soon}>
        {soonText.body}
      </Notice>
      <PairPhone
        workspace={workspace}
        state={pairing.state}
        {...(reach === null ? {} : { reach })}
        onLetIn={pairing.letIn}
        {...(pairing.shutOut === undefined ? {} : { onShutOut: pairing.shutOut })}
        {...(pairing.shutProblem === null ? {} : { shutProblem: pairing.shutProblem })}
        onNewCode={pairing.again}
        onDone={onClose}
        onPairAnother={pairing.again}
      />
      <RelayOfferHere at="phone" />
      {list.length > 0 && (
        <section className={s.paired}>
          <span className={s.pairedHead}>Paired with a code</span>
          <PhoneList workspace={workspace} phones={list.map((device) => phoneOf(device, now, phones.fresh))} onRemove={phones.remove} />
          {phones.problem !== null && <span className={s.problem}>{phones.problem}</span>}
        </section>
      )}
    </Dialog>
  )
}
