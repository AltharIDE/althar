import type { AccountStatus, AgentStatus } from '@althar/contracts'
import { type AccountEntry, Accounts, AccountSignIn } from '@althar/ui/setup'
import { words } from '@althar/words'

import { signInCautionOf, signInWordsOf, waysFrom } from '../../shared/models/agents'
import { shortFolder } from '../../shared/words/folders'
import { clock } from '../../shared/words/time'
import { useWorkspaceName } from '../workspaces/useWorkspaces'
import type { StartModel } from '../start/useStart'
import type { AccountSignInModel } from './useAccountSignIn'
import { useAccountRemoval } from './useAccountRemoval'

/*
 * An agent's accounts, drawn by the kit: one quiet line each, in the order
 * work tries them, each to sign in again, rename, move and remove, with a
 * moment to take a removal back (useAccountRemoval); the usual folder's to
 * sign out too, where its agent has a command that does. Adding one
 * or signing one in happens in the list, in the line it is for, by the ways
 * the agent offers: the browser and a one-time code where Althar runs its
 * login, Terminal for any with a command of its own, or a folder another
 * tool signed in.
 */

/**
 * The providers within the agent the line says, each in its own state: one paid a way Althar knows (OpenCode Go on a plan,
 * Zen per use), and any that refused work lately, as the button that signs it in. None where none is either.
 */
const providersOf = (account: AccountStatus): Pick<AccountEntry, 'providers'> => {
  const said = (account.providers ?? []).filter((provider) => provider.refusedAt !== null || provider.pays !== undefined)
  if (said.length === 0) return {}
  return {
    providers: said.map((provider) => ({
      name: provider.name,
      ...(provider.pays === undefined ? {} : { paid: provider.pays }),
      ...(provider.refusedAt === null ? {} : { refused: true }),
    })),
  }
}

/**
 * When an account's sign-in ends, where its agent says, only once it ends soon: within the days the runtime raises its one
 * warning in. Quiet before then, and none once it has ended, as its row then says it is signed out.
 */
const endsOf = (account: AccountStatus, now: Date): Pick<AccountEntry, 'ends'> => {
  const at = account.endsAt === undefined ? Number.NaN : Date.parse(account.endsAt)
  if (account.endsAt === undefined || account.endsSoon !== true || Number.isNaN(at) || at <= now.getTime()) return {}
  return { ends: { at: clock(account.endsAt, now) } }
}

/** An account, as a line of the kit's list of an agent's accounts. */
export const accountEntry = (account: AccountStatus, now: Date = new Date()): AccountEntry => ({
  id: account.id,
  name: account.name,
  ...(account.paused === true ? { paused: true } : {}),
  ...endsOf(account, now),
  // Each provider within the agent in its own state, one that refused work lately as the line's button.
  ...providersOf(account),
  place:
    account.home === null
      ? { kind: 'usual' }
      : account.adoptedFrom === null
        ? { kind: 'own' }
        : { kind: 'adopted', folder: shortFolder(account.home), from: account.adoptedFrom },
  state:
    account.outUntil !== null
      ? { kind: 'out', back: clock(account.outUntil, now) }
      : account.signIn === 'signed_out'
        ? { kind: 'signedOut' }
        : { kind: 'ready', ...(account.paidBy === 'unknown' ? {} : { paid: account.paidBy }) },
})

/**
 * The agent's own sign-in, in the line it is for: the ways in the agent
 * offers, then each step of the way chosen. Nothing while no sign-in of this
 * agent is under way. `position` and `account` say which line it stands in.
 */
export function AgentSignIn({
  agent,
  signIn,
  position,
  account,
}: {
  agent: AgentStatus
  signIn: AccountSignInModel
  position: number
  account?: { readonly name: string }
}) {
  const flow = signIn.signingIn?.agentId === agent.id ? signIn.signingIn : null
  // The workspace the agent signs in on: this computer, or another's, where no folder of this one's can be chosen.
  const home = useWorkspaceName()
  if (flow === null) return null
  const caution = signInCautionOf(agent.id)
  const ways = waysFrom(agent, home.remote)
  return (
    <AccountSignIn
      agent={agent.name}
      text={{
        folder: words.app.settings.agentAccounts.folderOn(home.name),
        ...(agent.id === 'copilot-direct' ? { checking: () => words.app.settings.agentAccounts.connectingGitHub } : {}),
      }}
      position={position}
      {...(account === undefined ? {} : { account })}
      {...(caution === undefined ? {} : { caution })}
      step={flow.step}
      ways={{
        ...(ways.includes('browser') ? { browser: signInWordsOf(agent.id).plan } : {}),
        ...(ways.includes('device') ? { code: true } : {}),
        // An agent that signs in only inside Althar has no command for a terminal.
        terminal: agent.login !== '',
        ...(agent.id === 'copilot-direct' || agent.id === 'copilot' ? { enterprise: true } : {}),
        found: signIn.found.map((place) => ({ id: place.grant, name: place.name, folder: shortFolder(place.path), from: place.tool })),
        choose: agent.id !== 'copilot-direct' && !home.remote,
      }}
      onWay={signIn.way}
      onEnterprise={signIn.enterprise}
      onOpen={signIn.reopen}
      onCheck={signIn.check}
      onPaste={signIn.paste}
      onAdopt={signIn.adopt}
      onChooseFolder={signIn.chooseFolder}
      onBack={signIn.back}
      onDone={signIn.done}
      onCancel={signIn.cancel}
    />
  )
}

export function AgentAccounts({
  agent,
  start,
  signIn,
  readOnly = false,
}: {
  agent: AgentStatus
  start: StartModel
  signIn: AccountSignInModel
  /** Shown only, with nothing to press: on a workspace that doesn't let this window sign its agents in. */
  readOnly?: boolean
}) {
  const flow = signIn.signingIn?.agentId === agent.id ? signIn.signingIn : null
  const removal = useAccountRemoval(start.removeAccount)
  const removing = removal.removing?.agentId === agent.id ? removal.removing : null
  // The account made for a sign-in under way is that sign-in's line until it is named; one being removed is gone already.
  const accounts = agent.accounts.filter((account) => account.id !== flow?.made && account.id !== removing?.accountId)
  const again = flow?.again == null ? undefined : accounts.find((account) => account.id === flow.again)
  // Shown only, it has no sign-in to show either.
  const node =
    readOnly || flow === null ? null : (
      <AgentSignIn
        agent={agent}
        signIn={signIn}
        position={again === undefined ? accounts.length + 1 : accounts.indexOf(again) + 1}
        {...(again === undefined ? {} : { account: { name: again.name } })}
      />
    )
  return (
    <Accounts
      agent={agent.name}
      accounts={accounts.map((account) =>
        accountEntry(
          agent.id === 'copilot-direct' && (!agent.installed || account.signIn === 'unknown')
            ? { ...account, signIn: 'signed_out' }
            : account,
        ),
      )}
      {...(readOnly
        ? {}
        : {
            // An agent whose sign-in every folder shares has its one account (the registry's `workspace.accounts`): added only where
            // the person removed it, which brings it back.
            ...(agent.addsAccounts || agent.accounts.length === 0 ? { onAdd: () => signIn.add(agent.id) } : {}),
            onSignIn: (accountId: string) => signIn.again(agent.id, accountId),
            onRename: (accountId: string, name: string) => void start.renameAccount(accountId, name),
            onMove: (accountId: string, to: 'up' | 'down') => void start.moveAccount(agent.id, accountId, to),
            onPause: (accountId: string, paused: boolean) => void start.pauseAccount(accountId, paused),
            onRemove: (accountId: string) =>
              removal.remove({
                accountId,
                agentId: agent.id,
                name: accounts.find((account) => account.id === accountId)?.name ?? '',
                at: accounts.findIndex((account) => account.id === accountId),
              }),
            // The usual folder's account, signed out with the agent's own command, where it has one that does.
            ...(agent.signsOut === true ? { onSignOut: (accountId: string) => void start.signOutAccount(accountId) } : {}),
          })}
      {...(flow === null || node === null ? {} : { signIn: { account: flow.again, at: accounts.length, node } })}
      {...(removing === null ? {} : { removed: { name: removing.name, at: removing.at, onUndo: removal.undo } })}
    />
  )
}
