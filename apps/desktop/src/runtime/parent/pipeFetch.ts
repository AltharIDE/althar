import type { Fetch } from '@althar/connectors'

/*
 * The runtime's calls to code hosts and trackers, made by the native app for it, as Electron's `net.fetch` made them: by
 * the system's proxies, a script's among them, signed in to where one asks, which Node knows nothing of (apps/native,
 * `shell/src/runtime/fetching.rs`). They go over the pipe the two share already, so there is no port to find and no
 * secret to keep. Each is said by its number:
 *
 * - The runtime says `fetch`, then its body in pieces (`fetch-body`) and that it is whole (`fetch-sent`); `fetch-cancel`
 *   where it is no longer wanted.
 * - The app says `fetch-head` once it is answered, the answer's body in pieces (`fetch-piece`) and its end (`fetch-end`),
 *   or that it failed (`fetch-failed`), with the code Node's own would have.
 * - Either says `fetch-more` for each piece it has taken, and a few at most are on their way: a large body waits on whoever
 *   reads it, never in memory, and never in the way of what else the pipe carries.
 *
 * A body crosses as base64 in a string, as the wire's bytes do.
 */

/** Pieces that may be on their way before one is said to be taken; the app has the same (`AHEAD`). */
const AHEAD = 8
const PIECE = 128 * 1024
/** Statuses whose answer has no body: a Response made with one throws. */
const BODILESS = new Set([101, 204, 205, 304])

interface Call {
  readonly said: (message: Record<string, unknown>) => void
  readonly gone: () => void
}

export interface PipeFetch {
  readonly fetch: Fetch
  /** Hears what the app says of a call: whether it was of one. */
  readonly heard: (message: unknown) => boolean
  /** The app is gone, and every call with it. */
  readonly closed: () => void
}

/** A failure as Node's `fetch` says one: its code in its cause. */
const failure = (message: unknown, code: unknown) =>
  new TypeError('fetch failed', {
    cause: Object.assign(new Error(typeof message === 'string' ? message : 'The call failed'), typeof code === 'string' ? { code } : {}),
  })

const headersOf = (said: unknown) => {
  const headers = new Headers()
  if (Array.isArray(said)) for (const [name, value] of said as Array<[string, string]>) headers.append(name, value)
  return headers
}

export const pipeFetch = (post: (message: unknown) => void): PipeFetch => {
  const calls = new Map<string, Call>()
  let last = 0
  let over = false

  const fetch: Fetch = async (input, init) => {
    // As `fetch` reads what it is given: a relative address, a GET with a body or an unknown redirect throws here.
    const request = new Request(input, init)
    const signal = init?.signal ?? undefined
    signal?.throwIfAborted()
    const body = request.body === null ? undefined : Buffer.from(await request.arrayBuffer())
    signal?.throwIfAborted()
    if (over) throw failure('Althar is closing', 'ECONNRESET')
    last += 1
    const requestId = `fetch-${last}`
    return await new Promise<Response>((resolve, reject) => {
      // The answer's pieces not taken yet, how it ended, and the read that waits for either.
      const pieces: Array<Buffer> = []
      let ended: { readonly error?: unknown } | undefined
      let wake = () => {}
      let sent = 0
      let room = AHEAD
      const end = () => {
        calls.delete(requestId)
        signal?.removeEventListener('abort', aborted)
      }
      const fail = (error: unknown) => {
        end()
        reject(error)
        ended ??= { error }
        wake()
      }
      const aborted = () => {
        pieces.length = 0
        fail(signal?.reason)
        post({ type: 'fetch-cancel', requestId })
      }
      const send = () => {
        if (body === undefined) return
        while (room > 0 && sent < body.length) {
          room -= 1
          post({ type: 'fetch-body', requestId, piece: body.toString('base64', sent, sent + PIECE) })
          sent += PIECE
          if (sent >= body.length) post({ type: 'fetch-sent', requestId })
        }
      }
      const answered = (message: Record<string, unknown>) => {
        const status = message.status as number
        const streamed = new ReadableStream<Uint8Array>(
          {
            pull: async (controller) => {
              if (pieces.length === 0 && ended === undefined) await new Promise<void>((arrived) => (wake = arrived))
              const piece = pieces.shift()
              if (piece !== undefined) {
                controller.enqueue(piece)
                post({ type: 'fetch-more', requestId })
              } else if (ended !== undefined && 'error' in ended) controller.error(ended.error)
              else controller.close()
            },
            cancel: () => {
              pieces.length = 0
              if (ended !== undefined) return
              ended = {}
              wake()
              end()
              post({ type: 'fetch-cancel', requestId })
            },
          },
          { highWaterMark: 0 },
        )
        const bodiless = BODILESS.has(status)
        const response = new Response(bodiless ? null : streamed, {
          status,
          statusText: typeof message.statusText === 'string' ? message.statusText : '',
          headers: headersOf(message.headers),
        })
        if (typeof message.url === 'string') Object.defineProperty(response, 'url', { value: message.url })
        resolve(response)
      }
      calls.set(requestId, {
        said: (message) => {
          if (message.type === 'fetch-more') {
            room += 1
            send()
          } else if (message.type === 'fetch-head') {
            // What a Response can't be made of fails its own call: thrown here, it would close the whole pipe.
            try {
              answered(message)
            } catch (error) {
              fail(error)
              post({ type: 'fetch-cancel', requestId })
            }
          } else if (message.type === 'fetch-piece') {
            pieces.push(Buffer.from(String(message.piece), 'base64'))
            wake()
          } else if (message.type === 'fetch-end') {
            end()
            ended ??= {}
            wake()
          } else if (message.type === 'fetch-failed') fail(failure(message.message, message.code))
        },
        gone: () => fail(failure('Althar is closing', 'ECONNRESET')),
      })
      signal?.addEventListener('abort', aborted, { once: true })
      post({
        type: 'fetch',
        requestId,
        url: request.url,
        method: request.method,
        headers: [...request.headers],
        redirect: request.redirect,
        body: body !== undefined && body.length > 0,
      })
      send()
    })
  }

  return {
    fetch,
    heard: (message) => {
      if (typeof message !== 'object' || message === null) return false
      const { type, requestId } = message as { readonly type?: unknown; readonly requestId?: unknown }
      if (typeof type !== 'string' || !type.startsWith('fetch-')) return false
      // One that was cancelled meanwhile is nobody's.
      calls.get(String(requestId))?.said(message as Record<string, unknown>)
      return true
    },
    closed: () => {
      over = true
      for (const call of calls.values()) call.gone()
    },
  }
}
