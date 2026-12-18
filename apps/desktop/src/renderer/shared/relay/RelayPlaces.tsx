import { device } from '@althar/ui/device'
import { Problem } from '@althar/ui/primitives'
import { SignInCode } from '@althar/ui/screens'
import { RelayBand, RelayCard, RelayOffer } from '@althar/ui/setup'

import { type CloudSignInModel, useCloudSignIn } from '../account/useCloudSignIn'
import { useWindowWorkspace } from '../../features/workspaces/windowWorkspace'
import { usePairedPhones } from '../../features/phones/usePairing'
import { useRelay } from './useRelay'
import { useFeature } from '../window/features'

/*
 * Reach this computer from anywhere, where the window offers it (direction B, the wire): its setting on Settings › Your
 * account, the band at the head of Computers, and the line at the foot of Pair a phone and Add a worker. Each signs in
 * in place, its code under it as Your account draws one, and turns the relay on there and then. Only in this computer's
 * own window: another workspace's relay isn't this computer's sign-in to turn on, and a workspace that runs none offers none.
 */

const HERE = { name: device.This }

/*
 * Each place only while the person's Althar account is on (its feature flag, off until accounts ship): off, nothing of
 * the relay or its sign-in is drawn, or read from the runtime.
 */

/** The setting, on the account's page, under who they are. */
export function AccountRelay() {
  return useFeature('accounts') ? <AccountRelayOn /> : null
}

/** The band at the head of Computers: while it isn't on, the way to it, in place; on, slim. */
export function ComputersRelay() {
  return useFeature('accounts') ? <ComputersRelayOn /> : null
}

/** The line at the foot of Pair a phone, or of Add a worker: where the relay isn't on, the way to it, in place. */
export function RelayOfferHere({ at }: { at: 'phone' | 'worker' }) {
  return useFeature('accounts') ? <RelayOfferOn at={at} /> : null
}

/** The relay as this window offers it: none where its home isn't this computer's own. */
const useRelayHere = () => {
  const relay = useRelay()
  const standalone = useWindowWorkspace().standalone
  return standalone ? { ...relay, view: null } : relay
}

/** The sign-in's code while it waits, as Settings › Your account draws it; nothing otherwise. */
const codeOf = (signIn: CloudSignInModel) => {
  const step = signIn.step
  if (step.kind !== 'starting' && step.kind !== 'code' && step.kind !== 'ranOut') return undefined
  return (
    <SignInCode
      compact
      code={step.kind === 'starting' ? null : step.code}
      {...(step.kind === 'code' ? { left: step.left } : {})}
      ranOut={step.kind === 'ranOut'}
      onOpenPage={signIn.openPage}
      onCancel={signIn.cancel}
      onNewCode={signIn.signIn}
    />
  )
}

/** What the workspace refused of a press, said once under it. */
const Refused = ({ problem }: { problem: string | null }) =>
  problem === null ? null : (
    <Problem as="div" size="small">
      {problem}
    </Problem>
  )

/** The setting, on the account's page, under who they are. */
function AccountRelayOn() {
  const relay = useRelayHere()
  const phones = usePairedPhones()
  if (relay.view === null) return null
  return (
    <>
      <RelayCard
        stage={relay.view.stage}
        here={HERE}
        phone={phones.devices?.[0]?.name}
        missed={relay.view.missed}
        onChange={relay.set}
        onNewKey={relay.newKey}
      />
      <Refused problem={relay.problem} />
    </>
  )
}

/** The band at the head of Computers: while it isn't on, the way to it, in place; on, slim. */
function ComputersRelayOn() {
  const relay = useRelayHere()
  const signIn = useCloudSignIn()
  const phones = usePairedPhones()
  if (relay.view === null) return null
  const under = codeOf(signIn)
  return (
    <>
      <RelayBand
        stage={relay.view.stage}
        here={HERE}
        phone={phones.devices?.[0]?.name}
        missed={relay.view.missed}
        onTurnOn={() => relay.set(true)}
        onSignIn={signIn.signIn}
        onNewKey={relay.newKey}
        {...(under === undefined ? {} : { under })}
      />
      <Refused problem={relay.problem} />
    </>
  )
}

/** The line at the foot of Pair a phone, or of Add a worker: where the relay isn't on, the way to it, in place. */
function RelayOfferOn({ at }: { at: 'phone' | 'worker' }) {
  const relay = useRelayHere()
  const signIn = useCloudSignIn()
  if (relay.view === null) return null
  const under = codeOf(signIn)
  return (
    <RelayOffer
      at={at}
      stage={relay.view.stage}
      onTurnOn={() => relay.set(true)}
      onSignIn={signIn.signIn}
      onNewKey={relay.newKey}
      {...(under === undefined ? {} : { under })}
    />
  )
}
