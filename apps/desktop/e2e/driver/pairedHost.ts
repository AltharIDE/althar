import { execFileSync, spawn } from 'node:child_process'
import { chmodSync, copyFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

import { Schema } from 'effect'
import { ClientDeviceId, WorkspaceId } from '@althar/contracts'
import { ownPort } from '@althar/testing'

import { expect } from './driver'

/*
 * Another computer's workspace, over HTTPS, for an app to pair with: a host of its own (networkHost.config.ts) on this computer, on
 * what `root` holds, with a certificate of the tests'.
 */

const Ready = Schema.Struct({ workspaceId: WorkspaceId, hostDeviceId: ClientDeviceId, projectId: Schema.String, taskId: Schema.String })

export const pairedHost = async (root: string) => {
  const fixtures = resolve('../../packages/transport-node/tests/fixtures/tls')
  for (const name of ['certificate.pem', 'key.pem']) {
    copyFileSync(join(fixtures, name), join(root, name))
    chmodSync(join(root, name), 0o600)
  }
  const entry = resolve('test-results/network-host/network-host.js')
  execFileSync(process.execPath, [resolve('node_modules/vite-plus/bin/vp'), 'build', '--config', 'e2e/networkHost.config.ts'], {
    stdio: 'pipe',
  })
  // Named before the host starts, as its pairing code carries it, and the same after a restart, as the paired desktop
  // knows the workspace by it: one the system never hands out by itself, so nothing else takes it meanwhile (`ownPort`).
  const port = await ownPort()
  return {
    port,
    start: async () => {
      let output = ''
      const child = spawn(process.execPath, [entry, 'serve', root, String(port)], { stdio: ['ignore', 'pipe', 'pipe'] })
      let diagnostics = ''
      child.stdout.on('data', (chunk: Buffer) => {
        output = (output + chunk.toString('utf8')).slice(-16_384)
      })
      child.stderr.on('data', (chunk: Buffer) => {
        diagnostics = (diagnostics + chunk.toString('utf8')).slice(-16_384)
      })
      const closed = new Promise<void>((done) => child.once('close', () => done()))
      const stop = async () => {
        child.kill('SIGTERM')
        await closed
      }
      try {
        await expect
          .poll(() => {
            if (child.exitCode !== null) throw new Error(diagnostics || 'Host fixture stopped')
            return output.includes('\n')
          })
          .toBe(true)
        return { stop, ready: Schema.decodeUnknownSync(Ready)(JSON.parse(output.trim())) }
      } catch (error) {
        await stop()
        throw error
      }
    },
    /** A code a computer pairs with it by, once. */
    invite: () =>
      Schema.decodeUnknownSync(Schema.Struct({ code: Schema.String }))(
        JSON.parse(execFileSync(process.execPath, [entry, 'pair', root], { encoding: 'utf8' })),
      ).code,
    /** Lets a computer it was paired with in no more. */
    revoke: (device: string) => void execFileSync(process.execPath, [entry, 'revoke', root, device]),
  }
}
