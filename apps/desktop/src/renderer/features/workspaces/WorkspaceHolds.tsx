import type { KeyboardEvent, ReactNode, SyntheticEvent } from 'react'

import { Icon, type IconName } from '@althar/ui/foundations'
import { EmptyState } from '@althar/ui/setup'
import { words } from '@althar/words'

import { LAST_WITHOUT_PROJECT_SETTINGS } from '../../../workspaces/workspaces'
import { canCall, workspaceLacksCall } from '../../data/client'
import { useServices } from '../../data/Services'
import { type Behind, behindText, WorkspaceBehind } from './WorkspaceBehind'
import s from './Workspaces.module.css'
import { device } from '../../shared/words/device'
import { useWorkspaceName } from './useWorkspaces'

/*
 * A part of a screen as the window's workspace lets this window have it. A workspace
 * says which calls a window on another computer may make (`GetConnectionInfo`'s
 * `calls`), and the window shows no more than that: where the workspace won't show a
 * part, a calm line on what is there and still works there; where it shows it
 * but won't take a change from here, the part as it stands, unchangeable, under
 * one quiet line. Never an error, and never a placeholder waiting on a read
 * that won't come. Where it is because the workspace is of an older release, which
 * doesn't have the call or doesn't let a window on another computer make it yet
 * (`workspaceLacksCall`), its update in the line's place, run from here where the
 * window can: the part shown as it stands under it, or nothing more where the
 * workspace doesn't show it. In this computer's own window every call is the
 * window's, and the part is just itself.
 */

export const holdsText = words.app.connections.workspaceHolds

/** Why a part isn't shown, before what still holds there: the same words wherever it is. */
export const farText = holdsText.far

/** What a part is, said where the workspace doesn't show it: what isn't shown, and what still holds there. */
/** Where what a workspace holds is, as a page says it: This Mac in this computer's own window, else the workspace's name. */
export const useHomePlace = (): string => {
  const { remote, name } = useWorkspaceName()
  return remote ? name : device.This
}

export interface Unshown {
  readonly icon: IconName
  readonly title: (workspace: string) => string
  readonly line: string
}

/** Keys that move between controls: the rest, a held part keeps from the controls in it. */
const PASSING = new Set(['Tab', 'Escape'])
const stop = (event: SyntheticEvent) => {
  event.preventDefault()
  event.stopPropagation()
}

/**
 * A part shown as it stands, with nothing in it to change: its native controls disabled, and every press and key that
 * would reach one of its own (a slider drawn from a div, a row dragged into place) kept from it before it arrives.
 */
export function Held({ children }: { children: ReactNode }) {
  return (
    <fieldset
      disabled
      className={s.held}
      onPointerDownCapture={stop}
      onClickCapture={stop}
      onKeyDownCapture={(event: KeyboardEvent) => {
        if (!PASSING.has(event.key)) stop(event)
      }}
    >
      {children}
    </fieldset>
  )
}

export function WorkspaceHolds({
  reads = [],
  changes = [],
  unshown,
  since = LAST_WITHOUT_PROJECT_SETTINGS,
  behind = behindText.shown,
  children,
}: {
  /** The calls the part reads what it shows with: without any of them, it isn't shown. */
  reads?: ReadonlyArray<string>
  /** The calls its changes make: without any of them, it is shown as it stands. */
  changes?: ReadonlyArray<string>
  unshown: Unshown
  /** The newest host release without the part's calls: a workspace on it, or older, is offered its update once one is past it. */
  since?: string
  /** What its update brings, where an older workspace doesn't show the part. */
  behind?: Behind
  children: ReactNode
}) {
  const { client } = useServices()
  const { remote, name } = useWorkspaceName()
  if (!remote) return <>{children}</>
  const older = (tags: ReadonlyArray<string>) => tags.some((tag) => workspaceLacksCall(client, tag))
  if (reads.some((tag) => !canCall(client, tag)))
    return older(reads) ? (
      <WorkspaceBehind line={behind} since={since} />
    ) : (
      <EmptyState variant="flush" icon={unshown.icon} title={unshown.title(name)} line={unshown.line} />
    )
  if (changes.every((tag) => canCall(client, tag))) return <>{children}</>
  return (
    <div className={s.holds}>
      {older(changes) ? (
        <WorkspaceBehind line={behindText.settings} since={since} />
      ) : (
        <p className={s.holdsLine}>
          <Icon name="lock" size={13} className={s.holdsIcon} />
          {holdsText.cantChange(name)}
        </p>
      )}
      <Held>{children}</Held>
    </div>
  )
}
