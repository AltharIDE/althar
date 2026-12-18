import { words } from '@althar/words'
import { useEffect, useState } from 'react'

import type { WorkspaceState, WorkspacesHost } from '../../../workspaces/workspaces'
import { useServices } from '../../data/Services'
import { device } from './device'

/*
 * The workspace the window is on, by its state and as the window's words name
 * it: what several features say of where things are, as a merge landed, a
 * connection is kept or agents work (features/homes keeps the rest of
 * what the window's workspaces share).
 */

/** A slower first read never replaces a newer event: shared by the window's workspace and the overview. */
export const useFollowed = <A>(
  read: (() => Promise<A>) | undefined,
  follow: ((listener: (value: A) => void) => () => void) | undefined,
) => {
  const [value, setValue] = useState<A | null>(null)
  useEffect(() => {
    if (read === undefined || follow === undefined) return
    let live = true
    let events = 0
    const off = follow((next) => {
      events++
      if (live) setValue(next)
    })
    const readAt = events
    void read()
      .then((next) => {
        if (live && events === readAt) setValue(next)
      })
      .catch(() => undefined)
    return () => {
      live = false
      off()
    }
  }, [read, follow])
  return value
}

export const useWorkspaceState = (workspaces: WorkspacesHost | undefined): WorkspaceState | null =>
  useFollowed(workspaces?.state, workspaces?.onState)

/**
 * The workspace the window is on, as its words name it: another computer's by its name (runner-1), this one's as this
 * computer is named, in a sentence (`name`, this Mac) and at its start (`title`, This Mac).
 */
export const useWorkspaceName = (): { readonly remote: boolean; readonly name: string; readonly title: string } => {
  const { client, host } = useServices()
  const state = useWorkspaceState(host.workspaces)
  const remote = client.connection !== undefined
  if (!remote) return { remote, name: device.this, title: device.This }
  const name =
    state !== null && state.current.kind !== 'local' ? state.current.workspace.name : words.app.shared.workspaceName.thisWorkspace
  return {
    remote,
    name,
    title: name === words.app.shared.workspaceName.thisWorkspace ? words.app.shared.workspaceName.thisWorkspaceTitle : name,
  }
}
