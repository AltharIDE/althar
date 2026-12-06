import { Icon } from '@althar/ui/foundations'
import { Button, Dialog, KeyValues } from '@althar/ui/primitives'

import type { AccountModel } from './account'
import s from './parts.module.css'
import { words } from './words'

/* ---- deleting it ------------------------------------------------------------------ */

/** Set apart at the foot of the page, in the danger colour. While it waits to go, the banner says so instead. */
export function DeleteAccount({ model }: { model: AccountModel }) {
  if (model.state.deletion !== null) return null
  return (
    <div className={s.leave}>
      <span className={s.leaveWords}>
        <span className={s.leaveTitle}>{words.deleteTitle}</span>
        <span className={s.leaveNote}>{words.deleteNote}</span>
      </span>
      <Button size="small" variant="danger" onClick={model.askDelete}>
        {words.deleteAccount}
      </Button>
    </div>
  )
}

/** Asked once, with what goes and what stays; a passkey confirms it. */
export function DeleteDialog({ model }: { model: AccountModel }) {
  const { deleting, person } = model.state
  if (deleting === null) return null
  const waiting = deleting === 'passkey'
  return (
    <Dialog
      title={words.ask}
      description={words.askLine}
      onClose={model.closeDelete}
      holding={waiting}
      width={460}
      actions={
        <>
          <Button variant="quiet" onClick={model.closeDelete}>
            {words.cancel}
          </Button>
          <Button variant="danger" icon="key" busy={waiting} onClick={model.delete}>
            {waiting ? words.waitingPasskey : words.withPasskey}
          </Button>
        </>
      }
    >
      <KeyValues
        keyWidth={64}
        className={s.facts}
        items={[
          [words.erased, words.erasedWhat(person.handle)],
          [words.stays, words.staysWhat],
        ]}
      />
    </Dialog>
  )
}

/** Across the top of Settings while the account waits to go: when, and Cancel deletion. */
export function DeletionBanner({ model }: { model: AccountModel }) {
  const { deletion, phase } = model.state
  if (deletion === null || phase !== 'in') return null
  return (
    <output className={s.banner}>
      <Icon name="clock" size={14} className={s.bannerMark} />
      <span className={s.bannerWords}>{words.banner(deletion)}</span>
      <Button size="small" onClick={model.cancelDeletion}>
        {words.cancelDeletion}
      </Button>
    </output>
  )
}
