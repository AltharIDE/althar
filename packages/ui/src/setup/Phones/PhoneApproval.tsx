import { words } from '@althar/words'

import { Button } from '../../primitives/Button/Button'
import { Dialog } from '../../primitives/Dialog/Dialog'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { minutesLeft } from './PairPhone'
import s from './PhoneApproval.module.css'

/*
 * Whether a paired phone approves (ADR-119), under its name in its row: Let it approve where it doesn't; while the phone
 * finishes in Althar, the time left; its new key to confirm, by the print the phone shows too, with where the key is
 * kept and what confirming lets it do; and, once it approves, since when and where its key is. Stop approvals asks
 * first, as Remove does.
 */

/** Whether a phone approves, as its row shows it. Where it's kept and what unlocks it are in the window's words. */
export type PhoneApproval =
  /** It doesn't: Let it approve. */
  | { readonly kind: 'off' }
  /** Asked: the phone finishes in Althar within what is left, in milliseconds. */
  | { readonly kind: 'waiting'; readonly left: number }
  /** Its key enrolled, to confirm: the print the phone shows too, where the key is kept, and what each approval asks for. */
  | { readonly kind: 'confirm'; readonly print: string; readonly place: string; readonly unlock: string }
  /** It approves: since when ("Today", "3 Nov"), and where its key is kept. */
  | { readonly kind: 'on'; readonly since: string; readonly place: string }

/** What the person does with a phone's approvals, each by the phone's id. */
export interface PhoneApprovalActions {
  readonly onLetApprove: (id: string) => void
  readonly onConfirm: (id: string) => void
  /** Takes its key off: a key not yet confirmed, or Stop approvals once the person says so. */
  readonly onStop: (id: string) => void
}

const said = words.kit.setup.phoneApproval

/** A phone's approvals under its name: one line, or its key to confirm. */
export function PhoneApprovalPart({
  id,
  phone,
  approval,
  actions,
}: {
  id: string
  /** The phone's name. */
  phone: string
  approval: PhoneApproval
  actions: PhoneApprovalActions
}) {
  switch (approval.kind) {
    case 'off':
      return (
        <span className={s.line}>
          <LinkButton onClick={() => actions.onLetApprove(id)}>{said.letApprove}</LinkButton>
        </span>
      )
    case 'waiting': {
      const left = minutesLeft(approval.left)
      return (
        <span className={s.line}>
          <span className={s.waiting}>{said.waiting(phone)}</span>
          <span className={s.left} aria-label={said.left(left)}>
            {left}
          </span>
        </span>
      )
    }
    case 'on':
      return <span className={s.on}>{said.on(approval.since, approval.place)}</span>
    case 'confirm':
      return (
        <section className={s.confirm} aria-label={said.check(phone)}>
          <span className={s.check}>{said.check(phone)}</span>
          <span className={s.print}>{approval.print}</span>
          <span className={s.kept}>{said.kept(approval.place)}</span>
          <p className={s.note}>{said.note(phone, approval.unlock)}</p>
          <span className={s.actions}>
            <Button size="small" variant="quiet" onClick={() => actions.onStop(id)}>
              {said.decline}
            </Button>
            <Button size="small" variant="signal" onClick={() => actions.onConfirm(id)}>
              {said.confirm}
            </Button>
          </span>
        </section>
      )
  }
}

/** Asks before a phone's approvals stop. */
export function StopApprovals({ phone, onClose, onStop }: { phone: string; onClose: () => void; onStop: () => void }) {
  return (
    <Dialog
      title={said.stopTitle(phone)}
      description={said.stopNote(phone)}
      onClose={onClose}
      actions={
        <>
          <Button onClick={onClose}>{said.cancel}</Button>
          <Button
            variant="danger"
            onClick={() => {
              onClose()
              onStop()
            }}
          >
            {said.stop}
          </Button>
        </>
      }
    />
  )
}
