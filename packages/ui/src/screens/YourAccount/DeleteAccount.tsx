import type { ReactNode } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { Button } from '../../primitives/Button/Button'
import { Dialog } from '../../primitives/Dialog/Dialog'
import { KeyValues } from '../../primitives/KeyValues/KeyValues'
import { Problem } from '../../primitives/Problem/Problem'
import s from './YourAccount.module.css'
import { type YourAccountText, yourAccountText } from './yourAccountText'

export interface DeleteAccountProps {
  onDelete: () => void
  /** Under it: why what was asked wasn't done. */
  notice?: ReactNode
  text?: Partial<YourAccountText>
}

/** Deleting the account: set apart at the foot of its page, in the danger colour, asked once more before it is. */
export function DeleteAccount({ onDelete, notice, text }: DeleteAccountProps) {
  const t = { ...yourAccountText, ...text }
  return (
    <div className={s.leave}>
      <span className={s.leaveWords}>
        <span className={s.leaveTitle}>{t.deleteTitle}</span>
        <span className={s.leaveNote}>{t.deleteNote}</span>
      </span>
      <Button size="small" variant="danger" onClick={onDelete}>
        {t.deleteAccount}
      </Button>
      {notice !== undefined && <span className={s.leaveNotice}>{notice}</span>}
    </div>
  )
}

/**
 * Where deleting stands: asked, with what goes and what stays; being asked of the cloud; waiting on the person to prove
 * it is them with their passkey in their browser; or, with no passkey, to sign in again, which is that proof.
 */
export type DeletingStage = 'ask' | 'busy' | 'confirm' | 'confirming' | 'signIn'

export interface DeleteAccountDialogProps {
  stage: DeletingStage
  /** Their handle, in what is erased. */
  handle?: string | undefined
  /** When it would be deleted, as the person reads a date: 5 January 2027. */
  on: string
  /** Why it wasn't asked for, under it. */
  problem?: string | undefined
  onDelete: () => void
  /** Opens the page where they prove it is them again. */
  onOpenPage: () => void
  onClose: () => void
  /** Signing in again: the way in, or its code, in place. */
  signIn?: ReactNode
  text?: Partial<YourAccountText>
}

/** Asked once, with what goes and what stays; then, where the cloud asks it, proof that it is them. */
export function DeleteAccountDialog({ stage, handle, on, problem, onDelete, onOpenPage, onClose, signIn, text }: DeleteAccountDialogProps) {
  const t = { ...yourAccountText, ...text }
  const busy = stage === 'busy' || stage === 'confirming'
  const proving = stage === 'confirm' || stage === 'confirming'
  return (
    <Dialog
      title={proving ? t.confirmTitle : stage === 'signIn' ? t.signInAgainTitle : t.deleteAsk}
      description={proving ? t.confirmLine : stage === 'signIn' ? t.signInAgainLine : t.deleteLine(on)}
      onClose={onClose}
      holding={busy}
      width={460}
      actions={
        <>
          <Button variant="quiet" onClick={onClose}>
            {t.cancel}
          </Button>
          {proving && (
            <Button icon="external" onClick={onOpenPage}>
              {t.openPageAgain}
            </Button>
          )}
          {stage !== 'signIn' && (
            <Button variant="danger" busy={busy} onClick={onDelete}>
              {proving ? t.confirmedDelete : t.deleteDo}
            </Button>
          )}
        </>
      }
    >
      <div className={s.deleting}>
        {(stage === 'ask' || stage === 'busy') && (
          <KeyValues
            keyWidth={64}
            className={s.facts}
            items={[
              [t.erased, t.erasedWhat(handle)],
              [t.stays, t.staysWhat],
            ]}
          />
        )}
        {stage === 'signIn' && signIn}
        {problem !== undefined && (
          <Problem as="div" size="small">
            {problem}
          </Problem>
        )}
      </div>
    </Dialog>
  )
}

export interface DeletionBannerProps {
  /** When it will be deleted: 5 January. */
  on: string
  onCancel: () => void
  text?: Partial<YourAccountText>
}

/** Across the top of Settings while the account waits to go: when, and Cancel deletion. */
export function DeletionBanner({ on, onCancel, text }: DeletionBannerProps) {
  const t = { ...yourAccountText, ...text }
  return (
    <output className={s.banner}>
      <Icon name="clock" size={14} className={s.bannerMark} />
      <span className={s.bannerWords}>{t.banner(on)}</span>
      <Button size="small" onClick={onCancel}>
        {t.cancelDeletion}
      </Button>
    </output>
  )
}
