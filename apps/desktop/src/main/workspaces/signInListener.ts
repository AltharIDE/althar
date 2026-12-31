import { createServer, type ServerResponse } from 'node:http'

import { callbackIn, type SignInCallback } from '@althar/provider-adapters/signInCallback'
import { words } from '@althar/words'

/*
 * The browser's way back from an agent's sign-in on a worker. The agent listens on the worker's loopback, where a browser
 * here can't reach it, so main listens in its place, on the same port of this computer's loopback, while that sign-in runs.
 * It takes one request, this sign-in's own (`callbackIn`), and gives its path to the worker over the SSH connection already
 * open; anything else is turned away and never reaches the worker, whose agent would end its sign-in on it. The path holds
 * the sign-in's code: it is never logged.
 */

export interface SignInListener {
  /** What the agent answered, for the browser that waits; a page of Althar's own where it gave none. */
  readonly answer: (answer: { readonly status: number; readonly page?: string }) => void
  /** Listens no more; a browser still waiting is sent back to Althar. */
  readonly close: () => void
}

/** The page is the worker's: shown as it is, with nothing in it run or fetched. */
const HEADERS = {
  'content-type': 'text/html; charset=utf-8',
  'content-security-policy': "default-src 'none'; style-src 'unsafe-inline'; img-src data:; sandbox",
  'x-content-type-options': 'nosniff',
  'referrer-policy': 'no-referrer',
  'cache-control': 'no-store',
  connection: 'close',
}
const pageOf = ({ title, body }: { readonly title: string; readonly body: string }) =>
  `<!DOCTYPE html><meta charset="utf-8"><title>${title}</title><body style="font-family:system-ui,sans-serif;text-align:center;margin-top:15vh"><h1>${title}</h1><p>${body}</p>`

/** A little longer than the worker gives its agent's sign-in, which says itself that it ran out. */
export const LISTENS_FOR = 16 * 60_000

/**
 * Listens for one sign-in's way back, giving its path to `came`; null where it can't here, as when another program has the
 * port.
 */
export const listenForSignIn = (expected: SignInCallback, came: (path: string) => void, limit = LISTENS_FOR) =>
  new Promise<SignInListener | null>((resolve) => {
    let waiting: ServerResponse | undefined
    let taken = false
    const server = createServer((request, response) => {
      const path = request.method === 'GET' && !taken ? callbackIn(expected, request.url ?? '') : null
      if (path === null) {
        response.writeHead(404, HEADERS).end(pageOf(words.main.app.workerSetup.signInStray))
        return
      }
      taken = true
      waiting = response
      // The one it was here for: no other connection is taken.
      server.close()
      came(path)
    })
    const answer: SignInListener['answer'] = ({ status, page }) => {
      const response = waiting
      waiting = undefined
      response?.writeHead(page === undefined ? 200 : status, HEADERS).end(page ?? pageOf(words.main.app.workerSetup.signInBack))
    }
    const close = () => {
      clearTimeout(timer)
      answer({ status: 200 })
      server.close()
      server.closeIdleConnections()
    }
    const timer = setTimeout(close, limit)
    timer.unref()
    server.once('error', () => {
      clearTimeout(timer)
      resolve(null)
    })
    server.listen({ host: expected.address, port: expected.port, exclusive: true }, () => resolve({ answer, close }))
  })
