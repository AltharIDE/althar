/*
 * What a host gives the runtime, beside its Host port (`@althar/runtime/host`, host.ts): the agents, code hosts and
 * secrets it may give in place of the runtime's own, and what they are made of; what it is told, as types; the errors
 * it tells apart; and the plain functions it shares with the runtime. No service a host would reach inside: what a
 * client does, it does through the API. Where a profile keeps things, and the bridges to the app's main process, are
 * entries of their own.
 */
export { Agents, type AgentEntry, type AgentStderr, type BakedSignIns, signInsOf } from './store/instance/config'
export { Connectors, type Screenshot, type Shot } from './store/instance/config'
export * from './kit/errors/errors'
export { Secrets, SecretsUnavailable } from './connections/secrets'
export { type OnDevice } from './agents/installs/installs'
export { type WorkerExecutionPlatform } from './store/plans/workerExecution'
export { ApprovalCredentials } from './api/clients/permissionApprovals'
export { PtySpawner, type Pty } from './workspace/launches/terminals'
export { CALL_FAILED, type Failure } from './store/instance/failures'
export { type Settled, type Took, type UsageEvent } from './read/usage/usageData'
export { words } from './store/words/words'
export { redact } from './store/artifacts/diagnostics'
export { gitFields } from './kit/git/gitSaid'
export { AfterOpen, startup } from './kit/background/startup'
export { lagLogged, watchLag } from './kit/background/lag'
