import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { failureForWindow, storeFailureOf } from '../../../src/main/runtimeProcess/storeFailure'
import type { StoreFailure } from '../../../src/renderer/data/Services'
import { UpdateStoppedView } from '../../../src/renderer/features/update/UpdateStoppedView'
import { lastOpenedBy, openedBy } from '../../../src/runtime/profile/openedBy'
import { fakeHost } from '../../fixtures'

const failure: StoreFailure = {
  stopped: 'moving',
  backup: '~/Library/Application Support/Althar/backups/althar-0018-2026-10-11-103248.sqlite',
  reason: 'Migration "19_task_numbers" failed: Failed to prepare statement: no such column: number',
}

describe('an update that couldn’t move the store', () => {
  it('shows the copy in this system’s file manager, and offers no report until the app can send one', async () => {
    const host = fakeHost({ platform: 'win32' })
    render(<UpdateStoppedView failure={failure} host={host} />)
    screen.getByRole('heading', { name: 'This update couldn’t move your data' })
    await userEvent.click(screen.getByRole('button', { name: 'Show in File Explorer' }))
    expect(host.showBackup).toHaveBeenCalledOnce()
    expect(screen.queryByRole('button', { name: 'Report this' })).toBeNull()
  })

  it('reports what stopped the update, once the app can send a report', async () => {
    const reportProblem = vi.fn()
    render(<UpdateStoppedView failure={failure} host={fakeHost({ reportProblem })} />)
    await userEvent.click(screen.getByRole('button', { name: 'Report this' }))
    expect(reportProblem).toHaveBeenCalledWith({ kind: 'update', reason: failure.reason })
  })
})

describe('a store a newer Althar moved on', () => {
  const said = { type: 'store-failed', stopped: 'newer', backup: null, reason: 'The store is at migration 131, and this Althar knows 130' }

  it('says which version to install, goes to its release, and offers no report', async () => {
    const open = vi.spyOn(window, 'open').mockReturnValue(null)
    const failure = failureForWindow(storeFailureOf({ ...said, version: '0.15.0' })!, '/home/ana') as StoreFailure
    render(<UpdateStoppedView failure={failure as never} host={fakeHost({ reportProblem: vi.fn() })} />)
    screen.getByRole('heading', { name: 'This Althar is older than your data' })
    expect(screen.getByRole('alert').textContent).toContain('Install 0.15.0 or later')
    expect(screen.queryByRole('button', { name: 'Report this' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Download Althar 0.15.0' }))
    expect(open).toHaveBeenCalledWith('https://github.com/AltharIDE/althar/releases/tag/v0.15.0', '_blank')
  })

  it('goes to the newest where none said which', async () => {
    const open = vi.spyOn(window, 'open').mockReturnValue(null)
    const failure = failureForWindow(storeFailureOf(said)!, '/home/ana') as StoreFailure
    render(<UpdateStoppedView failure={failure as never} host={fakeHost()} />)
    await userEvent.click(screen.getByRole('button', { name: 'Download the newest Althar' }))
    expect(open).toHaveBeenLastCalledWith('https://github.com/AltharIDE/althar/releases/latest', '_blank')
  })

  it('is known by what the last version to open it kept beside it, read as a version or not at all', () => {
    const profile = mkdtempSync(join(tmpdir(), 'althar-opened-'))
    expect(lastOpenedBy(profile)).toBeNull()
    openedBy(profile, '0.0.0')
    expect(lastOpenedBy(profile)).toBeNull()
    openedBy(profile, '0.15.0')
    openedBy(profile, '0.14.0')
    expect(lastOpenedBy(profile)).toBe('0.14.0')
    writeFileSync(join(profile, 'opened-by.json'), '{"version":"../../elsewhere"}')
    expect(lastOpenedBy(profile)).toBeNull()
  })
})
