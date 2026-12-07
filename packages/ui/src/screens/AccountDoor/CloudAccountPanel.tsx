import { HalftoneMark } from '../../foundations/HalftoneMark/HalftoneMark'
import { Button } from '../../primitives/Button/Button'
import { Problem } from '../../primitives/Problem/Problem'
import { SettingGroup } from '../../setup/Preferences/Preferences'
import { accountDoorText, type AccountDoorStep, initialsOf } from './AccountDoor'
import s from './AccountDoor.module.css'
import { CloudBenefits, type CloudBenefit } from './CloudBenefits'
import { SignInCode, type SignInCodeText } from './SignInCode'

/*
 * Settings › Your account: the same sign-in as the door's, for whoever used Althar on this computer first, in place.
 * Signed out, one row offers it, and under it what an account brings; signing in, the row opens out into the code;
 * signed in, it says who, with signing out at its end.
 */

export interface CloudAccountPanelText {
  signIn: string
  signInNote: string
  signInButton: string
  finish: string
  finishLine: string
  stopped: string
  tryAgain: string
  signOut: string
  stays: string
  brings: string
  code?: Partial<SignInCodeText>
}

export const cloudAccountPanelText: CloudAccountPanelText = {
  signIn: accountDoorText.signIn,
  signInNote: 'Or make an account, free, in your browser.',
  signInButton: 'Sign in',
  finish: accountDoorText.finish,
  finishLine: accountDoorText.finishLine,
  stopped: accountDoorText.stoppedLine,
  tryAgain: accountDoorText.tryAgain,
  signOut: 'Sign out',
  stays: accountDoorText.stays,
  brings: 'What an account brings',
}

export interface CloudAccountPanelProps {
  /** Where it stands: `door` while nobody is signed in and no sign-in is under way. */
  step: AccountDoorStep
  onSignIn: () => void
  onOpenPage: () => void
  onCancel: () => void
  onSignOut: () => void
  benefits?: readonly CloudBenefit[]
  text?: Partial<CloudAccountPanelText>
}

export function CloudAccountPanel({ step, onSignIn, onOpenPage, onCancel, onSignOut, benefits, text }: CloudAccountPanelProps) {
  const t = { ...cloudAccountPanelText, ...text }
  if (step.kind === 'signedIn')
    return (
      <div className={s.panel}>
        <div className={s.row}>
          <div className={s.rowHead}>
            <span className={s.rowFace} aria-hidden="true">
              {initialsOf(step.name)}
            </span>
            <span className={s.rowWords}>
              <span className={s.rowName}>{step.name}</span>
              <span className={s.rowNote}>{step.email}</span>
            </span>
            <Button size="small" variant="quiet" onClick={onSignOut}>
              {t.signOut}
            </Button>
          </div>
        </div>
        <p className={s.panelNote}>{t.stays}</p>
      </div>
    )
  const offering = step.kind === 'door'
  return (
    <div className={s.panel}>
      <div className={s.row}>
        <div className={s.rowHead}>
          <span className={s.rowMark} aria-hidden="true">
            <HalftoneMark size={22} rise={false} />
          </span>
          <span className={s.rowWords}>
            <span className={s.rowName}>{offering ? t.signIn : t.finish}</span>
            <span className={s.rowNote}>{offering ? t.signInNote : step.kind === 'stopped' ? t.stopped : t.finishLine}</span>
          </span>
          {offering && (
            <Button size="small" icon="external" onClick={onSignIn}>
              {t.signInButton}
            </Button>
          )}
        </div>
        {(step.kind === 'starting' || step.kind === 'code' || step.kind === 'ranOut') && (
          <div className={s.rowUnder}>
            <SignInCode
              compact
              code={step.kind === 'starting' ? null : step.code}
              {...(step.kind === 'code' ? { left: step.left } : {})}
              ranOut={step.kind === 'ranOut'}
              onOpenPage={onOpenPage}
              onCancel={onCancel}
              onNewCode={onSignIn}
              {...(t.code === undefined ? {} : { text: t.code })}
            />
          </div>
        )}
        {(step.kind === 'stopped' || step.kind === 'failed') && (
          <div className={s.rowUnder}>
            {step.kind === 'failed' && <Problem as="div">{step.said}</Problem>}
            <div className={s.againStart}>
              <Button size="small" onClick={onSignIn}>
                {t.tryAgain}
              </Button>
            </div>
          </div>
        )}
      </div>
      {offering && (
        <SettingGroup title={t.brings} className={s.brings}>
          <CloudBenefits {...(benefits === undefined ? {} : { benefits })} />
        </SettingGroup>
      )}
    </div>
  )
}
