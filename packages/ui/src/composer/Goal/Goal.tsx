import { useId, useState } from 'react'

import { words } from '@althar/words'

import { ActionButton } from '../../primitives/ActionButton/ActionButton'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import s from './Goal.module.css'

interface GoalView {
  readonly objective: string
  readonly status: keyof typeof words.kit.composer.goal.status
  readonly rounds: number
  readonly roundLimit: number
  readonly progress: string | null
  readonly detail: string | null
  readonly waiting: boolean
  /**
   * Who set it, where its home says: the person, or another connection, as a window on another computer, which the line
   * says. With none, or one it doesn't know, it says nothing more.
   */
  readonly setBy?: 'person' | 'anotherConnection' | 'unknown'
}

export function Goal({
  goal,
  objectiveLimit,
  expanded,
  onExpand,
  onPause,
  onResume,
  onEdit,
  unsent,
  onPutBack,
  onClear,
}: {
  readonly goal: GoalView
  readonly objectiveLimit: number
  readonly expanded: boolean
  readonly onExpand: (expanded: boolean) => void
  /** What can be done to it, where the window may: without them, it is shown as it stands. */
  readonly onPause?: () => void
  readonly onResume?: () => void
  readonly onEdit?: (objective: string) => void
  /** What the person changed it to, where that didn't hold: open to change, on those words, until it is saved again or put back. */
  readonly unsent?: string
  /** What was being changed is put back as it was. */
  readonly onPutBack?: () => void
  readonly onClear?: () => void
}) {
  const t = words.kit.composer.goal
  const detailsId = useId()
  const [typed, setEdit] = useState<string | null>(null)
  const edit = typed ?? (onEdit === undefined ? null : (unsent ?? null))
  const status = goal.waiting ? t.waiting : t.status[goal.status]
  const update = goal.detail ?? goal.progress
  return (
    <section aria-label={t.label} className={s.goal}>
      <div className={s.line}>
        <ActionButton
          className={s.summary}
          aria-expanded={expanded}
          aria-controls={detailsId}
          title={goal.objective}
          onClick={() => onExpand(!expanded)}
        >
          <span className={s.label}>{t.label}</span>
          <span className={s.objective}>{expanded ? null : goal.objective}</span>
          {goal.setBy === 'anotherConnection' && <span className={s.setBy}>{t.fromAnotherConnection}</span>}
          <output className={s.status}>{status}</output>
        </ActionButton>
        {goal.status === 'active'
          ? onPause !== undefined && <LinkButton onClick={onPause}>{t.pause}</LinkButton>
          : goal.status !== 'complete'
            ? onResume !== undefined && <LinkButton onClick={onResume}>{t.resume}</LinkButton>
            : null}
      </div>
      <div id={detailsId} hidden={!expanded} className={s.details}>
        {edit === null ? (
          <>
            <p>{goal.objective}</p>
            {update !== null && <p className={s.detail}>{update}</p>}
            <p className={s.detail}>{t.turns(goal.rounds, goal.roundLimit)}</p>
            {(onEdit !== undefined || onClear !== undefined) && (
              <div className={s.actions}>
                {onEdit !== undefined && <LinkButton onClick={() => setEdit(goal.objective)}>{t.edit}</LinkButton>}
                {onClear !== undefined && <LinkButton onClick={onClear}>{t.clear}</LinkButton>}
              </div>
            )}
          </>
        ) : (
          <>
            <label htmlFor={detailsId + '-edit'}>{t.objective}</label>
            <textarea
              id={detailsId + '-edit'}
              maxLength={objectiveLimit}
              rows={3}
              value={edit}
              onChange={(event) => setEdit(event.target.value)}
            />
            <div className={s.actions}>
              <LinkButton
                onClick={() => {
                  setEdit(null)
                  onPutBack?.()
                }}
              >
                {t.cancel}
              </LinkButton>
              <LinkButton
                disabled={edit.trim() === ''}
                onClick={() => {
                  setEdit(null)
                  onEdit?.(edit)
                }}
              >
                {t.save}
              </LinkButton>
            </div>
          </>
        )}
      </div>
    </section>
  )
}
