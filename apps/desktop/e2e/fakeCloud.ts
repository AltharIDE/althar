import { createServer, type IncomingMessage, type ServerResponse } from 'node:http'
import type { AddressInfo } from 'node:net'

/*
 * Althar Cloud's account API, faked on this computer for a spec, as its routes answer (althar-cloud's routes/api.rs):
 * signing in by a code the spec confirms in the browser's place, as whoever it names; sessions whose tokens rotate
 * as they are renewed; who is signed in, their ways in and where they're signed in; and deleting the account, which
 * asks for a sign-in from the last ten minutes, as it does of a person with no passkey; and a computer's relay key,
 * taken, and its relay pass, which it fails to give (503, with a reason of its own), so the relay keeps asking and never
 * dials Althar's relay, or refuses once as a spec says. The app reaches it through ALTHAR_CLOUD_ORIGIN.
 */

export interface CloudPerson {
  readonly id: string
  readonly name: string
  readonly handle: string
  readonly email: string
}

interface Session {
  readonly id: string
  readonly person: string
  access: string
  refresh: string
  signedInAt: number
  ended: boolean
}

const TEN_MINUTES = 10 * 60 * 1000

export const fakeCloud = async () => {
  const people = new Map<string, CloudPerson & { deletion: { requestedAt: string; dueAt: string } | null }>()
  const sessions: Array<Session> = []
  const codes = new Map<string, string | null>()
  let made = 0
  let signOuts = 0
  /** Each computer's relay key, by its home, as the person's account keeps it. */
  const relayKeys = new Map<string, string>()
  let passesAsked = 0
  /** The reasons the next passes are refused with, in turn, as the cloud says them. */
  const passRefusals: Array<string> = []
  // Every call made of it, as `METHOD /path`: none, while accounts are off.
  const heard: Array<string> = []
  const next = (prefix: string) => `${prefix}_${(made += 1)}`

  const tokensOf = (session: Session) => ({
    accessToken: session.access,
    refreshToken: session.refresh,
    expiresIn: 600,
    person: session.person,
    session: session.id,
    device: 'dev_1',
  })
  const sessionOf = (request: IncomingMessage) =>
    sessions.find((one) => !one.ended && request.headers.authorization === `Bearer ${one.access}`) ?? null

  const answer = (response: ServerResponse, status: number, body?: unknown) => {
    response.writeHead(status, body === undefined ? {} : { 'content-type': 'application/json' })
    response.end(body === undefined ? undefined : JSON.stringify(body))
  }
  const refuse = (response: ServerResponse, reason: string) => answer(response, 403, { error: 'refused', reason })

  const route = (request: IncomingMessage, response: ServerResponse, body: Record<string, unknown>) => {
    const path = new URL(request.url ?? '/', 'http://cloud.test').pathname
    const said = `${request.method} ${path}`
    if (said === 'POST /api/device/code') {
      const deviceCode = next('device')
      codes.set(deviceCode, null)
      return answer(response, 200, {
        deviceCode,
        userCode: 'KX4-27Q',
        verificationUri: 'http://cloud.test/device',
        verificationUriComplete: 'http://cloud.test/device?code=KX4-27Q',
        expiresIn: 600,
        interval: 1,
      })
    }
    if (said === 'POST /api/token') {
      if (typeof body.deviceCode === 'string') {
        const person = codes.get(body.deviceCode)
        if (person === undefined) return refuse(response, 'expired_token')
        if (person === null) return refuse(response, 'authorization_pending')
        codes.delete(body.deviceCode)
        const session: Session = {
          id: next('ses'),
          person,
          access: next('access'),
          refresh: next('refresh'),
          signedInAt: Date.now(),
          ended: false,
        }
        sessions.push(session)
        return answer(response, 200, tokensOf(session))
      }
      const session = sessions.find((one) => one.refresh === body.refreshToken)
      if (session === undefined) return refuse(response, 'unknown_token')
      if (session.ended) return refuse(response, 'session_ended')
      session.access = next('access')
      session.refresh = next('refresh')
      return answer(response, 200, tokensOf(session))
    }
    if (path.startsWith('/api/avatars/')) return answer(response, 404)
    const session = sessionOf(request)
    if (session === null) return answer(response, 401)
    const me = people.get(session.person)
    if (me === undefined) return answer(response, 401)
    switch (said) {
      case 'GET /api/me':
        return answer(response, 200, { ...me, avatar: null, createdAt: '2026-12-01T09:00:00.000Z', session: { id: session.id } })
      case 'GET /api/me/sign-in-methods':
        return answer(response, 200, { email: me.email, passkeys: [], providers: [] })
      case 'GET /api/me/sessions':
        return answer(
          response,
          200,
          sessions
            .filter((one) => one.person === me.id && !one.ended)
            .map((one) => ({
              id: one.id,
              via: 'app',
              device: 'Mara’s MacBook Pro',
              method: 'email_code',
              signedInAt: new Date(one.signedInAt).toISOString(),
              lastSeenAt: new Date(one.signedInAt).toISOString(),
              current: one.id === session.id,
            })),
        )
      case 'POST /api/me/deletion':
        // With no passkey to confirm by, a sign-in from the last ten minutes is the proof.
        if (Date.now() - session.signedInAt > TEN_MINUTES) return refuse(response, 'add_a_passkey')
        me.deletion = { requestedAt: new Date().toISOString(), dueAt: new Date(Date.now() + 30 * 24 * 60 * 60 * 1000).toISOString() }
        return answer(response, 200, me.deletion)
      case 'DELETE /api/me/deletion':
        if (me.deletion === null) return refuse(response, 'not_found')
        me.deletion = null
        return answer(response, 204)
      case 'POST /api/sign-out':
        session.ended = true
        signOuts += 1
        return answer(response, 204)
      default: {
        const keyFor = /^PUT \/api\/me\/computers\/([^/]+)\/relay-key$/.exec(said)?.[1]
        if (keyFor !== undefined && typeof body.key === 'string') {
          relayKeys.set(keyFor, body.key)
          return answer(response, 200, {})
        }
        if (/^POST \/api\/me\/computers\/[^/]+\/relay-pass$/.test(said)) {
          passesAsked += 1
          const refusal = passRefusals.shift()
          if (refusal !== undefined) return refuse(response, refusal)
          return answer(response, 503, { error: 'unavailable', reason: 'service_unavailable' })
        }
        const ended = /^DELETE \/api\/me\/sessions\/(.+)$/.exec(said)?.[1]
        const place = sessions.find((one) => one.id === ended && one.person === me.id)
        if (place === undefined) return refuse(response, 'not_found')
        place.ended = true
        return answer(response, 204)
      }
    }
  }

  const server = createServer((request, response) => {
    heard.push(`${request.method} ${new URL(request.url ?? '/', 'http://cloud.test').pathname}`)
    let text = ''
    request.on('data', (chunk: Buffer) => {
      text += chunk.toString()
    })
    request.on('end', () => {
      let body: Record<string, unknown> = {}
      try {
        body = text === '' ? {} : (JSON.parse(text) as Record<string, unknown>)
      } catch {
        // Raw bytes, as a picture is sent.
      }
      route(request, response, body)
    })
  })
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
  const { port } = server.address() as AddressInfo

  return {
    origin: `http://127.0.0.1:${port}`,
    /** The person confirms the code shown in their browser, signed in there as `person`. */
    confirm: (person: CloudPerson) => {
      if (!people.has(person.id)) people.set(person.id, { ...person, deletion: null })
      for (const [code, who] of codes) if (who === null) codes.set(code, person.id)
    },
    /** Every sign-in so far is older than ten minutes. */
    age: () => {
      for (const session of sessions) session.signedInAt -= TEN_MINUTES + 60_000
    },
    deletionOf: (person: string) => people.get(person)?.deletion ?? null,
    signOuts: () => signOuts,
    /** How many computers' relay keys the account has, and how often a relay pass was asked for. */
    relayKeys: () => relayKeys.size,
    passesAsked: () => passesAsked,
    /** The next relay pass is refused, as the cloud refuses it: `home_removed` where this computer was unlinked. */
    refusePass: (reason: string) => void passRefusals.push(reason),
    /** Every call made of it so far, as `METHOD /path`. */
    heard: (): ReadonlyArray<string> => [...heard],
    close: () => new Promise<void>((resolve) => server.close(() => resolve())),
  }
}
