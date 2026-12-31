import type { ApiHandlers } from '@althar/contracts'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Accounts } from '../agents/accounts/accounts'
import { AccountSignIns } from '../agents/accounts/accountSignIns'
import { RuntimeConfig } from '../store/instance/config'
import { Folders } from '../workspace/projects/folders'
import { PlanUsage } from '../agents/accounts/planUsage'
import { Policies } from '../policy/policies'
import { Models } from '../agents/models/models'
import { Sessions } from '../sessions/sessions'
import { pauseAccount } from '../sessions/turningOff'
import { SignIns } from '../agents/accounts/signIns'
import type { ApiKit } from './kit'

/**
 * An agent's accounts: adding, naming, ordering, signing in and out, removing.
 * Plan usage, usage limits, which accounts a project uses, and the warning that a sign-in ends.
 */
export const accountsHandlers = ({ actorId, api, accountStatus }: ApiKit) =>
  Effect.gen(function* () {
    const planUsage = yield* PlanUsage
    const sessions = yield* Sessions
    const sql = yield* SqlClient.SqlClient
    const folders = yield* Folders
    const signIns = yield* SignIns
    const accounts = yield* Accounts
    const models = yield* Models
    const accountSignIns = yield* AccountSignIns
    const policies = yield* Policies
    const config = yield* RuntimeConfig
    return {
      AddAccount: ({ agentId, name, grant }) =>
        api(
          Effect.gen(function* () {
            const folder = grant === undefined ? undefined : yield* folders.path(grant)
            const account = yield* accounts.add({ agentId, name, ...(folder === undefined ? {} : { folder }) })
            return yield* accountStatus(account, true)
          }),
        ),
      RenameAccount: ({ accountId, name }) => api(accounts.rename(accountId, name)),
      RemoveAccount: ({ accountId, anyway }) =>
        // Removed, it offers its agent's models no more.
        api(accounts.remove(accountId, { anyway: anyway === true }).pipe(Effect.tap(() => models.forgetAccount(accountId)))),
      SignOutAccount: ({ accountId }) =>
        api(
          Effect.gen(function* () {
            yield* accounts.signOut(accountId)
            // Signed out, it offers its agent's models no more, and every screen says so: checked again, its plan with it.
            yield* models.forgetAccount(accountId)
            yield* signIns.account(yield* accounts.get(accountId), true)
            yield* planUsage.retell
          }),
        ),
      // Paused, it takes no new work; a conversation on it finishes its turn and moves on (`Limits`), so nothing is stopped here.
      PauseAccount: ({ accountId, paused }) =>
        api(
          pauseAccount(accountId, paused).pipe(
            Effect.provideService(Accounts, accounts),
            Effect.provideService(PlanUsage, planUsage),
            Effect.provideService(Sessions, sessions),
            Effect.provideService(SqlClient.SqlClient, sql),
          ),
        ),
      OrderAccounts: ({ agentId, accountIds }) => api(accounts.order(agentId, accountIds)),
      FindAccounts: ({ agentId }) =>
        api(
          Effect.gen(function* () {
            const found = yield* accounts.found(agentId)
            return {
              found: yield* Effect.forEach(found, (place) =>
                Effect.map(folders.allow(place.path), (grant) => ({ grant, name: place.name, path: place.path, tool: place.tool })),
              ),
            }
          }),
        ),
      SignInAccount: ({ accountId, host }) =>
        api(
          Effect.gen(function* () {
            // The agent whose models a sign-in to another host has asked afresh, read before it signs in, as an account removed
            // meanwhile leaves nothing to forget once it has.
            const hosted = host === undefined ? undefined : (yield* accounts.get(accountId)).agentId
            const line = yield* accounts.login(accountId, host)
            // Signed in to another host, it is another sign-in, whose models are asked afresh.
            if (hosted !== undefined) yield* models.forget(hosted)
            // Signed in again in Terminal, it may be someone else's sign-in, offered other models: asked afresh, and again as
            // its sign-in is checked for a while, as Althar can't see the sign-in end there.
            else yield* models.signingIn(accountId)
            // Opened where the app can, in Terminal; elsewhere the person runs it.
            return { line, opened: config.openTerminal === undefined ? false : yield* config.openTerminal(line) }
          }),
        ),
      StartAccountSignIn: ({ accountId, way, host }) =>
        api(accountSignIns.start({ accountId, way, ...(host === undefined ? {} : { host }) })),
      GetAccountSignIn: ({ flowId }) => accountSignIns.get(flowId),
      PasteAccountSignInCode: ({ flowId, code }) => api(accountSignIns.paste(flowId, code)),
      CancelAccountSignIn: ({ flowId }) => api(accountSignIns.cancel(flowId)),
      SetProjectAccounts: ({ projectId, rotate, only }) =>
        api(policies.setAccounts(projectId, only === null ? { rotate } : { rotate, only }, actorId)),
      SetUsageLimit: ({ projectId, policy }) => api(policies.setUsageLimit(projectId, policy, actorId)),
      GetPlanUsage: ({ refresh }) => api(planUsage.now(refresh === true)),
      DismissSignInEnding: ({ accountId, endsAt, stage }) => api(planUsage.dismiss(accountId, endsAt, stage)),
    } satisfies Partial<ApiHandlers>
  })
