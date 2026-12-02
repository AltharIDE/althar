import type { Index } from '../permissions/authorize'
import { handleOf } from '../rules/handles'
import { call } from '../rules/rules'

/**
 * Which presets, skills and MCP servers reach one person's sessions on one project. Setup follows where the work is:
 * the organization, then each team from the top down to the one that owns the project, then the project. At each
 * level an item is for everyone or for one function, and is required, recommended or available. The person adds their
 * own and turns off what is only recommended. A team can also give its own people items that travel with them onto
 * other teams' projects, as recommendations only. The rules are the Rust's (core/src/setup.rs).
 */

export type SetupKind = 'preset' | 'skill' | 'mcp_server'

export type Standing = 'required' | 'recommended' | 'available'

export type Level =
  | { readonly kind: 'organization' }
  | { readonly kind: 'team'; readonly team: string }
  | { readonly kind: 'project'; readonly project: string }

export interface SetupItem {
  readonly kind: SetupKind
  /** What two levels' items are compared by: a skill's or server's name, a preset's name. */
  readonly name: string
  /** The content digest or version the level publishes. */
  readonly version: string
  readonly level: Level
  readonly standing: Standing
  /** Null: for everyone at the level. */
  readonly function: string | null
  /** "projects": on the projects the level holds. "people": with a team's members wherever they work, as a recommendation. */
  readonly reach: 'projects' | 'people'
}

/** The person's own: an item they added, or a choice about one a level gave. */
export interface Own {
  readonly added: ReadonlyArray<{ readonly kind: SetupKind; readonly name: string; readonly version: string }>
  /** By `kind:name`. On turns an available item on; off turns a recommended one off. Required ignores both. */
  readonly choices: ReadonlyMap<string, boolean>
}

export type Source = { readonly kind: 'level'; readonly level: Level; readonly standing: Standing } | { readonly kind: 'own' }

export interface Resolved {
  readonly kind: SetupKind
  readonly name: string
  readonly version: string
  readonly from: Source
}

export interface Unsettled {
  readonly kind: SetupKind
  readonly name: string
  /** Every version offered, with where it came from: the person picks, or a level's admins settle it. */
  readonly offers: ReadonlyArray<Resolved>
}

export interface Resolution {
  /** What the session gets, recorded with it. */
  readonly on: ReadonlyArray<Resolved>
  /** What the person could turn on, or turned off. */
  readonly off: ReadonlyArray<Resolved>
  readonly toSettle: ReadonlyArray<Unsettled>
}

/** How an item is named among the person's choices. */
export const keyOf = (item: { readonly kind: SetupKind; readonly name: string }): string => `${item.kind}:${item.name}`

/** Throws, saying where, for an item that isn't one. */
export const resolveSetup = (
  index: Index,
  input: { readonly person: string; readonly project: string; readonly items: ReadonlyArray<SetupItem>; readonly own: Own },
): Resolution =>
  call<Resolution>('resolveSetup', {
    handle: handleOf(index),
    person: input.person,
    project: input.project,
    items: input.items,
    own: { added: input.own.added, choices: [...input.own.choices] },
  })
