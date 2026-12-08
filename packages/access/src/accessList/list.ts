import type { OrganizationRole, ProjectAccess } from '../permissions/roles'
import { call } from '../rules/rules'

/**
 * The access list Althar Cloud compiles for one home: who may act there, through which teams and grants, on which
 * projects. The cloud signs it (sign.ts); the home keeps the newest one it has verified and checks every call against
 * it, so members keep working while the cloud is out of reach, until the list expires. Althar Cloud's sync service
 * applies the same list to calls for projects in the cloud.
 *
 * Ids follow the identities every client already uses: a kind's prefix, an underscore and 32 lowercase hex digits. What
 * makes a list well formed is the Rust's (core/src/list.rs): these are its shapes as TypeScript reads them.
 */

export interface Team {
  readonly id: string
  readonly name: string
  /** The team it sits in; null for a team directly under the organization, which is the top team. */
  readonly parent: string | null
  /** What its own members, and the members of the teams inside it, get on the projects it owns. Null: none. */
  readonly defaultAccess: ProjectAccess | null
}

export interface WorkFunction {
  readonly id: string
  readonly name: string
  /** A team's own function, for its projects; null for one of the organization's. */
  readonly team: string | null
}

export interface TeamMembership {
  readonly team: string
  readonly admin: boolean
}

/** A passkey whose assertion the home accepts as the person's word for the irreversible list. */
export interface Passkey {
  readonly credentialId: string
  /** COSE public key, unpadded base64url. */
  readonly publicKey: string
}

export interface Person {
  readonly id: string
  readonly name: string
  /** Null for a guest: someone with access to particular projects only. */
  readonly role: OrganizationRole | null
  readonly teams: ReadonlyArray<TeamMembership>
  /** The person's functions in the organization. */
  readonly functions: ReadonlyArray<string>
  /** Per project, where the person's functions differ there ("on FX Manager I'm QA"). */
  readonly projectFunctions: ReadonlyArray<{ readonly project: string; readonly functions: ReadonlyArray<string> }>
  readonly passkeys: ReadonlyArray<Passkey>
}

export interface ServiceAccount {
  readonly id: string
  readonly name: string
}

export interface Project {
  readonly id: string
  /** The one team it belongs to; null for the organization itself. Its setup follows this team and those above it. */
  readonly team: string | null
  /** Only grants reach a private project: not base access, a team's default, or an organization admin's role. */
  readonly private: boolean
}

export type Principal =
  | { readonly kind: 'person'; readonly id: string }
  | { readonly kind: 'team'; readonly id: string }
  | { readonly kind: 'service_account'; readonly id: string }

export interface Grant {
  readonly id: string
  readonly principal: Principal
  readonly project: string
  readonly access: ProjectAccess
  /** Null: every repository. Otherwise the only repositories its work may change ("writing only to fx-design"). */
  readonly writes: ReadonlyArray<string> | null
  /** With `writes` set, whether it may still read the project's other repositories. */
  readonly readsOthers: boolean
  /** Null: until revoked. */
  readonly expiresAt: string | null
}

export interface AccessList {
  /** The permission catalog it was compiled for (permissions/catalog.ts). */
  readonly catalog: number
  readonly home: string
  readonly organization: string
  /** Rises with every change; a home never goes back to a lower one. */
  readonly revision: number
  readonly issuedAt: string
  /** A home that can't reach the cloud keeps serving until here, then refuses members until a new list comes. */
  readonly expiresAt: string
  /** What every member, but not a guest, gets on every project that isn't private. Null: none. */
  readonly baseAccess: ProjectAccess | null
  /** Whether members may invite people, and make projects in the teams they belong to. */
  readonly membersMayInvite: boolean
  readonly membersMayCreateProjects: boolean
  readonly teams: ReadonlyArray<Team>
  readonly functions: ReadonlyArray<WorkFunction>
  readonly people: ReadonlyArray<Person>
  readonly serviceAccounts: ReadonlyArray<ServiceAccount>
  readonly projects: ReadonlyArray<Project>
  readonly grants: ReadonlyArray<Grant>
}

/** A list as the rules read it, with any field they don't know left behind; throws, saying where, if it isn't one. */
export const decodeAccessList = (input: unknown): AccessList => call<AccessList>('decodeList', { list: input })
