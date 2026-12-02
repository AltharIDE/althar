import { ApiError } from '../api/shared'
import type { ErrorCode } from './errorCodes'

/*
 * What a client decides an error by (docs/plans/refactor.md, 3.6): its code, never the words it came in. A screen that
 * acts on one failure and not another (a name taken, a sign-in to make again, a merge that conflicts) asks for its
 * code's name and why here. A home of an older release sends no code, and a newer one may send one this client doesn't
 * know: either is decided by the reason and why it sent before codes, which name the same where the code keeps its
 * reason's name, and are told here where it doesn't.
 */

/** A failure as a client decides it: its code's name, and its why, where it has one. */
export interface Refusal {
  readonly name: string
  readonly why?: string
}

/** The reasons a home sent before codes whose code has another name, and the why each gives it there. */
const RENAMED: Readonly<Record<string, Refusal>> = {
  WorkerUnavailable: { name: 'WorkspaceSnapshotRefused' },
  PairingLimit: { name: 'PairingRefused', why: 'too_many' },
  PhonesCantReach: { name: 'PairingRefused', why: 'unreachable' },
  AuthenticationFailed: { name: 'DeviceRefused', why: 'unauthenticated' },
  ClientRevoked: { name: 'DeviceRefused', why: 'revoked' },
  ClientNotFound: { name: 'DeviceRefused', why: 'not_found' },
  AcpConnectionRefused: { name: 'AgentConnectionRefused' },
}

/**
 * The whys a home sent before codes only in its words: a document too large to show, which the window offers to open
 * in an editor where it refused others quietly.
 */
const SAID_ONLY: Readonly<Record<string, (message: string) => string | undefined>> = {
  DocumentRefused: (message) => (/too large/.test(message) ? 'too_large' : undefined),
}

/** The fact of a code it is told apart by within its kind: its why, what isn't there, or a draft's state. */
const whyOf = (code: ErrorCode): string | undefined => {
  for (const key of ['why', 'what', 'state', 'missing']) {
    const value: unknown = Reflect.get(code, key)
    if (typeof value === 'string') return value
  }
  return undefined
}

/**
 * What a client decides an error by: its code's name and why, as this release reads them; from a home that sends none,
 * or a code this release doesn't know, the reason and why it sent before codes. Undefined for what isn't the API's error.
 */
export const refusalOf = (error: unknown): Refusal | undefined => {
  if (!(error instanceof ApiError)) return undefined
  if (error.code !== undefined && error.code._tag !== 'Unknown') {
    const why = whyOf(error.code)
    return why === undefined ? { name: error.code._tag } : { name: error.code._tag, why }
  }
  const renamed = RENAMED[error.reason]
  if (renamed !== undefined) return renamed
  const why = error.why ?? SAID_ONLY[error.reason]?.(error.message)
  return why === undefined ? { name: error.reason } : { name: error.reason, why }
}

/** Whether an error is the refusal of that name, and, where given, of one of those whys. */
export const refusedAs = (error: unknown, name: ErrorCode['_tag'], ...whys: ReadonlyArray<string>): boolean => {
  const refusal = refusalOf(error)
  return refusal?.name === name && (whys.length === 0 || (refusal.why !== undefined && whys.includes(refusal.why)))
}
