/*
 * Whose quota ran out, kept with the fact that it did (the runtime's agents/accounts/quotaBlocks.ts). An account's status said
 * only that the account was out: one provider's limit within an agent that reaches several (OpenCode) counted for all of them,
 * and any turn of the account's, on any of them, seemed to show it was back.
 *
 * `provider` is the provider within the agent, null where the account has one quota; `pool` the models a limit of their own
 * stopped, as the plan's window names them (Opus's week), null for all; `worker_id` the worker it ran out on, which uses its own
 * sign-in, null for this computer's. A session says its worker too, so a turn there shows only that worker's quota works.
 * Statuses from before say none of it, and count for the whole account, as they did.
 */
export const statements: ReadonlyArray<string> = [
  'ALTER TABLE account_statuses ADD COLUMN provider TEXT',
  'ALTER TABLE account_statuses ADD COLUMN pool TEXT',
  'ALTER TABLE account_statuses ADD COLUMN worker_id TEXT',
  'ALTER TABLE provider_sessions ADD COLUMN worker_id TEXT',
  // An account's turns since its quota ran out, read each time work is placed: found among every session without it.
  'CREATE INDEX provider_sessions_by_account ON provider_sessions (account_id)',
]
