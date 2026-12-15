import { type Words, words } from '@althar/words'

import { Button } from '../../primitives/Button/Button'
import { Dialog } from '../../primitives/Dialog/Dialog'
import { Problem } from '../../primitives/Problem/Problem'
import s from './RemoveProject.module.css'

/*
 * Taking a project out of Althar, asked first: what stops, what goes and what
 * stays. It is the one step; nothing goes until it is pressed, and Cancel,
 * first, has focus as it opens. One that didn't go says why, and Remove
 * project stays to try again.
 */

export type RemoveProjectText = Words['kit']['chrome']['removeProject']

export const removeProjectText: RemoveProjectText = words.kit.chrome.removeProject

export interface RemoveProjectProps {
  project: string
  /** Its tasks under way: running, or waiting on the person. */
  working: number
  /** Where its tasks' worktrees are; null where it has none. */
  worktrees: string | null
  onRemove: () => void
  onClose: () => void
  busy?: boolean
  error?: string
  text?: Partial<RemoveProjectText>
}

export function RemoveProject({ project, working, worktrees, onRemove, onClose, busy = false, error, text }: RemoveProjectProps) {
  const t = { ...removeProjectText, ...text }
  return (
    <Dialog
      title={t.title(project)}
      onClose={onClose}
      width={460}
      actions={
        <>
          <Button variant="quiet" onClick={onClose}>
            {t.cancel}
          </Button>
          <Button variant="danger" busy={busy} onClick={onRemove}>
            {t.remove}
          </Button>
        </>
      }
    >
      <div className={s.body}>
        <ul className={s.list}>
          {working > 0 && <li>{t.working(working)}</li>}
          <li>{worktrees === null ? t.keptFolders : t.kept}</li>
        </ul>
        {error !== undefined && <Problem>{error}</Problem>}
      </div>
    </Dialog>
  )
}
