import type { CloudEnded } from '@althar/contracts'
import { Button, LinkButton, Problem } from '@althar/ui/primitives'
import {
  accountDoorText,
  DeleteAccount,
  DeleteAccountDialog,
  ProfileHead,
  SignedInPlaces,
  SignInCode,
  SignInHero,
  SignInWays,
  yourAccountText,
} from '@althar/ui/screens'
import { useEffect, useRef, useState } from 'react'

import { type CloudAccountModel, useCloudAccount } from '../../../shared/account/useCloudAccount'
import { AccountRelay } from '../../../shared/relay/RelayPlaces'
import { type CloudSignInModel, useCloudSignIn } from '../../../shared/account/useCloudSignIn'
import s from './AccountSection.module.css'

const t = yourAccountText

/**
 * Settings › Your account, in this computer's own window: signed in, the person's whole account on one page (who they
 * are, how they sign in, where they're signed in, and deleting it); signed out, the way in, in the same shape, or why
 * they were signed out and that their projects here still work.
 */
export function AccountSection({ signInAsked = false, onTaken }: { signInAsked?: boolean; onTaken?: () => void }) {
  const signIn = useCloudSignIn()
  const model = useCloudAccount(signIn)
  const [left, setLeft] = useState(false)
  const account = model.account
  const read = account !== undefined
  // Asked from the window's bar: Sign in again opens here with the sign-in started. Once for each ask: taken, the
  // address forgets it, so signing out later starts nothing; asked while signed in, there's nothing to start.
  const taken = useRef(false)
  useEffect(() => {
    if (!signInAsked) {
      taken.current = false
      return
    }
    if (taken.current || !read) return
    taken.current = true
    if (account.person === null) signIn.signIn()
    onTaken?.()
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- once for each ask, as the account is read
  }, [signInAsked, read])
  if (account === undefined) return null
  if (account.person === null) return <SignedOut signIn={signIn} ended={account.ended} left={left} />
  const person = account.person
  return (
    <>
      <ProfileHead
        person={person}
        onName={model.setName}
        onHandle={model.setHandle}
        onChoosePicture={model.choosePicture}
        onRemovePicture={model.removePicture}
        problems={model.problems}
      />
      <AccountRelay />
      <SignInWays
        ways={model.ways.rows}
        failed={model.ways.failed}
        onRetry={model.readWaysAgain}
        onRemove={model.removeWay}
        onAddPasskey={model.addPasskey}
        notice={<WaysNotice model={model} signIn={signIn} />}
      />
      <SignedInPlaces
        places={model.places.rows}
        failed={model.places.failed}
        onRetry={model.readPlacesAgain}
        onSignOutHere={() => {
          setLeft(true)
          signIn.signOut()
        }}
        onSignOut={model.signOutPlace}
        notice={
          model.places.said === undefined ? undefined : (
            <Problem as="div" size="small">
              {model.places.said}
            </Problem>
          )
        }
      />
      {person.deletion === undefined && (
        <DeleteAccount
          onDelete={model.askDelete}
          notice={
            model.deleting.said === undefined ? undefined : (
              <Problem as="div" size="small">
                {model.deleting.said}
              </Problem>
            )
          }
        />
      )}
      {model.deleting.stage !== null && (
        <DeleteAccountDialog
          stage={model.deleting.stage}
          handle={person.handle}
          on={model.deleting.on}
          problem={model.deleting.problem}
          onDelete={model.deleteAccount}
          onOpenPage={model.openProofPage}
          onClose={model.closeDelete}
          signIn={<ProveBySigningIn signIn={signIn} onSignIn={model.signInToProve} />}
        />
      )}
    </>
  )
}

/** Under the ways in: what didn't take, or the proof a removal waits on. */
function WaysNotice({ model, signIn }: { model: CloudAccountModel; signIn: CloudSignInModel }) {
  const proving = model.proving
  if (proving === null)
    return model.ways.said === undefined ? null : (
      <Problem as="div" size="small">
        {model.ways.said}
      </Problem>
    )
  return (
    <div className={s.proving}>
      <p className={s.provingLine}>{proving.by === 'passkey' ? t.confirmLine : t.signInAgainLine}</p>
      {proving.problem !== undefined && (
        <Problem as="div" size="small">
          {proving.problem}
        </Problem>
      )}
      {proving.by === 'passkey' ? (
        <span className={s.provingWays}>
          <Button size="small" variant="ink" busy={proving.busy} onClick={model.proveAgain}>
            {t.confirmedDelete}
          </Button>
          <Button size="small" icon="external" onClick={model.openProofPage}>
            {t.openPageAgain}
          </Button>
          <LinkButton onClick={model.stopProving}>{t.cancel}</LinkButton>
        </span>
      ) : (
        <>
          <ProveBySigningIn signIn={signIn} onSignIn={model.signInToProve} />
          <span className={s.provingWays}>
            <LinkButton onClick={model.stopProving}>{t.cancel}</LinkButton>
          </span>
        </>
      )}
    </div>
  )
}

/** Signing in again to prove it is them: the way in, then its code in place. */
function ProveBySigningIn({ signIn, onSignIn }: { signIn: CloudSignInModel; onSignIn: () => void }) {
  const step = signIn.step
  if (step.kind === 'starting' || step.kind === 'code' || step.kind === 'ranOut')
    return (
      <SignInCode
        compact
        code={step.kind === 'starting' ? null : step.code}
        {...(step.kind === 'code' ? { left: step.left } : {})}
        ranOut={step.kind === 'ranOut'}
        onOpenPage={signIn.openPage}
        onCancel={signIn.cancel}
        onNewCode={onSignIn}
      />
    )
  return (
    <span className={s.provingWays}>
      {step.kind === 'failed' && (
        <Problem as="div" size="small">
          {step.said}
        </Problem>
      )}
      <Button size="small" icon="external" onClick={onSignIn}>
        {t.signInAgain}
      </Button>
    </span>
  )
}

/** Signed out: the way in, in the same shape as the page signed in; signed out without choosing to, why, and whose. */
function SignedOut({ signIn, ended, left }: { signIn: CloudSignInModel; ended: CloudEnded | undefined; left: boolean }) {
  const step = signIn.step
  const code = step.kind === 'starting' || step.kind === 'code' || step.kind === 'ranOut'
  const why = ended === undefined || ended.why === 'unknown' ? undefined : ended.why
  const title = code ? t.finish : ended === undefined ? t.signInTitle : why === undefined ? t.signedOut : t.why[why]
  const line = code
    ? t.finishLine
    : ended !== undefined
      ? t.stillWork
      : step.kind === 'stopped'
        ? accountDoorText.stoppedLine
        : left
          ? t.signInLineAfter
          : t.signInLine
  return (
    <>
      <SignInHero person={ended?.person} title={title} line={line}>
        {code ? (
          <SignInCode
            compact
            code={step.kind === 'starting' ? null : step.code}
            {...(step.kind === 'code' ? { left: step.left } : {})}
            ranOut={step.kind === 'ranOut'}
            onOpenPage={signIn.openPage}
            onCancel={signIn.cancel}
            onNewCode={signIn.signIn}
          />
        ) : (
          <span className={s.provingWays}>
            {step.kind === 'failed' && (
              <Problem as="div" size="small">
                {step.said}
              </Problem>
            )}
            <Button icon="external" onClick={signIn.signIn}>
              {ended === undefined ? t.signIn : t.signInAgain}
            </Button>
          </span>
        )}
      </SignInHero>
    </>
  )
}
