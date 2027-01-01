import { execFileSync } from 'node:child_process'
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'

import { apiClient, openLocalConnection } from '@althar/transport-node'
import { Effect, type Scope } from 'effect'

import { startHost } from '../../../packages/runtime/src/host'
import { Secrets } from '../../../packages/runtime/src/connections/secrets'
import { fakeAgents } from '../../../packages/runtime/tests/support/support'
import { folder } from './folders'

export const id = (of: string, digit: string) => `${of}_${digit.repeat(32)}`

/** A workspace that runs, its project, and a task of it with nobody on it. */
export const workspace: Effect.Effect<
  { readonly profile: string; readonly workspaceId: string; readonly projectId: string; readonly threadId: () => Promise<string> },
  unknown,
  Scope.Scope
> = Effect.gen(function* () {
  const at = folder('cli')
  const [profile, repository] = [join(at, 'profile'), join(at, 'meridian')]
  mkdirSync(profile, { mode: 0o700 })
  execFileSync('git', ['init', '--quiet', '-b', 'main', repository])
  const author = ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test']
  execFileSync('git', ['-C', repository, ...author, 'commit', '--allow-empty', '-qm', 'Start'])
  const host = yield* startHost({
    database: join(profile, 'althar.sqlite'),
    worktreeRoot: join(at, 'worktrees'),
    accountsRoot: join(at, 'accounts'),
    artifactsRoot: join(at, 'artifacts'),
    agentConfigs: { homeDir: at, folder: join(at, 'sync') },
    appVersion: 'test',
    deviceName: 'fixture',
    agents: fakeAgents({}),
    secrets: Secrets.memory(),
  })
  const { projectId } = yield* host.openProject(repository)
  const { workspaceId } = yield* host.listenLocal(profile)
  const { api } = yield* apiClient(yield* openLocalConnection(profile, workspaceId))
  let made = 0
  const threadId = () =>
    Effect.runPromise(
      Effect.map(
        api.CreateTask({ commandId: `cmd_${String(++made).padStart(32, '0')}`, projectId, title: 'Keep working' }),
        (task) => task.threadId,
      ),
    )
  return { profile, workspaceId, projectId, threadId }
})
