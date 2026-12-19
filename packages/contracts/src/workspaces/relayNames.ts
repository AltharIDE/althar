import { Schema } from 'effect'

/*
 * The names a workspace answers to at Althar's relay (apps/relay/PROTOCOL.md,
 * section 1). A phone connects to its region's address and puts the workspace's
 * own name only in TLS, so no lookup gives the workspace's id away. Kept apart
 * from the pass, which needs identities: identities and pairing codes carry
 * these names.
 */

/** Althar's own relay. A self-hosted relay has a domain of its own. */
export const RELAY_DOMAIN = 'althar-relay.net'

const LABEL = '[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?'
const DOMAIN = `${LABEL}(?:\\.${LABEL})+`
const REGION = '[a-z]{2,8}'

export const RelayRegion = Schema.String.check(Schema.isPattern(new RegExp(`^${REGION}$`)))
/** A relay's zone, lower-case, of two labels or more: `althar-relay.net`. Short enough that every name under it fits DNS. */
export const RelayDomain = Schema.String.check(Schema.isMaxLength(200), Schema.isPattern(new RegExp(`^${DOMAIN}$`)))
/** A workspace's name in one region: `h-<the workspace id's 32 hex digits>.<region>.<domain>`, lower-case. */
export const RelayHomeName = Schema.String.check(
  Schema.isMaxLength(253),
  Schema.isPattern(new RegExp(`^h-[0-9a-f]{32}\\.${REGION}\\.${DOMAIN}$`)),
)
/** A workspace's relay names, in the order its clients try them: one for each region its pass names. */
export const RelayNames = Schema.Array(RelayHomeName).check(Schema.isMinLength(1), Schema.isMaxLength(8))
export type RelayNames = typeof RelayNames.Type

/** Where a region's nodes are: the only relay name that is ever looked up. */
export const relayRegionHost = (region: string, domain: string) => `${region}.${domain}`
/** The name a workspace's link gives in TLS. */
export const relayLinkName = (region: string, domain: string) => `link.${region}.${domain}`
/** A workspace's name in a region, from its id (`home_<32 hex>`). */
export const relayHomeName = (workspaceId: string, region: string, domain: string) =>
  `h-${workspaceId.slice('home_'.length)}.${region}.${domain}`
/** A workspace's names, region by region, in the pass's order. */
export const relayNamesOf = (workspaceId: string, regions: ReadonlyArray<string>, domain: string): ReadonlyArray<string> =>
  regions.map((region) => relayHomeName(workspaceId, region, domain))
/** The same workspace's name for its workers in a region (PROTOCOL.md, section 1): `w-` where its API's is `h-`. */
export const relayWorkerName = (workspaceId: string, region: string, domain: string) =>
  `w-${workspaceId.slice('home_'.length)}.${region}.${domain}`
/** A workspace's names for its workers, from its API's, in the same order. */
export const relayWorkerNamesOf = (names: ReadonlyArray<string>): ReadonlyArray<string> =>
  names.filter((name) => name.startsWith('h-')).map((name) => `w-${name.slice('h-'.length)}`)
/** A workspace's worker names, read as a worker keeps them: `w-<32 hex>.<region>.<domain>`, lower-case. */
export const RelayWorkerName = Schema.String.check(
  Schema.isMaxLength(253),
  Schema.isPattern(new RegExp(`^w-[0-9a-f]{32}\\.${REGION}\\.${DOMAIN}$`)),
)

/** A name under the relay's zone: a workspace's door (`api`, its `h-` name; `workers`, its `w-` name), or a link's. */
export type RelayName =
  | { readonly kind: 'home'; readonly home: string; readonly region: string; readonly door: 'api' | 'workers' }
  | { readonly kind: 'link'; readonly region: string }

/** What a name under `domain` is, read as the relay reads a server name: any case, one trailing dot. Anything else is nothing. */
export const readRelayName = (given: string, domain: string): RelayName | undefined => {
  const name = given.toLowerCase().replace(/\.$/, '')
  const suffix = `.${domain.toLowerCase()}`
  if (name.length > 253 || !name.endsWith(suffix)) return undefined
  const labels = name.slice(0, -suffix.length).split('.')
  const [first, region] = labels
  if (labels.length !== 2 || first === undefined || region === undefined || !new RegExp(`^${REGION}$`).test(region)) return undefined
  if (first === 'link') return { kind: 'link', region }
  const found = /^([hw])-([0-9a-f]{32})$/.exec(first)
  const hex = found?.[2]
  if (found === null || hex === undefined) return undefined
  return { kind: 'home', home: `home_${hex}`, region, door: found[1] === 'w' ? 'workers' : 'api' }
}
