import { execFile } from 'node:child_process'
import { X509Certificate } from 'node:crypto'
import { hostname } from 'node:os'
import { join } from 'node:path'

import { type ApiError, codedError, type CodeOf } from '@althar/contracts'
import type { Host } from '@althar/runtime/host'
import { readPrivate, writePrivate } from '@althar/runtime/privateFiles'
import { authoritySignedCertificate, newAuthority, selfSignedCertificate } from '@althar/transport-node'
import { deviceWords } from '@althar/ui/device'
import { Clock, Effect, Exit, Scope, Semaphore } from 'effect'
import { said } from '../startup/language'

/*
 * Letting phones in to This Mac's workspace (Settings › Computers, Pair a phone):
 * the runtime's HTTPS listener, the one althar-host opens on a server, on the
 * Mac's own Bonjour name on the local network, with a certificate the Mac
 * makes itself. A phone checks its key's pin, so the key is made once and
 * kept: re-pairing is never needed. At a name that isn't .local the Mac is its
 * own certificate authority, made once and kept beside the key, which a phone
 * takes as its root: the certificate it signs is short-lived, as iOS asks
 * there, and made again from the same key months before it ends. Whether
 * phones are let in is kept too, so it holds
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

/** The certificate and key phones reach the home with, the name it was made for, and the authority that signs it. */
export interface KeptTls {
  readonly name: string
  /** PEM. */
  readonly certificate: string
  /** PKCS #8 PEM. */
  readonly key: string
  /**
   * The home's own authority for phones and other clients, its certificate and key (PEM), once a name that isn't .local
   * asked for it: kept from then on, whatever the name, so a client that took it as its root still connects. A sibling
   * of the workers' authority, never the same one.
   */
  readonly authority?: { readonly certificate: string; readonly key: string }
  /**
   * Names it was made for before, at names that aren't .local, newest first: the authority's certificate still names
   * them, so a client paired at one, reaching the home through the relay after the name changed, still finds it named.
   */
  readonly names?: ReadonlyArray<string>
}

/** How many earlier names a certificate keeps naming. */
const NAMES_KEPT = 8

/** Whether a name is one iOS asks nothing of a certificate's length at: a .local one, which App Transport Security exempts. */
const localOnly = (name: string) => /\.local$/i.test(name)

/** Whether a certificate is signed by the kept authority. */
const signedBy = (certificate: X509Certificate, authority: KeptTls['authority']) => {
  if (authority === undefined) return false
  const issuer = new X509Certificate(authority.certificate)
  return certificate.checkIssued(issuer) && certificate.verify(issuer.publicKey)
}

/**
 * Whether the kept certificate is made again: for another name, once it ends within `RENEW_WITHIN`, or, at a name that
 * isn't .local, where it lasts longer than iOS lets one there or isn't the kept authority's.
 *
 * At a .local name it lasts into 2049, as it always has, self-signed, or the authority's where an earlier name made
 * one: iOS asks nothing of its length there, and a
 * client released before the home's authority trusts the certificate it paired with by its bytes, so one made again
 * would turn it away. The authority's short-lived certificates go where iOS needs them, any other name, where a
 * certificate into 2049 never reached an iPhone; .local follows once every client in use takes the authority.
 */
export const tlsDue = (kept: KeptTls, name: string, now: number) => {
  if (kept.name !== name) return true
  try {
    const certificate = new X509Certificate(kept.certificate)
    const from = Date.parse(certificate.validFrom)
    const to = Date.parse(certificate.validTo)
    if (to - now <= RENEW_WITHIN) return true
    return !localOnly(name) && (to - from > IOS_MOST || !signedBy(certificate, kept.authority))
  } catch {
    return true
  }
}

/** The earlier names kept in what was read, where they are names. */
const namesIn = (kept: object): KeptTls['names'] => {
  const names = Reflect.get(kept, 'names') as unknown
  return Array.isArray(names) && names.every((one) => typeof one === 'string') ? names.slice(0, NAMES_KEPT) : undefined
}

/** The authority kept in what was read, where it is whole. */
const authorityIn = (kept: object): KeptTls['authority'] => {
  const authority = Reflect.get(kept, 'authority') as unknown
  if (typeof authority !== 'object' || authority === null) return undefined
  const certificate = Reflect.get(authority, 'certificate') as unknown
  const key = Reflect.get(authority, 'key') as unknown
  return typeof certificate === 'string' && typeof key === 'string' ? { certificate, key } : undefined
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
        ? {
            name: kept.name,
            certificate: kept.certificate,
            key: kept.key,
            ...withAuthority(authorityIn(kept)),
            ...withNames(namesIn(kept)),
          }
        : undefined
    const now = yield* Clock.currentTimeMillis
    if (was !== undefined && !tlsDue(was, name, now)) return was
    const title = `Althar on ${name}`
    // The names it was made for before, the one it had last first, but this one.
    const earlier = [...new Set(was === undefined ? [] : [was.name, ...(was.names ?? [])])]
      .filter((one) => one !== name && !localOnly(one))
      .slice(0, NAMES_KEPT)
    if (localOnly(name)) {
      // Into 2049 at .local, as ever. A home that has had an authority, at a name before, has it sign this one too, still
      // naming those names: a client paired at one, reaching it through the relay, still trusts it.
      const made =
        was?.authority === undefined
          ? selfSignedCertificate(title, [name, 'localhost'], now, was?.key)
          : authoritySignedCertificate(title, [name, ...earlier, 'localhost'], now, was.authority, was.key, 'long')
      const next: KeptTls = { name, ...made, ...withAuthority(was?.authority), ...withNames(earlier) }
      yield* keepTls(profile, next)
      return next
    }
    const authority = was?.authority ?? newAuthority('Althar workspace clients', now)
    const hosts = [name, ...earlier, 'localhost']
    const next: KeptTls = {
      name,
      ...authoritySignedCertificate(title, hosts, now, authority, was?.key),
      authority,
      ...withNames(earlier),
    }
    yield* keepTls(profile, next)
    return next
  })

const withAuthority = (authority: KeptTls['authority']) => (authority === undefined ? {} : { authority })
const withNames = (names: KeptTls['names']) => (names === undefined || names.length === 0 ? {} : { names })

const keepTls = (profile: string, next: KeptTls) =>
  Effect.tryPromise({
    try: () => writePrivate(join(profile, TLS), JSON.stringify(next), true),
    catch: () => failed('certificate'),
  })

/**
 * What is told the certificate to serve, each time the home looks: its listener for phones, and its relay's door. Each
 * keeps the one it serves and takes this one where it differs, so one it missed or failed to take, it takes next time.
 */
export type TlsToServe = (current: KeptTls) => Effect.Effect<void>

/**
 * The certificate and key phones pinned, at this Mac's name now, for the listener and the relayed door alike: made
 * again before it ends while the app runs, looked at every `RENEWAL_LOOK`, and told each time to what serves it.
 */
export const phonesTls = (profile: string) =>
  Effect.gen(function* () {
    let asked = false
    const told = new Set<TlsToServe>()
    // One at a time, so a listener opening as the home looks doesn't make two.
    const one = yield* Semaphore.make(1)
    const here = one.withPermits(1)(
      Effect.gen(function* () {
        asked = true
        return yield* tlsFor(profile, yield* hostHere)
      }),
    )
    // Told only here, never as `here` makes one again: what serves it may be opening, and asking it, at that moment.
    const look = Effect.gen(function* () {
      const current = yield* here
      for (const tell of told) yield* tell(current)
    })
    yield* Effect.forkScoped(
      Effect.forever(
        Effect.sleep(RENEWAL_LOOK).pipe(
          // Only once something serves it: until then the listener or the relay makes it afresh as it opens.
          Effect.andThen(Effect.suspend(() => (asked ? look : Effect.void))),
          Effect.catch((error) => Effect.logWarning('The certificate for phones could not be made again', error.message)),
        ),
      ),
    )
    return {
      here,
      serving: (tell: TlsToServe) => Effect.sync(() => void told.add(tell)),
    }
  })

export type PhonesTls = Effect.Success<ReturnType<typeof phonesTls>>

/** The home's listener for phones, open. */
type NetworkListener = Effect.Success<ReturnType<Host['listenNetwork']>>

/**
 * What the listener serves of what is kept, and the authority pairing codes carry, where it signed the certificate: one
 * kept from a name that wasn't .local, beside a .local home's own certificate, is no root of it.
 */
export const served = (kept: KeptTls) => ({
  certificate: Buffer.from(kept.certificate),
  key: Buffer.from(kept.key),
  ...(kept.authority === undefined || !signedBy(new X509Certificate(kept.certificate), kept.authority)
    ? {}
    : { authority: Buffer.from(kept.authority.certificate) }),
})

/**
 * Lets a window switch phones in and out of the runtime's workspace, and opens the
 * listener at once where the person had let them in before.
 */
export const phonesIn = (profile: string, host: Host, tls: PhonesTls) =>
  Effect.gen(function* () {
    let open: { readonly scope: Scope.Closeable; readonly name: string; readonly listener: NetworkListener; installed: string } | undefined
    /**
     * Whether phones are let in, as the person last set it: while it is, each look opens the listener where it isn't
     * open, as after it couldn't open again at a new name.
     */
    let wanted = false
    // The switch and the certificate served one at a time, so neither opens a listener the other has just shut.
    const one = yield* Semaphore.make(1)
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
          ...served(kept),
          version: process.env.ALTHAR_APP_VERSION ?? '0.0.0',
        })
        .pipe(
          Scope.provide(scope),
          Effect.tapError(() => Scope.close(scope, Exit.void)),
          Effect.mapError(() => failed('port_taken', said().phones.portTaken(port, deviceWords(process.platform).this))),
        )
      open = { scope, name, listener, installed: kept.certificate }
    })
    // The certificate made again for the same name is served at once, connections open keeping theirs; one for a new
    // name (the Mac renamed) opens the listener again at it, while phones are still wanted.
    yield* tls.serving((current) =>
      one
        .withPermits(1)(
          Effect.suspend(() => {
            const was = open
            if (!wanted) return Effect.void
            // Wanted and not open, as where it couldn't open again at a new name or as the app started: tried again.
            if (was === undefined) return start
            if (was.name !== current.name) return Effect.andThen(close, start)
            if (was.installed === current.certificate) return Effect.void
            return was.listener
              .useCertificate(served(current))
              .pipe(Effect.tap(() => Effect.sync(() => void (was.installed = current.certificate))))
          }),
        )
        .pipe(Effect.catch((error) => Effect.logWarning('Phones are not served the certificate made again', error.message))),
    )
    const change = (on: boolean) =>
      one.withPermits(1)(
        Effect.suspend(() => {
          // Wanted once let in, so a listener that fails to open as asked isn't opened later behind the person's back;
          // not wanted at once as they let phones out.
          if (!on) wanted = false
          return on
            ? start.pipe(
                Effect.andThen(keepSetting(profile, true)),
                Effect.tap(() => Effect.sync(() => void (wanted = true))),
                Effect.tapError(() => close),
              )
            : close.pipe(
                Effect.andThen(keepSetting(profile, false)),
                Effect.mapError(() => failed('shut_unsaved')),
              )
        }),
      )
    const wasOn = yield* savedSetting(profile)
    yield* host.phones(change, wasOn)
    if (wasOn)
      yield* one
        .withPermits(1)(
          Effect.suspend(() => {
            wanted = true
            return start
          }),
        )
        .pipe(Effect.catch((error) => Effect.logWarning('Phones could not be let in', error.message)))
    yield* Effect.addFinalizer(() => close)
  })
