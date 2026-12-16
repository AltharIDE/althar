import { clientProtocol, emitterPort, type FilePiece, type FileSide, PictureApi, untraced, refusedAs } from '@althar/contracts'
import { Effect, Exit, Layer, Scope } from 'effect'
import { RpcClient, type RpcClientError } from 'effect/rpc'

/*
 * What the main process reads of a home for its windows, over a connection
 * of its own: the pictures a thread shows (a lead's report, show_pictures, a
 * check's or review's shots, a canvas's picture), which are kept in the
 * home's artifact store, not this computer's, and the bytes of the files its
 * viewer draws. A window draws them by the same address whatever home it is
 * on (althar-picture://shot/<digest>, althar-file://thread/…), which main
 * answers in that home's session: from what it fetched before, else through
 * the connection (`ReadPicture`, `ReadFilePiece`), opened when one is first
 * wanted and kept while a window is on the home. Nothing reaches the window
 * but the bytes it asked for.
 */

type PictureClient = RpcClient.FromGroup<typeof PictureApi, RpcClientError.RpcClientError>

/** Opens a port to the home's API, as a connected window of it would: null where no window is connected to it. */
export type HomePort = (homeId: string, signal: AbortSignal) => Promise<Electron.MessagePortMain>

/** A file the viewer draws, as its address names it: one a thread shows, or a canvas version's entry. */
export type FileNamed =
  | { readonly kind: 'thread'; readonly threadId: string; readonly path: string; readonly side: FileSide | null }
  | { readonly kind: 'canvas'; readonly canvasId: string; readonly number: number; readonly path: string }

export interface PieceWanted {
  readonly offset: number
  readonly length: number
  readonly version?: string
}

interface Open {
  readonly client: Promise<PictureClient>
  readonly scope: Scope.Closeable
  readonly controller: AbortController
}

export const homePictures = (port: HomePort) => {
  const open = new Map<string, Open>()
  /* Pictures being fetched, by home and digest: the full one and its smaller copy, asked at once, are fetched once. */
  const fetching = new Map<string, Promise<Buffer | null>>()

  const close = (homeId: string, which?: Open) => {
    const one = open.get(homeId)
    if (one === undefined || (which !== undefined && one !== which)) return
    open.delete(homeId)
    one.controller.abort()
    void Effect.runPromise(Scope.close(one.scope, Exit.void)).catch(() => undefined)
  }

  const clientOf = (homeId: string): Open => {
    const there = open.get(homeId)
    if (there !== undefined) return there
    const scope = Effect.runSync(Scope.make())
    const controller = new AbortController()
    const client = Effect.runPromise(
      Effect.gen(function* () {
        const opened = yield* Effect.tryPromise(() => port(homeId, controller.signal))
        yield* Effect.addFinalizer(() => Effect.sync(() => opened.close()))
        const protocol = yield* Layer.build(clientProtocol(emitterPort(opened)))
        return yield* RpcClient.make(PictureApi, untraced).pipe(Effect.provideContext(protocol))
      }).pipe(Scope.provide(scope)),
      { signal: controller.signal },
    )
    const made: Open = { client, scope, controller }
    open.set(homeId, made)
    // One that couldn't open is opened afresh when a picture is next wanted.
    client.catch(() => close(homeId, made))
    return made
  }

  /** Asks the home, over its connection; a connection that went (the home restarted, the network moved) is opened once more. */
  const ask = async <A, E>(
    homeId: string,
    call: (client: PictureClient) => Effect.Effect<A, E>,
    signal?: AbortSignal,
    again = true,
  ): Promise<A> => {
    const one = clientOf(homeId)
    try {
      const client = await one.client
      return await Effect.runPromise(call(client), {
        signal: signal === undefined ? one.controller.signal : AbortSignal.any([signal, one.controller.signal]),
      })
    } catch (error) {
      // What the home said is its answer: nothing to try again.
      if (signal?.aborted === true || refusedAs(error, 'NotFound') || refusedAs(error, 'DocumentRefused')) throw error
      close(homeId, one)
      if (!again) throw error
      return ask(homeId, call, signal, false)
    }
  }

  return {
    /** A picture's bytes from the home, by its digest; null where the home doesn't keep it or can't be asked now. */
    read: (homeId: string, digest: string): Promise<Buffer | null> => {
      const key = `${homeId} ${digest}`
      const going = fetching.get(key)
      if (going !== undefined) return going
      const read = ask(homeId, (client) => client.ReadPicture({ digest }))
        .then((picture) => Buffer.from(picture.bodyBase64, 'base64'))
        .catch(() => null)
        .finally(() => fetching.delete(key))
      fetching.set(key, read)
      return read
    },
    /** A piece of a file's bytes from the home; failing with the home's own error where it has none to give. */
    piece: (homeId: string, file: FileNamed, wanted: PieceWanted, signal?: AbortSignal): Promise<FilePiece> =>
      ask(
        homeId,
        (client) =>
          file.kind === 'canvas'
            ? client.ReadCanvasPiece({ canvasId: file.canvasId, number: file.number, ...wanted })
            : client.ReadFilePiece({
                threadId: file.threadId,
                path: file.path,
                ...(file.side === null ? {} : { side: file.side }),
                ...wanted,
              }),
        signal,
      ),
    /** Closes the home's picture connection, as its last window closes. */
    forget: (homeId: string) => close(homeId),
    stop: () => {
      for (const homeId of [...open.keys()]) close(homeId)
    },
  }
}
