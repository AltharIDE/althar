/*
 * What a host gives the runtime, beside its Host port (`@althar/runtime/host`, Host.ts): the agents, code hosts and
 * secrets it may give in place of the runtime's own, and what they are made of; what it is told, as types; the errors
 * it tells apart; and the plain functions it shares with the runtime. No service a host would reach inside: what a
 * client does, it does through the API. Where a profile keeps things, and the bridges to the app's main process, are
 * entries of their own.
 */
export { Agents, type AgentEntry, type AgentStderr, type BakedSignIns, signInsOf } from './Config'
export { Connectors, type Screenshot, type Shot } from './Config'
export * from './errors'
export { Secrets, SecretsUnavailable } from './Secrets'
export { type OnDevice } from './Installs'
export { type WorkerExecutionPlatform } from './workerExecution'
export { ApprovalCredentials } from './permissionApprovals'
export { PtySpawner, type Pty } from './Terminals'
export { CALL_FAILED, type Failure } from './Failures'
export { type Settled, type Took, type UsageEvent } from './UsageData'
export { words } from './words'
export { redact } from './diagnostics'
export { gitFields } from './gitSaid'
export { AfterOpen, startup } from './startup'
export { lagLogged, watchLag } from './lag'
