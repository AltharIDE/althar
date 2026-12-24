import { Cause } from 'effect'

/* Whether something failed as the disk the store is on has no room left. */

/** SQLite's SQLITE_FULL: no room for a write, in the database or its log. */
const FULL = 13

const fieldOf = (value: object, key: string): unknown => (key in value ? Reflect.get(value, key) : undefined)

/** Whether an error is the store's of having no room, or was caused by one. */
export const saysFull = (error: unknown): boolean => {
  for (
    let at = error, depth = 0;
    typeof at === 'object' && at !== null && depth < 8;
    at = fieldOf(at, 'cause') ?? fieldOf(at, 'reason'), depth++
  ) {
    const code = fieldOf(at, 'errcode')
    if (typeof code === 'number' && (code & 0xff) === FULL) return true
    const message = fieldOf(at, 'message')
    if (typeof message === 'string' && message.includes('database or disk is full')) return true
  }
  return false
}

/** Whether something failed because the store's disk is full. */
export const outOfRoom = (cause: Cause.Cause<unknown>): boolean =>
  cause.reasons.some((reason) =>
    saysFull(Cause.isFailReason(reason) ? reason.error : Cause.isDieReason(reason) ? reason.defect : undefined),
  )
