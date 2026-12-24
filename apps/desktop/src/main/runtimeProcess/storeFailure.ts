import { shownAt } from '@althar/runtime/repositories'

import type { StoreFailure as ShownFailure } from '../../renderer/data/Services'

/*
 * A store the runtime can't serve, as it says it: an update that couldn't
 * move it (what stopped, a migration or the copy before it, and where the
 * copy from before the update is), one a newer Althar moved on, or a profile another runtime has open;
 * and what was said. The main process keeps it, starts no
 * other runtime, and every window shows it instead of opening. The window
 * gets where the copy is as the person knows the place; showing it in the
 * file manager goes through here, so the page never sends a path.
 */

export interface StoreFailure {
  readonly stopped: 'moving' | 'copying' | 'newer' | 'held'
  /** The copy's path; null where none was made. */
  readonly backup: string | null
  readonly reason: string
  /** With `newer`, the version that opened it last; null where none said. */
  readonly version?: string | null
}

/**
 * The runtime's message, checked; undefined for anything else. A profile
 * another runtime has open (`profile-in-use`) is a failure that moves and
 * copies nothing: `held`, in the words the runtime has for it.
 */
export const storeFailureOf = (message: unknown): StoreFailure | undefined => {
  if (typeof message !== 'object' || message === null) return undefined
  const { type, stopped, backup, reason } = message as Record<string, unknown>
  if (type === 'profile-in-use') return typeof reason === 'string' ? { stopped: 'held', backup: null, reason } : undefined
  if (type === 'store-failed' && stopped === 'newer' && typeof reason === 'string') {
    const { version } = message as Record<string, unknown>
    return { stopped, backup: null, reason, version: typeof version === 'string' ? version : null }
  }
  if (type !== 'store-failed' || (stopped !== 'moving' && stopped !== 'copying') || typeof reason !== 'string') return undefined
  if (backup !== null && typeof backup !== 'string') return undefined
  return { stopped, backup, reason }
}

/** What the window shows: the copy where the person knows it, from ~. A profile in use has none. */
export const failureForWindow = (failure: StoreFailure, home: string): ShownFailure =>
  failure.stopped === 'held'
    ? { stopped: 'held', backup: null, reason: failure.reason }
    : failure.stopped === 'newer'
      ? { stopped: 'newer', backup: null, reason: failure.reason, version: failure.version ?? null }
      : { stopped: failure.stopped, backup: failure.backup === null ? null : shownAt(failure.backup, home), reason: failure.reason }
