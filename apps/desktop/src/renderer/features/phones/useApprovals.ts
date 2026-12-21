import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'

import { APPROVER_ENROLLMENT_LIFETIME, type Approver, approverPrint, touchesAny } from '@althar/contracts'
import type { PhoneApproval, PhoneApprovalActions } from '@althar/ui/setup'
import { words } from '@althar/words'

import { canCall, messageOf } from '../../data/client'
import { usePress } from '../../data/press'
import { useServices, useWatch } from '../../data/Services'
import { useNow } from '../../shared/words/time'
import { pairedWords } from './days'

/*
 * Whether each paired phone approves (ADR-119), where the window lets phones approve: the workspace's owner, as this
 * computer's own window is. Let it approve makes an enrollment for the phone, which the phone finds itself in Althar and
 * finishes within five minutes; its key then shows here by the print the phone shows too, where it is kept and what
 * unlocks it, to confirm or remove; once confirmed, Stop approvals takes it off. Every press shows at once, held over the
 * reads until one says the same, and a refusal comes back with its line. The approvers are read again on every change the
 * workspace says of its devices, as an approver's is (`touchesAny(…, 'devices')`).
 */

const text = words.app.connections.approvals

export const APPROVERS = ['phones', 'approvers'] as const

/** What the window holds of its own presses until a read says the same. */
export interface HeldApprovals {
  /** Phones asked to approve, by device: when, by this window's clock, the enrollment made for each runs out. */
  readonly waiting: ReadonlyMap<string, number>
  /** Approvers confirmed here: none goes back to unconfirmed, so each is held for good. */
  readonly confirmed: ReadonlySet<string>
  /** Approvers taken off here: an approver's id is never used again, so each is held for good. */
  readonly stopped: ReadonlySet<string>
}

const NONE: HeldApprovals = { waiting: new Map(), confirmed: new Set(), stopped: new Set() }

/** Where an approver's key is kept, in a sentence. */
const placeOf = (approver: Approver): string => text.kept[approver.protection]

/** What each approval asks for on its phone, in a sentence: Face ID on an iPhone, a fingerprint on Android. */
const unlockOf = (approver: Approver): string =>
  approver.unlock === 'biometric'
    ? approver.platform === 'ios'
      ? text.unlock.biometric_ios
      : approver.platform === 'android'
        ? text.unlock.biometric_android
        : text.unlock.biometric
    : text.unlock[approver.unlock]

/** A device's approver, where it has one not taken off. */
const approverOf = (approvers: ReadonlyArray<Approver>, held: HeldApprovals, deviceId: string) =>
  approvers.find((one) => one.deviceId === deviceId && one.revokedAt === null && !held.stopped.has(one.approverId))

/** Whether a phone approves, as its row shows it, from the approvers read and what the window holds; `now` is an ISO time. */
export const approvalOf = (deviceId: string, approvers: ReadonlyArray<Approver>, held: HeldApprovals, now: string): PhoneApproval => {
  const approver = approverOf(approvers, held, deviceId)
  if (approver === undefined) {
    const until = held.waiting.get(deviceId)
    const left = until === undefined ? 0 : until - Date.parse(now)
    return left > 0 ? { kind: 'waiting', left } : { kind: 'off' }
  }
  if (approver.confirmedAt === null && !held.confirmed.has(approver.approverId))
    return { kind: 'confirm', print: approverPrint(approver.fingerprint), place: placeOf(approver), unlock: unlockOf(approver) }
  return { kind: 'on', since: pairedWords(approver.confirmedAt ?? now, now), place: placeOf(approver) }
}

const without = <K, V>(map: ReadonlyMap<K, V>, key: K) => {
  const next = new Map(map)
  next.delete(key)
  return next
}
const minus = <T>(set: ReadonlySet<T>, one: T) => new Set([...set].filter((each) => each !== one))

/**
 * The approvals of the phones listed (`reads`, where the window lists them), and what their presses do: none where the
 * window can't let a phone approve, as a window its workspace doesn't take approvers' calls from, or one of an older
 * release, can't; nor while the approvers can't be read, as the phones' own list says where the workspace doesn't answer.
 */
export function useApprovals(reads: boolean) {
  const { client } = useServices()
  const queries = useQueryClient()
  const asks = reads && canCall(client, 'ListApprovers') && canCall(client, 'CreateApproverEnrollment')
  const read = useQuery({
    queryKey: APPROVERS,
    enabled: asks,
    queryFn: async () => (await client.listApprovers({})).approvers,
  })
  // An approver enrolled, confirmed or taken off, or an enrollment made, is a change of its device's; a log read again may hold any.
  useWatch((event) => {
    if (event._tag === 'SnapshotRequired' || (event._tag === 'Changed' && touchesAny(event, 'devices')))
      void queries.invalidateQueries({ queryKey: APPROVERS })
  })
  const [held, setHeld] = useState<HeldApprovals>(NONE)
  const [problem, setProblem] = useState<string | null>(null)
  const press = usePress()
  const now = useNow(held.waiting.size > 0)
  const approvers = read.data
  // A phone asked is waited on until its key is read, or its enrollment runs out: let go of as the window draws it so.
  const at = Date.parse(now)
  const done = [...held.waiting].filter(
    ([deviceId, until]) => until <= at || (approvers !== undefined && approverOf(approvers, held, deviceId) !== undefined),
  )
  if (done.length > 0) setHeld({ ...held, waiting: done.reduce((left, [deviceId]) => without(left, deviceId), held.waiting) })

  // Counted from when the workspace made it, which it did as it answered: by this window's clock, never against the workspace's.
  const enrolling = (deviceId: string) => (was: HeldApprovals) => ({
    ...was,
    waiting: new Map(was.waiting).set(deviceId, Date.now() + APPROVER_ENROLLMENT_LIFETIME),
  })
  const letApprove = (deviceId: string) =>
    void press({
      show: () => {
        setProblem(null)
        setHeld(enrolling(deviceId))
      },
      send: () => client.createApproverEnrollment({ deviceId }),
      kept: () => setHeld(enrolling(deviceId)),
      back: (failure) => {
        setHeld((was) => ({ ...was, waiting: without(was.waiting, deviceId) }))
        setProblem(messageOf(failure))
      },
    })
  const confirm = (deviceId: string) => {
    const approver = approvers === undefined ? undefined : approverOf(approvers, held, deviceId)
    if (approver === undefined) return
    const { approverId } = approver
    void press({
      show: () => {
        setProblem(null)
        setHeld((was) => ({ ...was, confirmed: new Set([...was.confirmed, approverId]) }))
      },
      send: () => client.confirmApprover({ approverId }),
      kept: (now) =>
        queries.setQueryData<ReadonlyArray<Approver>>(APPROVERS, (was) => was?.map((one) => (one.approverId === approverId ? now : one))),
      back: (failure) => {
        setHeld((was) => ({ ...was, confirmed: minus(was.confirmed, approverId) }))
        setProblem(messageOf(failure))
      },
    })
  }
  const stop = (deviceId: string) => {
    const approver = approvers === undefined ? undefined : approverOf(approvers, held, deviceId)
    if (approver === undefined) return
    const { approverId } = approver
    void press({
      show: () => {
        setProblem(null)
        setHeld((was) => ({ ...was, stopped: new Set([...was.stopped, approverId]), waiting: without(was.waiting, deviceId) }))
      },
      send: () => client.revokeApprover({ approverId }),
      kept: () => queries.setQueryData<ReadonlyArray<Approver>>(APPROVERS, (was) => was?.filter((one) => one.approverId !== approverId)),
      back: (failure) => {
        setHeld((was) => ({ ...was, stopped: minus(was.stopped, approverId) }))
        setProblem(messageOf(failure))
      },
    })
  }
  const shows = asks && approvers !== undefined
  const actions: PhoneApprovalActions | undefined = shows ? { onLetApprove: letApprove, onConfirm: confirm, onStop: stop } : undefined
  return {
    /** Whether a phone approves; undefined where the window doesn't say. */
    of: (deviceId: string): PhoneApproval | undefined =>
      shows && approvers !== undefined ? approvalOf(deviceId, approvers, held, now) : undefined,
    actions,
    problem,
  }
}
