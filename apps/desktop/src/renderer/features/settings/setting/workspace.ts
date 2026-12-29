import { canCall } from '../../../data/client'
import { useServices } from '../../../data/Services'
import { device } from '../../../shared/words/device'
import { useWorkspaceName } from '../../workspaces/useWorkspaces'

/*
 * Whose settings a section changes, in a window on another computer's workspace:
 * the workspace's (its agents, MCP servers, skills, code hosts, how its tasks go,
 * its pull requests, its computers), under its name; or this
 * computer's own (how Althar works on it, notifications, appearance, the
 * editor and the pages beside conversations), under This Mac. In this
 * computer's own window the workspace is this computer, and nothing is split.
 */

export interface SettingsWorkspace {
  /** Another computer's workspace, rather than this computer's own. */
  readonly remote: boolean
  /** As the person knows it: runner-1; this Mac in this computer's own window. */
  readonly name: string
}

export const useSettingsWorkspace = (): SettingsWorkspace => {
  const { remote, name } = useWorkspaceName()
  return { remote, name: remote ? name : device.this }
}

/** Whether the window's workspace takes a change from it: any, on this computer's own; on another's, what it says it takes. */
export const useWorkspaceTakes = (tag: string): boolean => canCall(useServices().client, tag)
