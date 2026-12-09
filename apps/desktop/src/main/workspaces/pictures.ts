import { clientProtocol, emitterPort, PictureApi, untraced, refusedAs } from '@althar/contracts'
import { Effect, Exit, Layer, Scope } from 'effect'
import { RpcClient, type RpcClientError } from 'effect/rpc'

/*
 * The pictures a thread shows on a workspace (a lead's report, show_pictures, a
 * check's or review's shots, a canvas's picture) are kept in the workspace's
 * artifact store, not this computer's. A window paired with the workspace draws
 * them by the same address as a local one (althar-picture://shot/<digest>),
 * which main answers in that workspace's session: from what it fetched before,
 * else through a connection of its own to the workspace (`ReadPicture`), opened
 * when a picture is first wanted and kept while a window is on the workspace.
 * Nothing reaches the window but the picture, and nothing but a picture is
 * asked for.
 */

type PictureClient = RpcClient.FromGroup<typeof PictureApi, RpcClientError.RpcClientError>

/** Opens a port to the workspace's API, as a connected window of it would: null where no window is connected to it. */
export type WorkspacePort = (workspaceId: string, signal: AbortSignal) => Promise<Electron.MessagePortMain>

interface Open {
  readonly client: Promise<PictureClient>
  readonly scope: Scope.Closeable
  readonly controller: AbortController
}

export const homePictures = (port: WorkspacePort) => {
  const open = new Map<string, Open>()
  /* Pictures being fetched, by workspace and digest: the full one and its smaller copy, asked at once, are fetched once. */
  const fetching = new Map<string, Promise<Buffer | null>>()

  const close = (workspaceId: string, which?: Open) => {
    const one = open.get(workspaceId)
    if (one === undefined || (which !== undefined && one !== which)) return
    open.delete(workspaceId)
    one.controller.abort()
    void Effect.runPromise(Scope.close(one.scope, Exit.void)).catch(() => undefined)
  }

  const clientOf = (workspaceId: string): Open => {
    const there = open.get(workspaceId)
    if (there !== undefined) return there
    const scope = Effect.runSync(Scope.make())
    const controller = new AbortController()
    const client = Effect.runPromise(
      Effect.gen(function* () {
        const opened = yield* Effect.tryPromise(() => port(workspaceId, controller.signal))
        yield* Effect.addFinalizer(() => Effect.sync(() => opened.close()))
        const protocol = yield* Layer.build(clientProtocol(emitterPort(opened)))
        return yield* RpcClient.make(PictureApi, untraced).pipe(Effect.provideContext(protocol))
      }).pipe(Scope.provide(scope)),
      { signal: controller.signal },
    )
    const made: Open = { client, scope, controller }
    open.set(workspaceId, made)
    // One that couldn't open is opened afresh when a picture is next wanted.
    client.catch(() => close(workspaceId, made))
    return made
  }

  const ask = async (workspaceId: string, digest: string, again: boolean): Promise<Buffer | null> => {
    const one = clientOf(workspaceId)
    try {
      const client = await one.client
      const read = await Effect.runPromise(client.ReadPicture({ digest }), { signal: one.controller.signal })
      return Buffer.from(read.bodyBase64, 'base64')
    } catch (error) {
      // The workspace has no such picture: nothing to try again.
      if (refusedAs(error, 'NotFound')) return null
      // A connection that went (the workspace restarted, the network moved) is opened once more.
      close(workspaceId, one)
      return again ? ask(workspaceId, digest, false) : null
    }
  }

  return {
    /** A picture's bytes from the workspace, by its digest; null where the workspace doesn't keep it or can't be asked now. */
    read: (workspaceId: string, digest: string): Promise<Buffer | null> => {
      const key = `${workspaceId} ${digest}`
      const going = fetching.get(key)
      if (going !== undefined) return going
      const read = ask(workspaceId, digest, true).finally(() => fetching.delete(key))
      fetching.set(key, read)
      return read
    },
    /** Closes the workspace's picture connection, as its last window closes. */
    forget: (workspaceId: string) => close(workspaceId),
    stop: () => {
      for (const workspaceId of [...open.keys()]) close(workspaceId)
    },
  }
}
