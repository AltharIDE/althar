import { createPublicKey, verify } from 'node:crypto'
import { createServer, type IncomingMessage } from 'node:http'
import type { AddressInfo } from 'node:net'

/*
 * Althar Cloud, faked on this computer for a run, as its account API answers: signing in by a code a scenario confirms in the
 * browser's place; sessions whose tokens rotate as they are renewed; who is signed in, their picture, ways in, places and
 * deletion; and a computer's relay key and pass, which it fails to give, so no link to a relay is dialled. It keeps each call it
 * was made, with what signs it checked against the device key that began the sign-in, so a scenario compares them. Its times stand
 * still, as the runtime's do, and its tokens are counted, no one's.
 */

/** What a scenario has the cloud do, or stand as, from here on. */
export type CloudAct =
  /** The person confirms the code shown, signed in in their browser as this one. */
  | { readonly confirms: 'mara' | 'lena' }
  /** Each poll, or each renewal, is refused so, or no more. */
  | { readonly polls: string | null }
  | { readonly renews: string | null }
  /** The tokens there are now are turned down once. */
  | { readonly turnsDown: number }
  /** The person proved it is them. */
  | { readonly confirmed: boolean }
  /** Every call about the account is answered with this status and reason, or no more. */
  | { readonly fails: { readonly status: number; readonly reason?: string } | null }
  /** What the person changed elsewhere. */
  | { readonly now: Readonly<Record<string, unknown>> }

const AT = '2026-12-01T09:00:00.000Z'
const DUE = '2026-12-31T09:00:00.000Z'
const PEOPLE = {
  mara: { id: 'act_1', name: 'Mara Okafor', handle: 'mara', email: 'mara@kestrel.dev' },
  lena: { id: 'act_2', name: 'Lena Brandt', handle: 'lena', email: 'lena@kestrel.dev' },
} as const

interface Session {
  readonly id: string
  readonly person: string
  pair: number
  ended: boolean
}

interface Heard {
  readonly said: string
  readonly token?: string
  readonly body?: unknown
  readonly signed?: boolean
}

interface Answer {
  readonly status: number
  readonly json?: unknown
  readonly picture?: Uint8Array
}

const answers = (json: unknown): Answer => ({ status: 200, json })
const refuses = (reason: string): Answer => ({ status: 403, json: { error: 'refused', reason } })
const DONE: Answer = { status: 204 }
const TURNED_DOWN: Answer = { status: 401 }

/** Whether a device's key signed this. */
const signs = (publicKey: string, message: string, signature: unknown) =>
  verify(
    null,
    Buffer.from(message),
    createPublicKey({ key: { kty: 'OKP', crv: 'Ed25519', x: publicKey }, format: 'jwk' }),
    Buffer.from(String(signature), 'base64url'),
  )

const read = async (request: IncomingMessage) => {
  const parts: Array<Buffer> = []
  for await (const part of request) parts.push(part as Buffer)
  return Buffer.concat(parts)
}

export interface CloudHere {
  readonly origin: string
  readonly act: (act: CloudAct) => void
  /** Every call made of it since this was last asked, in the order they came: the relay's last, which it asks beside the rest. */
  readonly heard: () => ReadonlyArray<Heard>
  /** Waits until nothing has been asked of it for a while: the relay asks beside what is settled for, in its own time. */
  readonly quiet: () => Promise<void>
  readonly close: () => Promise<void>
}

/** How long nothing is asked before it counts as quiet, in milliseconds, and how long that is waited for. */
const QUIET = 400
const QUIET_WITHIN = 20_000

export const cloudHere = async (): Promise<CloudHere> => {
  const people = new Map<string, Record<string, unknown>>(
    Object.values(PEOPLE).map((person) => [person.id, { ...person, avatar: null, createdAt: AT, deletion: null }]),
  )
  const sessions: Array<Session> = []
  let heard: Array<Heard> = []
  let askedAt = 0
  let deviceKey = ''
  let confirmed: string | null = null
  let made = 0
  let pictures = 0
  let turnsDown = 0
  let proven = false
  let polls: string | null = null
  let renews: string | null = null
  let fails: { readonly status: number; readonly reason?: string } | null = null

  const tokensOf = (session: Session) =>
    answers({
      accessToken: `access ${session.id} ${session.pair}`,
      refreshToken: `refresh ${session.id} ${session.pair}`,
      expiresIn: 600,
      person: session.person,
      session: session.id,
      device: 'dev_1',
    })

  const token = (body: Record<string, unknown>): Answer => {
    if (body.deviceCode !== undefined) {
      if (polls !== null) return refuses(polls)
      if (confirmed === null) return refuses('authorization_pending')
      const session = { id: `ses_${(made += 1)}`, person: confirmed, pair: 1, ended: false }
      confirmed = null
      sessions.push(session)
      return tokensOf(session)
    }
    if (renews !== null) return refuses(renews)
    const session = sessions.find((one) => body.refreshToken === `refresh ${one.id} ${one.pair}`)
    if (session === undefined) return refuses('token_reused')
    if (session.ended) return refuses('session_ended')
    session.pair += 1
    return tokensOf(session)
  }

  const route = (said: string, bearer: string | undefined, body: Record<string, unknown>, bytes: Buffer): Answer => {
    const [, path = ''] = said.split(' ')
    if (said === 'POST /api/device/code')
      return answers({
        deviceCode: 'made-up-device-code',
        userCode: 'KX4-27Q',
        verificationUri: 'https://cloud.test/device',
        verificationUriComplete: 'https://cloud.test/device?code=KX4-27Q',
        expiresIn: 600,
        interval: 1,
      })
    if (said === 'POST /api/token') return token(body)
    if (path.startsWith('/api/avatars/')) return { status: 200, picture: Buffer.from([0x89, 0x50, 0x4e, 0x47]) }
    if (fails !== null) return { status: fails.status, json: fails.reason === undefined ? undefined : { reason: fails.reason } }
    if (turnsDown > 0) {
      turnsDown -= 1
      return TURNED_DOWN
    }
    const session = sessions.find((one) => !one.ended && bearer === `Bearer access ${one.id} ${one.pair}`)
    const me = session === undefined ? undefined : people.get(session.person)
    if (session === undefined || me === undefined) return TURNED_DOWN
    const ended = /^DELETE \/api\/me\/sessions\/(.+)$/.exec(said)?.[1]
    if (ended !== undefined) {
      const place = sessions.find((one) => one.id === ended && !one.ended)
      if (place === undefined) return refuses('not_found')
      place.ended = true
      return DONE
    }
    switch (said) {
      case 'GET /api/me':
        return answers({ ...me, session: { id: session.id } })
      case 'PATCH /api/me': {
        const handle = typeof body.handle === 'string' ? body.handle.trim().toLowerCase() : undefined
        if (handle === 'admin') return refuses('handle_taken')
        if (handle?.includes(' ') === true) return refuses('malformed_handle')
        if (typeof body.name === 'string' && body.name.trim() === '') return refuses('malformed_name')
        if (typeof body.name === 'string') me.name = body.name.trim()
        if (handle !== undefined) me.handle = handle
        const { deletion: _deletion, ...profile } = me
        return answers(profile)
      }
      case 'PUT /api/me/avatar':
        if (bytes.length < 4) return { status: 422 }
        me.avatar = `avt_${(pictures += 1)}`
        return answers({ avatar: me.avatar })
      case 'DELETE /api/me/avatar':
        me.avatar = null
        return DONE
      case 'GET /api/me/sign-in-methods':
        return answers({
          email: me.email,
          passkeys: [
            { credentialId: 'cred_1', name: 'iCloud Keychain', createdAt: AT, lastUsedAt: null },
            { credentialId: 'cred/2', name: 'A key', createdAt: AT, lastUsedAt: AT },
          ],
          providers: ['github', 'gitlab'].map((provider) => ({ provider, linkedAt: AT })),
        })
      case 'GET /api/me/sessions':
        return answers(
          [
            ...sessions
              .filter((one) => !one.ended && one.person === session.person)
              .map((one) => ({ id: one.id, via: 'app', device: 'A computer', method: 'passkey', current: one === session })),
            { id: 'ses_browser', via: 'browser', device: null, method: 'saml', current: false },
            { id: 'ses_new', via: 'watch', device: 'A watch', method: 'email_code', current: false },
          ].map((place) => ({ ...place, signedInAt: AT, lastSeenAt: AT })),
        )
      case 'DELETE /api/me/passkeys/cred%2F2':
      case 'DELETE /api/me/providers/github':
        return proven ? DONE : refuses('confirm_it_is_you')
      case 'POST /api/me/confirm/options':
        return answers({ ceremony: 'cer_1', options: {}, url: 'https://cloud.test/confirm?ceremony=cer_1' })
      case 'POST /api/me/deletion':
        if (!proven) return refuses('add_a_passkey')
        me.deletion = { requestedAt: AT, dueAt: DUE }
        return answers(me.deletion)
      case 'DELETE /api/me/deletion':
        if (me.deletion === null) return refuses('not_found')
        me.deletion = null
        return DONE
      case 'POST /api/sign-out':
        session.ended = true
        return DONE
      default:
        if (/^PUT \/api\/me\/computers\/[^/]+\/relay-key$/.test(said)) return answers({})
        return { status: 503, json: { error: 'unavailable', reason: 'service_unavailable' } }
    }
  }

  const server = createServer((request, response) => {
    askedAt = performance.now()
    void read(request).then((bytes) => {
      const said = `${request.method} ${request.url}`
      const isJson = request.headers['content-type'] === 'application/json'
      const { signature, ...body } = isJson ? (JSON.parse(bytes.toString()) as Record<string, unknown>) : {}
      const { device } = body as { readonly device?: { readonly publicKey: string } }
      if (device !== undefined) {
        deviceKey = device.publicKey
        // Its own at random in each runtime.
        body.device = { ...device, publicKey: `${device.publicKey.length} characters` }
      }
      if (typeof body.key === 'string') body.key = `${body.key.length} characters`
      const { deviceCode, refreshToken } = body as { readonly deviceCode?: string; readonly refreshToken?: string }
      const signed = deviceCode === undefined ? `refresh.v1\n${refreshToken}` : `device.v1\n${deviceCode}`
      const { authorization } = request.headers
      heard.push({
        said,
        ...(authorization === undefined ? {} : { token: authorization }),
        ...(isJson ? { body } : bytes.length === 0 ? {} : { body: `${request.headers['content-type']}, ${bytes.length} bytes` }),
        ...(signature === undefined ? {} : { signed: signs(deviceKey, `althar.cloud.${signed}`, signature) }),
      })
      const { status, json, picture } = route(said, authorization, body, bytes)
      if (picture !== undefined) return response.writeHead(status, { 'content-type': 'image/png' }).end(picture)
      if (json === undefined) return response.writeHead(status).end()
      return response.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(json))
    })
  })
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
  return {
    origin: `http://127.0.0.1:${(server.address() as AddressInfo).port}`,
    act: (act) => {
      if ('confirms' in act) confirmed = PEOPLE[act.confirms].id
      if ('polls' in act) polls = act.polls
      if ('renews' in act) renews = act.renews
      if ('turnsDown' in act) turnsDown = act.turnsDown
      if ('confirmed' in act) proven = act.confirmed
      if ('fails' in act) fails = act.fails
      if ('now' in act) for (const me of people.values()) Object.assign(me, act.now)
    },
    heard: () => {
      const all = heard
      heard = []
      const forRelay = ({ said }: Heard) => said.includes('/api/me/computers/')
      return [...all.filter((one) => !forRelay(one)), ...all.filter(forRelay)]
    },
    quiet: async () => {
      const from = performance.now()
      for (let now = from; now - Math.max(askedAt, from) < QUIET && now - from < QUIET_WITHIN; now = performance.now())
        await new Promise((resolve) => setTimeout(resolve, 20))
    },
    close: () =>
      new Promise((resolve) => {
        server.close(() => resolve())
        server.closeAllConnections()
      }),
  }
}
