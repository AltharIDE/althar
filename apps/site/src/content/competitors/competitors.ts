import { CODING_AGENTS } from './agents'
import { CLOUD_PLATFORMS } from './cloud'
import { EDITORS } from './editors'
import { WORKFLOW_ENGINES } from './engines'
import { type Competitor, Kind } from './model'
import { REMOTE_CONTROLS } from './remote'
import { REVIEWERS } from './review'
import { TERMINAL_MANAGERS } from './terminals'
import { WORKSPACES } from './workspaces'

/*
 * Every competitor, a file for each kind (model.ts says what each kind is).
 * Althar's own entry, which every page sets beside these, is althar.ts.
 */

export const BY_KIND: Record<Kind, readonly Competitor[]> = {
  [Kind.Workspace]: WORKSPACES,
  [Kind.TerminalManager]: TERMINAL_MANAGERS,
  [Kind.WorkflowEngine]: WORKFLOW_ENGINES,
  [Kind.CloudPlatform]: CLOUD_PLATFORMS,
  [Kind.Editor]: EDITORS,
  [Kind.Agent]: CODING_AGENTS,
  [Kind.Remote]: REMOTE_CONTROLS,
  [Kind.Review]: REVIEWERS,
}

export const COMPETITORS: readonly Competitor[] = Object.values(BY_KIND).flat()

const byId = new Map(COMPETITORS.map((one) => [one.id, one]))

/** The competitor with this id, or undefined where there is none. */
export const competitor = (id: string): Competitor | undefined => byId.get(id)

/** The products that are part of this one: the Codex app and Codex CLI of Codex. */
export const familyOf = (id: string): readonly Competitor[] => COMPETITORS.filter((one) => one.family === id)
