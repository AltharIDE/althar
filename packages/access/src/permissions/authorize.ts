import type { AccessList, Person, Project, Team } from '../accessList/list'
import { handleOf, hold, index } from '../rules/handles'
import { call } from '../rules/rules'
import type { Permission } from './catalog'
import type { ProjectAccess } from './roles'

/**
 * One check, everywhere: may this principal do this, here? The cloud asks it of organization actions and every home
 * asks it of project ones, from the same access list and the same code (core/src/authorize.rs), so both answer alike.
 *
 * Access only adds up: a person's grants, their teams' grants, their team's default and the organization's base access
 * combine, and the highest wins. There are no deny rules. Membership counts upward (someone in FX Manager also counts
 * as in Markets, which it sits in); administration reaches downward (an admin of Markets runs FX Manager's projects).
 */

/** A list made ready to answer from. Where a list names an id twice, the later one counts. */
export interface Index {
  readonly list: AccessList
  /** Milliseconds since the epoch. */
  readonly expiresAt: number
  readonly people: ReadonlyMap<string, Person>
  readonly teams: ReadonlyMap<string, Team>
  readonly projects: ReadonlyMap<string, Project>
  /** Each team with the teams above it, itself first. */
  readonly ancestry: ReadonlyMap<string, ReadonlyArray<string>>
}

/** Throws, saying where, if the list isn't one. */
export const indexList = (list: AccessList): Index => {
  const { handle, index: made } = index(list)
  const indexed: Index = {
    list: made.list,
    expiresAt: made.expiresAt,
    people: new Map(made.list.people.map((person) => [person.id, person])),
    teams: new Map(made.list.teams.map((team) => [team.id, team])),
    projects: new Map(made.list.projects.map((project) => [project.id, project])),
    ancestry: new Map(made.ancestry),
  }
  hold(indexed, handle)
  return indexed
}

export type Actor = { readonly kind: 'person'; readonly id: string } | { readonly kind: 'service_account'; readonly id: string }

export interface Request {
  readonly actor: Actor
  readonly permission: Permission
  /** For a project permission. */
  readonly project?: string
  /** For a team permission. */
  readonly team?: string
  /** For a permission that comes as `own` or `any`: who owns the task it acts on. */
  readonly taskOwner?: string
  /** For a permission that changes repositories: every repository the action changes. An empty list changes none. */
  readonly repositories?: ReadonlyArray<string>
  /** Milliseconds since the epoch, from the caller's clock. */
  readonly now: number
}

export type Refusal =
  /** The list is past its expiry: the home waits for a new one. */
  | 'list_expired'
  /** Not on this home's list. */
  | 'unknown_actor'
  /** No such project, or none the actor can see: the caller answers "not found", never "forbidden". */
  | 'not_found'
  | 'unknown_team'
  /** A service account asked for a permission only a person's word gives. */
  | 'needs_person'
  | 'not_permitted'
  /** An `own` permission, on someone else's task. */
  | 'others_task'
  /** A grant limited to some repositories, and the action changes another or doesn't say which. */
  | 'repository_not_writable'
  /** The request named no project for a project permission, or no team for a team one. */
  | 'no_scope'

export type Decision = { readonly allowed: true } | { readonly allowed: false; readonly reason: Refusal }

export const authorize = (index: Index, request: Request): Decision => call<Decision>('authorize', { handle: handleOf(index), request })

/** Every team the person counts as in: those they belong to and every team above those. */
export const teamsOf = (index: Index, person: Person): ReadonlySet<string> =>
  new Set(call<ReadonlyArray<string>>('teamsOf', { handle: handleOf(index), person }))

/** What someone may do on one project, and which of its repositories their work may change and read. */
export interface Reach {
  readonly access: ProjectAccess | undefined
  readonly writes: 'all' | ReadonlySet<string>
  readonly reads: 'all' | ReadonlySet<string>
}

type Repositories = 'all' | ReadonlyArray<string>

const repositories = (wire: Repositories): 'all' | ReadonlySet<string> => (wire === 'all' ? 'all' : new Set(wire))

export const reachOf = (index: Index, actor: Actor, project: Project, now: number): Reach => {
  const reach = call<{ access?: ProjectAccess; writes: Repositories; reads: Repositories }>('reach', {
    handle: handleOf(index),
    actor,
    project,
    now,
  })
  return { access: reach.access, writes: repositories(reach.writes), reads: repositories(reach.reads) }
}

/** The projects someone can see at all: what a member's change feed carries. */
export const visibleProjects = (index: Index, actor: Actor, now: number): ReadonlySet<string> =>
  new Set(call<ReadonlyArray<string>>('visible', { handle: handleOf(index), actor, now }))

/** Whether a person takes a seat: an owner, admin or member, or a guest who can change something somewhere. */
export const holdsSeat = (index: Index, person: string, now: number): boolean =>
  call<boolean>('holdsSeat', { handle: handleOf(index), person, now })
