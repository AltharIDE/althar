import { useEffect, useState } from 'react'

import { type AgentStatus, MOST_AT_ONCE } from '@althar/contracts'
import { fewerOf, UpdateReady } from '@althar/ui/chrome'
import { EdgeSpot, Icon } from '@althar/ui/foundations'
import { Choices, LinkButton, Segmented, Problem } from '@althar/ui/primitives'
import {
  AboutHeader,
  AgentInstall,
  AgentsAtOnce,
  BrowserPreferences,
  type AgentTab,
  AgentTabList,
  AgentTabPanel,
  AgentTabs,
  CoAuthor,
  CoAuthorFace,
  DictationSettings,
  DockPreview,
  EdgeHere,
  EdgeMini,
  EdgePlaces,
  KeepAwake,
  SettingGroup,
  NotificationSettings,
  NotificationSound,
  type NotifyChoices,
  OpenFilesIn,
  ReviewSeal,
  ReviewSealGlyph,
  SettingList,
  SettingRow,
  SettingsLayout,
  SettingsNav,
  SettingSwitch,
  HelpImprove,
  Storage,
  TaskFolderPlace,
  TaskFolders,
  taskFoldersText,
} from '@althar/ui/setup'

import altharFace from '../../../../resources/faces/althar-ai.svg'
import type { AccentSource, Appearance } from '../../../main/preferences/appPreferences'
import { SYSTEM_SOUND } from '../../../main/attention/notify'
import { canCall } from '../../data/client'
import { useAgentsOff, useModels, useSetAgentOff } from '../../data/models'
import { type StoragePlace, useServices } from '../../data/Services'
import { agentLineOf, brandOf, canPick, pinnedOf } from '../../shared/models/agents'
import { systemAccentState } from '../../shared/window/accent'
import { useAppVersion } from '../../shared/window/appVersion'
import { LAST_WITHOUT_HOME_SETTINGS, LAST_WITHOUT_INSTRUCTIONS, LAST_WITHOUT_PROJECT_SETTINGS } from '../../../workspaces/workspaces'
import { behindText, WorkspaceBehind } from '../workspaces/WorkspaceBehind'
import { farText, WorkspaceHolds, type Unshown } from '../workspaces/WorkspaceHolds'
import { device, platform } from '../../shared/words/device'
import { useWorkspaceName } from '../../shared/words/workspaceName'
import { choosing, edgePlaces, edgeWords } from '../../shared/window/edge'
import { useEditorPictures, useEditorsRead } from '../../shared/code/OpenIn'
import { usePlaces } from '../../shared/computers/usePlaces'
import { type PreferencesModel, usePreferences } from '../../shared/window/usePreferences'
import { useSounds } from '../../shared/window/useSounds'
import { CHANGELOG, COMMUNITY, WEBSITE } from '../../shared/window/links'
import { useUpdate } from '../../shared/window/useUpdate'
import { useDesktopChrome } from '../../shared/window/useWindowChrome'
import { AgentAccounts } from '../accounts/AgentAccounts'
import { type AccountSignInModel, useAccountSignIn } from '../accounts/useAccountSignIn'
import { ConnectionsView } from '../connections/ConnectionsView'
import { type ConnectionsModel, useConnections } from '../connections/useConnections'
import { AgentProblem, openGuide, StartError } from '../start/StartView'
import type { StartModel } from '../start/useStart'
import { EXAMPLE, IslandPicture, MenuPicture, shownGlance } from './appearance/EdgePicture'
import { ComputersSection } from './computer/ComputersSection'
import { ModelsView } from './agents/ModelsView'
import { QuickCards } from './QuickCards'
import { ChangedBy } from './setting/ChangedBy'
import { AccountDeletionBanner } from './account/AccountDeletionBanner'
import { AccountSection } from './account/AccountSection'
import { CLOUD_SIGN_IN } from '../../shared/account/useCloudSignIn'
import { YourAccountCard } from './account/YourAccountCard'
import { FIRST_SECTION, groupsFor, type Section, type SectionGroup, type SettingsFocus, sectionText } from './setting/sections'
import { useFeature } from '../../shared/window/features'
import { type SettingsWorkspace, useSettingsWorkspace } from './setting/workspace'
import { WorkspaceSettings } from './computer/WorkspaceSettings'
import s from './setting/Settings.module.css'
import { text } from './setting/text'
import { useDictationSettings } from './computer/useDictationSettings'
import { useAgentsAtOnce } from './computer/useAgentsAtOnce'
import { useAutomationsPaused } from './tasks/useAutomationsPaused'
import { type AppIconModel, useAppIcon } from './appearance/useAppIcon'
import { useCoAuthor } from './tasks/useCoAuthor'
import { useReviewSeal } from './tasks/useReviewSeal'
import { useEdgeGlance } from './appearance/useEdgeGlance'
import { TasksSection } from './tasks/TasksSection'
import { type EdgePlaceModel, useEdgePlace } from './appearance/useEdgePlace'
import { PresetsSection, presetsText } from './tasks/PresetsSection'
import { usePostTeamReviews } from './tasks/usePostTeamReviews'
import { PLACES, useStorage } from './computer/useStorage'
import { type RunOutside, useRunOutside } from './tasks/useRunOutside'
import { useTaskFolderPlace } from './computer/useTaskFolderPlace'
import { useTaskFolders } from './computer/useTaskFolders'
import { OwnSetupSection, ServersSection, SkillsSection } from './agents/ToolSections'
import { AgentCatalogSection } from './agents/AgentCatalogSection'
import { InstructionsSection } from '../../shared/instructions/InstructionsSection'
import { type InstructionsModel, useInstructions } from '../../shared/instructions/useInstructions'

/*
 * Althar's settings, as a tab of the window beside the workspace's. Down the
 * side, the quick settings' cards, what is changed most often, then every
 * section by what it is about; beside them, the section open, on a sheet of
 * its own with a line on what it is for. The agents are signed in here: a
 * sign-in under way lasts while the tab does, from one section to another,
 * and is left, as Cancel leaves it, when the tab closes or another has the
 * window. Each change goes out at once; one that can't be kept is said
 * where it was made, and what was kept comes back. Nothing here says what
 * is running: settings are calm.
 */

/** The person's instructions for every project, where the window's workspace doesn't show them here. */
const unshownInstructions: Unshown = {
  icon: 'pencil',
  title: (workspace: string) => `Your instructions for every project stay on ${workspace} for now`,
  line: `${farText('them')} Its agents there still follow them.`,
}

export interface SettingsPageProps {
  start: StartModel
  /** The section open, as the tab's address says it. */
  section: Section
  /** Opens a section; with a focus, that setting comes into view and lights for a moment. */
  onSection: (section: Section, focus?: SettingsFocus) => void
  /** The setting the person was sent to, as the tab's address says it. */
  focus?: SettingsFocus
  /** Opens a task, by its thread: one whose folder shows under Work on this computer. */
  onTask?: (threadId: string) => void
  /** About Althar's What's new: Althar's own page, in the window. Without it, the notes in the browser. */
  onWhatsNew?: () => void
  /**
   * An agent to sign in again, by its id, as a signed-out agent's error asks:
   * its tab opens, with its sign-in started, once while the page shows.
   */
  signIn?: string
  /** Its account to sign in again, where one is meant: one whose sign-in ends soon. */
  account?: string
  /** An agent whose tab opens, nothing started: one that isn't installed, where its Install is. */
  agent?: string
  /** The computer opened out in Computers, as the tab's address says it: the workspace, or a worker by its id. */
  worker?: string
  /** Opens a computer out in Computers, or none: all of them. */
  onComputer?: (id: string | null) => void
  /** Your account's sign-in, asked for in the address (`signIn`), started: the address forgets the ask, so nothing starts it again. */
  onSignInTaken?: () => void
}

export function SettingsPage({
  start,
  section: addressed,
  onSection,
  focus,
  onTask,
  onWhatsNew,
  signIn,
  account: meant,
  agent: shown,
  worker,
  onComputer,
  onSignInTaken,
}: SettingsPageProps) {
  // The person's Althar account is behind its feature flag, off until accounts ship: off, its address opens the first section.
  const accountsOn = useFeature('accounts')
  const section = addressed === 'account' && !accountsOn ? FIRST_SECTION : addressed
  const preferences = usePreferences()
  const sounds = useSounds()
  const connections = useConnections()
  const { client } = useServices()
  const catalog = canCall(client, 'GetAgentCatalog')
  // An older workspace doesn't let this window sign its agents in: a link to an agent's sign-in opens its tab, with its update.
  const signsIn = canCall(client, 'StartAccountSignIn')
  // Here, and not in the agents' section, so a sign-in lasts from one section to another.
  const accounts = useAccountSignIn(start)
  // Here too, so a choice still being kept outlasts a look at another section; where Althar shows is asked again as its section opens.
  const looks: Looks = { appIcon: useAppIcon(), edge: useEdgePlace(section === 'appearance') }
  // And what the person is writing of their instructions, unsaved, so a look at another section loses none of it.
  const instructions = useInstructions(null)
  const agents = start.status?.agents ?? []
  const off = useAgentsOff()
  // Asked to sign an agent in again: its tab opens with its signed-out account's sign-in started, which takes focus. Once.
  const [asked, setAsked] = useState(signIn ?? shown)
  if ((signIn ?? shown) !== undefined && (signIn ?? shown) !== asked) setAsked(signIn ?? shown)
  // Started once the agents are read again as the page opens: a read already under way would take a Terminal sign-in as done.
  const [openedAt] = useState(start.checkedAt)
  const wanted = signsIn && start.checkedAt > openedAt ? agents.find((agent) => agent.id === signIn) : undefined
  useEffect(() => {
    if (wanted === undefined) return
    if (wanted.installed && wanted.problem === null) {
      // The account signed out, else one a provider within it refused (OpenCode Go), else its first.
      const account =
        wanted.accounts.find((one) => one.id === meant) ??
        wanted.accounts.find((one) => one.signIn === 'signed_out') ??
        wanted.accounts.find((one) => one.providers?.some((provider) => provider.refusedAt !== null) === true) ??
        wanted.accounts[0]
      if (account === undefined) accounts.add(wanted.id)
      else accounts.again(wanted.id, account.id)
    }
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- started once for the agent and account asked about, as it is read
  }, [wanted?.id, meant])
  // A section where something waits on the person has a dot: an account to sign in again.
  const yours: Partial<Record<Section, boolean>> = {
    agents: agents.some((agent) => !off.has(agent.id) && agent.accounts.some((account) => account.signIn === 'signed_out')),
    'code-hosts': connections.list?.connections.some((connection) => connection.state === 'reauth_required') === true,
  }
  const open = sectionText[section]
  const workspace = useSettingsWorkspace()
  const navItem = (id: Section) => ({
    id,
    title: sectionText[id].title,
    icon: sectionText[id].icon,
    ...(yours[id] === true ? { yours: true } : {}),
  })
  const navGroup = (group: SectionGroup) => ('sections' in group ? { ...group, sections: group.sections.map(navItem) } : group.map(navItem))
  return (
    <SettingsLayout
      section={section}
      title={open.title}
      {...(workspace.remote || !accountsOn ? {} : { banner: <AccountDeletionBanner /> })}
      side={
        <>
          {/* Who the person is, on top: their Althar account is this computer's, so a window on another workspace has none. */}
          {!workspace.remote && accountsOn && <YourAccountCard current={section === 'account'} onOpen={() => onSection('account')} />}
          <QuickCards side preferences={preferences} sounds={sounds.list} onSection={onSection} />
          <Failed when={preferences.failed} />
          <SettingsNav
            label={text.settings}
            groups={groupsFor(workspace).map(navGroup)}
            value={section}
            onChange={(next) => onSection(next)}
          />
        </>
      }
    >
      <ChangedBy projectId={null} section={`althar/${section}`} />
      <SectionBody
        section={section}
        start={start}
        accounts={accounts}
        connections={connections}
        looks={looks}
        instructions={instructions}
        workspace={workspace}
        {...(asked === undefined ? {} : { asked })}
        accountAsked={signIn === CLOUD_SIGN_IN}
        {...(onSignInTaken === undefined ? {} : { onSignInTaken })}
        {...(onTask === undefined ? {} : { onTask })}
        {...(onWhatsNew === undefined ? {} : { onWhatsNew })}
        lit={focus === 'task-folders'}
        onFreeUp={() => onSection('this-mac', 'task-folders')}
        computer={worker ?? null}
        onComputer={onComputer ?? (() => onSection('computers'))}
      />
      {/* More agents, where the workspace lets this window read them: another computer's workspace doesn't, so they aren't offered. */}
      {catalog && (
        <div hidden={section !== 'agents'}>
          <AgentCatalogSection start={start} active={section === 'agents'} />
        </div>
      )}
    </SettingsLayout>
  )
}

/** How Althar looks: its icon, and where it shows in another app. */
interface Looks {
  readonly appIcon: AppIconModel
  readonly edge: EdgePlaceModel
}

function SectionBody({
  section,
  start,
  accounts,
  connections,
  looks,
  instructions,
  workspace,
  asked,
  accountAsked,
  onSignInTaken,
  onTask,
  onWhatsNew,
  lit,
  onFreeUp,
  computer,
  onComputer,
}: {
  section: Section
  start: StartModel
  accounts: AccountSignInModel
  connections: ConnectionsModel
  looks: Looks
  /** The person's instructions for every project, as they are being written. */
  instructions: InstructionsModel
  /** The workspace the window is on, whose sections are its own. */
  workspace: SettingsWorkspace
  /** The agent the person was sent here to sign in again. */
  asked?: string
  /** Sent here to sign in to Althar again, as the window's bar does: until it is taken. */
  accountAsked: boolean
  onSignInTaken?: () => void
  onTask?: (threadId: string) => void
  onWhatsNew?: () => void
  /** The task folders' row comes into view and lights for a moment: the person was sent there to free space. */
  lit: boolean
  /** Sends the person to the task folders' row, from About's storage. */
  onFreeUp: () => void
  /** The computer opened out in Computers. */
  computer: string | null
  onComputer: (id: string | null) => void
}) {
  const { client } = useServices()
  switch (section) {
    case 'account':
      return <AccountSection signInAsked={accountAsked} {...(onSignInTaken === undefined ? {} : { onTaken: onSignInTaken })} />
    case 'agents':
      return <AgentsSection start={start} accounts={accounts} {...(asked === undefined ? {} : { asked })} />
    case 'mcp-servers':
      // A workspace's own, where it shows them to its window; an older one offers its update in their place.
      return workspace.remote && !canCall(client, 'GetAgentTools') ? (
        <WorkspaceBehind line={behindText.servers} since={LAST_WITHOUT_HOME_SETTINGS} />
      ) : (
        <ServersSection start={start} {...(workspace.remote ? { whose: `${workspace.name}’s` } : {})} />
      )
    case 'skills':
      return workspace.remote && !canCall(client, 'ListSkills') ? (
        <WorkspaceBehind line={behindText.skills} since={LAST_WITHOUT_HOME_SETTINGS} />
      ) : (
        <SkillsSection start={start} {...(workspace.remote ? { whose: `${workspace.name}’s` } : {})} />
      )
    case 'instructions':
      // A workspace's own, shown to a window on another computer as they stand: only its own window changes them.
      return (
        <WorkspaceHolds
          reads={['GetInstructions']}
          changes={['SetInstructions']}
          unshown={unshownInstructions}
          since={LAST_WITHOUT_INSTRUCTIONS}
          behind={behindText.instructions}
        >
          <InstructionsSection model={instructions} />
        </WorkspaceHolds>
      )
    case 'code-hosts':
      return <CodeHostsSection model={connections} />
    case 'computers':
      return (
        <ComputersSection
          start={start}
          opened={computer}
          onOpen={onComputer}
          onTask={onTask}
          // A workspace's finished tasks' folders are on its disk: under it, with its agents at once.
          {...(workspace.remote ? { folders: <WorkspaceFolders workspace={workspace.name} lit={lit} onTask={onTask} /> } : {})}
        />
      )
    case 'this-mac':
      return <ThisMacSection workspace={workspace} lit={lit} {...(onTask === undefined ? {} : { onTask })} />
    case 'tasks':
      return (
        <WorkspaceSettings>
          <TasksSection />
          {/* A workspace's automations are its own: paused here, with how its tasks go, rather than with this computer's. */}
          {workspace.remote && <PauseAutomations />}
          <SettingGroup title={presetsText.title} headingLevel={2}>
            <PresetsSection agents={(start.status?.agents ?? []).filter(canPick)} />
          </SettingGroup>
        </WorkspaceSettings>
      )
    case 'pull-requests':
      return (
        <WorkspaceSettings>
          <ReviewsSection connections={connections} />
        </WorkspaceSettings>
      )
    case 'notifications':
      return <NotificationsSection />
    case 'appearance':
      return <AppearanceSection {...looks} />
    case 'editor-and-browser':
      return (
        <>
          <EditorSection />
          <SettingGroup title={text.pageBesideConversations} headingLevel={2}>
            <BrowserSection />
          </SettingGroup>
        </>
      )
    case 'about':
      return (
        <AboutSection
          start={start}
          // This computer's storage is measured by its own runtime, which a workspace's window doesn't reach: it shows here only.
          {...(workspace.remote ? {} : { onFreeUp })}
          {...(onWhatsNew === undefined ? {} : { onWhatsNew })}
        />
      )
  }
}

/** What couldn't be kept, said where it was made. */
function Failed({ when, children = text.failed }: { when: boolean; children?: string }) {
  if (!when) return null
  return <Problem className={s.failed}>{children}</Problem>
}

/**
 * The code hosts and trackers, on another computer's workspace as on this one's, connected there from here. An older workspace that
 * can't connect one from here offers its update in their place.
 */
function CodeHostsSection({ model }: { model: ConnectionsModel }) {
  const { client } = useServices()
  if (!canCall(client, 'ConnectToken')) return <WorkspaceBehind line={behindText.hosts} />
  return <ConnectionsView model={model} columns />
}

/* ---- the agents ------------------------------------------------------------------- */

/** An agent as a tab: a dot on one with an account signed out, unless the person turned it off, which its tab says. */
const tabOf = (agent: AgentStatus, off: boolean): AgentTab => {
  const brand = brandOf(agent.id)
  const line = agentLineOf(agent)
  return {
    id: agent.id,
    name: agent.name,
    ...(brand === undefined ? {} : { brand }),
    ...(line === undefined ? {} : { line }),
    ...(off ? { off: true } : {}),
    ...(!off && agent.accounts.some((account) => account.signIn === 'signed_out') ? { yours: true } : {}),
    // Not on this computer: its tab quieter, after those that are.
    ...(agent.installed || agent.id === 'copilot-direct' ? {} : { away: true }),
  }
}

/** The agents, one at a time by their tabs: each one's accounts, and the models its work may use; or downloading one that isn't here. */
function AgentsSection({ start, accounts, asked }: { start: StartModel; accounts: AccountSignInModel; asked?: string }) {
  const [agentId, setAgentId] = useState<string | null>(null)
  // The agents of the workspace the window is on: this computer's, or another's, by its name; on an older one, shown only, with its
  // update in place of signing them in.
  const { name: where } = useWorkspaceName()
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
  // Those on this computer first, then the others Althar runs, each in the registry's order.
  const all = start.status?.agents ?? []
  const agents = [...all.filter((agent) => agent.installed), ...all.filter((agent) => !agent.installed)]
  // The agent chosen, else the one signing in, else the one the person was sent here for, else one that needs them, else the first.
  const chosen =
    agents.find((agent) => agent.id === agentId) ??
    agents.find((agent) => agent.id === accounts.signingIn?.agentId) ??
    agents.find((agent) => agent.id === asked) ??
    agents.find((agent) => !isOff(agent.id) && agent.accounts.some((account) => account.signIn === 'signed_out')) ??
    agents[0]
  if (chosen === undefined)
    return (
      <>
        <StartError model={start} />
        <p className={s.quiet}>{text.connecting(where)}</p>
      </>
    )
  const brand = brandOf(chosen.id)
  return (
    <>
      {/* Once, over every agent: an older workspace's agents show here, and sign in once it's updated. */}
      {!signsIn && <WorkspaceBehind line={behindText.agents} />}
      <AgentTabs value={chosen.id} onValueChange={setAgentId} className={s.agents}>
        <AgentTabList
          label={text.agents}
          agents={agents.map((agent) => tabOf(agent, isOff(agent.id)))}
          text={{ away: `not on ${where}` }}
        />
        <StartError model={start} />
        {/* What its work may use, beside its accounts, once it is on this computer and can say; and whether Althar uses it at all. */}
        <AgentTabPanel
          agent={tabOf(chosen, isOff(chosen.id))}
          headingLevel={2}
          {...(chosen.installed ? { aside: <ModelsView key={chosen.id} agent={chosen} /> } : {})}
          {...(turns && (chosen.installed || chosen.id === 'copilot-direct') ? { onUse: (on: boolean) => turn(chosen, on) } : {})}
        >
          <Failed when={notTurned?.agentId === chosen.id}>{text.notTurned(chosen.name, notTurned?.off ?? true)}</Failed>
          {chosen.problem !== null ? (
            <AgentProblem why={chosen.problem} model={start} />
          ) : chosen.id === 'copilot-direct' || (chosen.installed && chosen.download?.installing !== true) ? (
            <>
              <AgentAccounts agent={chosen} start={start} signIn={accounts} readOnly={!signsIn} />
              {/* What of the person's own setup it doesn't load, where the workspace reads their agents' tools at all. */}
              {canCall(client, 'GetAgentTools') && <OwnSetupSection agentId={chosen.id} />}
            </>
          ) : (
            <AgentInstall
              name={chosen.name}
              text={{ missing: (name: string) => text.agentHere(name, where) }}
              {...(brand === undefined ? {} : { brand })}
              {...(chosen.download === null ? {} : { size: chosen.download.size })}
              {...(pinnedOf(chosen) === undefined ? {} : { pinned: pinnedOf(chosen) })}
              state={
                chosen.download?.installing === true
                  ? { kind: 'installing' }
                  : start.installFailed[chosen.id] === undefined
                    ? { kind: 'idle' }
                    : { kind: 'failed', why: start.installFailed[chosen.id] ?? '' }
              }
              // Downloaded where the workspace lets this window: another computer's workspace is told its guide instead.
              {...(installs ? { onInstall: () => void start.install(chosen.id) } : {})}
              {...(chosen.guide === null ? {} : { onHelp: () => openGuide(start, chosen.id) })}
              onCheck={checkAgain}
              checking={checking}
              {...(chosen.noBuild === true ? { noBuild: true } : {})}
            />
          )}
        </AgentTabPanel>
      </AgentTabs>
    </>
  )
}

/* ---- work on this computer --------------------------------------------------------- */

/** The system lets Althar open at login: a Mac, and Windows. */
const opensAtLogin = platform === 'darwin' || platform === 'win32'

/**
 * How Althar works on this computer. In a window on another computer's workspace, only what is this computer's own: keeping
 * it awake, the bar's load, opening at login and dictation; the workspace's agents at once and task folders are under
 * Computers, and its automations under Tasks. Whether the command line reaches it shows only in its own window.
 */
function ThisMacSection({ workspace, lit, onTask }: { workspace: SettingsWorkspace; lit: boolean; onTask?: (threadId: string) => void }) {
  const { preferences, set, failed } = usePreferences()
  const atOnce = useAgentsAtOnce()
  const places = usePlaces(!workspace.remote)
  const paused = useAutomationsPaused()
  const folders = useTaskFolders(onTask)
  const place = useTaskFolderPlace()
  const own = !workspace.remote
  const words = text.atOnce(workspace.name)
  return (
    <>
      <SettingList>
        <KeepAwake
          on={preferences.keepAwake}
          onChange={(on) => set('keepAwake', on)}
          onBattery={preferences.awakeOnBattery}
          onBatteryChange={(on) => set('awakeOnBattery', on)}
          text={{ title: text.awakeTitle, note: text.awakeNote }}
        />
        {own && atOnce !== null && (
          <AgentsAtOnce
            count={atOnce.atOnce.count}
            own={atOnce.atOnce.own !== null}
            machine={atOnce.atOnce.machine}
            most={MOST_AT_ONCE}
            onChange={atOnce.set}
            fewer={places === null ? null : fewerOf(places)}
            text={words}
          />
        )}
        {/* The bar's load is the workspace's the window is on: named by it. */}
        <SettingSwitch
          title={text.loadTitle(workspace.name)}
          glyph={<Icon name="load" size={15} />}
          checked={preferences.showLoad}
          onChange={(on) => set('showLoad', on)}
        />
        {opensAtLogin && (
          <SettingSwitch
            title={text.atLoginTitle}
            note={text.atLoginNote}
            glyph={<Icon name="automation" size={15} />}
            checked={preferences.openAtLogin}
            onChange={(on) => set('openAtLogin', on)}
          />
        )}
        {/* The command line reaches this computer's own runtime, so the switch is in its own window. */}
        {own && (
          <SettingSwitch
            title={text.commandLineTitle}
            note={text.commandLineNote}
            glyph={<Icon name="terminal" size={15} />}
            checked={preferences.commandLine}
            onChange={(on) => set('commandLine', on)}
          />
        )}
        {own && paused !== null && (
          <SettingSwitch
            title={text.pauseAllTitle}
            note={text.pauseAllNote}
            glyph={<Icon name="hold" size={15} />}
            checked={paused.on}
            onChange={paused.set}
          />
        )}
        {/* Where new tasks' folders go on this computer (DEV-145): a workspace's are on its disk, chosen there. */}
        {own && place?.state != null && (
          <TaskFolderPlace
            crumbs={place.state.crumbs}
            path={place.state.shown}
            defaultPath={place.state.defaultFolder}
            inUse={place.state.inUse}
            from={place.state.from}
            problem={place.state.problem}
            free={place.state.disk?.free ?? null}
            earlier={place.state.earlier}
            onChoose={place.choose}
            onDefault={place.useDefault}
            onShow={place.show}
            error={place.error}
          />
        )}
        {/* When finished tasks' folders go, and what of this computer's disk they take (ADR-056). */}
        {own && folders !== null && <Folders folders={folders} lit={lit} />}
      </SettingList>
      <Failed when={failed || (own && (atOnce?.failed === true || paused?.failed === true))} />
      <SettingGroup title={text.dictation} headingLevel={2}>
        <DictationSection />
      </SettingGroup>
    </>
  )
}

/** When finished tasks' folders go, and what of the disk they take: this computer's, or the workspace's, named. */
function Folders({
  folders,
  lit,
  workspace,
}: {
  folders: NonNullable<ReturnType<typeof useTaskFolders>>
  lit: boolean
  workspace?: string
}) {
  return (
    <TaskFolders
      wait={folders.wait}
      onWait={folders.setWait}
      disk={folders.disk}
      goes={folders.goes}
      held={folders.held}
      {...(folders.cleanUp === undefined ? {} : { onCleanUp: folders.cleanUp })}
      {...(folders.remove === undefined ? {} : { onRemove: folders.remove })}
      listed={folders.listed}
      {...(folders.open === undefined ? {} : { onOpen: folders.open })}
      measuring={folders.measuring}
      freed={folders.freed}
      busy={folders.busy}
      {...(folders.error === null ? {} : { error: folders.error })}
      lit={lit}
      {...(workspace === undefined
        ? {}
        : { text: { ask: { ...taskFoldersText.ask, unpushed: (n: number) => text.keptOn(workspace, n) } } })}
    />
  )
}

/** A workspace's finished tasks' folders, on its disk, under it in Computers. */
function WorkspaceFolders({
  workspace,
  lit,
  onTask,
}: {
  workspace: string
  lit: boolean
  onTask: ((threadId: string) => void) | undefined
}) {
  const folders = useTaskFolders(onTask)
  if (folders === null) return null
  return (
    <SettingList>
      <Folders folders={folders} lit={lit} workspace={workspace} />
    </SettingList>
  )
}

/** Pausing a workspace's automations, with how its tasks go. */
function PauseAutomations() {
  const paused = useAutomationsPaused()
  if (paused === null) return null
  return (
    <>
      <SettingList>
        <SettingSwitch
          title={text.pauseAllTitle}
          note={text.pauseAllNote}
          glyph={<Icon name="hold" size={15} />}
          checked={paused.on}
          onChange={paused.set}
        />
      </SettingList>
      <Failed when={paused.failed} />
    </>
  )
}

/* ---- reviews and pull requests ---------------------------------------------------- */

const face = <img src={altharFace} alt="" />

function ReviewsSection({ connections }: { connections: ConnectionsModel }) {
  const postTeam = usePostTeamReviews()
  const runOutside = useRunOutside()
  const coAuthor = useCoAuthor()
  const seal = useReviewSeal()
  // The person, on the commit co-author is shown on, as GitHub names them.
  const author = connections.list?.connections.find((connection) => connection.product === 'github')?.account.login ?? text.you
  return (
    <>
      <SettingList>
        {postTeam?.set !== undefined && (
          <SettingSwitch
            title={text.postTeamTitle}
            note={text.postTeamNote}
            glyph={<Icon name="pr" size={15} />}
            checked={postTeam.on}
            onChange={postTeam.set}
          />
        )}
        {runOutside !== null && (
          <SettingRow title={text.runOutsideTitle} note={text.runOutsideNote} glyph={<Icon name="lock" size={15} />}>
            {() => (
              <Segmented<RunOutside>
                label={text.runOutsideTitle}
                value={runOutside.to}
                onChange={runOutside.set}
                options={[
                  { value: 'ask', label: text.runOutsideAsk },
                  { value: 'safe', label: text.runOutsideSafe },
                  { value: 'full', label: text.runOutsideFull },
                ]}
              />
            )}
          </SettingRow>
        )}
        {coAuthor !== null && (
          <SettingSwitch
            title={text.coAuthorTitle}
            glyph={<CoAuthorFace picture={face} size={30} />}
            checked={coAuthor.on}
            onChange={coAuthor.set}
          />
        )}
      </SettingList>
      {coAuthor !== null && (
        <div className={s.coAuthor}>
          <CoAuthor on={coAuthor.on} onChange={coAuthor.set} trailer={coAuthor.line} author={author} commit={text.commit} picture={face} />
        </div>
      )}
      {seal !== null && (
        <>
          <SettingList>
            <SettingSwitch
              title={text.reviewSealTitle}
              note={text.reviewSealNote}
              mark={<ReviewSealGlyph facts={text.pullRequest.facts} />}
              checked={seal.on}
              onChange={seal.set}
            />
          </SettingList>
          <div className={s.coAuthor}>
            <ReviewSeal on={seal.on} style={seal.style} onStyle={seal.choose} sample={text.pullRequest} />
          </div>
        </>
      )}
      <Failed when={postTeam?.failed === true || runOutside?.failed === true || coAuthor?.failed === true || seal?.failed === true} />
    </>
  )
}

/* ---- notifications ---------------------------------------------------------------- */

/** The notification switches as the kit shows them, from the preferences as kept. */
const notifyChoicesOf = (preferences: PreferencesModel['preferences']): NotifyChoices => ({
  calls: preferences.notifyCalls,
  ready: preferences.notifyReady,
  stopped: preferences.notifyStopped,
  badge: preferences.badge,
})

const NOTIFY_KEYS = { calls: 'notifyCalls', ready: 'notifyReady', stopped: 'notifyStopped', badge: 'badge' } as const

function NotificationsSection() {
  const { preferences, set, failed } = usePreferences()
  const sounds = useSounds()
  return (
    <>
      <SettingList>
        <NotificationSettings
          value={notifyChoicesOf(preferences)}
          onChange={(key, on) => set(NOTIFY_KEYS[key], on)}
          count={device.count !== null}
          text={{ badge: text.badge }}
        />
        {/* A Mac offers its alert sounds by name; Windows and Linux, their own sound or none. */}
        {(sounds.list.length > 0 || platform !== 'darwin') && (
          <NotificationSound
            sounds={sounds.list}
            {...(platform === 'darwin' ? {} : { system: SYSTEM_SOUND })}
            value={preferences.sound}
            onChange={(sound) => {
              // The one chosen is the one Sound's card puts back, after it silences them.
              if (sound !== null) set('lastSound', sound)
              set('sound', sound)
            }}
            onPlay={sounds.play}
          />
        )}
      </SettingList>
      <Failed when={failed} />
    </>
  )
}

/* ---- appearance ------------------------------------------------------------------- */

/** Where Althar shows while the person is in another app, as the screen would look; and the app's icon, in a Dock, where there is one. */
function AppearanceSection({ appIcon, edge }: Looks) {
  const glance = shownGlance(useEdgeGlance())
  const offered = appIcon.offered
  const icon = offered.find((one) => one.value === appIcon.icon)
  const { spot } = edge
  const words = spot === null ? null : edgeWords(spot)
  const { preferences, set, failed } = usePreferences()
  const { host } = useServices()
  const accent = systemAccentState(useDesktopChrome(host)?.accent)
  return (
    <>
      <SettingList>
        <SettingRow title={text.theme} glyph={<Icon name="theme" size={15} />}>
          {() => (
            <Segmented<Appearance>
              label={text.theme}
              value={preferences.appearance}
              onChange={(appearance) => set('appearance', appearance)}
              options={[
                { value: 'light', label: text.themeLight },
                { value: 'dark', label: text.themeDark },
                { value: 'system', label: text.themeSystem },
              ]}
            />
          )}
        </SettingRow>
        <SettingRow
          title={text.accent}
          {...(preferences.accent === 'system' && accent !== 'used'
            ? { note: accent === 'none' ? text.accentNone : text.accentIllegible }
            : {})}
          glyph={<Icon name="theme" size={15} />}
        >
          {() => (
            <Segmented<AccentSource>
              label={text.accent}
              value={preferences.accent}
              onChange={(source) => set('accent', source)}
              options={[
                { value: 'althar', label: text.accentAlthar },
                { value: 'system', label: text.accentSystem },
              ]}
            />
          )}
        </SettingRow>
        {spot !== null && words !== null && (
          <SettingRow
            title={text.edge}
            note={glance === EXAMPLE ? text.examples : text.edgeNote}
            glyph={<Icon name="globe" size={15} />}
            under={
              <div className={s.under}>
                {choosing(spot) && edge.place !== null ? (
                  <EdgePlaces
                    label={text.edge}
                    options={edgePlaces.map((one) => ({
                      value: one.value,
                      title: one.title,
                      note: one.note,
                      picture:
                        one.value === 'island' ? (
                          <IslandPicture glance={glance} height={260} />
                        ) : (
                          <MenuPicture glance={glance} height={260} />
                        ),
                    }))}
                    value={edge.place}
                    onChange={edge.choose}
                  />
                ) : (
                  <EdgeHere
                    title={words.title}
                    note={words.note}
                    {...(words.why === undefined ? {} : { why: words.why })}
                    // A Mac's menu bar as it would be, the sheet open; elsewhere the system's edge, larger.
                    picture={spot === EdgeSpot.MenuBar ? <MenuPicture glance={glance} /> : <EdgeMini spot={spot} scale={2.6} />}
                  />
                )}
                <Failed when={edge.failed} />
              </div>
            }
          >
            {() => null}
          </SettingRow>
        )}
        {icon !== undefined && (
          <SettingRow
            title={text.icon}
            note={icon.title}
            glyph={<Icon name="image" size={15} />}
            under={
              <div className={s.under}>
                <DockPreview name={icon.title} picture={<img src={icon.picture} alt="" />} />
                <Choices
                  label={text.icon}
                  layout="tiles"
                  options={offered.map((one) => ({ value: one.value, title: one.title, picture: <img src={one.picture} alt="" /> }))}
                  value={appIcon.icon}
                  onChange={appIcon.choose}
                />
                <Failed when={appIcon.failed}>{text.iconFailed}</Failed>
              </div>
            }
          >
            {() => null}
          </SettingRow>
        )}
      </SettingList>
      <Failed when={failed} />
    </>
  )
}

/* ---- the editor ------------------------------------------------------------------- */

export const editorText = {
  /** On another computer's workspace, whose files open here over SSH. */
  onHome: (workspace: string) => ({
    none: `No editor here opens ${workspace}’s files`,
    noneLine: `${workspace}’s files open in VS Code, Cursor, Windsurf or Zed on ${device.this}, through the SSH this window reaches it by. Install one, and it shows here.`,
  }),
}

/**
 * The editor files open in. On another computer's workspace they are this computer's that open a folder over SSH, and its
 * files open there through the SSH the window reaches it by; an older workspace that can't say where they are offers its update.
 */
function EditorSection() {
  const { client } = useServices()
  const workspace = useWorkspaceName()
  const { preferences, set, failed } = usePreferences()
  const { editors, loading, looking, again } = useEditorsRead()
  const pictures = useEditorPictures()
  if (workspace.remote && !canCall(client, 'PlaceInTask'))
    return <WorkspaceBehind line={behindText.editor} since={LAST_WITHOUT_PROJECT_SETTINGS} />
  // Until they are read, none isn't known: nothing yet, not an empty state that gives way.
  if (loading) return null
  return (
    <>
      <OpenFilesIn
        {...(workspace.remote ? { text: editorText.onHome(workspace.name) } : {})}
        onLookAgain={again}
        looking={looking}
        editors={editors.map((editor) => ({
          value: editor.id,
          label: editor.name,
          ...(pictures[editor.id] === undefined ? {} : { picture: <img src={pictures[editor.id]} alt="" /> }),
        }))}
        value={editors.find((editor) => editor.id === preferences.editor)?.id ?? editors[0]?.id ?? null}
        onChange={(editor) => set('editor', editor)}
      />
      <Failed when={failed} />
    </>
  )
}

/* ---- dictation -------------------------------------------------------------------- */

/** Which microphone dictation hears, whether the system lets it, and the speech model on disk, with Remove. */
function DictationSection() {
  const dictation = useDictationSettings()
  if (dictation.kind === 'none') return <p className={s.quiet}>{text.noDictation}</p>
  if (dictation.kind === 'loading') return null
  if (dictation.kind === 'unreadable')
    return (
      <p className={s.quiet}>
        {text.dictationUnreadable} <LinkButton onClick={dictation.retry}>{text.tryAgain}</LinkButton>
      </p>
    )
  return (
    <>
      <DictationSettings
        microphones={dictation.microphones}
        microphone={dictation.microphone}
        onMicrophone={dictation.choose}
        permission={dictation.permission}
        {...(dictation.openSettings === undefined ? {} : { onOpenSettings: dictation.openSettings })}
        model={dictation.model}
        onRemove={dictation.remove}
        removing={dictation.removing}
        text={dictation.text}
      />
      <Failed when={dictation.failed}>{text.removeFailed}</Failed>
    </>
  )
}

/* ---- the browser ------------------------------------------------------------------ */

/**
 * The pages beside conversations (ADR-100): where a thread's links open, how
 * long pages keep cookies, and clearing what every page kept, at once.
 */
function BrowserSection() {
  const { preferences, set, failed } = usePreferences()
  const pages = useServices().host.pages
  const [clearing, setClearing] = useState<'no' | 'clearing' | 'cleared'>('no')
  return (
    <>
      <BrowserPreferences
        links={preferences.browserLinks}
        onLinks={(links) => set('browserLinks', links)}
        keep={preferences.browserCookies}
        onKeep={(keep) => set('browserCookies', keep)}
        onClear={() => {
          if (pages === undefined) return
          setClearing('clearing')
          void pages.clearAll().then(
            () => setClearing('cleared'),
            () => setClearing('no'),
          )
        }}
        clearing={clearing === 'clearing'}
        cleared={clearing === 'cleared'}
      />
      <Failed when={failed} />
    </>
  )
}

/* ---- about ------------------------------------------------------------------------ */

/** Where this computer's Althar keeps its data, and how much each place takes: from its own runtime. */
function StorageRows({ onFreeUp }: { onFreeUp: () => void }) {
  const storage = useStorage()
  return (
    <Storage
      places={PLACES.map((place) => ({
        id: place,
        title: text.storage[place],
        path: storage.paths[place] ?? '',
        figure: storage.figures[place],
        ...(storage.problems[place] === undefined ? {} : { problem: storage.problems[place] }),
      }))}
      onShow={(id) => storage.show(id as StoragePlace)}
      onMeasureAgain={storage.measureAgain}
      freeUp={{ id: 'worktrees', onFreeUp }}
      text={{ show: text.storage.show }}
    />
  )
}

/**
 * Which Althar this is, with its release's notes; a newer one, once it is
 * ready to install; Report a problem (DEV-61), where the app can report;
 * and whether it sends anonymous usage data, and crash reports (DEV-66),
 * each with a switch of its own, both off, and staying off here, while
 * DO_NOT_TRACK is set where it started.
 */
function AboutSection({ start, onFreeUp, onWhatsNew }: { start: StartModel; onFreeUp?: () => void; onWhatsNew?: () => void }) {
  const update = useUpdate()
  const { preferences, set, failed } = usePreferences()
  const { client, host } = useServices()
  // This app's, on whichever workspace the window is: a workspace's runtime says its own release.
  const own = useAppVersion()
  const version = client.connection === undefined ? (own ?? start.status?.appVersion) : own
  const report = host.reportProblem
  return (
    <>
      <AboutHeader
        {...(version === undefined ? {} : { version })}
        {...(update.ready === null ? {} : { update: <UpdateReady {...update.ready} /> })}
        {...(update.check === undefined ? {} : { onCheck: update.check })}
        checking={update.checking}
        website={WEBSITE}
        notes={CHANGELOG}
        {...(onWhatsNew === undefined ? {} : { onNotes: onWhatsNew })}
        community={COMMUNITY}
        {...(report === undefined ? {} : { onReport: () => report({ kind: 'asked', from: 'settings' }) })}
      />
      {/* This computer's storage, measured by its own runtime: in its own window, where freeing space goes to its task folders. */}
      {onFreeUp !== undefined && <StorageRows onFreeUp={onFreeUp} />}
      <HelpImprove
        usage={preferences.usageData}
        onUsage={(on) => set('usageData', on)}
        crashes={preferences.crashReports}
        onCrashes={(on) => set('crashReports', on)}
        doNotTrack={host.doNotTrack === true}
      />
      <Failed when={failed} />
    </>
  )
}
