import * as fs from 'node:fs/promises'
import { join } from 'node:path'

import type { RegisteredClient } from '@althar/contracts'
import { enrollOwner } from '@althar/runtime/host'
import { apiClient, openLocalConnection, TransportError } from '@althar/transport-node'
import { Effect, Exit } from 'effect'

import { configuredHome } from '../config/configuration'
import { HostError } from '../config/errors'
import type { HostOptions } from '../config/options'
import type { UpdateServices } from '../updates/execute'
import { loadInstallation } from '../updates/store'

/*
 * The person's window made the workspace's owner (docs/decisions/foundations.md, "A paired window is the person on its
 * workspace"), as the window runs it over SSH once it installed or updated the workspace. Its key is enrolled with the
 * workspace's service stopped: no agent runs, and nothing but this has the store, which the store's own lock holds. The
 * service starts again after. A window that is the owner already, or one the workspace refuses, is told so by the
 * running workspace, with nothing stopped.
 */

const refused = (message: string) => new HostError({ code: 'InvalidConfig', message })
const OWNED = 'This workspace has an owner already: another window’s key. It stays this window’s socket.'
const TAKEN = 'This key is another device’s here, or one taken away. The window keeps its socket.'

/** Every device the running workspace lists, through its private socket; none where it isn't running. */
const devicesNow = (profile: string) =>
  Effect.scoped(
    Effect.gen(function* () {
      const connection = yield* openLocalConnection(profile)
      const { api, info } = yield* apiClient(connection)
      const devices: Array<RegisteredClient> = []
      let after: string | undefined
      do {
        const page = yield* api.ListClientDevices({ limit: 100, ...(after === undefined ? {} : { after }) })
        devices.push(...page.clients)
        after = page.next ?? undefined
      } while (after !== undefined)
      return { workspaceId: info.identity.workspaceId, devices }
    }),
  ).pipe(
    Effect.catch((error) =>
      error instanceof TransportError && error.why === 'not_listening'
        ? Effect.succeed(undefined)
        : Effect.fail(refused('The running workspace couldn’t list its devices. Check its status, then try again.')),
    ),
  )

/** The service the workspace runs as: its managed installation's, where this profile is the one it runs, else the default. */
const serviceOf = (options: HostOptions, profile: string) =>
  Effect.promise(async () => {
    try {
      const installation = await loadInstallation(options.updateRoot)
      return installation.config.profile === profile ? installation.config.serviceName : options.serviceName
    } catch {
      return options.serviceName
    }
  })

export const claimOwner = (options: HostOptions, services: UpdateServices) =>
  Effect.gen(function* () {
    const owner = options.owner
    if (owner === undefined) return yield* refused('claim-owner requires --owner-key and --owner-name.')
    const configured = yield* configuredHome(options)
    const store = { filename: join(configured.profile, 'althar.sqlite'), backups: join(configured.profile, 'backups') }
    // A profile with no store has no workspace to own: opening one would make it.
    const kept = yield* Effect.promise(() =>
      fs.stat(store.filename).then(
        (file) => file.isFile(),
        () => false,
      ),
    )
    if (!kept) return yield* unset()
    const running = yield* devicesNow(configured.profile)
    if (running !== undefined) {
      const same = running.devices.find((device) => device.publicKey === owner.publicKey)
      if (same !== undefined) {
        if (same.role === 'paired_device' && same.revokedAt === null)
          return { workspaceId: running.workspaceId, deviceId: same.deviceId, enrolled: false }
        return yield* refused(TAKEN)
      }
      if (running.devices.some((device) => device.role === 'paired_device' && device.revokedAt === null)) return yield* refused(OWNED)
    }
    const service = yield* serviceOf(options, configured.profile)
    const active = yield* Effect.promise(() => services.active(service))
    const stopped = active
      ? Effect.tryPromise({
          try: () => services.stop(service),
          catch: () => new HostError({ code: 'ServiceUnavailable', message: `The workspace’s service, ${service}, didn’t stop.` }),
        })
      : Effect.void
    const started = active
      ? Effect.tryPromise({
          try: () => services.start(service),
          catch: () =>
            new HostError({
              code: 'ServiceUnavailable',
              message: `The workspace’s service, ${service}, didn’t start again. Start it with systemctl --user start ${service}.service.`,
            }),
        })
      : Effect.void
    yield* stopped
    // Started again whatever the enrollment came to; the command fails where it doesn't start.
    const enrolled = yield* Effect.exit(enrollOwner(store, owner).pipe(Effect.mapError(enrollmentError)))
    yield* started
    if (Exit.isSuccess(enrolled)) return enrolled.value
    return yield* Effect.failCause(enrolled.cause)
  })

const unset = () => new HostError({ code: 'NotInitialized', message: 'This profile holds no workspace yet. Set it up first.' })

/** Why the store refused the owner, in the host's words. */
const enrollmentError = (error: { readonly _tag: string; readonly why?: string }): HostError => {
  switch (error._tag) {
    case 'OwnerRefused':
      if (error.why === 'owned') return refused(OWNED)
      if (error.why === 'key_taken') return refused(TAKEN)
      if (error.why === 'unset') return unset()
      return refused('That isn’t a window’s key: an Ed25519 public key, with its computer’s name.')
    case 'DatabaseInUse':
      return new HostError({
        code: 'ServiceUnavailable',
        message: 'Something else has the workspace open. Stop its service, then try again.',
      })
    case 'DatabaseInMaintenance':
      return new HostError({ code: 'UpdateBusy', message: 'An update holds the workspace. Try again once it is done.' })
    default:
      return new HostError({ code: 'StorageUnavailable', message: 'The workspace’s store couldn’t be opened to enroll its owner.' })
  }
}
