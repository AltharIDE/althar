import { mkdtempSync, readdirSync, readFileSync, realpathSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { SECRET_PLACES } from '@althar/provider-adapters'
import { budget } from '@althar/testing'
import { vectors } from '@althar/testing/vectors'
import { describe, it, vi } from '@effect/vitest'

import { guard } from '../../../src/policy/rules/pushGuard'
import { commandsIn, hostsIn, hostsOfRemote, writesIn } from '../../../src/policy/rules/sandboxReach'
import { cachesOf, TOOL_PLACES } from '../../../src/policy/rules/toolPlaces'
import { REMOTES, repositoriesOf } from '../../support/ruleRepositories'
import { onDisk } from '../../support/ruleDisk'

/*
 * What a lead's sandbox lets through from the start, and the guard its git runs, kept for the Rust to say the same
 * (apps/runtime/crates/rules/tests/reach.rs; docs/plans/native/runtime.md, 4c): the lists as they are written, the
 * guard's scripts, and what is worked out from repositories and remotes no test would think of.
 */

const PLATFORMS = ['darwin', 'linux', 'win32'] as const

/** What always runs outside on a system, which the module says as it is read. */
const alwaysOn = async (platform: NodeJS.Platform) => {
  const own = Object.getOwnPropertyDescriptor(process, 'platform')!
  vi.resetModules()
  Object.defineProperty(process, 'platform', { ...own, value: platform })
  try {
    return (await import('../../../src/policy/rules/sandboxReach')).ALWAYS
  } finally {
    Object.defineProperty(process, 'platform', own)
  }
}

// As in ruleVectors.test.ts: its repositories are on a made-up disk of Linux's paths, which Node reads otherwise on Windows.
describe.skipIf(process.platform === 'win32')('what a lead’s sandbox lets through, kept for the Rust to say the same', () => {
  it(
    'lists, scripts, repositories and remotes',
    async () => {
      const kept = vectors(new URL('../../../../../apps/runtime/crates/rules/tests/vectors/reach.json', import.meta.url))
      kept.vector('secrets', null, SECRET_PLACES)
      for (const tool of TOOL_PLACES)
        kept.vector(
          `tool ${tool.name}`,
          PLATFORMS,
          PLATFORMS.map((platform) => cachesOf(tool, platform)),
        )
      for (const platform of ['darwin', 'linux'] as const) kept.vector(`always on ${platform}`, platform, await alwaysOn(platform))

      const at = guard(realpathSync(mkdtempSync(join(tmpdir(), 'althar-guard-vectors-'))))
      const hooks = readdirSync(at.hooks).toSorted()
      const texts = [...new Set(hooks.map((hook) => readFileSync(join(at.hooks, hook), 'utf8')))]
      kept.vector('hooks', hooks, texts)
      kept.vector('guard', null, readFileSync(join(at.hooks, '../guard'), 'utf8'))

      for (const [index, { folder, root, disk }] of repositoriesOf(20_261_228, 120).entries()) {
        const worked = onDisk(
          () => ({
            commands: PLATFORMS.map((platform) => commandsIn(folder, root, platform)),
            hosts: hostsIn(folder, root),
            writes: writesIn(folder, root, 'linux'),
          }),
          disk,
        )
        // Windows' commands are Linux's: only a Mac has more.
        const [mac, ...others] = worked.commands
        kept.vector(`repository ${index + 1}`, { folder, root, files: disk.files }, { ...worked, commands: [mac, others[0]] })
      }
      for (const remote of REMOTES) kept.vector(`remote ${JSON.stringify(remote)}`, remote, hostsOfRemote(remote))
      kept.kept()
    },
    budget.large,
  )
})
