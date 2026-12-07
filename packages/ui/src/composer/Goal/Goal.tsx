import { useId, useState } from 'react'

import { ActionButton } from '../../primitives/ActionButton/ActionButton'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import s from './Goal.module.css'

const goalStatus = {
  active: 'Active',
  paused: 'Paused',
  blocked: 'Blocked',
  complete: 'Complete',
  limited: 'Limit reached',
}

interface GoalView {
  readonly objective: string
  readonly status: keyof typeof goalStatus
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
  readonly onClear?: () => void
}) {
  const detailsId = useId()
  const [edit, setEdit] = useState<string | null>(null)
  const status = goal.waiting ? 'Waiting' : goalStatus[goal.status]
  const update = goal.detail ?? goal.progress
  return (
    <section aria-label="Goal" className={s.goal}>
      <div className={s.line}>
        <ActionButton
          className={s.summary}
          aria-expanded={expanded}
          aria-controls={detailsId}
          title={goal.objective}
          onClick={() => onExpand(!expanded)}
        >
          <span className={s.label}>Goal</span>
          <span className={s.objective}>{expanded ? null : goal.objective}</span>
          {goal.setBy === 'anotherConnection' && <span className={s.setBy}>Set from another connection</span>}
          <output className={s.status}>{status}</output>
        </ActionButton>
        {goal.status === 'active'
          ? onPause !== undefined && <LinkButton onClick={onPause}>Pause</LinkButton>
          : goal.status !== 'complete'
            ? onResume !== undefined && <LinkButton onClick={onResume}>Resume</LinkButton>
            : null}
      </div>
      <div id={detailsId} hidden={!expanded} className={s.details}>
        {edit === null ? (
          <>
            <p>{goal.objective}</p>
            {update !== null && <p className={s.detail}>{update}</p>}
            <p className={s.detail}>
              {goal.rounds} of {goal.roundLimit} automatic turns used
            </p>
            {(onEdit !== undefined || onClear !== undefined) && (
              <div className={s.actions}>
                {onEdit !== undefined && <LinkButton onClick={() => setEdit(goal.objective)}>Edit</LinkButton>}
                {onClear !== undefined && <LinkButton onClick={onClear}>Clear</LinkButton>}
              </div>
            )}
          </>
        ) : (
          <>
            <label htmlFor={detailsId + '-edit'}>Objective</label>
            <textarea
              id={detailsId + '-edit'}
              maxLength={objectiveLimit}
              rows={3}
              value={edit}
              onChange={(event) => setEdit(event.target.value)}
            />
            <div className={s.actions}>
              <LinkButton onClick={() => setEdit(null)}>Cancel</LinkButton>
              <LinkButton
                disabled={edit.trim() === ''}
                onClick={() => {
                  setEdit(null)
                  onEdit?.(edit)
                }}
              >
                Save
              </LinkButton>
            </div>
          </>
        )}
      </div>
    </section>
  )
}
