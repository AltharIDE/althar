/*
 * Whose quota ran out, kept with the fact that it did (the runtime's agents/accounts/quotaBlocks.ts). An account's status said
 * only that the account was out: one provider's limit within an agent that reaches several (OpenCode) counted for all of them,
 * and any turn of the account's, on any of them, seemed to show it was back.
 *
 * `provider` is the provider within the agent, null where the account has one quota; `pool` the models a limit of their own
 * stopped, as the plan's window names them (Opus's week), null for all; `worker_id` the worker it ran out on, which uses its own
 * sign-in, null for this computer's. A session says its worker too, so a turn there shows only that worker's quota works.
 * Statuses from before say none of it, and count for the whole account, as they did.
 *
 * A principal is one sign-in of an account: `signed_in_at` is when it took the place of the one before, null where nothing says
 * that it did, and `subscription` a fingerprint of the subscription it is on, null where its agent doesn't say. What ran out was
 * the sign-in's, and is that of every other on the same subscription.
 */
export const statements: ReadonlyArray<string> = [
  'ALTER TABLE account_statuses ADD COLUMN provider TEXT',
  'ALTER TABLE account_statuses ADD COLUMN pool TEXT',
  'ALTER TABLE account_statuses ADD COLUMN worker_id TEXT',
  'ALTER TABLE provider_sessions ADD COLUMN worker_id TEXT',
  'ALTER TABLE principals ADD COLUMN subscription TEXT',
  'ALTER TABLE principals ADD COLUMN signed_in_at TEXT',
  'CREATE INDEX principals_by_account ON principals (account_id, observed_at)',
  'CREATE INDEX principals_by_subscription ON principals (subscription) WHERE subscription IS NOT NULL',
  // An account's turns since its quota ran out, read each time work is placed: found among every session without it.
  'CREATE INDEX provider_sessions_by_account ON provider_sessions (account_id)',
]
