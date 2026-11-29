import { lstatSync, mkdirSync, readdirSync, realpathSync, statSync, symlinkSync } from 'node:fs'
import { homedir } from 'node:os'
import { isAbsolute, join, relative, sep } from 'node:path'

import { Ids, newId } from '@althar/domain'
import { signInHost } from '@althar/contracts'
import type { Ledger, RevisionConflict, RowNotFound } from '@althar/persistence-sqlite'
import { adapterNode, type AgentDefinition, agentVersion, majorOf, removeFully, signOut } from '@althar/provider-adapters'
import { Context, type Crypto, Effect, Layer, Schema } from 'effect'
import { SqlClient, type SqlError } from 'effect/sql'

import { Agents, RuntimeConfig } from './Config'
import { Copilot } from './Copilot'
import { NotFound, UnknownAgent } from './errors'
import { Instance } from './Instance'
import { change, fact, timestamp } from './records'
import { warnedKey } from './signInEnding'
import { makeKeyedLock } from './keyedLock'

/*
 * Several accounts per agent (ADR-012, docs/architecture/03): each one sign-in
 * of an agent, kept by the agent in a folder of its own, its home. The
 * agent's usual folder is its first account, made the first time the agent
 * is asked for. Althar points the agent at a home through its environment
 * and never opens what the agent keeps there: a home it makes gets the
 * person's settings linked in and the agent's own sign-in opened in it, and
 * one another tool made is adopted as it is.
 */

/** One sign-in of an agent on this device. */
export interface Account {
  readonly id: string
  readonly agentId: string
  readonly name: string
  /** Its folder; null for the agent's usual one, its first account. */
  readonly home: string | null
  readonly position: number
  /** What made its home, when Althar didn't. */
  readonly adoptedFrom: string | null
  /** Copilot CLI's selected authentication host, kept independently of shell environment variables. */
  readonly signInHost?: string
}

/** A folder a known switcher keeps an account in, not yet an account here. */
export interface Found {
  readonly path: string
  /** What it is called there, as a name for the account. */
  readonly name: string
  readonly tool: string
}

/** What the usual folder's account is called until the person names it. */
export const USUAL = 'main'

/** The agent didn't sign an account out, so it and its folder stay: the line that signs it out by hand. */
export class SignOutFailed extends Schema.TaggedError<SignOutFailed>()('SignOutFailed', {
  line: Schema.String,
  /** Only signing out, not removing: the account stays either way, so there is nothing to remove anyway. */
  staying: Schema.optional(Schema.Boolean),
}) {}

export class AccountRefused extends Schema.TaggedError<AccountRefused>()('AccountRefused', {
  reason: Schema.Literals(['no_room', 'not_a_folder', 'usual', 'taken', 'no_name', 'one', 'no_terminal', 'host', 'no_sign_out']),
}) {}

/**
 * Where switchers people use keep each account in a folder of its own, by
 * agent: read by name only. Swapping switchers keep no such folders, and
 * rotating ones work inside a single home (docs/architecture/03).
 */
const switchers = (
  agentId: string,
  env: Readonly<Record<string, string | undefined>>,
  home: string,
): ReadonlyArray<{ readonly tool: string; readonly within: string; readonly prefix?: string }> => {
  switch (agentId) {
    case 'claude-code':
      // ccam and the like: ~/.claude-work beside ~/.claude.
      return [{ tool: '~/.claude-*', within: home, prefix: '.claude-' }]
    case 'codex':
      return [
        // codex-profiles: ~/.codex-work beside ~/.codex; its app keeps new ones in Application Support.
        { tool: 'codex-profiles', within: home, prefix: '.codex-' },
        { tool: 'codex-profiles', within: join(home, 'Library', 'Application Support', 'Codex Profiles', 'accounts') },
        {
          tool: 'codex-account-switcher',
          within: join(env.CODEX_ACCOUNTS_HOME ?? join(home, '.local', 'share', 'codex-accounts'), 'accounts'),
        },
      ]
    default:
      return []
  }
}

/** Folders named like an account's that aren't one. */
const NOT_HOMES = new Set(['.claude-code-router'])

/** A word quoted for a POSIX shell. */
const quoted = (word: string) => `'${word.replaceAll("'", `'\\''`)}'`

const hostKey = (accountId: string) => `copilot.cli.host:${accountId}`
const withHost = ({ host, ...account }: Account & { readonly host: string | null }): Account => {
  const selected = account.agentId === 'copilot' ? (host ?? (process.env.COPILOT_GH_HOST || process.env.GH_HOST || undefined)) : undefined
  return selected === undefined ? account : { ...account, signInHost: selected }
}

type Store = SqlClient.SqlClient | Ledger | Crypto.Crypto | Instance | Agents | RuntimeConfig | Copilot
type Failure = SqlError.SqlError | Schema.SchemaError | RowNotFound | RevisionConflict

export class Accounts extends Context.Service<
  Accounts,
  {
    /** An agent's accounts on this device, in the person's order, its usual one made if it has none. */
    of(agentId: string): Effect.Effect<ReadonlyArray<Account>, SqlError.SqlError>
    get(accountId: string): Effect.Effect<Account, NotFound | SqlError.SqlError>
    /** What points the agent at the account's home: nothing for its usual folder. */
    env(account: Account): Readonly<Record<string, string>>
    /** Readies a home Althar made for a session: what came to the usual folder since is linked in too. */
    prepare(account: Account): Effect.Effect<void>
    /** Adds an account: in the folder given, as another tool made it, or in a home Althar makes. */
    add(input: {
      readonly agentId: string
      readonly name: string
      readonly folder?: string
    }): Effect.Effect<Account, AccountRefused | UnknownAgent | SqlError.SqlError | Schema.SchemaError>
    rename(accountId: string, name: string): Effect.Effect<void, AccountRefused | NotFound | Failure>
    /**
     * Stops using an account. One in a folder Althar made is signed out
     * with the agent's own tool and its folder deleted; one another tool made
     * stays as it is, signed in, that tool's.
     */
    remove(
      accountId: string,
      options?: { readonly anyway?: boolean },
    ): Effect.Effect<void, AccountRefused | SignOutFailed | NotFound | Failure>
    /**
     * Signs an account out with its agent's own tool, in its home, and keeps it, to sign in again, as the same sign-in or
     * another: the usual folder's account too, which signs the agent's own command out with it, as that is where it reads
     * its sign-in. Where the agent has no tool that signs out, it is refused; where it didn't sign out, the line that does.
     */
    signOut(accountId: string): Effect.Effect<void, AccountRefused | SignOutFailed | NotFound | SqlError.SqlError>
    /** Puts an agent's accounts in the order given; any left out keep theirs, after. */
    order(agentId: string, accountIds: ReadonlyArray<string>): Effect.Effect<void, Failure>
    /** Folders known switchers keep the agent's accounts in that aren't accounts here yet. */
    found(agentId: string): Effect.Effect<ReadonlyArray<Found>, SqlError.SqlError>
    /** The line that signs the account in with the agent's own tool, in its home. */
    login(accountId: string, host?: string): Effect.Effect<string, AccountRefused | NotFound | UnknownAgent | SqlError.SqlError>
  }
>()('@althar/runtime/Accounts') {
  static readonly layer: Layer.Layer<Accounts, never, Store> = Layer.effect(
    Accounts,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const instance = yield* Instance
      const agents = yield* Agents
      const config = yield* RuntimeConfig
      const copilot = yield* Copilot
      const provide = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)

      const definitionOf = (agentId: string): AgentDefinition | undefined =>
        agents.list.find((entry) => entry.definition.id === agentId)?.definition
      /** Where the agent keeps its usual sign-in on this Mac. */
      const usualOf = (definition: AgentDefinition) => definition.home.usual(process.env, homedir())
      const real = (path: string) => {
        try {
          return realpathSync(path)
        } catch {
          return path
        }
      }

      const rows = (agentId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const accounts = yield* sql<Account & { host: string | null }>`
            SELECT a.id, a.agent_id, a.name, a.home, a.position, a.adopted_from, h.value AS host
            FROM agent_accounts a LEFT JOIN settings h ON h.key = 'copilot.cli.host:' || a.id
            WHERE a.device_id = ${instance.deviceId} AND a.agent_id = ${agentId} AND a.removed_at IS NULL
            ORDER BY a.position, a.created_at`
          return accounts.map(withHost)
        })

      const record = (account: Account, type: string, revision: number, payload: unknown) =>
        fact({ aggregateType: 'agent_account', aggregateId: account.id, revision, type, payload, actorId: instance.personId })

      const insert = (input: Omit<Account, 'id' | 'position'>) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const id = yield* newId(Ids.agentAccount)
          const [last] = yield* sql<{ position: number | null }>`
            SELECT max(position) AS position FROM agent_accounts
            WHERE device_id = ${instance.deviceId} AND agent_id = ${input.agentId} AND removed_at IS NULL`
          const account: Account = { ...input, id, position: last?.position === null || last === undefined ? 0 : last.position + 1 }
          yield* sql`INSERT INTO agent_accounts ${sql.insert({
            id,
            agentId: account.agentId,
            deviceId: instance.deviceId,
            name: account.name,
            home: account.home,
            position: account.position,
            adoptedFrom: account.adoptedFrom,
            createdAt: yield* timestamp,
          })}`
          return account
        })

      // An agent's accounts read, and its usual one made where it has none yet, one at a time per agent: two first reads at
      // once (the plan usage reader's and a session's, as the runtime starts) would each make it, and the second fail.
      const firsts = makeKeyedLock()
      const of = (agentId: string) => firsts.withLock(agentId, ofNow(agentId))
      const ofNow = (agentId: string) =>
        Effect.gen(function* () {
          const known = yield* rows(agentId)
          const definition = definitionOf(agentId)
          if (definition?.native === 'copilot') {
            if (!known.some((account) => account.home === null)) return known
            // Native accounts have no external default sign-in. Keep existing IDs and names from the retired engine,
            // but make that account removable like every account Althar owns; never import the engine's credentials.
            const sql = yield* SqlClient.SqlClient
            return yield* sql
              .withTransaction(
                Effect.gen(function* () {
                  for (const account of known.filter((account) => account.home === null)) {
                    const home = config.accountsRoot === undefined ? usualOf(definition) : join(config.accountsRoot, `${agentId}-usual`)
                    const revision = yield* change('agent_accounts', account.id, { home })
                    yield* record(account, 'agent_account.native_owned', revision, { home })
                  }
                  return yield* rows(agentId)
                }),
              )
              .pipe(Effect.catchTags({ SchemaError: Effect.die, RowNotFound: Effect.die, RevisionConflict: Effect.die }))
          }
          if (known.some((account) => account.home === null)) return known
          const sql = yield* SqlClient.SqlClient
          // The agent's usual folder is its first account; who it was seen as before accounts were kept goes with it.
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const usual = yield* insert({ agentId, name: USUAL, home: null, adoptedFrom: null })
              yield* sql`UPDATE principals SET account_id = ${usual.id}
                WHERE agent_id = ${agentId} AND device_id = ${instance.deviceId} AND account_id IS NULL`
            }),
          )
          return yield* rows(agentId)
        })

      const get = (accountId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [account] = yield* sql<Account & { host: string | null }>`
            SELECT a.id, a.agent_id, a.name, a.home, a.position, a.adopted_from, h.value AS host
            FROM agent_accounts a LEFT JOIN settings h ON h.key = 'copilot.cli.host:' || a.id
            WHERE a.id = ${accountId} AND a.device_id = ${instance.deviceId} AND a.removed_at IS NULL`
          return account === undefined ? yield* new NotFound({ kind: 'account', id: accountId }) : withHost(account)
        })

      /** The folder of an account Althar made, where it is still under the runtime's own: never one another tool made. */
      const madeHere = (account: Account): string | undefined => {
        const root = config.accountsRoot
        if (account.home === null || account.adoptedFrom !== null || root === undefined) return undefined
        // One folder right under the root, named by the account: never the root itself, nor anything above or deeper.
        const inside = relative(root, account.home)
        return inside === '' || isAbsolute(inside) || inside.startsWith('..') || inside.includes(sep) ? undefined : account.home
      }

      /**
       * Signs the account out with its agent's own tool, in its home, then
       * deletes the folder. Where the agent didn't sign it out, the folder
       * stays, so no sign-in is left with nothing pointing at it: Claude
       * Code's Keychain item is named after the folder's path. Deleting it is
       * the work, which the record says was done, so a folder that stays, after
       * a moment's tries where the sign-out tool still holds it, fails it.
       */
      const forget = (account: Account, folder: string) =>
        Effect.gen(function* () {
          const definition = definitionOf(account.agentId)
          const logout = definition?.signIn.logout
          if (definition !== undefined && logout !== undefined && !(yield* signOut(definition, adapterNode(), env(account))))
            return yield* new SignOutFailed({
              line: `${definition.home.variable}=${quoted(folder)} ${logout.line}`,
            })
          yield* deleted(folder)
        })

      /** Deletes an account's folder, or dies saying it couldn't, as removing the account can't be said to have happened. */
      const deleted = (folder: string) => Effect.orDie(removeFully(folder))

      const env = (account: Account): Readonly<Record<string, string>> => {
        const definition = definitionOf(account.agentId)
        if (definition === undefined) return {}
        if (definition.native === 'copilot') return { ALTHAR_COPILOT_ACCOUNT: account.id }
        const host = account.agentId === 'copilot' && account.signInHost !== undefined ? signInHost(account.signInHost) : null
        const hostEnv = host === null ? {} : { GH_HOST: host, COPILOT_GH_HOST: host }
        if (account.home === null && definition.home.managed === true) {
          const home =
            config.accountsRoot === undefined
              ? definition.home.usual(process.env, homedir())
              : join(config.accountsRoot, `${account.agentId}-usual`)
          return { ...hostEnv, [definition.home.variable]: home }
        }
        // The host Claude CLI cannot see the Flatpak's fresh home. Keep its
        // usual account in Althar's persistent profile and point both the
        // host CLI and bundled ACP at that same config directory.
        if (
          account.home === null &&
          account.agentId === 'claude-code' &&
          config.onDevice !== undefined &&
          config.accountsRoot !== undefined
        )
          return { [definition.home.variable]: join(config.accountsRoot, 'claude-usual') }
        return account.home === null ? hostEnv : { ...hostEnv, [definition.home.variable]: account.home }
      }

      const found = (agentId: string) =>
        Effect.gen(function* () {
          const definition = definitionOf(agentId)
          if (definition === undefined) return []
          const taken = new Set([
            real(usualOf(definition)),
            ...(yield* of(agentId)).flatMap((account) => (account.home === null ? [] : [real(account.home)])),
          ])
          const seen: Array<Found> = []
          for (const place of switchers(agentId, process.env, homedir())) {
            for (const entry of listing(place.within)) {
              if (!entry.isDirectory() && !entry.isSymbolicLink()) continue
              if (place.prefix !== undefined && (!entry.name.startsWith(place.prefix) || NOT_HOMES.has(entry.name))) continue
              const path = join(place.within, entry.name)
              if (taken.has(real(path)) || !isFolder(path)) continue
              taken.add(real(path))
              seen.push({ path, name: place.prefix === undefined ? entry.name : entry.name.slice(place.prefix.length), tool: place.tool })
            }
          }
          return seen
        })

      const named = (name: string) =>
        Effect.succeed(name.trim()).pipe(
          Effect.filterOrFail(
            (trimmed) => trimmed !== '',
            () => new AccountRefused({ reason: 'no_name' }),
          ),
        )

      const add = (input: { readonly agentId: string; readonly name: string; readonly folder?: string }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const definition = definitionOf(input.agentId)
          if (definition === undefined) return yield* new UnknownAgent({ agentId: input.agentId })
          // Its sign-in isn't kept in a folder, so a second account would sign the first out (the registry's `home.accounts`).
          if (definition.home.accounts === 'one') return yield* new AccountRefused({ reason: 'one' })
          const name = yield* named(input.name)
          const accounts = yield* of(input.agentId)
          const folder = input.folder
          if (folder !== undefined) {
            if (!isFolder(folder)) return yield* new AccountRefused({ reason: 'not_a_folder' })
            if (real(folder) === real(usualOf(definition))) return yield* new AccountRefused({ reason: 'usual' })
            if (accounts.some((account) => account.home !== null && real(account.home) === real(folder)))
              return yield* new AccountRefused({ reason: 'taken' })
            const known = (yield* found(input.agentId)).find((place) => real(place.path) === real(folder))
            const tool = known === undefined ? 'a folder you chose' : known.tool
            return yield* sql.withTransaction(
              Effect.gen(function* () {
                const account = yield* insert({ agentId: input.agentId, name, home: folder, adoptedFrom: tool })
                yield* record(account, 'agent_account.adopted', 1, { agentId: account.agentId, name, home: folder, tool })
                return account
              }),
            )
          }
          if (config.accountsRoot === undefined) return yield* new AccountRefused({ reason: 'no_room' })
          const id = yield* newId(Ids.agentAccount)
          // Named by the account, so it never moves: Claude Code ties its sign-in to the folder's path.
          const home = join(config.accountsRoot, id)
          yield* Effect.sync(() => mkdirSync(home, { recursive: true, mode: 0o700 }))
          link(definition, home)
          return yield* sql.withTransaction(
            Effect.gen(function* () {
              const account = yield* insert({ agentId: input.agentId, name, home, adoptedFrom: null })
              yield* record(account, 'agent_account.added', 1, { agentId: account.agentId, name, home })
              return account
            }),
          )
        })

      return Accounts.of({
        of: (agentId) => provide(of(agentId)),
        get: (accountId) => provide(get(accountId)),
        env,
        prepare: (account) =>
          Effect.sync(() => {
            const definition = definitionOf(account.agentId)
            const made = madeHere(account)
            if (definition?.home.managed === true && account.home === null) {
              const home = env(account)[definition.home.variable]
              if (home !== undefined) mkdirSync(home, { recursive: true, mode: 0o700 })
            }
            if (definition !== undefined && made !== undefined) link(definition, made)
            else if (
              definition !== undefined &&
              account.home === null &&
              account.agentId === 'claude-code' &&
              config.onDevice !== undefined &&
              config.accountsRoot !== undefined
            ) {
              const home = join(config.accountsRoot, 'claude-usual')
              mkdirSync(home, { recursive: true, mode: 0o700 })
              link(definition, home)
            }
          }),
        add: (input) => provide(add(input)),
        rename: (accountId, name) =>
          provide(
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              const account = yield* get(accountId)
              const trimmed = yield* named(name)
              if (trimmed === account.name) return
              yield* sql.withTransaction(
                Effect.gen(function* () {
                  const revision = yield* change('agent_accounts', account.id, { name: trimmed })
                  yield* record(account, 'agent_account.renamed', revision, { name: trimmed })
                }),
              )
            }),
          ),
        remove: (accountId, options = {}) =>
          provide(
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              let account = yield* get(accountId)
              if (account.home === null && definitionOf(account.agentId)?.native === 'copilot') {
                yield* of(account.agentId)
                account = yield* get(accountId)
              }
              if (account.home === null) return yield* new AccountRefused({ reason: 'usual' })
              if (definitionOf(account.agentId)?.native === 'copilot')
                yield* copilot
                  .forget(account.id)
                  .pipe(Effect.mapError(() => new SignOutFailed({ line: 'Remove this account again in Althar.' })))
              // A folder Althar made is signed out with the agent's own tool, then goes; one another tool made stays its.
              const made = madeHere(account)
              // Anyway, as when the agent's tool is gone: the folder goes even where its sign-out didn't happen.
              if (made !== undefined)
                yield* forget(account, made).pipe(
                  Effect.catchTag('SignOutFailed', (failed) => (options.anyway === true ? deleted(made) : Effect.fail(failed))),
                )
              yield* sql.withTransaction(
                Effect.gen(function* () {
                  const revision = yield* change('agent_accounts', account.id, { removedAt: yield* timestamp })
                  yield* record(account, 'agent_account.removed', revision, { signedOutAndDeleted: made !== undefined })
                  // What was kept of its sign-in's warning goes with it (DEV-196).
                  yield* sql`DELETE FROM settings WHERE key = ${warnedKey(account.id)}`
                  yield* sql`DELETE FROM settings WHERE key = ${hostKey(account.id)}`
                }),
              )
            }),
          ),
        signOut: (accountId) =>
          provide(
            Effect.gen(function* () {
              const account = yield* get(accountId)
              const definition = definitionOf(account.agentId)
              const logout = definition?.native === undefined ? definition?.signIn.logout : undefined
              if (definition === undefined || logout === undefined) return yield* new AccountRefused({ reason: 'no_sign_out' })
              const home = env(account)
              if (yield* signOut(definition, adapterNode(), home)) return
              const folder = home[definition.home.variable]
              return yield* new SignOutFailed({
                line: folder === undefined ? logout.line : `${definition.home.variable}=${quoted(folder)} ${logout.line}`,
                staying: true,
              })
            }),
          ),
        order: (agentId, accountIds) =>
          provide(
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              const accounts = yield* of(agentId)
              const ordered = [
                ...accountIds.flatMap((id) => accounts.filter((account) => account.id === id)),
                ...accounts.filter((account) => !accountIds.includes(account.id)),
              ]
              yield* sql.withTransaction(
                Effect.forEach(ordered, (account, position) =>
                  account.position === position
                    ? Effect.void
                    : Effect.gen(function* () {
                        const revision = yield* change('agent_accounts', account.id, { position })
                        yield* record(account, 'agent_account.moved', revision, { position })
                      }),
                ),
              )
            }),
          ),
        found: (agentId) => provide(found(agentId)),
        login: (accountId, inputHost) =>
          provide(
            Effect.gen(function* () {
              const account = yield* get(accountId)
              const definition = definitionOf(account.agentId)
              if (definition === undefined) return yield* new UnknownAgent({ agentId: account.agentId })
              // One that signs in only inside Althar (Antigravity, over ACP) has nothing to run in a terminal.
              if (definition.signIn.login === '') return yield* new AccountRefused({ reason: 'no_terminal' })
              if (inputHost !== undefined && account.agentId !== 'copilot') return yield* new AccountRefused({ reason: 'host' })
              const selected = inputHost ?? account.signInHost
              const host = account.agentId === 'copilot' && selected !== undefined ? signInHost(selected) : undefined
              if (host === null) return yield* new AccountRefused({ reason: 'host' })
              if (host !== undefined) {
                const sql = yield* SqlClient.SqlClient
                yield* sql`INSERT INTO settings (key, value, updated_at) VALUES (${hostKey(account.id)}, ${host}, ${yield* timestamp})
                  ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at`
              }
              // The home a session gets (`env`), not the folder: the usual
              // Claude account in a Flatpak signs in where its sessions read.
              const home = env(account)[definition.home.variable]
              // An older version installed runs its own line, where it differs: OpenCode 1.x's has no `--standalone`.
              const before = definition.signIn.loginBefore
              const version = before === undefined ? null : yield* agentVersion(definition, adapterNode())
              const major = version === null ? null : majorOf(version)
              const base = before !== undefined && major !== null && major < before.major ? before.line : definition.signIn.login
              const line = host === undefined ? base : `${base} --host ${quoted(`https://${host}`)}`
              return home === undefined ? line : `${definition.home.variable}=${quoted(home)} ${line}`
            }),
          ),
      })
    }),
  )
}

/**
 * Links into a home Althar made what of the agent's usual folder isn't
 * the account's own (the registry's `shared`), where the home hasn't it
 * yet: the person's settings, or other tools' data. Never a sign-in.
 */
const link = (definition: AgentDefinition, home: string) => {
  if (definition.native !== undefined) return
  const usual = definition.home.usual(process.env, homedir())
  const names = listing(usual).map((entry) => entry.name)
  for (const name of definition.home.shared(names)) {
    try {
      symlinkSync(join(usual, name), join(home, name))
    } catch {
      // There already, as the home's own or linked before.
      // A `skills` folder of the home's own, as Claude Code makes for what it syncs, would keep the person's out: they go in it, one by one. OpenCode's shared folders are other tools' data.
      if (name === 'skills' && definition.id !== 'opencode' && isOwnFolder(join(home, name)))
        for (const skill of listing(join(usual, name)))
          try {
            symlinkSync(join(usual, name, skill.name), join(home, name, skill.name))
          } catch {
            // There already.
          }
    }
  }
}

/** A folder's entries, by name and kind; none where it can't be read. */
const listing = (path: string) => {
  try {
    return readdirSync(path, { withFileTypes: true })
  } catch {
    return []
  }
}

/** A folder itself, not a link to one. */
const isOwnFolder = (path: string) => {
  try {
    return lstatSync(path).isDirectory()
  } catch {
    return false
  }
}

const isFolder = (path: string) => {
  try {
    return statSync(path).isDirectory()
  } catch {
    return false
  }
}
