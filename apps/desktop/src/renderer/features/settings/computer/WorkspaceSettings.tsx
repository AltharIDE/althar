import type { ReactNode } from 'react'

import { LAST_WITHOUT_HOME_SETTINGS } from '../../../../workspaces/workspaces'
import { behindText, WorkspaceBehind } from '../../workspaces/WorkspaceBehind'
import { Held } from '../../workspaces/WorkspaceHolds'
import { useWorkspaceTakes } from '../setting/workspace'
import s from '../setting/Settings.module.css'

/**
 * A workspace's own settings, as it has them. Where it doesn't take a change from this window yet (a workspace from before it
 * did), they show as they stand there, unchangeable, under one strip that offers its update.
 */
export function WorkspaceSettings({ children, inset = false }: { children: ReactNode; inset?: boolean }) {
  const takes = useWorkspaceTakes('SetPlansAndReviews')
  if (takes) return <>{children}</>
  return (
    // Inset, inside a card of its own (the workspace opened out in Computers): the strip clear of the card's edge.
    <div className={inset ? s.heldInset : s.heldPage}>
      <WorkspaceBehind line={behindText.settings} since={LAST_WITHOUT_HOME_SETTINGS} />
      <Held>{children}</Held>
    </div>
  )
}
