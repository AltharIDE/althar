import { request } from 'node:http'

import type { SignInCallback } from '@althar/provider-adapters'

/** What the agent's own listener gave the browser: its status, and its page where it is one to show. */
export interface BroughtBack {
  readonly status: number
  readonly page?: string
}

/** The longest page passed on. */
const LONGEST_PAGE = 65_536
/** How long the agent has to answer: it may trade the code for its sign-in first. */
const ANSWER_WITHIN = 60_000

/**
 * Hands the agent, on this worker's loopback, the browser's request its sign-in waits for, which came to the person's
 * computer (packages/provider-adapters/src/signIn/signInCallback.ts): one GET, to the address the agent's own page named. A
 * redirect it answers with is never followed. It never fails: with no answer, it says 502. Nothing of it is logged, as the
 * path carries the sign-in's code.
 */
export const bringBack = (to: SignInCallback, path: string, within = ANSWER_WITHIN) =>
  new Promise<BroughtBack>((resolve) => {
    const none = () => resolve({ status: 502 })
    const asked = request(
      {
        host: to.address,
        port: to.port,
        path,
        method: 'GET',
        agent: false,
        headers: { host: new URL(to.origin).host, accept: 'text/html' },
        signal: AbortSignal.timeout(within),
      },
      (response) => {
        const status = response.statusCode ?? 502
        const chunks: Buffer[] = []
        let size = 0
        response.on('data', (chunk: Buffer) => {
          size += chunk.length
          if (size <= LONGEST_PAGE) chunks.push(chunk)
        })
        response.on('error', none)
        response.on('end', () => {
          const shown = /^text\/html\b/iu.test(response.headers['content-type'] ?? '') && size > 0 && size <= LONGEST_PAGE
          const redirected = status >= 300 && status < 400
          resolve({ status, ...(shown && !redirected ? { page: Buffer.concat(chunks).toString('utf8') } : {}) })
        })
      },
    )
    asked.on('error', none)
    asked.end()
  })
