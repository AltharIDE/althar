import type { ApiError, NewServer, PortLike } from '@althar/contracts'
import type { LocalApiEndpoint } from '@althar/transport-node'
import { Database, Ledger } from '@althar/persistence-sqlite'
import { Clock, Context, Effect, Layer, type Scope, Stream } from 'effect'
import type { SqlError } from 'effect/sql'

import { connection, services } from './api/api'
import { listenLocalApi, type LocalApiOptions } from './api/clients/apiSocket'
import { enrollOwner as enrollOwnerOn } from './api/clients/identities'
import { Connectivity } from './connections/connectivity'
import { CloudAccount, type CloudAnswer } from './connections/cloudAccount'
import { DevicePairings, type PhoneSwitch } from './api/clients/devicePairings'
import { type RelayControl, RelayReaches, type RelayStanding } from './api/clients/relayReach'
import { envelope } from './store/records/envelope'
import { type Failure, Failures } from './store/instance/failures'
import { Folders } from './workspace/projects/folders'
import {
  type AgentFact,
  atWork,
  type AtWork,
  type OwnSkill,
  ownServers,
  ownSkills,
  reportFacts,
  storeNames,
  storeSize,
} from './read/host/hostReads'
import { Instance } from './store/instance/instance'
import { WebCrypto } from './store/instance/config'
import { MachineLoad } from './read/usage/machineLoad'
import { listenNetworkApi, type NetworkApiOptions, type NetworkListener } from './api/clients/networkApi'
import { type OpenedProject, Projects } from './workspace/projects/projects'
import { type RelayOptions, type RelayRefused, type ServedRelay, serveRelay } from './api/clients/relayedDoor'
import type { RuntimeLayerOptions } from './runtime'
import { settledAmong, settling } from './workflow/tasks/settled'
import { ToolServer } from './agents/tools/toolServer'
import { UsageData } from './read/usage/usageData'

/*
 * The runtime as a host has it (ADR-003): the desktop's utility process, the
 * Linux workspace, the command line. A host starts it with its options, serves the
 * API over the ports and sockets its clients come in by, passes on what the
 * runtime tells it, and asks it the few things it reads for itself. It never
 * reaches a service inside: what a client does, it does through the API.
 */

/** What a host gives the runtime: where the store and the profile's folders are, and what only the host can do. */
export type HostOptions = RuntimeLayerOptions

export interface Host {
  /** This workspace, and the device it runs on. */
  readonly workspaceId: string
  readonly deviceId: string
  /** The port Althar's tools are served to agents on, which no canvas may reach (ADR-104). */
  readonly toolPort: number
  /**
   * The API over one client's port, until the port closes: a window's, or the
   * command line's own (`command_line`), with a window's powers and the
   * person's word, whose answers keep that they were given there; or the
   * app's main process's own (`internal`).
   */
  readonly serve: (port: PortLike, role: 'window' | 'command_line' | 'internal') => Effect.Effect<never>
  /** The private local API, on the profile's socket, for clients on this computer with the socket's restricted role. */
  readonly listenLocal: (profile: string, options?: LocalApiOptions) => Effect.Effect<LocalApiEndpoint, ApiError, Scope.Scope>
  /** The HTTPS listener paired devices reach the workspace on, until its scope closes. */
  readonly listenNetwork: (options: NetworkApiOptions) => Effect.Effect<NetworkListener, ApiError, Scope.Scope>
  /**
   * Phones in through Althar's relay, until its scope closes: the workspace's link to the relay and the door behind it, which
   * serves only what a paired phone may ask through it (apps/relay/PROTOCOL.md, section 9), to the same certificate and
   * key as `listenNetwork`.
   */
  readonly serveRelay: (options: RelayOptions) => Effect.Effect<ServedRelay, ApiError | RelayRefused, Scope.Scope>
  /** Lets a window turn the listener for phones on and off with `change`, which is on or off as the host starts. */
  readonly phones: (change: PhoneSwitch, on: boolean) => Effect.Effect<void>
  /**
   * Reach this computer from anywhere, where the host runs the relay itself (the desktop's own workspace): lets a window
   * switch it with `control`, standing as given; `relayStands` says how it stands as that changes.
   */
  readonly relay: (control: RelayControl, standing: RelayStanding) => Effect.Effect<void>
  readonly relayStands: (standing: RelayStanding) => Effect.Effect<void>
  /**
   * This computer's Althar account, as the relay asks it for its key's registration and its pass: who is signed in, by
   * their account's id (their address where the cloud gave none), or null; a call on their session
   * (`CloudAccount.authorized`); a word each time the account changes (`CloudAccount.changes`), profile edits too; and
   * which session is kept, a number that moves only with a new sign-in or a sign-out (`CloudAccount.session`).
   */
  readonly cloud: {
    readonly who: Effect.Effect<string | null>
    readonly authorized: (path: string, init?: { readonly method?: string; readonly body?: unknown }) => Effect.Effect<CloudAnswer>
    readonly changes: Stream.Stream<void>
    readonly session: Effect.Effect<number>
  }
  /** Opens a folder as a project on the host's own word, as its operator sets a workspace up: no client's command. */
  readonly openProject: (path: string) => Effect.Effect<OpenedProject, Effect.Error<ReturnType<Projects['Service']['open']>>>
  /** A folder the person chose on the host, allowed: its grant, which a window opens it by. */
  readonly allowFolder: (path: string) => Effect.Effect<string>
  /** Whether the computer is online, as the host reads it (ADR-060). */
  readonly online: (online: boolean) => Effect.Effect<void>
  /** Whether the load meter is on, as the host keeps it: only then does the runtime read the computer on its own. */
  readonly meter: (on: boolean) => Effect.Effect<void>
  /**
   * Whether the person's Althar account is on, as the host's feature flag says (off until accounts ship): off, nothing
   * reaches Althar Cloud, and a session kept from before stays for when it is on again.
   */
  readonly accounts: (on: boolean) => Effect.Effect<void>
  /** What usage data says happened, as it happens (ADR-036), for the host to send while the person allows it. */
  readonly usage: UsageData['Service']['events']
  /** What the runtime kept to what it belonged to and carried on past (ADR-047), for a handled crash report. */
  readonly failures: Stream.Stream<Failure>
  /** Tasks that are over and projects removed, as they come to be, for what the host keeps beside them (ADR-100). */
  readonly settling: Stream.Stream<ReadonlyArray<string>>
  /** Of these tasks and projects, the ones that are over. */
  readonly settledAmong: (owners: ReadonlyArray<string>) => Effect.Effect<ReadonlyArray<string>, SqlError.SqlError>
  /** How many projects, tasks and threads the store holds. */
  readonly size: Effect.Effect<
    { readonly projects: number; readonly tasks: number; readonly threads: number } | undefined,
    SqlError.SqlError
  >
  /** What Quit would stop (DEV-118). */
  readonly work: Effect.Effect<AtWork, SqlError.SqlError>
  /** What a report needs of the runtime, about a thread or none (DEV-61). */
  readonly facts: (threadId: string | null) => Effect.Effect<
    {
      readonly agents: ReadonlyArray<AgentFact>
      readonly migrations: ReadonlyArray<{ readonly id: number; readonly name: string }>
      readonly thread: { readonly taskId: string | null; readonly projectId: string } | null
      readonly turns: ReadonlyArray<{
        readonly id: string
        readonly threadId: string
        readonly taskId: string | null
        readonly agent: string
        readonly state: string
        readonly errorClass: string | null
        readonly endedAt: string | null
      }>
    },
    SqlError.SqlError
  >
  /** The names a report may carry, for the host to hide: the projects', and the rows that name repositories. */
  readonly names: Effect.Effect<Effect.Success<typeof storeNames>, SqlError.SqlError>
  /**
   * The person's own MCP servers here, as a server is added, and the skills they added from GitHub, each at the commit
   * they approved: for the desktop's main process to add to a workspace a window is on, the window told only their names.
   */
  readonly ownServers: Effect.Effect<ReadonlyArray<NewServer>>
  readonly ownSkills: Effect.Effect<ReadonlyArray<OwnSkill>>
}

/**
 * Starts the runtime for a host: the store opened and migrated (copied first,
 * where a migration is pending), what an earlier launch left reconciled, and
 * every service up. A store that can't be copied or migrated, or that another
 * runtime has open, fails it, so nothing runs on it. Closing the scope it is
 * started in stops every session and records the end of the launch. `beside` runs in the runtime once it is up: what a
 * harness holds it by (`@althar/runtime/testing`), in a build with the test hooks alone.
 */
export const startHost = (
  options: HostOptions,
  beside: Effect.Effect<void, never, Layer.Success<ReturnType<typeof services>>> = Effect.void,
) =>
  Effect.gen(function* () {
    const context = yield* Layer.build(services(options))
    const clock = yield* Clock.Clock
    const instance = Context.get(context, Instance)
    const host: Host = {
      workspaceId: instance.workspaceId,
      deviceId: instance.deviceId,
      toolPort: Context.get(context, ToolServer).port,
      serve: (port, role) => Layer.launch(connection(port, { kind: role })).pipe(Effect.provideContext(context)),
      listenLocal: (profile, given) => listenLocalApi(profile, given).pipe(Effect.provideContext(context)),
      listenNetwork: (given) => listenNetworkApi(given).pipe(Effect.provideContext(context)),
      serveRelay: (given) => serveRelay(given).pipe(Effect.provideContext(context)),
      phones: (change, on) => Context.get(context, DevicePairings).switchable(change, on),
      relay: (control, standing) => Context.get(context, RelayReaches).switchable(control, standing),
      relayStands: (standing) => Context.get(context, RelayReaches).stands(standing),
      cloud: {
        who: Effect.map(Context.get(context, CloudAccount).account, ({ person }) => (person === null ? null : (person.id ?? person.email))),
        authorized: (path, init) => Context.get(context, CloudAccount).authorized(path, init),
        changes: Context.get(context, CloudAccount).changes,
        session: Context.get(context, CloudAccount).session,
      },
      openProject: (path) =>
        Effect.flatMap(envelope('project.open', { path }), (said) => Context.get(context, Projects).open({ path, envelope: said })).pipe(
          Effect.provideContext(context),
        ),
      allowFolder: (path) => Context.get(context, Folders).allow(path),
      online: (online) => Context.get(context, Connectivity).set(online),
      meter: (on) => Context.get(context, MachineLoad).meter(on),
      // What it sets going goes by the runtime's clock, a harness's where one holds it, not by that of whoever says it.
      accounts: (on) => Effect.provideService(Context.get(context, CloudAccount).turn(on), Clock.Clock, clock),
      usage: Context.get(context, UsageData).events,
      failures: Context.get(context, Failures).events,
      settling: settling.pipe(Stream.provideContext(context)),
      settledAmong: (owners) => settledAmong(owners).pipe(Effect.provideContext(context)),
      size: storeSize.pipe(Effect.provideContext(context)),
      work: atWork.pipe(Effect.provideContext(context)),
      facts: (threadId) => reportFacts(threadId).pipe(Effect.provideContext(context)),
      names: storeNames.pipe(Effect.provideContext(context)),
      ownServers: ownServers.pipe(Effect.provideContext(context)),
      ownSkills: ownSkills.pipe(Effect.provideContext(context)),
    }
    yield* beside.pipe(Effect.provideContext(context))
    return host
  })

/**
 * Enrolls the person's window as the workspace's owner, by its key, with no runtime started (`enrollOwner` in
 * `api/clients/identities.ts`): its store opened as a launch opens it, so a workspace whose service has it open, or an
 * update holds, refuses it (`DatabaseInUse`, `DatabaseInMaintenance`). Its device, and whether it is new.
 */
export const enrollOwner = (
  store: { readonly filename: string; readonly backups: string },
  owner: { readonly name: string; readonly publicKey: string },
) =>
  Effect.scoped(
    Effect.gen(function* () {
      const context = yield* Layer.build(Ledger.layer.pipe(Layer.provideMerge(Database.layer(store)), Layer.provideMerge(WebCrypto)))
      return yield* enrollOwnerOn(owner).pipe(Effect.provideContext(context))
    }),
  )
