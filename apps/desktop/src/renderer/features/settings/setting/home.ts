import { canCall } from '../../../data/client'
import { useServices } from '../../../data/Services'
import { device } from '../../../shared/words/device'
import { useHomeName } from '../../homes/useHomes'

/*
 * Whose settings a section changes, in a window on another computer's home:
 * the home's (its agents, MCP servers, skills, code hosts, how its tasks go,
 * its pull requests, its computers), under its name; or this
 * computer's own (how Althar works on it, notifications, appearance, the
 * editor and the pages beside conversations), under This Mac. In this
 * computer's own window the home is this computer, and nothing is split.
 */

export interface SettingsHome {
  /** Another computer's home, rather than this computer's own. */
  readonly remote: boolean
  /** As the person knows it: runner-1; this Mac in this computer's own window. */
  readonly name: string
}

export const useSettingsHome = (): SettingsHome => {
  const { remote, name } = useHomeName()
  return { remote, name: remote ? name : device.this }
}

/** Whether the window's home takes a change from it: any, on this computer's own; on another's, what it says it takes. */
export const useHomeTakes = (tag: string): boolean => canCall(useServices().client, tag)
