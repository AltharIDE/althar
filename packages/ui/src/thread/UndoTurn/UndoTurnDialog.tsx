import { useId, useState } from 'react'
import { type Words, words } from '@althar/words'

import { inOrder } from '../../lib/dom/inOrder'
import { Button } from '../../primitives/Button/Button'
import { Dialog } from '../../primitives/Dialog/Dialog'
import { Disclosure, DisclosureTrigger, Fold } from '../../primitives/Fold/Fold'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { Problem } from '../../primitives/Problem/Problem'
import s from './UndoTurnDialog.module.css'

export type UndoTurnText = Words['kit']['thread']['undoTurn']
export const undoTurnText: UndoTurnText = words.kit.thread.undoTurn

export interface UndoTurnDialogProps {
  prompt: string
  busy?: boolean
  error?: string | null
  /** Files named by the refusal, kept separate from its words so they can be read as code. */
  errorFiles?: ReadonlyArray<string>
  errorKind?: 'edited' | 'staged'
  /** Opens the affected file's changes; returning lets the host recheck undo. */
  onReviewEdits?: () => void
  onUndo: () => void
  onClose: () => void
  returnFocus?: () => HTMLElement | null
  text?: Partial<UndoTurnText>
}

/** One explicit choice, with the original prompt and any refusal kept in place. */
export function UndoTurnDialog({
  prompt,
  busy = false,
  error,
  errorFiles = [],
  errorKind,
  onReviewEdits,
  onUndo,
  onClose,
  returnFocus,
  text,
}: UndoTurnDialogProps) {
  const t = { ...undoTurnText, ...text }
  const [expanded, setExpanded] = useState(false)
  const promptId = useId()
  const long = prompt.length > 120 || prompt.split('\n').length > 3
  const blocked = error != null && onReviewEdits !== undefined
  const files = errorFiles.map((path, index) => (
    <span key={path}>
      {index > 0 && t.fileSeparator}
      <code>{path}</code>
    </span>
  ))
  return (
    <Dialog
      title={t.title}
      description={t.description}
      width={460}
      className={s.confirm}
      holding={busy}
      onClose={() => {
        if (!busy) onClose()
      }}
      {...(returnFocus === undefined ? {} : { returnFocus })}
      actions={
        <>
          <Button variant="quiet" disabled={busy} onClick={onClose}>
            {t.cancel}
          </Button>
          <Button variant="danger" busy={busy} disabled={blocked} onClick={onUndo}>
            {t.undo}
          </Button>
        </>
      }
    >
      <div className={s.selected}>
        <div className={s.well}>
          <blockquote id={promptId} className={s.prompt} data-expanded={expanded || undefined} title={expanded ? undefined : prompt}>
            {prompt}
          </blockquote>
        </div>
        {long && (
          <LinkButton className={s.expand} aria-expanded={expanded} aria-controls={promptId} onClick={() => setExpanded(!expanded)}>
            {expanded ? t.showLess : t.showFull}
          </LinkButton>
        )}
      </div>
      {error != null && (
        <Problem
          banner
          as="div"
          action={
            onReviewEdits === undefined ? undefined : (
              <LinkButton disabled={busy} onClick={onReviewEdits}>
                {t.reviewEdits}
              </LinkButton>
            )
          }
        >
          {errorKind !== undefined && errorFiles.length > 0 ? (
            <>
              <span className={s.problemTitle}>{inOrder((errorKind === 'edited' ? t.newerEdits : t.stagedEdits)(files))}</span>
              <span className={s.problemHelp}>{errorKind === 'edited' ? t.keepEdits : t.unstage}</span>
            </>
          ) : (
            <>
              <span className={s.problemTitle}>{error}</span>
              {errorFiles.length > 0 && <span className={s.problemHelp}>{files}</span>}
            </>
          )}
        </Problem>
      )}
      <div className={s.meta}>
        <span>{t.draft}</span>
        <Disclosure className={s.details}>
          <DisclosureTrigger>
            <LinkButton className={s.detailsTrigger}>{t.whatStays}</LinkButton>
          </DisclosureTrigger>
          <Fold>
            <p className={s.fine}>{t.stays}</p>
          </Fold>
        </Disclosure>
      </div>
    </Dialog>
  )
}
