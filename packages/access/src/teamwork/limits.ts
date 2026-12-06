// Generated from core/src/wakes.rs by `bun run build:rules`. Change the Rust, then run it.

/** The limits on agents waking teammates' agents, unless a caller gives its own. */
export const defaultWakeLimits = {
  duplicateWindowMs: 600000,
  maxHops: 3,
  maxLength: 2000,
  perPairPerHour: 6,
  perPersonPerDay: 30,
} as const
