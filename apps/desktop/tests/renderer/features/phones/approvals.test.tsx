import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { ApiError, type Approver, type RegisteredClient } from '@althar/contracts'

import { approvalOf, type HeldApprovals } from '../../../../src/renderer/features/phones/useApprovals'
import { SettingsPage } from '../../../../src/renderer/features/settings/SettingsPage'
import { useStart } from '../../../../src/renderer/features/start/useStart'
import { changed, fakeClient } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * Whether each paired phone approves, under it in Settings › Computers (ADR-119): Let it approve, waiting for the phone
 * to finish in Althar, its key to confirm by the print the phone shows too, and Stop approvals. Each press shows at once,
 * and the approvers are read again as the workspace says its devices changed.
 */

const NOW = '2026-12-20T12:00:00.000Z'
const iPhone: RegisteredClient = {
  deviceId: 'dev_1a2b3c4d5e6f708192a3b4c5d6e7f809',
  name: 'iPhone',
  publicKey: 'A'.repeat(43),
  role: 'socket',
  revision: 1,
  createdAt: new Date().toISOString(),
  revokedAt: null,
}
const enrolled: Approver = {
  approverId: `apr_${'1'.repeat(32)}`,
  deviceId: iPhone.deviceId,
  fingerprint: `3f2a91c07b4ed215${'0'.repeat(48)}`,
  platform: 'ios',
  protection: 'secure_enclave',
  unlock: 'biometric',
  enrolledAt: new Date().toISOString(),
  confirmedAt: null,
  revokedAt: null,
}
const NONE: HeldApprovals = { waiting: new Map(), confirmed: new Set(), stopped: new Set() }

function Computers() {
  return <SettingsPage start={useStart({ recheck: true })} section="computers" onComputer={() => undefined} onSection={() => undefined} />
}

const phones = async () => within(await within(screen.getByRole('main')).findByRole('region', { name: 'Phones' }))

describe('whether a phone approves, as its row shows it', () => {
  it('offers to let a phone with no approver approve, and counts down one asked until its enrollment runs out', () => {
    expect(approvalOf(iPhone.deviceId, [], NONE, NOW)).toEqual({ kind: 'off' })
    const asked = { ...NONE, waiting: new Map([[iPhone.deviceId, Date.parse(NOW) + 90_000]]) }
    expect(approvalOf(iPhone.deviceId, [], asked, NOW)).toEqual({ kind: 'waiting', left: 90_000 })
    expect(approvalOf(iPhone.deviceId, [], asked, new Date(Date.parse(NOW) + 90_000).toISOString())).toEqual({ kind: 'off' })
  })

  it('shows a key to confirm by its print, where it is kept and what unlocks it on its phone', () => {
    expect(approvalOf(iPhone.deviceId, [enrolled], NONE, NOW)).toEqual({
      kind: 'confirm',
      print: '3F2A 91C0 7B4E D215',
      place: 'the Secure Enclave',
      unlock: 'Face ID or Touch ID',
    })
    const pixel = { ...enrolled, platform: 'android' as const, protection: 'strongbox' as const }
    expect(approvalOf(iPhone.deviceId, [pixel], NONE, NOW)).toMatchObject({ place: 'StrongBox', unlock: 'a fingerprint or face' })
    expect(approvalOf(iPhone.deviceId, [{ ...enrolled, unlock: 'passcode' }], NONE, NOW)).toMatchObject({ unlock: 'its passcode' })
  })

  it('says since when a confirmed one approves, holds one confirmed here, and none taken off here', () => {
    const confirmed = { ...enrolled, confirmedAt: NOW }
    expect(approvalOf(iPhone.deviceId, [confirmed], NONE, NOW)).toEqual({ kind: 'on', since: 'Today', place: 'the Secure Enclave' })
    expect(approvalOf(iPhone.deviceId, [enrolled], { ...NONE, confirmed: new Set([enrolled.approverId]) }, NOW)).toMatchObject({
      kind: 'on',
    })
    expect(approvalOf(iPhone.deviceId, [confirmed], { ...NONE, stopped: new Set([enrolled.approverId]) }, NOW)).toEqual({ kind: 'off' })
  })
})

describe('approvals under each phone in Settings › Computers', () => {
  it('lets a phone approve, waits for it, confirms its key and stops it, each at once', async () => {
    let approvers: Approver[] = []
    const fake = fakeClient({
      listClientDevices: vi.fn(async () => ({ clients: [iPhone], next: null })),
      listApprovers: vi.fn(async () => ({ approvers })),
      createApproverEnrollment: vi.fn(
        () =>
          new Promise<never>(() => {
            // The workspace hasn't answered yet: the row says what to do at once.
          }),
      ),
      confirmApprover: vi.fn(async () => {
        approvers = [{ ...enrolled, confirmedAt: new Date().toISOString() }]
        return approvers[0] as Approver
      }),
      revokeApprover: vi.fn(async () => {
        approvers = []
      }),
    })
    const { client } = fake
    withServices(<Computers />, client)
    const list = await phones()
    await userEvent.click(await list.findByRole('button', { name: 'Let it approve' }))
    expect(client.createApproverEnrollment).toHaveBeenCalledWith({ deviceId: iPhone.deviceId })
    expect(list.getByText('Open Althar on iPhone to finish')).toBeTruthy()
    expect(list.getByLabelText(/^[45]:\d\d left$/)).toBeTruthy()

    // The phone enrolled its key: the workspace says its device changed, and the key shows to confirm.
    approvers = [enrolled]
    act(() => fake.emit(changed('client_device', iPhone.deviceId, null, null)))
    const confirming = within(await list.findByRole('region', { name: 'Check that iPhone shows this key' }))
    expect(confirming.getByText('3F2A 91C0 7B4E D215')).toBeTruthy()
    expect(confirming.getByText('Kept in the Secure Enclave')).toBeTruthy()
    expect(
      confirming.getByText('Confirming lets iPhone do anything this window can, asking for Face ID or Touch ID each time.'),
    ).toBeTruthy()
    expect(list.queryByText('Open Althar on iPhone to finish')).toBeNull()

    await userEvent.click(confirming.getByRole('button', { name: 'Confirm' }))
    expect(client.confirmApprover).toHaveBeenCalledWith({ approverId: enrolled.approverId })
    expect(list.getByText('Approves since Today, its key in the Secure Enclave')).toBeTruthy()

    // Stop approvals asks first, then the phone can be let approve again.
    await userEvent.click(list.getByRole('button', { name: 'Stop approvals' }))
    const asking = within(screen.getByRole('dialog', { name: 'Stop approvals from iPhone?' }))
    await userEvent.click(asking.getByRole('button', { name: 'Stop approvals' }))
    expect(client.revokeApprover).toHaveBeenCalledWith({ approverId: enrolled.approverId })
    expect(list.getByRole('button', { name: 'Let it approve' })).toBeTruthy()
  })

  it('puts a key back to confirm with the workspace’s reason, by its code, where it refuses', async () => {
    const { client } = fakeClient({
      listClientDevices: vi.fn(async () => ({ clients: [iPhone], next: null })),
      listApprovers: vi.fn(async () => ({ approvers: [enrolled] })),
      confirmApprover: vi.fn(async () => {
        throw new ApiError({ reason: 'Conflict', message: 'Revoked.', code: { _tag: 'ApproverRefused', why: 'revoked' } })
      }),
    })
    withServices(<Computers />, client)
    const list = await phones()
    await userEvent.click(await list.findByRole('button', { name: 'Confirm' }))
    expect(await list.findByText('This approver was turned off.')).toBeTruthy()
    await waitFor(() => expect(list.getByRole('button', { name: 'Confirm' })).toBeTruthy())
  })

  it('says nothing of approving where the window can’t let a phone approve', async () => {
    const { client } = fakeClient({
      listClientDevices: vi.fn(async () => ({ clients: [iPhone], next: null })),
      listApprovers: vi.fn(async () => {
        throw new ApiError({ reason: 'Forbidden', message: 'Admins only.', code: { _tag: 'Forbidden', why: 'admin' } })
      }),
    })
    withServices(<Computers />, client)
    const list = await phones()
    expect(await list.findByText('iPhone')).toBeTruthy()
    await waitFor(() => expect(client.listApprovers).toHaveBeenCalled())
    expect(list.queryByRole('button', { name: 'Let it approve' })).toBeNull()
  })
})
