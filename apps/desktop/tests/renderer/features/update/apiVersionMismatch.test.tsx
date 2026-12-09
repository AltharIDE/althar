import { API_VERSION, API_VERSION_MISMATCH, ApiError, type DomMessagePort, workspaceVersionRefusal } from '@althar/contracts'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { Effect, Stream } from 'effect'
import { describe, expect, it, vi } from 'vitest'

import { connect } from '../../../../src/renderer/data/client'
import { failedOpenWords, openWindow } from '../../../../src/renderer/data/open'
import { WorkspaceOpening } from '../../../../src/renderer/features/workspaces/WorkspaceOpening'
import { ApiVersionMismatchView } from '../../../../src/renderer/features/update/ApiVersionMismatchView'
import { fakeHost, onLinuxWorkspace } from '../../../fixtures'

/* A runtime that serves another API version than the window speaks (DEV-117): the window says so and never half-opens. */

vi.mock('../../../../src/renderer/data/client', async (original) => ({ ...(await original<object>()), connect: vi.fn() }))

const refusal = new ApiError({
  reason: API_VERSION_MISMATCH,
  message: 'This client speaks API version 2; this runtime serves version 1.',
  clientVersion: 2,
  runtimeVersion: 1,
})

describe('the window, opening over a runtime of another API version', () => {
  it('fails to open with the runtime’s refusal, naming both versions, rather than opening with nothing in it', async () => {
    vi.mocked(connect).mockResolvedValue({
      listProjects: () => Promise.reject(refusal),
      // Its store's reads are refused alike.
      workspace: { getCollections: () => Effect.fail(refusal), watchFrom: () => Stream.fail(refusal), projections: Effect.fail(refusal) },
    } as unknown as Awaited<ReturnType<typeof connect>>)
    const failure = await openWindow({} as DomMessagePort, fakeHost()).then(
      () => undefined,
      (error: unknown) => error,
    )
    expect(failure).toBe(refusal)
  })
})

describe('the page it shows', () => {
  it('names both versions and tries again on the person’s word', async () => {
    const reload = vi.fn()
    vi.stubGlobal('location', { ...window.location, reload })
    render(<ApiVersionMismatchView windowVersion={2} runtimeVersion={1} host={fakeHost()} />)
    expect(screen.getByRole('alert').textContent).toContain('The window speaks API version 2; the runtime serves version 1.')
    await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(reload).toHaveBeenCalledOnce()
    vi.unstubAllGlobals()
  })

  it('says so where the window named none', () => {
    render(<ApiVersionMismatchView windowVersion={null} runtimeVersion={1} host={fakeHost()} />)
    expect(screen.getByRole('alert').textContent).toContain('didn’t say which API version')
  })
})

describe('a workspace on another computer of another major version', () => {
  it('says under the workspace’s name which of the two to update, rather than this computer’s own page', () => {
    // As the window gives its opening page a workspace's refusal (main.tsx), before this computer's runtime's page.
    const runner = onLinuxWorkspace('runner-1')
    const workspace = {
      id: `remote_${'5'.repeat(32)}`,
      name: 'runner-1',
      workspaceId: `home_${'6'.repeat(32)}`,
      ssh: { target: 'runner-1' },
    }
    for (const [version, words] of [
      [API_VERSION + 1, 'This workspace runs a newer Althar than this one. Update this one, then connect again.'],
      [API_VERSION - 1, 'This workspace runs an older Althar than this one. Update Althar on the workspace, then connect again.'],
    ] as const) {
      const view = render(
        <WorkspaceOpening
          host={fakeHost()}
          workspaces={runner.workspaces}
          workspace={workspace}
          problem={workspaceVersionRefusal(version).message}
        />,
      )
      expect(screen.getByRole('heading', { name: 'runner-1' })).toBeTruthy()
      expect(screen.getByRole('alert').textContent).toBe(words)
      expect(screen.queryByText('This window and its runtime don’t match')).toBeNull()
      view.unmount()
    }
  })
})

describe('why the window didn’t open', () => {
  it('says a refusal by its code in the window’s words, else as it was said', () => {
    const gone = new ApiError({ reason: 'NotFound', message: 'Gone.', code: { _tag: 'NotFound', what: 'project' } })
    expect(failedOpenWords(gone)).toBe("That project isn't there any more.")
    expect(failedOpenWords(new ApiError({ reason: 'DatabaseInUse', message: 'Another copy of Althar is using this profile.' }))).toBe(
      'Another copy of Althar is using this profile.',
    )
    expect(failedOpenWords(new Error('The port closed.'))).toBe('The port closed.')
    expect(failedOpenWords('stopped')).toBe('stopped')
  })
})
