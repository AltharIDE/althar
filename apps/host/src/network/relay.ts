import { X509Certificate } from 'node:crypto'
import { realpath } from 'node:fs/promises'
import { isAbsolute } from 'node:path'

import { RELAY_DOMAIN, RelayDomain, SignedRelayPass } from '@althar/contracts'
import { relayKey, type RelayKey } from '@althar/transport-node'
import { Effect, Schema } from 'effect'

import { HostError } from '../config/errors'
import type { HostOptions } from '../config/options'
import { insidePath, readPrivate } from '../config/privateFiles'

/*
 * Phones in through Althar's relay (apps/relay/PROTOCOL.md): the private
 * file `configure-network --relay` names, which says where the workspace's relay
 * pass and relay key are kept, the relay's domain, and, for a self-hosted or
 * test relay, the certificate authority its nodes' certificates come from.
 * Every file is the host user's own, private and outside project storage, as
 * the worker relay's are; the key is outside the profile too.
 */

const RelayConfiguration = Schema.Struct({
  version: Schema.Literal(1),
  /** The signed pass, as Althar Cloud gave it; renewals are written over it. */
  pass: Schema.String,
  /** The relay key: the 32 raw bytes of an Ed25519 private key. */
  key: Schema.String,
  domain: Schema.optional(RelayDomain),
  ca: Schema.optional(Schema.String),
})
export type RelayConfiguration = typeof RelayConfiguration.Type

const PASS_MAX = 16 * 1024
const invalid = (message = 'Choose a private relay file, pass, key and authority, outside project folders, as the host README shows.') =>
  new HostError({ code: 'InvalidConfig', message })
const clean = (path: string) =>
  isAbsolute(path) && !Array.from(path).some((character) => character.charCodeAt(0) < 32 || character.charCodeAt(0) === 127)

/** The pass where it is kept, as JSON: read again for each renewal. */
export const readRelayPassFile = (path: string) =>
  Effect.tryPromise({
    try: async () => {
      const bytes = await readPrivate(path, PASS_MAX, true)
      if (bytes === null) throw invalid('The relay pass file is missing.')
      try {
        const pass: unknown = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes))
        return pass
      } catch {
        throw invalid('The relay pass file isn’t JSON. Write the pass Althar Cloud gave, as it gave it.')
      }
    },
    catch: (error) => (error instanceof HostError ? error : invalid()),
  })

export interface RelayFiles {
  readonly domain: string
  readonly passPath: string
  /** The pass as read, sent on to the relay exactly so. */
  readonly pass: unknown
  readonly key: RelayKey
  readonly ca?: Buffer
}

/**
 * Reads and checks everything the relay file names: that the pass is a pass,
 * for this relay key, and, given `now`, hasn't ended (whose workspace it is, the
 * running workspace checks). Nothing is kept from a file that fails.
 */
export const relayFiles = (options: Pick<HostOptions, 'profile' | 'worktrees'>, path: string, now?: number) =>
  Effect.gen(function* () {
    const read = yield* Effect.tryPromise({
      try: async () => {
        if (!clean(path)) throw invalid()
        const worktrees = await realpath(options.worktrees)
        const profile = await realpath(options.profile)
        if (insidePath(worktrees, await realpath(path))) throw invalid()
        const bytes = await readPrivate(path, 4096, true)
        if (bytes === null) throw invalid('The relay file is missing.')
        let config: RelayConfiguration
        try {
          config = Schema.decodeUnknownSync(RelayConfiguration, { onExcessProperty: 'error' })(
            JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes)),
          )
        } catch {
          throw invalid('The relay file isn’t one this host reads: version 1, pass, key, and optionally domain and ca.')
        }
        for (const file of [config.pass, config.key, ...(config.ca === undefined ? [] : [config.ca])]) {
          if (!clean(file) || insidePath(worktrees, await realpath(file))) throw invalid()
        }
        if (insidePath(profile, await realpath(config.key))) throw invalid('Keep the relay key outside the host profile.')
        const seed = await readPrivate(config.key, 64, true)
        if (seed === null) throw invalid('The relay key file is missing.')
        let key: RelayKey
        try {
          if (seed.length !== 32) throw invalid('The relay key file holds the 32 raw bytes of an Ed25519 private key.')
          key = relayKey(seed)
        } catch (error) {
          throw error instanceof HostError ? error : invalid('This relay key is one no signature can be trusted under. Make a new one.')
        } finally {
          seed.fill(0)
        }
        const ca = config.ca === undefined ? undefined : await readPrivate(config.ca, 64 * 1024, true)
        if (ca === null) throw invalid('The relay authority file is missing.')
        if (ca !== undefined) {
          try {
            if (!new X509Certificate(ca).ca) throw new Error('Not an authority')
          } catch {
            throw invalid('The relay authority file isn’t a certificate authority’s certificate.')
          }
        }
        return { config, key, ...(ca === undefined ? {} : { ca }) }
      },
      catch: (error) => (error instanceof HostError ? error : invalid()),
    })
    const pass = yield* readRelayPassFile(read.config.pass)
    const signed = Schema.decodeUnknownOption(SignedRelayPass)(pass)
    if (signed._tag === 'None')
      return yield* invalid('The relay pass file isn’t a relay pass. Write the pass Althar Cloud gave, as it gave it.')
    if (signed.value.pass.key !== read.key.publicKey) return yield* invalid('This relay pass is for another relay key.')
    if (now !== undefined && Date.parse(signed.value.pass.notAfter) <= now)
      return yield* invalid('This relay pass has ended. Get a new one from Althar Cloud.')
    const files: RelayFiles = {
      domain: read.config.domain ?? RELAY_DOMAIN,
      passPath: read.config.pass,
      pass,
      key: read.key,
      ...(read.ca === undefined ? {} : { ca: read.ca }),
    }
    return files
  })
