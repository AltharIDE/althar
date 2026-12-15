import { useState } from 'react'
import { type Words, words } from '@althar/words'

import { Button } from '../../primitives/Button/Button'
import { Choices } from '../../primitives/Choices/Choices'
import { Dialog } from '../../primitives/Dialog/Dialog'

/** What clearing the chat takes: only the view, or the conversation the coordinator holds with it. */
export type ClearKind = 'view' | 'forget'

export type ClearChatText = Words['kit']['thread']['clearChat']

export const clearChatText: ClearChatText = words.kit.thread.clearChat

export interface ClearChatDialogProps {
  /** The kind it opens on: the view, or, from the session's own controls, the conversation, so it reads as the warning it is. */
  startOn?: ClearKind
  /** The view has something in it to clear; without, only forgetting can be chosen. */
  clearable: boolean
  /** The person chose a kind and pressed its button. The dialog closes after. */
  onClear: (kind: ClearKind) => void
  /** Escape, a click outside, or Cancel. */
  onClose: () => void
  /** Where focus goes on closing when the control that opened it is gone by then, as the context ring's is. */
  returnFocus?: () => HTMLElement | null
  text?: Partial<ClearChatText>
}

/**
 * The question both ways of clearing the coordinator's chat are asked in. The
 * kind to forget is red, and nothing in it is the default: it is chosen with
 * the choices and done with its own button, so it can't happen in passing.
 */
export function ClearChatDialog({ startOn = 'view', clearable, onClear, onClose, returnFocus, text }: ClearChatDialogProps) {
  const t = { ...clearChatText, ...text }
  const [chosen, setChosen] = useState<ClearKind>(clearable ? startOn : 'forget')
  const forget = chosen === 'forget'
  return (
    <Dialog
      title={t.title}
      description={forget ? t.aboutForget : t.aboutView}
      onClose={onClose}
      {...(returnFocus === undefined ? {} : { returnFocus })}
      width={460}
      actions={
        <>
          <Button variant="quiet" onClick={onClose}>
            {t.cancel}
          </Button>
          <Button
            variant={forget ? 'danger' : 'default'}
            onClick={() => {
              onClear(chosen)
              onClose()
            }}
          >
            {forget ? t.clearForget : t.clearView}
          </Button>
        </>
      }
    >
      <Choices<ClearKind>
        label={t.choice}
        value={chosen}
        onChange={setChosen}
        options={[
          { value: 'view', title: t.view, note: clearable ? t.viewNote : t.viewClear, disabled: !clearable },
          { value: 'forget', title: t.forget, note: t.forgetNote },
        ]}
      />
    </Dialog>
  )
}
