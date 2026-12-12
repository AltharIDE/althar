import { type ComponentProps, type ReactNode, useState } from 'react'

import { type AgentStatus, isAgentDefault } from '@althar/contracts'
import { Button, Problem, Switch } from '@althar/ui/primitives'
import { AgentInstall, SettingDrill, SettingGroup, SettingItem, SettingItems, SettingNote } from '@althar/ui/setup'

import { canCall } from '../../../data/client'
import { useModels, useSetAgentOff } from '../../../data/models'
import { useServices } from '../../../data/Services'
import { agentLineOf, brandOf, pinnedOf } from '../../../shared/models/agents'
import { useHomeName } from '../../../shared/words/homeName'
import { AgentAccounts } from '../../accounts/AgentAccounts'
import { AgentProblem, openGuide, StartError } from '../../start/StartView'
import type { Section } from '../setting/sections'
import { text as settingsText } from '../setting/text'
import s from './AgentsSection.module.css'

/** How the agents stand, as the start screen reads them. */
type StartModel = ComponentProps<typeof StartError>['model']
/** Signing an agent's accounts in, as its accounts take it. */
type AccountSignInModel = ComponentProps<typeof AgentAccounts>['signIn']
import { AgentsToInstall, markOf, present } from './AgentsToInstall'
import { ModelsView } from './ModelsView'
import { OwnSetupSection } from './ToolSections'

/*
 * Settings › Agents: the agents of the home the window is on, a module each, as Computers lists its computers: its mark,
 * its name, how its accounts stand in a line under it, how many of its models work may use, and whether Althar uses it
 * at all, as a switch at its end. One with an account to sign in again has a dot, unless the person turned it off. Pressed,
 * it opens in place of the page (SettingDrill): its accounts, a module each, where it is signed in; its models; and what of
 * the person's own setup it didn't load. Only those on the home are here: the others Althar runs are under More agents, to
 * install (AgentsToInstall), and open to their download. Which is open is the page's (useOpenedAgent), so More agents,
 * under them, gives way to it.
 */

export const text = {
  back: 'All agents',
  use: (agent: string) => `Use ${agent}`,
  off: 'Off',
  /** In an agent's page while it is off: what that means for its work. */
  offLine: (agent: string) => `No work goes to ${agent}: its models leave every picker, and its steps go to the next agent with room.`,
  turnOn: 'Turn on',
  unchecked: 'Couldn’t be checked',
  /** None of the agents Althar runs is on the home yet: they are all under More agents. */
  none: (where: string) => `No agent on ${where} yet`,
  more: 'More agents',
  signingIn: 'Signing in…',
  noAccounts: 'No accounts yet',
  accounts: (count: number) => `${count} accounts`,
  /** Its one account, by its name and what pays for it, where that is known. */
  account: (name: string, paid: 'plan' | 'key' | 'unknown') =>
    paid === 'unknown' ? name : `${name} · ${paid === 'plan' ? 'on a plan' : 'per use'}`,
  signedOut: (name: string, alone: boolean) => (alone ? 'Signed out' : `${name} is signed out`),
  signedOutMany: (count: number) => `${count} accounts are signed out`,
  /** None of its accounts takes work. */
  paused: (alone: boolean) => (alone ? 'Paused' : 'All accounts paused'),
  models: (on: number, all: number) =>
    all === 0 ? undefined : on === all ? `${all} ${all === 1 ? 'model' : 'models'}` : `${on} of ${all} models`,
}

/**
 * Which agent is open, kept by the page so a sign-in lasts from one section to another: the one the person was sent here
 * for, as it is asked; the one a sign-in starts for; none as the section opens again, unless one is signing in.
 */
export function useOpenedAgent(section: Section, asked: string | undefined, signingIn: string | undefined) {
  const [opened, setOpened] = useState<string | null>(asked ?? signingIn ?? null)
  const [was, setWas] = useState({ section, asked, signingIn })
  if (was.section !== section || was.asked !== asked || was.signingIn !== signingIn) {
    setWas({ section, asked, signingIn })
    if (asked !== undefined && asked !== was.asked) setOpened(asked)
    else if (signingIn !== undefined && signingIn !== was.signingIn) setOpened(signingIn)
    else if (section !== was.section) setOpened(signingIn ?? null)
  }
  return [opened, setOpened] as const
}

/** An account the person is asked to sign in to: signed out, and not one they paused. */
export const wantsSignIn = (account: AgentStatus['accounts'][number]) => account.signIn === 'signed_out' && account.paused !== true

/** The accounts to sign in again: the agent needs the person, unless they turned it off. */
const signedOut = (agent: AgentStatus) => agent.accounts.filter(wantsSignIn)

/** The one line under its name: what it waits on, else how its accounts stand. */
const detailOf = (agent: AgentStatus, off: boolean, signing: boolean): string => {
  if (off) return text.off
  if (agent.problem !== null) return text.unchecked
  if (signing) return text.signingIn
  const out = signedOut(agent)
  if (out.length > 1) return text.signedOutMany(out.length)
  if (out.length === 1) return text.signedOut(out[0]!.name, agent.accounts.length === 1)
  if (agent.accounts.length === 0) return text.noAccounts
  const [only] = agent.accounts
  if (agent.accounts.every((account) => account.paused === true)) return text.paused(agent.accounts.length === 1)
  return only === undefined || agent.accounts.length > 1 ? text.accounts(agent.accounts.length) : text.account(only.name, only.paidBy)
}

export function AgentsSection({
  start,
  accounts,
  opened,
  onOpen,
  behind,
}: {
  start: StartModel
  accounts: AccountSignInModel
  /** On a home too old to sign its agents in from here: its update, offered over them. */
  behind?: ReactNode
  /** The agent open in place of the page, by its id; null for all of them. */
  opened: string | null
  onOpen: (id: string | null) => void
}) {
  // The agents of the home the window is on: this computer's, or another's, by its name; on an older one, shown only, with its
  // update in place of signing them in.
  const { name: where } = useHomeName()
  const { client } = useServices()
  const signsIn = canCall(client, 'StartAccountSignIn')
  const installs = canCall(client, 'InstallAgent')
  // Which agents the person turned off, as every picker shows them: a switch shows at once, and goes back with a line if it isn't kept.
  const known = useModels()
  const setAgentOff = useSetAgentOff()
  const turns = canCall(client, 'SetAgentOff')
  const [notTurned, setNotTurned] = useState<{ readonly agentId: string; readonly off: boolean } | null>(null)
  const isOff = (agentId: string) => known?.find((offered) => offered.agentId === agentId)?.off === true
  const turn = (agent: AgentStatus, on: boolean) => {
    setNotTurned(null)
    setAgentOff({ agentId: agent.id, off: !on }, () => setNotTurned({ agentId: agent.id, off: !on }))
  }
  // Looking for an agent again, after the person installed it themselves: the agents are read afresh, sign-ins too.
  const [checking, setChecking] = useState(false)
  const checkAgain = () => {
    setChecking(true)
    void start.recheck().finally(() => setChecking(false))
  }
  // Those on the home, in the registry's order, with any that couldn't be checked; the rest are under More agents.
  const all = start.status?.agents ?? []
  const agents = all.filter((agent) => present(agent) || agent.problem !== null)
  if (all.length === 0)
    return (
      <>
        <StartError model={start} />
        <p className={s.quiet}>{settingsText.connecting(where)}</p>
      </>
    )
  const failed = (agent: AgentStatus) =>
    notTurned?.agentId === agent.id && <Problem className={s.failed}>{settingsText.notTurned(agent.name, notTurned.off)}</Problem>
  // Whether Althar uses it, where this window may turn it: on the home, or needing nothing there.
  const switchOf = (agent: AgentStatus) =>
    turns && present(agent) ? (
      <Switch checked={!isOff(agent.id)} onChange={(on) => turn(agent, on)} label={text.use(agent.name)} />
    ) : undefined
  const modelsOf = (agent: AgentStatus) => {
    const offered = known?.find((one) => one.agentId === agent.id)
    const models = (offered?.models ?? []).filter((model) => !isAgentDefault(model))
    return text.models(models.filter((model) => !(offered?.blocked.includes(model.id) ?? false)).length, models.length)
  }

  const open = all.find((agent) => agent.id === opened)
  if (open !== undefined) {
    const off = isOff(open.id)
    const brand = brandOf(open.id)
    const line = agentLineOf(open)
    const use = switchOf(open)
    return (
      <SettingDrill
        title={open.name}
        back={text.back}
        onBack={() => onOpen(null)}
        {...(line === undefined && use === undefined
          ? {}
          : {
              aside: (
                <span className={s.drillAside}>
                  {line}
                  {use}
                </span>
              ),
            })}
      >
        {!signsIn && behind}
        <StartError model={start} />
        {failed(open)}
        {off && (
          <SettingNote
            {...(use === undefined
              ? {}
              : {
                  action: (
                    <Button size="small" onClick={() => turn(open, true)}>
                      {text.turnOn}
                    </Button>
                  ),
                })}
          >
            {text.offLine(open.name)}
          </SettingNote>
        )}
        {open.problem !== null ? (
          <AgentProblem why={open.problem} model={start} />
        ) : present(open) && open.download?.installing !== true ? (
          <>
            <AgentAccounts agent={open} start={start} signIn={accounts} readOnly={!signsIn} />
            {open.installed && <ModelsView key={open.id} agent={open} />}
            {/* What of the person's own setup it doesn't load, where the home reads their agents' tools at all. */}
            {canCall(client, 'GetAgentTools') && <OwnSetupSection agentId={open.id} />}
          </>
        ) : (
          <AgentInstall
            name={open.name}
            text={{ missing: (name: string) => settingsText.agentHere(name, where) }}
            {...(brand === undefined ? {} : { brand })}
            {...(open.download === null ? {} : { size: open.download.size })}
            {...(pinnedOf(open) === undefined ? {} : { pinned: pinnedOf(open) })}
            state={
              open.download?.installing === true
                ? { kind: 'installing' }
                : start.installFailed[open.id] === undefined
                  ? { kind: 'idle' }
                  : { kind: 'failed', why: start.installFailed[open.id] ?? '' }
            }
            // Downloaded where the home lets this window: another computer's home is told its guide instead.
            {...(installs ? { onInstall: () => void start.install(open.id) } : {})}
            {...(open.guide === null ? {} : { onHelp: () => openGuide(start, open.id) })}
            onCheck={checkAgain}
            checking={checking}
            {...(open.noBuild === true ? { noBuild: true } : {})}
          />
        )}
      </SettingDrill>
    )
  }

  return (
    <>
      {/* Once, over every agent: an older home's agents show here, and sign in once it's updated. */}
      {!signsIn && behind}
      <StartError model={start} />
      {agents.map((agent) => failed(agent))}
      {agents.length === 0 ? (
        <SettingNote>{text.none(where)}</SettingNote>
      ) : (
        <SettingItems label={settingsText.agents}>
          {agents.map((agent) => {
            const off = isOff(agent.id)
            const yours = !off && signedOut(agent).length > 0
            const models = present(agent) && agent.problem === null ? modelsOf(agent) : undefined
            const use = switchOf(agent)
            return (
              <SettingItem
                key={agent.id}
                className={off ? s.quieter : undefined}
                mark={markOf(agent)}
                name={agent.name}
                detail={
                  <span className={yours ? s.yours : undefined}>{detailOf(agent, off, accounts.signingIn?.agentId === agent.id)}</span>
                }
                {...(models === undefined && !yours
                  ? {}
                  : {
                      aside: (
                        <span className={s.aside}>
                          {models}
                          {yours && <span className={s.dot} aria-hidden="true" />}
                        </span>
                      ),
                    })}
                {...(use === undefined ? {} : { control: use })}
                onOpen={() => onOpen(agent.id)}
              />
            )
          })}
        </SettingItems>
      )}
      {/* Where the home doesn't show its catalog to this window, More agents is only those to install, here. */}
      {!canCall(client, 'GetAgentCatalog') && (
        <AgentsToInstall start={start} onOpen={onOpen}>
          {(list) => <SettingGroup title={text.more}>{list}</SettingGroup>}
        </AgentsToInstall>
      )}
    </>
  )
}
