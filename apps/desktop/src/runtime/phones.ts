import { execFile } from 'node:child_process'
import { X509Certificate } from 'node:crypto'
import { hostname } from 'node:os'
import { join } from 'node:path'

import { type ApiError, codedError, type CodeOf } from '@althar/contracts'
import type { Host } from '@althar/runtime/host'
import { readPrivate, writePrivate } from '@althar/runtime/privateFiles'
import { selfSignedCertificate } from '@althar/transport-node'
import { Clock, Effect, Exit, Scope, Semaphore } from 'effect'
import { said } from '../startup/language'

/*
 * Letting phones in to This Mac's home (Settings › Computers, Pair a phone):
 * the runtime's HTTPS listener, the one althar-host opens on a server, on the
 * Mac's own Bonjour name on the local network, with a certificate the Mac
 * makes itself. A phone trusts it by its key's pin, so the key is made once
 * and kept: re-pairing is never needed. The certificate is short-lived, as
 * iOS asks of a name that isn't .local, and made again from the same key
 * months before it ends. Whether phones are let in is kept too, so it holds
 * across restarts. Every connection still proves a paired device's key
 * before it can do anything; the only thing open to anyone is completing a
 * pairing with a live code.
 */

export const PHONE_PORT = 6769
/** Tests name where phones reach the Mac themselves: a .local name may not resolve on CI, and port 6769 may be taken. */
const hostHere = Effect.promise(async () => process.env.ALTHAR_PHONE_HOST ?? localName(await bonjourName()))
const portHere = () => Number.parseInt(process.env.ALTHAR_PHONE_PORT ?? '', 10) || PHONE_PORT
const SETTING = 'phones.json'
const TLS = 'phones-tls.json'

/**
 * The name Bonjour publishes for this Mac (System Settings › General › Sharing,
 * Local hostname), which is what a phone on the Wi-Fi resolves; the configured
 * hostname may be another name entirely (studio.example.com). Elsewhere, or
 * where it can't be read, the hostname.
 */
export const bonjourName = () =>
  process.platform !== 'darwin'
    ? Promise.resolve(hostname())
    : new Promise<string>((resolve) =>
        execFile('/usr/sbin/scutil', ['--get', 'LocalHostName'], { timeout: 2_000 }, (error, out) => {
          const name = String(out).trim()
          resolve(error === null && name !== '' ? name : hostname())
        }),
      )

/** The Mac's name on the local network, from its Bonjour name: `studio-mac.local`. */
export const localName = (name = hostname()) => {
  const bare = name
    .replace(/\.local\.?$/i, '')
    .replace(/[^A-Za-z0-9-]/g, '-')
    .replace(/^-+|-+$/g, '')
  return `${bare === '' ? 'althar' : bare}.local`.toLowerCase()
}

/** Phones not let in or shut out as asked, by why, by the reason a client released before codes knows it by. */
const failed = (why: Exclude<CodeOf<'PhonesRefused'>['why'], 'unknown'>, said?: string): ApiError =>
  codedError({ _tag: 'PhonesRefused', why }, { reason: 'PhonesCantReach', ...(said === undefined ? {} : { said }) })

const readJson = (path: string) =>
  Effect.promise(async () => {
    const bytes = await readPrivate(path, 64 * 1024).catch(() => null)
    if (bytes === null) return undefined
    try {
      return JSON.parse(bytes.toString('utf8')) as unknown
    } catch {
      return undefined
    }
  })

/** Whether phones are let in, as kept across restarts. */
export const savedSetting = (profile: string) =>
  readJson(join(profile, SETTING)).pipe(
    Effect.map((setting) => typeof setting === 'object' && setting !== null && 'on' in setting && setting.on === true),
  )

/** Keeps whether phones are let in; fails where it couldn't, so nothing claims a setting that won't hold. */
export const keepSetting = (profile: string, on: boolean) =>
  Effect.tryPromise({
    try: async () => {
      if (!(await writePrivate(join(profile, SETTING), JSON.stringify({ on }), true))) throw new Error('not written')
    },
    catch: () => failed('unsaved'),
  })

const DAY = 24 * 60 * 60_000
/** A certificate is made again once it ends within this: months ahead, so one a phone last saw is still good meanwhile. */
const RENEW_WITHIN = 120 * DAY
/** How long iOS lets any TLS server certificate last, which App Transport Security holds a name that isn't .local to. */
const IOS_MOST = 825 * DAY
/** How often a running home looks whether its certificate is due. */
const RENEWAL_LOOK = '12 hours'

/** The certificate and key phones reach the home with, and the name it was made for. */
export interface KeptTls {
  readonly name: string
  /** PEM. */
  readonly certificate: string
  /** PKCS #8 PEM. */
  readonly key: string
}

/**
 * Whether the kept certificate is made again: for another name, once it ends within `RENEW_WITHIN`, or where it lasts
 * longer than iOS lets a name that isn't .local. One made before certificates were short-lived runs into 2049: a .local
 * name keeps it, as iOS asks nothing of its length there and a phone released before pins went by the key trusted its
 * bytes; any other name never reached an iPhone with it.
 */
export const tlsDue = (kept: KeptTls, name: string, now: number) => {
  if (kept.name !== name) return true
  try {
    const certificate = new X509Certificate(kept.certificate)
    const from = Date.parse(certificate.validFrom)
    const to = Date.parse(certificate.validTo)
    return to - now <= RENEW_WITHIN || (to - from > IOS_MOST && !/\.local$/i.test(name))
  } catch {
    return true
  }
}

/** The kept key and certificate, made the first time; the certificate is made again from the key as `tlsDue` says. */
export const tlsFor = (profile: string, name: string) =>
  Effect.gen(function* () {
    const kept = yield* readJson(join(profile, TLS))
    const was =
      typeof kept === 'object' &&
      kept !== null &&
      'key' in kept &&
      'certificate' in kept &&
      'name' in kept &&
      typeof kept.key === 'string' &&
      typeof kept.certificate === 'string' &&
      typeof kept.name === 'string'
        ? { name: kept.name, certificate: kept.certificate, key: kept.key }
        : undefined
    const now = yield* Clock.currentTimeMillis
    if (was !== undefined && !tlsDue(was, name, now)) return was
    const made = selfSignedCertificate(`Althar on ${name}`, [name, 'localhost'], now, was?.key)
    const next: KeptTls = { name, ...made }
    yield* Effect.tryPromise({
      try: () => writePrivate(join(profile, TLS), JSON.stringify(next), true),
      catch: () => failed('certificate'),
    })
    return next
  })

/** What is told a certificate made again while the home runs: its listener for phones, and its relay's door. */
export type TlsRenewed = (renewed: KeptTls) => Effect.Effect<void>

/**
 * The certificate and key phones pinned, at this Mac's name now, for the listener and the relayed door alike: made
 * again before it ends while the app runs, looked at every `RENEWAL_LOOK`, and each made again told to `renewed`.
 */
export const phonesTls = (profile: string) =>
  Effect.gen(function* () {
    let served: string | undefined
    const told = new Set<TlsRenewed>()
    // One at a time, so a listener opening as the loop looks doesn't make two; told after, as a listener told may open again.
    const one = yield* Semaphore.make(1)
    const here = Effect.gen(function* () {
      const { tls, was } = yield* one.withPermits(1)(
        Effect.gen(function* () {
          const tls = yield* tlsFor(profile, yield* hostHere)
          const was = served
          served = tls.certificate
          return { tls, was }
        }),
      )
      if (was !== undefined && was !== tls.certificate) for (const tell of told) yield* tell(tls)
      return tls
    })
    yield* Effect.forkScoped(
      Effect.forever(
        Effect.sleep(RENEWAL_LOOK).pipe(
          // Only once something serves it: until then the listener or the relay makes it afresh as it opens.
          Effect.andThen(Effect.suspend(() => (served === undefined ? Effect.void : here))),
          Effect.catch((error) => Effect.logWarning('The certificate for phones could not be made again', error.message)),
        ),
      ),
    )
    return {
      here,
      renewed: (tell: TlsRenewed) => Effect.sync(() => void told.add(tell)),
    }
  })

export type PhonesTls = Effect.Success<ReturnType<typeof phonesTls>>

/** The home's listener for phones, open. */
type NetworkListener = Effect.Success<ReturnType<Host['listenNetwork']>>

/**
 * Lets a window switch phones in and out of the runtime's home, and opens the
 * listener at once where the person had let them in before.
 */
export const phonesIn = (profile: string, host: Host, tls: PhonesTls) =>
  Effect.gen(function* () {
    let open: { readonly scope: Scope.Closeable; readonly name: string; readonly listener: NetworkListener } | undefined
    const close = Effect.suspend(() => {
      const was = open
      open = undefined
      return was === undefined ? Effect.void : Scope.close(was.scope, Exit.void)
    })
    const start = Effect.gen(function* () {
      if (open !== undefined) return
      const kept = yield* tls.here
      const name = kept.name
      const port = portHere()
      const scope = yield* Scope.make()
      const listener = yield* host
        .listenNetwork({
          origin: `https://${name}:${port}`,
          address: '0.0.0.0',
          port,
          certificate: Buffer.from(kept.certificate),
          key: Buffer.from(kept.key),
          version: process.env.ALTHAR_APP_VERSION ?? '0.0.0',
        })
        .pipe(
          Scope.provide(scope),
          Effect.tapError(() => Scope.close(scope, Exit.void)),
          Effect.mapError(() => failed('port_taken', said().phones.portTaken(port))),
        )
      open = { scope, name, listener }
    })
    // A certificate made again for the same name is served at once, connections open keeping theirs; one for a new name
    // (the Mac renamed) opens the listener again at it.
    yield* tls.renewed((renewed) =>
      Effect.suspend(() => {
        if (open === undefined) return Effect.void
        if (open.name !== renewed.name) return Effect.andThen(close, start)
        return open.listener.useCertificate({ certificate: Buffer.from(renewed.certificate), key: Buffer.from(renewed.key) })
      }).pipe(Effect.catch((error) => Effect.logWarning('Phones are not served the certificate made again', error.message))),
    )
    const change = (on: boolean) =>
      on
        ? start.pipe(
            Effect.andThen(keepSetting(profile, true)),
            Effect.tapError(() => close),
          )
        : close.pipe(
            Effect.andThen(keepSetting(profile, false)),
            Effect.mapError(() => failed('shut_unsaved')),
          )
    const wasOn = yield* savedSetting(profile)
    yield* host.phones(change, wasOn)
    if (wasOn) yield* start.pipe(Effect.catch((error) => Effect.logWarning('Phones could not be let in', error.message)))
    yield* Effect.addFinalizer(() => close)
  })
