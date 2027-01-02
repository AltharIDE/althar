import {
  apiVersionRefusal,
  codedError,
  BACKGROUND,
  LANE_HEADER,
  ClientAuthority,
  IsCommand,
  Lane,
  type MessageSender,
  type ClientIdentity,
  Api,
  type ApiHandlers,
  apiLayer,
  ApiError,
  type PortLike,
  serverProtocol,
} from '@althar/contracts'
import { ChangeCause, Database } from '@althar/persistence-sqlite'
import { Context, Effect, Layer, type Schema, Semaphore } from 'effect'
import { RpcServer, type RpcMiddleware } from 'effect/rpc'

import { failuresLayer } from '../store/instance/failures'
import { Folders } from '../workspace/projects/folders'
import { Instance } from '../store/instance/instance'
import { Nudges } from '../read/host/nudges'
import { ApiCommands } from './clients/apiCommands'
import { ClientIdentities } from './clients/identities'
import { AdminListener, ApprovedBy, CurrentClient, refusalOf, refusedBy, senderOf } from '../store/instance/clientContext'
import type { DecisionSender } from '../store/records/envelope'
import { UsageData } from '../read/usage/usageData'
import { Queries } from '../read/queries/queries'
import { Foreground } from '../kit/machine/spawner'
import * as Runtime from '../runtime'
import { AnswersFrom, apiKit, ConnectionSender } from './kit'
import { workspaceHandlers } from './workspace'
import { devicesHandlers } from './devices'
import { attentionHandlers } from './attention'
import { projectsHandlers } from './projects'
import { tasksHandlers } from './tasks'
import { threadsHandlers } from './threads'
import { searchHandlers } from './search'
import { canvasesHandlers } from './canvases'
import { plansHandlers } from './plans'
import { reviewsHandlers } from './reviews'
import { changesHandlers } from './changes'
import { sessionsHandlers } from './sessions'
import { modelsHandlers } from './models'
import { settingsHandlers } from './settings'
import { toolsHandlers } from './tools'
import { automationsHandlers } from './automations'
import { foldersHandlers } from './folders'
import { connectionsHandlers } from './connections'
import { accountsHandlers } from './accounts'
import { cloudHandlers } from './cloud'
import { workersHandlers } from './workers'
import { launchesHandlers } from './launches'
import { skillsHandlers } from './skills'
import { coordinatorHandlers } from './coordinator'
import { collectionsHandlers } from './collections'
import { approvalsHandlers } from './approvals'
import { ApprovalChallenges, type Approved } from './clients/approvalChallenges'

/*
 * The runtime's side of the API (`@althar/contracts`): each call runs the
 * service that owns it. Commands from the window become the person's commands
 * here, with the window's own command ids, so a retry gets the first one's
 * receipt. Every failure reaches the window as an `ApiError`, in words; what
 * the person can't put right goes to the log whole.
 */

/** The calls two areas would both answer, by name. */
type AnsweredTwice<T> = { [A in keyof T]: keyof T[A] & { [B in Exclude<keyof T, A>]: keyof T[B] }[Exclude<keyof T, A>] }[keyof T]

/** Every area's handlers, as long as no call is answered by two of them: where one is, `'none'` doesn't compile, and the error names it. */
const answeredOnce = <T extends Readonly<Record<string, object>>>(
  areas: T,
  _twice: [AnsweredTwice<T>] extends [never] ? 'none' : AnsweredTwice<T>,
) => areas

/**
 * Every call's handler, built once a connection: the kit (`kit.ts`), then each area's handlers, from its module
 * (`api/<area>.ts`), in the contract's order. A new call's handler goes in its area's module, never here; what more than
 * one area uses goes in the kit. A command's retry is answered by the connection's middleware (`ApiCommands`), across
 * connections and restarts, so no handler does anything of its own for it.
 */
export const handlers = apiLayer(
  Effect.gen(function* () {
    const kit = yield* apiKit
    const areas = answeredOnce(
      {
        workspace: yield* workspaceHandlers(kit),
        devices: yield* devicesHandlers(kit),
        attention: yield* attentionHandlers,
        projects: yield* projectsHandlers(kit),
        tasks: yield* tasksHandlers(kit),
        threads: yield* threadsHandlers(kit),
        search: yield* searchHandlers(kit),
        canvases: yield* canvasesHandlers(kit),
        plans: yield* plansHandlers(kit),
        reviews: yield* reviewsHandlers(kit),
        changes: yield* changesHandlers(kit),
        sessions: yield* sessionsHandlers(kit),
        models: yield* modelsHandlers(kit),
        settings: yield* settingsHandlers(kit),
        tools: yield* toolsHandlers(kit),
        automations: yield* automationsHandlers(kit),
        folders: yield* foldersHandlers(kit),
        connections: yield* connectionsHandlers(kit),
        accounts: yield* accountsHandlers(kit),
        cloud: yield* cloudHandlers,
        workers: yield* workersHandlers(kit),
        launches: yield* launchesHandlers(kit),
        skills: yield* skillsHandlers(kit),
        coordinator: yield* coordinatorHandlers(kit),
        collections: yield* collectionsHandlers(kit),
        approvals: yield* approvalsHandlers(kit),
      },
      'none',
    )
    return {
      ...areas.workspace,
      ...areas.devices,
      ...areas.attention,
      ...areas.projects,
      ...areas.tasks,
      ...areas.threads,
      ...areas.search,
      ...areas.canvases,
      ...areas.plans,
      ...areas.reviews,
      ...areas.changes,
      ...areas.sessions,
      ...areas.models,
      ...areas.settings,
      ...areas.tools,
      ...areas.automations,
      ...areas.folders,
      ...areas.connections,
      ...areas.accounts,
      ...areas.cloud,
      ...areas.workers,
      ...areas.launches,
      ...areas.skills,
      ...areas.coordinator,
      ...areas.collections,
      ...areas.approvals,
    } satisfies ApiHandlers
  }),
)

/** A call a phone approved (ADR-119), made as the person's: from that phone, its approver and its challenge, for that call alone. */
const approvedAs = <A, E, R>(effect: Effect.Effect<A, E, R>, approved: Approved) =>
  Effect.provideService(effect, ApprovedBy, approved.sender)

/** How many reads nobody waits on run at once (`BACKGROUND`): a few, so a press always finds the thread all but free. */
export const BEHIND_AT_ONCE = 2

/**
 * The lane every connection's background reads share: the reads the window's
 * change feed starts to keep what a screen holds current. They run a few at a
 * time, in turn; a command, a read a screen waits on and a watch never queue
 * here, so however many changes an agent makes, a press is answered next.
 */
export class Behind extends Context.Service<Behind, Semaphore.Semaphore>()('@althar/runtime/Behind') {
  static readonly layer: Layer.Layer<Behind> = Layer.effect(Behind, Semaphore.make(BEHIND_AT_ONCE))
}

/** The runtime's services: the store, this launch, and everything the API calls. Built once per launch. */
export const services = (options: Runtime.RuntimeLayerOptions) =>
  Layer.mergeAll(Nudges.layer, UsageData.layer, Folders.layer, Behind.layer).pipe(
    Layer.provideMerge(Queries.layer),
    Layer.provideMerge(Runtime.layer(options)),
    // Below everything, so a failure kept anywhere is said through the one listener.
    Layer.provideMerge(failuresLayer),
  )

/**
 * A layer built as nobody's change (0124). A device's connection opens inside other work, as the listener phones come in by
 * does inside the command that let them in: what its handlers keep of the context they are built in would put that
 * command, long answered, over the cause of each command the device makes, whose changes would then name none.
 */
const uncaused = <A, E, R>(layer: Layer.Layer<A, E, R>): Layer.Layer<A, E, R> =>
  Layer.fromBuild((memoMap, scope) =>
    Effect.updateContext(
      Layer.buildWithMemoMap(layer, memoMap, scope),
      (context: Context.Context<R>) => Context.omit(ChangeCause)(context) as Context.Context<R>,
    ),
  )

/**
 * One client's connection: the API served over its port, until the port closes. Each window gets one, and the command
 * line's own task one as a window's, which only its answers' decisions tell apart (`command_line`). `admin: false`
 * where its listener takes no call whose rules say `admin`, even from the person's own (`AdminListener`).
 */
export const connection = (
  port: PortLike,
  sender: DecisionSender,
  authenticated?: ClientIdentity,
  { admin: listener = true }: { readonly admin?: boolean } = {},
) =>
  uncaused(
    Layer.unwrap(
      Effect.gen(function* () {
        const instance = yield* Instance
        const identities = yield* ClientIdentities
        const commands = yield* ApiCommands
        const behind = yield* Behind
        const approvals = yield* ApprovalChallenges
        const identity: ClientIdentity = Object.freeze({
          ...(authenticated ?? {
            workspaceId: instance.workspaceId,
            actorId: instance.personId,
            deviceId: sender.kind === 'paired_device' ? sender.deviceId : instance.deviceId,
            // The command line's own task has a window's powers: what it says is the person's word, as a window's is.
            role: sender.kind === 'command_line' ? 'window' : sender.kind,
          }),
        })
        // Provenance follows the verified identity, even if an adapter supplied an inconsistent sender.
        const authority = senderOf(identity)
        const answersFrom: DecisionSender = authenticated === undefined && sender.kind === 'command_line' ? sender : authority
        let revoked = false
        const closing = new Set<() => void>()
        const guarded: PortLike = {
          post: (message) => {
            if (!revoked) port.post(message)
          },
          listen: (handler) =>
            port.listen((message) => {
              if (!revoked) handler(message)
            }),
          closed: (handler) => {
            closing.add(handler)
            const stop = port.closed?.(handler)
            return () => {
              closing.delete(handler)
              stop?.()
            }
          },
          close: () => port.close?.(),
        }
        const revoke = yield* identities.watchRevocation(identity.deviceId)
        yield* Effect.forkScoped(
          Effect.andThen(
            revoke,
            Effect.sync(() => {
              revoked = true
              port.close?.()
              for (const close of closing) close()
              closing.clear()
            }),
          ),
        )
        return RpcServer.layer(Api).pipe(
          Layer.provide(
            handlers.pipe(
              Layer.provide(
                Layer.mergeAll(
                  Layer.succeed(ConnectionSender, authority),
                  Layer.succeed(AnswersFrom, answersFrom),
                  Layer.succeed(CurrentClient, identity),
                  Layer.succeed(AdminListener, listener),
                ),
              ),
            ),
          ),
          Layer.provide(
            Layer.succeed(ClientAuthority, (effect, { rpc, headers, payload }) =>
              Effect.gen(function* () {
                const refusal = apiVersionRefusal(headers)
                if (refusal !== undefined) return yield* refusal
                yield* identities.check(identity)
                // Each call's rules, as the contract declares them on it (`packages/contracts/src/api/rpc.ts`).
                const refused = refusedBy(rpc.annotations, identity, instance, listener)
                // A phone's approval of this call alone lifts what refuses a socket (ADR-119); without one, refused as before.
                const approved =
                  refused === 'socket' || refused === 'admin'
                    ? yield* approvals.admit(identity, listener, rpc, headers, payload)
                    : undefined
                if (approved === undefined && refused === 'socket') return yield* refusalOf(refused, rpc._tag)
                if (refused === 'here') return yield* refusalOf(refused, rpc._tag)
                // Refused as the call's own failure, so a command's receipt keeps it as before.
                const allowed =
                  approved !== undefined
                    ? approvedAs(effect, approved)
                    : refused === 'admin'
                      ? Effect.fail(refusalOf(refused, rpc._tag))
                      : effect
                const background = headers[LANE_HEADER] === BACKGROUND && Context.get(rpc.annotations, Lane) === BACKGROUND
                const lane = allowed.pipe(
                  Effect.provideService(Foreground, !background),
                  Effect.provideService(Database.ReadPriority, background ? 'background' : 'interactive'),
                )
                if (!Context.get(rpc.annotations, IsCommand)) {
                  if (approved !== undefined) yield* approved.take
                  // A large read nobody waits on goes behind, a few at a time. Never a watch, which would keep its place for good.
                  return yield* background ? behind.withPermits(1)(lane) : lane
                }
                // A command's payload has its id: the contract's `command` puts it there, and the payload is decoded by now.
                const { commandId } = payload as { readonly commandId: string }
                // Effect RPC erases the handler's success type in middleware. The schema and effect come from the same validated RPC definition.
                const result = rpc.successSchema as Schema.Codec<RpcMiddleware.SuccessValue, unknown>
                // What it changes names who sent it and the command (0124): a client holding the press lets it go on that.
                // Closed as it answers: what a fiber it started writes later (an agent's turn it sent) is that work's own.
                const cause: ChangeCause = { actorId: identity.actorId, commandId, open: true }
                const caused = Effect.provideService(lane, ChangeCause, cause).pipe(
                  Effect.ensuring(
                    Effect.sync(() => {
                      cause.open = false
                    }),
                  ),
                )
                const handle = Effect.andThen(identities.check(identity), caused).pipe(
                  Effect.catch((error) => Effect.fail(error instanceof ApiError ? error : codedError({ _tag: 'RequestFailed' }))),
                )
                // An approved command is the person's, its receipt too: a retry of it, approved again, finds what it answered.
                return yield* commands.execute({
                  identity: approved?.identity ?? identity,
                  commandId,
                  method: rpc._tag,
                  payload,
                  result,
                  handle,
                  ...(approved === undefined ? {} : { take: approved.take }),
                })
              }),
            ),
          ),
          Layer.provide(serverProtocol(guarded)),
        )
      }),
    ),
  )

/**
 * The runtime serving the API over one port. Closing the layer's scope stops
 * every session and ends the launch.
 */
export const serve = (port: PortLike, options: Runtime.RuntimeLayerOptions, sender: MessageSender) =>
  connection(port, sender).pipe(Layer.provideMerge(services(options)))
