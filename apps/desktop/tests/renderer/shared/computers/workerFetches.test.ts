import { describe, expect, it } from 'vitest'

import type { WorkspaceWorker } from '@althar/contracts'

import { computerWorkerOf, loadWorkerOf, workerStateOf } from '../../../../src/renderer/shared/computers/useWorkers'

/*
 * A worker whose git can't fetch a project's repository from its code host (ADR-103), as Settings › Computers and the
 * load popover show it: not ready, with which repository, git's words and the commands that sign its git in there.
 */

const ready = { sandbox: { starts: true }, tools: [{ name: 'git', version: '2.47.0' }], models: [] } as const
const box: WorkspaceWorker = {
  workerId: `wrk_${'7'.repeat(32)}`,
  name: 'hermes-box',
  anyProject: true,
  connected: true,
  busy: false,
  providers: ['claude-code'],
  projects: [{ id: 'proj_m', name: 'Kestrel' }],
  task: null,
  readiness: ready,
}
const problem = 'fatal: could not read Username for ‘https://github.com’: terminal prompts disabled'

describe('a worker that can’t fetch a project’s repository', () => {
  it('is not ready, with the repository, git’s words and the commands that sign it in', () => {
    const worker: WorkspaceWorker = {
      ...box,
      access: [
        { projectId: 'proj_m', repository: 'meridian/web', fetches: true },
        {
          projectId: 'proj_m',
          repository: 'meridian/api',
          host: 'GitHub',
          fetches: false,
          problem,
          signIn: ['gh auth login', 'gh auth setup-git'],
        },
      ],
    }
    expect(workerStateOf(worker)).toBe('unready')
    expect(computerWorkerOf(worker, (id) => id).cantFetch).toEqual([
      { repository: 'meridian/api', host: 'GitHub', problem, signIn: ['gh auth login', 'gh auth setup-git'] },
    ])
    expect(loadWorkerOf(worker).detail).toBe('Can’t fetch meridian/api')
  })

  it('is as it was where it fetches each, or hasn’t said, as an older worker doesn’t', () => {
    for (const worker of [box, { ...box, access: [{ projectId: 'proj_m', repository: 'meridian/api', fetches: true }] }]) {
      expect(workerStateOf(worker)).toBe('free')
      expect(computerWorkerOf(worker, (id) => id).cantFetch).toBeUndefined()
    }
  })
})
