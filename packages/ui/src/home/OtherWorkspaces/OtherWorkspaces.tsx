import { type Words, words } from '@althar/words'

import { Icon, type IconName } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import s from './OtherWorkspaces.module.css'

/*
 * What waits on the person in their other workspaces, over the workspace they're on: one
 * quiet line, each workspace with its glyph, its name and the violet dot with how
 * many calls wait there, pressed to go there. Nothing where nothing waits
 * elsewhere: the workspace they're on is the page.
 */

/** Another workspace, as the line names it: what waits on the person there. */
export interface OtherWorkspace {
  id: string
  name: string
  /** computer for this one, home for another computer or a server, cloud for Althar Cloud. */
  icon: IconName
  /** Calls waiting on the person there. */
  yours: number
}

export type OtherWorkspacesText = Words['kit']['home']['otherWorkspaces']

export const otherWorkspacesText: OtherWorkspacesText = words.kit.home.otherWorkspaces

export type OtherWorkspacesProps = RootProps<
  'nav',
  {
    workspaces: readonly OtherWorkspace[]
    /** A workspace pressed: the window goes there. */
    onOpen: (id: string) => void
    text?: Partial<OtherWorkspacesText>
  }
>

export function OtherWorkspaces({ workspaces, onOpen, text, className, ...rest }: OtherWorkspacesProps) {
  const t = { ...otherWorkspacesText, ...text }
  const waiting = workspaces.filter((workspace) => workspace.yours > 0)
  if (waiting.length === 0) return null
  return (
    <nav aria-label={t.label} className={cx(s.line, className)} {...rest}>
      <span className={s.label} aria-hidden="true">
        {t.label}
      </span>
      <ul className={s.workspaces}>
        {waiting.map((workspace) => (
          <li key={workspace.id}>
            <button
              type="button"
              className={s.workspace}
              aria-label={t.workspace(workspace.name, workspace.yours)}
              title={workspace.name}
              onClick={() => onOpen(workspace.id)}
            >
              <Icon name={workspace.icon} size={13} className={s.glyph} />
              <span className={s.name}>{workspace.name}</span>
              <span className={s.dot} aria-hidden="true" />
              <span className={s.count} aria-hidden="true">
                {workspace.yours}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </nav>
  )
}
