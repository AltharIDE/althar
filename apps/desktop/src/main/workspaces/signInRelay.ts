import { callbackIn, callbackOf, type SignInCallback } from '@althar/provider-adapters/signInCallback'
import { words } from '@althar/words'

import type { WorkerSignInEvent } from '../../workspaces/workers'
import { listenForSignIn, type SignInListener } from './signInListener'

/** What the worker says of a sign-in: the window's own events, whether it takes the browser's way back, and what came of it. */
export type SaidByWorker =
  | (WorkerSignInEvent & { readonly callback?: unknown })
  | { readonly kind: 'called-back'; readonly status?: unknown; readonly page?: unknown }

/** The longest code passed on to the worker. */
const LONGEST_CODE = 4_096

/** What the window asks of the sign-in under way, as main reads it; null for anything else, which stops nothing. */
export const signInActionOf = (value: unknown): { readonly paste: string } | { readonly cancel: true } | null => {
  if (typeof value !== 'object' || value === null) return null
  if ('paste' in value && typeof value.paste === 'string') return { paste: value.paste }
  return 'cancel' in value && value.cancel === true ? { cancel: true } : null
}

/**
 * One sign-in on a worker, between the worker and the window. Where its page sends the browser back to the agent's own
 * loopback (`callbackOf`), this computer listens there before the page opens, and what comes goes to the worker, which
 * takes it to its agent. Where the port is taken here, the person pastes the address their browser ended on. A worker whose
 * release can't take it is said to need its update, and the page, which would end in an error, never opens. Every other
 * sign-in's steps pass as they are.
 */
export const signInRelay = ({
  say,
  send,
  stop,
  listen = listenForSignIn,
}: {
  readonly say: (event: WorkerSignInEvent) => void
  /** A message for the worker, on the sign-in's own connection. */
  readonly send: (message: { readonly paste: string } | { readonly callback: string }) => void
  /** Ends the sign-in on the worker. */
  readonly stop: () => void
  readonly listen?: typeof listenForSignIn
}) => {
  let expected: SignInCallback | null = null
  let listener: SignInListener | null = null
  /** What the worker said while the port is being taken: told after, in order. */
  let held: SaidByWorker[] | undefined
  let brought = false
  let ended = false
  let over = false
  let shown: WorkerSignInEvent | undefined

  const bring = (path: string) => {
    if (brought) return
    brought = true
    send({ callback: path })
  }
  const end = () => {
    ended = true
    held = undefined
    listener?.close()
  }
  const close = () => {
    over = true
    end()
  }
  const hear = (event: SaidByWorker): void => {
    if (over) return
    if (held !== undefined && event.kind !== 'done' && event.kind !== 'failed') return void held.push(event)
    switch (event.kind) {
      case 'called-back':
        return listener?.answer({
          status: typeof event.status === 'number' && event.status >= 200 && event.status <= 599 ? event.status : 502,
          ...(typeof event.page === 'string' ? { page: event.page } : {}),
        })
      case 'open':
      case 'browser': {
        const { callback, ...step } = event
        const back = callbackOf((step.kind === 'open' ? step.url : step.link) ?? '')
        if (back !== null && expected === null) {
          if (callback !== true) {
            say({ kind: 'failed', message: words.main.app.workerSetup.signInNeedsUpdate })
            close()
            return stop()
          }
          expected = back
          held = [event]
          void listen(back, bring).then((opened) => {
            if (ended) return opened?.close()
            listener = opened
            const waiting = held ?? []
            held = undefined
            for (const one of waiting) hear(one)
          })
          return
        }
        if (step.kind === 'open' || back === null || listener !== null) return say(step)
        shown = { ...step, paste: true, address: true }
        return say(shown)
      }
      case 'done':
      case 'failed':
        // Its end; what the worker then says of its agents is still told.
        end()
        return say(event)
      default:
        return say(event)
    }
  }
  return {
    hear,
    /** What the person pasted: the address their browser ended on, where that is asked for; else the code its page showed. */
    paste: (given: string) => {
      if (expected === null) {
        if (given.length > LONGEST_CODE) return say({ kind: 'refused', message: words.main.app.workerSetup.signInWrongCode })
        return send({ paste: given })
      }
      const path = callbackIn(expected, given)
      if (path === null) return say({ kind: 'refused', message: words.main.app.workerSetup.signInWrongAddress })
      // A refusal before it goes.
      if (shown !== undefined) say(shown)
      bring(path)
    },
    /** Its connection ended: this computer listens no more; what the worker said last is still told. */
    end,
    /** Stopped, or another took its place: nothing more is said, and this computer listens no more. */
    close,
  }
}
