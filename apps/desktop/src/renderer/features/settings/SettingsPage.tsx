import { useEffect, useState } from 'react'

import { MOST_AT_ONCE } from '@althar/contracts'
import { fewerOf } from '@althar/ui/chrome'
import { Icon } from '@althar/ui/foundations'
import { LinkButton, Segmented, Problem } from '@althar/ui/primitives'
import {
  AgentsAtOnce,
  CoAuthor,
  CoAuthorFace,
  DictationSettings,
  KeepAwake,
  SettingGroup,
  NotificationPermission,
  NotificationSettings,
  NotificationSound,
  type NotifyChoices,
  ReviewSeal,
  SettingList,
  SettingRow,
  SettingsLayout,
  SettingsNav,
  SettingSwitch,
  TaskFolderPlace,
  TaskFolders,
  taskFoldersText,
} from '@althar/ui/setup'
import { words } from '@althar/words'

import altharFace from '../../../../resources/faces/althar-ai.svg'
import { SYSTEM_SOUND } from '../../../main/attention/notify'
import { canCall } from '../../data/client'
import { useAgentsOff } from '../../data/models'
import { useServices } from '../../data/Services'
import { canPick } from '../../shared/models/agents'
import { LAST_WITHOUT_HOME_SETTINGS, LAST_WITHOUT_INSTRUCTIONS, LAST_WITHOUT_PROJECT_SETTINGS } from '../../../workspaces/workspaces'
import { behindText, WorkspaceBehind } from '../workspaces/WorkspaceBehind'
import { farText, WorkspaceHolds, type Unshown } from '../workspaces/WorkspaceHolds'
import { device, platform } from '../../shared/words/device'
import { usePlaces } from '../../shared/computers/usePlaces'
import { type PreferencesModel, usePreferences } from '../../shared/window/usePreferences'
import { useSounds } from '../../shared/window/useSounds'
import { type AccountSignInModel, useAccountSignIn } from '../accounts/useAccountSignIn'
import { CodeHostsSection } from '../connections/CodeHostsSection'
import { type ConnectionsModel, useConnections } from '../connections/useConnections'
import type { StartModel } from '../start/useStart'
import { AboutSection } from './about/AboutSection'
import { AppearanceSection } from './appearance/AppearanceSection'
import { BrowserSection } from './editor/BrowserSection'
import { EditorSection } from './editor/EditorSection'
import { ComputersSection } from './computer/ComputersSection'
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
import { useNotificationPermission } from './notifications/useNotificationPermission'
import { useAgentsAtOnce } from './computer/useAgentsAtOnce'
import { useAwakeRefused } from './computer/useAwakeRefused'
import { useAutomationsPaused } from './tasks/useAutomationsPaused'
import { type AppIconModel, useAppIcon } from './appearance/useAppIcon'
import { useCoAuthor } from './tasks/useCoAuthor'
import { useReviewSeal } from './tasks/useReviewSeal'
import { TasksSection } from './tasks/TasksSection'
import { type EdgePlaceModel, useEdgePlace } from './appearance/useEdgePlace'
import { PresetsSection, presetsText } from './tasks/PresetsSection'
import { usePostTeamReviews } from './tasks/usePostTeamReviews'
import { type RunOutside, useRunOutside } from './tasks/useRunOutside'
import { useTaskFolderPlace } from './computer/useTaskFolderPlace'
import { useTaskFolders } from './computer/useTaskFolders'
import { ServersSection, SkillsSection } from './agents/ToolSections'
import { AgentCatalogSection } from './agents/AgentCatalogSection'
import { AgentsSection, useOpenedAgent } from './agents/AgentsSection'
import { AgentsToInstall } from './agents/AgentsToInstall'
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
  title: words.app.settings.instructionsElsewhere.title,
  line: words.app.settings.instructionsElsewhere.line(farText('them')),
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
  // The agent open in Agents, in place of the page: the one asked about, or signing in. More agents gives way to it.
  const [agentOpen, openAgent] = useOpenedAgent(section, asked, accounts.signingIn?.agentId)
  const agentShown = agentOpen !== null && agents.some((agent) => agent.id === agentOpen)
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
        agentOpen={agentOpen}
        onAgent={openAgent}
        accountAsked={signIn === CLOUD_SIGN_IN}
        {...(onSignInTaken === undefined ? {} : { onSignInTaken })}
        {...(onTask === undefined ? {} : { onTask })}
        {...(onWhatsNew === undefined ? {} : { onWhatsNew })}
        lit={focus === 'task-folders'}
        onFreeUp={() => onSection('this-mac', 'task-folders')}
        computer={worker ?? null}
        onComputer={onComputer ?? (() => onSection('computers'))}
      />
      {/* More agents, where the workspace lets this window read them: those Althar runs to install, then the catalog's. Another
          computer's workspace doesn't, so Agents lists only those to install there. */}
      {catalog && (
        <div hidden={section !== 'agents' || agentShown}>
          <AgentCatalogSection start={start} active={section === 'agents' && !agentShown}>
            <AgentsToInstall start={start} onOpen={openAgent} />
          </AgentCatalogSection>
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
  agentOpen,
  onAgent,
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
  /** The agent open in Agents, in place of the page: one the person was sent here for, or opened. */
  agentOpen: string | null
  onAgent: (id: string | null) => void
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
      return (
        <AgentsSection
          start={start}
          accounts={accounts}
          opened={agentOpen}
          onOpen={onAgent}
          behind={<WorkspaceBehind line={behindText.agents} />}
        />
      )
    case 'mcp-servers':
      // A workspace's own, where it shows them to its window; an older one offers its update in their place.
      return workspace.remote && !canCall(client, 'GetAgentTools') ? (
        <WorkspaceBehind line={behindText.servers} since={LAST_WITHOUT_HOME_SETTINGS} />
      ) : (
        <ServersSection start={start} {...(workspace.remote ? { workspace: workspace.name } : {})} />
      )
    case 'skills':
      return workspace.remote && !canCall(client, 'ListSkills') ? (
        <WorkspaceBehind line={behindText.skills} since={LAST_WITHOUT_HOME_SETTINGS} />
      ) : (
        <SkillsSection start={start} {...(workspace.remote ? { workspace: workspace.name } : {})} />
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
      // An older workspace can't connect a host from here: it offers its update in their place.
      return canCall(client, 'ConnectToken') ? <CodeHostsSection model={connections} /> : <WorkspaceBehind line={behindText.hosts} />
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
          {/* An older workspace can't open a task's files in an editor here: it offers its update in their place. */}
          {workspace.remote && !canCall(client, 'PlaceInTask') ? (
            <WorkspaceBehind line={behindText.editor} since={LAST_WITHOUT_PROJECT_SETTINGS} />
          ) : (
            <EditorSection />
          )}
          <SettingGroup title={text.pageBesideConversations} headingLevel={2}>
            <BrowserSection />
          </SettingGroup>
        </>
      )
    case 'about':
      return (
        <AboutSection
          appVersion={start.status?.appVersion}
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
  const awakeRefused = useAwakeRefused()
  const atOnce = useAgentsAtOnce()
  const places = usePlaces(!workspace.remote)
  const paused = useAutomationsPaused()
  const folders = useTaskFolders(onTask)
  const place = useTaskFolderPlace()
  const own = !workspace.remote
  const atOnceWords = text.atOnce(workspace.name)
  return (
    <>
      <SettingGroup title={text.whileWork} headingLevel={2}>
        <SettingList>
          <KeepAwake
            on={preferences.keepAwake}
            onChange={(on) => set('keepAwake', on)}
            onBattery={preferences.awakeOnBattery}
            onBatteryChange={(on) => set('awakeOnBattery', on)}
            refused={awakeRefused}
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
              text={atOnceWords}
            />
          )}
          {/* The bar's load is the workspace's the window is on: named by it. */}
          <SettingSwitch
            title={text.loadTitle(workspace.name)}
            glyph={<Icon name="load" size={15} />}
            checked={preferences.showLoad}
            onChange={(on) => set('showLoad', on)}
          />
        </SettingList>
      </SettingGroup>
      <SettingGroup title={text.inBackground} headingLevel={2}>
        <SettingList>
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
        </SettingList>
      </SettingGroup>
      {own && (place?.state != null || folders !== null) && (
        <SettingGroup title={text.taskFolders} headingLevel={2}>
          <SettingList>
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
        </SettingGroup>
      )}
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
      {(postTeam?.set !== undefined || runOutside !== null) && (
        <SettingGroup title={text.fromTeam} headingLevel={2}>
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
          </SettingList>
        </SettingGroup>
      )}
      {coAuthor !== null && (
        <SettingGroup title={text.commits} headingLevel={2}>
          <SettingList>
            <SettingSwitch
              title={text.coAuthorTitle}
              glyph={<CoAuthorFace picture={face} size={30} />}
              checked={coAuthor.on}
              onChange={coAuthor.set}
            />
          </SettingList>
          <div className={s.coAuthor}>
            <CoAuthor
              on={coAuthor.on}
              onChange={coAuthor.set}
              trailer={coAuthor.line}
              author={author}
              commit={text.commit}
              picture={face}
            />
          </div>
        </SettingGroup>
      )}
      {seal !== null && (
        <SettingGroup title={text.reviews} headingLevel={2}>
          <SettingList>
            <SettingSwitch title={text.reviewSealTitle} note={text.reviewSealNote} checked={seal.on} onChange={seal.set} />
          </SettingList>
          <div className={s.coAuthor}>
            <ReviewSeal on={seal.on} style={seal.style} onStyle={seal.choose} sample={text.pullRequest} />
          </div>
        </SettingGroup>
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
  // Whether the system shows them at all, last: where it hasn't said, a test finds out (DEV-142).
  const permission = useNotificationPermission()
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
        {permission !== null && (
          <NotificationPermission
            permission={permission.permission}
            onOpenSettings={permission.openSettings}
            onTest={permission.test}
            sent={permission.sent}
            text={permission.text}
          />
        )}
      </SettingList>
      <Failed when={failed} />
      <Failed when={permission?.failed === true}>{text.testFailed}</Failed>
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
        {...(dictation.permission === undefined ? {} : { permission: dictation.permission })}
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
