import { join } from 'node:path'

import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

import {
  envFound,
  HOST_COMMANDS,
  portalPath,
  relayOut,
  whereFound,
  whereScript,
  worktreeEnvironment,
} from '../../desktop/src/runtime/onDevice'

/*
 * What reaches the device outside a Flatpak, held where the Rust does the same
 * (`apps/runtime/crates/runtime/src/on_device.rs`): `ALTHAR_WRITE_VECTORS=1` writes them.
 */

const kept = vectors(join(import.meta.dirname, '../crates/runtime/tests/vectors/on_device.json'))
afterAll(() => kept.kept())

const REPO = '/run/flatpak/doc/abc123/repo'
const DATA = '/home/me/.var/app/dev.althar.app/data'

describe('the device outside a Flatpak', () => {
  it('has the portal’s folders at another path', () => {
    for (const path of ['/run/flatpak/doc', `${REPO}/a b.ts:12`, '/run/flatpak/docx/p', '/run/user/1000/doc/a', DATA, '', 'acp'])
      kept.vector(`the path ${JSON.stringify(path)}`, { kind: 'path', path }, portalPath(path, 1000))
  })

  it('is told where a worktree’s git folder is', () => {
    for (const file of [
      `gitdir: ${REPO}/.git/worktrees/task\n`,
      'gitdir: ../../.git/worktrees/task/\r\n',
      'gitdir:/a/./b/../c',
      'other: x\ngitdir:   /a b/c  \n',
      'gitdir:',
      'a gitdir: /x',
      '',
    ])
      kept.vector(
        `a worktree of ${JSON.stringify(file)}`,
        { kind: 'worktree', cwd: REPO, file },
        Object.entries(worktreeEnvironment(REPO, file, 1000)),
      )
  })

  it('is asked where the person’s commands are, and in what environment', () => {
    kept.vector('the agents looked for', { kind: 'agents' }, HOST_COMMANDS)
    for (const names of [[...HOST_COMMANDS], ['code']])
      kept.vector(`a script for ${names.length}`, { kind: 'script', names }, whereScript(names))
    for (const said of ['opencode\t/home/me/.local/bin/opencode\ncodex\t/usr/bin/codex\n', 'nothing\n', 'a\t\n\tb\nc\t/c\tmore', ''])
      kept.vector(`found in ${JSON.stringify(said)}`, { kind: 'found', said }, Object.fromEntries(whereFound(said)))
    for (const said of ['HOME=/home/me\nA=b=c\n\n', '=x\nB\nC=\nC=2'])
      kept.vector(`the environment in ${JSON.stringify(said)}`, { kind: 'env', said }, envFound(said))
  })

  it('is given what the agent was meant to have, and nothing else', () => {
    const device = { HOME: '/home/me', PATH: '/usr/bin:/bin', XDG_RUNTIME_DIR: '/run/user/1000', SSH_AUTH_SOCK: '/ssh' }
    const ambient = { PATH: '/app/bin:/usr/bin', XDG_DATA_HOME: DATA, OPENAI_BASE_URL: 'http://127.0.0.1:8787/v1' }
    interface Given {
      readonly command: string
      readonly args: ReadonlyArray<string>
      readonly own: Record<string, string>
      readonly cwd: string | null
      readonly env: Record<string, string>
      readonly device: Record<string, string>
      readonly ambient: Record<string, string>
    }
    const relayed = (what: string, given: Given) => {
      const { command, args, own, cwd, env } = given
      const facts = { env: given.device, uid: 1000, ambient: given.ambient }
      const out = relayOut({ command, args, env: own }, { ...(cwd === null ? {} : { cwd }), env }, facts)
      kept.vector(what, { kind: 'relayed', ...given }, [out.command, out.args, out.inheritEnv])
    }
    const plain = { command: 'codex', args: ['acp', REPO], own: {}, cwd: REPO, env: ambient, device, ambient }
    relayed('one with nothing of its own', plain)
    relayed('one with an account', { ...plain, env: { ...ambient, XDG_DATA_HOME: `${REPO}/a`, GIT_CONFIG_VALUE_0: '', GH_TOKEN: 'x' } })
    relayed('one installed by npm', { ...plain, own: { PATH: '/home/me/.nvm/bin:/app/bin::/usr/bin' } })
    relayed('one the device says nothing of', { ...plain, own: { PATH: '/n' }, cwd: null, device: {}, ambient: {}, env: {} })
    // Every name an agent's launch sets, so none is left behind.
    const every = [...onlyNamed(relayOut)].map((name) => [name, `/set/${name}`] as const)
    relayed('one with everything set', { ...plain, env: Object.fromEntries(every) })
  })
})

/** The names a relay carries out of an environment that has any name: those it asks for. */
const onlyNamed = (relay: typeof relayOut) => {
  const asked = new Set<string>()
  const env = new Proxy<Record<string, string>>({}, { get: (_, name) => void asked.add(String(name)) })
  relay({ command: 'x', args: [] }, { env }, { env: {}, uid: 1000, ambient: {} })
  return asked
}
