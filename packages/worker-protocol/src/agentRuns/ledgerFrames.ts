/*
 * The workspace's worker ledger is one SQLite file, and an operator's command opens it from its own process (`worker-cancel`,
 * `worker-result`, `althar workers enroll`): while that command reads or writes, the ledger is busy for a moment, and the
 * workspace never waits for it on its event loop. A worker's stream takes its frames through `framesInOrder`, so that one the
 * ledger was busy for is taken again shortly rather than end the stream, and a run with it.
 */

/** As often as an operator's command asks a busy ledger again. */
const AGAIN_MS = 25
/** As long as a run's grant lasts: a ledger busy for longer than that isn't busy for a moment. */
const WAIT_MS = 2_000

/** What a stream says as it ends because the ledger was busy: never that the worker sent something invalid. */
export const LEDGER_BUSY = 'The workspace’s worker ledger was busy. Try again.'

const TAKEN_AGAIN = new Error('The frame is taken again once the ledger answers.')

/**
 * Asks the ledger before a stream takes any frame, such as whose certificate it is: a busy ledger is asked again 25 ms
 * on, off the event loop, for up to two seconds, and the stream's frames wait unread meanwhile. What it returns stops
 * asking, as the stream is cancelled.
 */
export const askWhenFree = <A>(
  ask: () => A,
  answered: (answer: A) => void,
  failed: (error: unknown) => void,
  busy: (error: unknown) => boolean = () => false,
): (() => void) => {
  const since = performance.now()
  let retry: ReturnType<typeof setTimeout> | undefined
  let stopped = false
  const attempt = (): void => {
    retry = undefined
    if (stopped) return
    let answer: A
    try {
      answer = ask()
    } catch (error) {
      if (busy(error) && performance.now() - since < WAIT_MS) {
        retry = setTimeout(attempt, AGAIN_MS)
        return
      }
      return failed(error)
    }
    answered(answer)
  }
  attempt()
  return () => {
    stopped = true
    clearTimeout(retry)
  }
}

/** Asks the ledger from work that goes on between frames, such as an upload between its chunks: `askWhenFree`, awaited. */
export const askedWhenFree = <A>(ask: () => A, busy: (error: unknown) => boolean): Promise<A> =>
  new Promise((resolve, reject) => void askWhenFree(ask, resolve, reject, busy))

/** How long something the workspace must record waits to be tried again once the ledger has been busy past two seconds. */
const LATER_MS = 1_000

/**
 * Records what the workspace must record whatever becomes of a stream, such as a kept run lost as its stream ends, from a
 * listener, a timer or a promise's handler, where nothing may throw: a busy ledger is asked again as a frame is, then
 * each second until it answers. Anything else goes to `failed`.
 */
export const recordWhenFree = (
  record: () => void,
  busy: (error: unknown) => boolean,
  failed: (error: unknown) => void = () => undefined,
): void => {
  askWhenFree(
    record,
    () => undefined,
    (error) => {
      if (!busy(error)) return failed(error)
      setTimeout(() => recordWhenFree(record, busy, failed), LATER_MS).unref()
    },
    busy,
  )
}

/**
 * A stream's frames, taken one at a time in the order they came, then its end. A frame asks the ledger through `before`
 * wherever it has changed nothing yet: a busy ledger there leaves the frame to be taken again 25 ms on, off the event
 * loop, with the frames behind it waiting, for up to two seconds from its first busy answer. Taken again, the frame's own
 * checks still refuse what ran out meanwhile, such as a grant; a ledger busy past those two seconds, or where the frame
 * had done something already, throws its error to the frame's handler, which says `LEDGER_BUSY`. While a frame waits,
 * the stream (`flow`) isn't read: what the worker sends meanwhile waits on the connection, not in the workspace's memory.
 */
export const framesInOrder = (
  take: (bytes: Buffer) => void,
  ended: () => void,
  busy: (error: unknown) => boolean = () => false,
  flow?: { readonly pause: () => unknown; readonly resume: () => unknown; readonly isPaused: () => boolean },
) => {
  // `undefined` once the worker ended its side.
  const waiting: Array<Buffer | undefined> = []
  let retry: ReturnType<typeof setTimeout> | undefined
  let since: number | undefined
  let closed = false
  // Paused here, while a frame waits: read again once it is taken. One paused already, for its own reasons, is left so.
  let paused = false
  const next = (): void => {
    retry = undefined
    while (!closed && waiting.length > 0) {
      const bytes = waiting[0]
      if (bytes === undefined) return ended()
      try {
        take(bytes)
      } catch (error) {
        if (error !== TAKEN_AGAIN) throw error
      }
      if (retry !== undefined) return
      waiting.shift()
      since = undefined
    }
    if (paused && !closed) {
      paused = false
      flow?.resume()
    }
  }
  return {
    push: (bytes: Buffer): void => {
      waiting.push(bytes)
      if (retry === undefined) next()
    },
    end: (): void => {
      waiting.push(undefined)
      if (retry === undefined) next()
    },
    /** Asks the ledger for the frame being taken, which has changed nothing yet. */
    before: <A>(ask: () => A): A => {
      try {
        return ask()
      } catch (error) {
        if (closed || !busy(error) || performance.now() - (since ??= performance.now()) >= WAIT_MS) throw error
        retry = setTimeout(next, AGAIN_MS)
        if (flow !== undefined && !paused && !flow.isPaused()) {
          paused = true
          flow.pause()
        }
        throw TAKEN_AGAIN
      }
    },
    /** Whether what the frame's handler caught is `before` leaving the frame to be taken again: it does nothing more with it. */
    again: (error: unknown): boolean => error === TAKEN_AGAIN,
    close: (): void => {
      closed = true
      clearTimeout(retry)
    },
  }
}
