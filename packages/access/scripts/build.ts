/**
 * Builds the rules (core/, in Rust) as WebAssembly and writes what the TypeScript reads of them: the module itself,
 * gzipped in src/rules/wasm.ts, and the names TypeScript types its calls by, the catalog and roles in
 * src/permissions/ and the wake limits in src/teamwork/. With --check it writes nothing and fails if any of them
 * differs from what the Rust builds now, as CI runs it (.github/workflows/access.yml).
 *
 * The module is built to be the same on every computer with the pinned toolchain: paths in it are rewritten to
 * `althar/…` and `crates/…`. Its digest, not its gzip, is what --check compares, since zlib's output may differ.
 */
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join, resolve } from 'node:path'
import { gunzipSync, gzipSync } from 'node:zlib'

import { webAssembly } from '../src/rules/rules'

const here = resolve(import.meta.dirname, '..')
const repository = resolve(here, '../..')
const check = process.argv.includes('--check')

const cargoHome = process.env.CARGO_HOME ?? join(homedir(), '.cargo')
const registry = join(cargoHome, 'registry/src')
const remaps = [
  `--remap-path-prefix=${repository}=althar`,
  ...readdirSync(registry, { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .map((entry) => `--remap-path-prefix=${join(registry, entry.name)}=crates`),
]
const built = spawnSync(
  'cargo',
  ['build', '--locked', '-p', 'althar-access', '--lib', '--target', 'wasm32-unknown-unknown', '--profile', 'wasm'],
  { cwd: repository, stdio: 'inherit', env: { ...process.env, RUSTFLAGS: remaps.join(' ') } },
)
if (built.status !== 0) process.exit(built.status ?? 1)
const wasm = readFileSync(join(repository, 'target/wasm32-unknown-unknown/wasm/althar_access.wasm'))
const digest = createHash('sha256').update(wasm).digest('hex')

// What the Rust says of the catalog, the roles and the limits, from the module just built.
const { exports } = new webAssembly.Instance(new webAssembly.Module(wasm), {})
const rules = exports as {
  memory: { buffer: ArrayBuffer }
  access_alloc: (len: number) => number
  access_call: (ptr: number, len: number) => number
  access_answer_ptr: () => number
  access_answer_len: () => number
}
const request = new TextEncoder().encode(JSON.stringify({ op: 'catalog' }))
const at = rules.access_alloc(request.length) >>> 0
new Uint8Array(rules.memory.buffer, at, request.length).set(request)
if (rules.access_call(at, request.length) !== 0) throw new Error('the catalog op failed')
const answer = new TextDecoder().decode(
  new Uint8Array(rules.memory.buffer, rules.access_answer_ptr() >>> 0, rules.access_answer_len() >>> 0),
)
const catalog = JSON.parse(answer) as {
  version: number
  permissions: ReadonlyArray<{ name: string; scope: string; about: string; qualified?: true; writes?: true; word?: true }>
  organizationRoles: ReadonlyArray<string>
  projectAccessLevels: ReadonlyArray<string>
  organizationPermissions: Record<string, ReadonlyArray<string>>
  seatRoles: ReadonlyArray<string>
  projectAdminRoles: ReadonlyArray<string>
  teamAdminPermissions: ReadonlyArray<string>
  projectPermissions: Record<string, ReadonlyArray<string>>
  anyTaskFrom: string
  defaultWakeLimits: Record<string, number>
}

const quote = (text: string): string => `'${text.replaceAll('\\', '\\\\').replaceAll("'", "\\'")}'`
const list = (names: ReadonlyArray<string>): string => `[${names.map(quote).join(', ')}]`
const generated = (source: string) => `// Generated from ${source} by \`bun run build:rules\`. Change the Rust, then run it.\n`

const catalogTs = `${generated('core/src/catalog.rs')}
/**
 * Every permission Althar checks, by name. Code checks permissions, never a role's name, so a custom role later is a
 * row, not a rewrite. A new feature adds its permission to the Rust in the same change, and the API's table of calls
 * names it.
 */

/** Where a permission is held: on the whole organization, on one team (and the teams inside it), or on one project. */
export type Scope = 'organization' | 'team' | 'project'

export interface PermissionInfo {
  readonly scope: Scope
  /** What it lets someone do, in a line. */
  readonly about: string
  /** Comes as \`own\` (tasks the person started or was handed) or \`any\`. */
  readonly qualified?: true
  /** Changes a repository, so a grant limited to some repositories narrows it. */
  readonly writes?: true
  /** The person's own word: a service account or an agent never holds it, whatever its role. */
  readonly word?: true
}

export const catalog = {
${catalog.permissions
  .map(({ name, scope, about, ...flags }) => {
    const parts = [`scope: ${quote(scope)}`, `about: ${quote(about)}`, ...Object.keys(flags).map((flag) => `${flag}: true`)]
    return `  ${quote(name)}: { ${parts.join(', ')} },`
  })
  .join('\n')}
} as const satisfies Record<string, PermissionInfo>

export type Permission = keyof typeof catalog

export const permissions = Object.keys(catalog) as ReadonlyArray<Permission>

export const isPermission = (name: string): name is Permission => Object.hasOwn(catalog, name)

export const permissionInfo = (permission: Permission): PermissionInfo => catalog[permission]

/** Bumped when a permission is removed or changes meaning; adding one doesn't need it. Access lists carry it. */
export const CATALOG_VERSION = ${catalog.version}
`

const set = (names: ReadonlyArray<string>, type: string) => `new Set<${type}>(${list(names)})`
const rolesTs = `${generated('core/src/roles.rs')}import type { Permission } from './catalog'

/**
 * The built-in roles: few, and fixed in code so they gain new permissions as features are added. People choose
 * between these; every check underneath is against a permission.
 */

export const organizationRoles = ${list(catalog.organizationRoles)} as const
export type OrganizationRole = (typeof organizationRoles)[number]

/** Access to one project, lowest first. */
export const projectAccessLevels = ${list(catalog.projectAccessLevels)} as const
export type ProjectAccess = (typeof projectAccessLevels)[number]

export const accessRank = (access: ProjectAccess): number => projectAccessLevels.indexOf(access)

export const higherAccess = (a: ProjectAccess | undefined, b: ProjectAccess | undefined): ProjectAccess | undefined =>
  a === undefined ? b : b === undefined ? a : accessRank(a) >= accessRank(b) ? a : b

/** What each organization role may do on the organization itself. A member's invite and project rights are the organization's settings. */
export const organizationPermissions: Record<OrganizationRole, ReadonlySet<Permission>> = {
${catalog.organizationRoles.map((role) => `  ${role}: ${set(catalog.organizationPermissions[role]!, 'Permission')},`).join('\n')}
}

/** Organization roles that hold a seat. Billing managers and auditors see no project content and are free. */
export const seatRoles: ReadonlySet<OrganizationRole> = ${set(catalog.seatRoles, 'OrganizationRole')}

/** Organization roles that are admin on every project that isn't private. */
export const projectAdminRoles: ReadonlySet<OrganizationRole> = ${set(catalog.projectAdminRoles, 'OrganizationRole')}

/** A team admin's rights over their team and the teams inside it. A team member may see the team. */
export const teamAdminPermissions: ReadonlySet<Permission> = ${set(catalog.teamAdminPermissions, 'Permission')}

/** What each level of project access may do. */
export const projectPermissions: Record<ProjectAccess, ReadonlySet<Permission>> = {
${catalog.projectAccessLevels.map((level) => `  ${level}: ${set(catalog.projectPermissions[level]!, 'Permission')},`).join('\n')}
}

/** For permissions that come as \`own\` or \`any\`: the lowest access that reaches anyone's tasks. */
export const anyTaskFrom: ProjectAccess = ${quote(catalog.anyTaskFrom)}
`

const limitsTs = `${generated('core/src/wakes.rs')}
/** The limits on agents waking teammates' agents, unless a caller gives its own. */
export const defaultWakeLimits = {
${Object.entries(catalog.defaultWakeLimits)
  .map(([name, value]) => `  ${name}: ${value},`)
  .join('\n')}
} as const
`

const gzipped = gzipSync(wasm, { level: 9 }).toString('base64')
const wasmTs = `${generated('core/')}
/** The rules as WebAssembly, gzipped. Its digest is that of the module, which --check rebuilds and compares. */
export const digest = '${digest}'

export const gzipped =
  '${gzipped}'
`

const files: ReadonlyArray<[path: string, text: string]> = [
  ['src/permissions/catalog.ts', catalogTs],
  ['src/permissions/roles.ts', rolesTs],
  ['src/teamwork/limits.ts', limitsTs],
]

if (!check) {
  for (const [path, text] of files) writeFileSync(join(here, path), text)
  writeFileSync(join(here, 'src/rules/wasm.ts'), wasmTs)
  // Formatted as the repository formats, so check and the formatter agree with what was written.
  const formatted = spawnSync('bunx', ['vp', 'fmt', ...files.map(([path]) => path), 'src/rules/wasm.ts'], { cwd: here, stdio: 'inherit' })
  process.exit(formatted.status ?? 1)
}

const stale: Array<string> = []
const committed = readFileSync(join(here, 'src/rules/wasm.ts'), 'utf8')
const committedDigest = /export const digest = '([0-9a-f]{64})'/.exec(committed)?.[1]
const committedModule = /'([A-Za-z0-9+/=]+)'\s*$/.exec(committed.trim())?.[1]
const unpacked =
  committedModule === undefined
    ? undefined
    : createHash('sha256')
        .update(gunzipSync(Buffer.from(committedModule, 'base64')))
        .digest('hex')
if (committedDigest !== digest || unpacked !== digest) stale.push('src/rules/wasm.ts')
for (const [path, text] of files) {
  const formatted = spawnSync('bunx', ['vp', 'fmt', `--stdin-filepath=${path}`], { cwd: here, input: text, encoding: 'utf8' })
  const want = formatted.status === 0 && formatted.stdout !== '' ? formatted.stdout : text
  if (readFileSync(join(here, path), 'utf8') !== want) stale.push(path)
}
if (stale.length > 0) {
  console.error(`The rules have changed since these were built: ${stale.join(', ')}. Run \`bun run build:rules\` in packages/access.`)
  process.exit(1)
}
process.stdout.write(`The rules' WebAssembly and what TypeScript reads of them match core/ (${digest.slice(0, 12)}).\n`)
