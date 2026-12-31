import { useQuery } from '@tanstack/react-query'
import { useEffect, useRef, useState } from 'react'

import type { SyncedAgent } from '@althar/contracts'
import { Button, Dialog, Problem } from '@althar/ui/primitives'
import {
  AddServerDialog,
  AddSkillDialog,
  type NewServerView,
  OwnSetup,
  reachOf,
  SERVER_STARTERS,
  ServerSheet,
  serverSheetText,
  type ServerStarter,
  type ServerTileModel,
  serverTilesText,
  serverWaits,
  SettingGroup,
  SettingItem,
  SettingItems,
  SkillSheet,
  skillSheetText,
  type SkillTileModel,
  skillTilesText,
  TOOL_ROLES,
  type ToolProjectView,
  type ToolRoleId,
  toolWordsText,
} from '@althar/ui/setup'

import { reads } from '../../../data/reads'
import { useServices } from '../../../data/Services'
import { canCall, messageOf } from '../../../data/client'
import { PartPending, pendingText } from '../../../shared/window/Pending'
import type { StartModel } from '../../start/useStart'
import s from '../setting/Settings.module.css'
import { text } from '../setting/text'
import { agentsOf, filesOf, ownSetupOf, projectsOf, serverTileOf, skillTileOf, syncOf } from './tools'
import { ServersFromThisComputer, SkillsFromThisComputer } from './FromThisComputer'
import { CHANGES, SameEverywhere, SyncChanges } from './SameEverywhere'
import { Fact, holdersOf, shortRuns, ToolItem, toolPicture, ToolsNone, toolText, useBackFocus, Waits } from './ToolItem'
import c from './ToolSections.module.css'
import { useAgentTools } from './useAgentTools'
import { useSkills } from './useSkills'

/*
 * Settings › MCP servers and Settings › Skills (ADR-097), on the settings system: the person's own as modules, and
 * under them in their section, Same servers (or skills) everywhere; then (for servers) those often added, each a press
 * from the form filled in, and a repository's own in a section of its own. A module's switch gives it to every role or none; pressed, it opens in place of
 * the page, and back returns to it; Remove… is on its hover where it is the person's own. Each read says while it is
 * under way, and says in words where it failed.
 */

/** The projects as the modules name them, and the three agents with where each keeps its own. */
const useToolPeople = (start: StartModel, tools: ReturnType<typeof useAgentTools>['tools']) => {
  const { client } = useServices()
  const projects = useQuery(reads(client).projects()).data?.projects ?? []
  return { projects: projectsOf(projects), agents: agentsOf(tools, start.status?.agents ?? []) }
}

type People = ReturnType<typeof useToolPeople>

const and = toolWordsText.and

/** Who gets it, where that differs from every role in every project; nothing while it is off, which its switch says. */
const reachLine = (one: Parameters<typeof reachOf>[0], projects: readonly ToolProjectView[]) =>
  one.roles.length === 0 ? '' : reachOf(one, projects, toolWordsText)

/** A project's name by its id, else the id. */
const projectName = (projects: readonly ToolProjectView[], id: string) => projects.find((one) => one.id === id)?.name ?? id

/** The repositories that hold any of their own, each once. */
const repositoriesOf = (list: ReadonlyArray<{ readonly repository: string | null }>) => [
  ...new Set(list.flatMap((one) => (one.repository === null ? [] : [one.repository]))),
]

/** Why they couldn't be read, in words, and Try again beside it. */
function Unread({ error, onRetry }: { error: string; onRetry: () => void }) {
  return (
    <Problem
      banner
      as="div"
      action={
        <Button size="small" icon="reload" onClick={onRetry}>
          {toolWordsText.retry}
        </Button>
      }
    >
      {error}
    </Problem>
  )
}

/** An opened server: each agent's own file, read when it opens, and its tools counted. */
function ServerOpened({
  server,
  back,
  model,
  people,
  sync,
  onRemove,
  removing,
  removeError,
}: {
  server: ServerTileModel
  back: () => void
  model: ReturnType<typeof useAgentTools>
  people: People
  sync: boolean
  onRemove: () => void
  removing: boolean
  removeError: string | null
}) {
  const { client } = useServices()
  const { name, repository } = server
  const detail = useQuery(reads(client).serverDetail(name, repository))
  const own = repository === null
  // A repository's own is shown whole as its file was read here, once it has been: what it runs, its lines, and the
  // roles, which are its row's only where the row is of the same set-up. Where they differ, both are read again.
  const read = detail.data?.setUp === undefined ? undefined : { setUp: detail.data.setUp, runs: detail.data.runs }
  const rowSetUp = model.tools?.servers.find((row) => row.name === name && row.repository === repository)?.setUp
  const apart = read !== undefined && read.setUp !== rowSetUp
  const { reload } = model
  useEffect(() => {
    if (apart) reload()
  }, [apart, read?.setUp, rowSetUp, reload])
  const shown = read === undefined ? server : { ...server, runs: read.runs, roles: apart ? [] : server.roles }
  return (
    <ServerSheet
      server={shown}
      agents={people.agents}
      projects={people.projects}
      sync={sync}
      files={detail.data === undefined ? null : filesOf(detail.data)}
      {...(detail.isError ? { filesError: messageOf(detail.error), onRetryFiles: () => void detail.refetch() } : {})}
      tools={detail.data?.tools ?? null}
      onBack={back}
      onRoles={(roles: readonly ToolRoleId[]) => model.setRoles('server', name, roles, repository, read)}
      onProject={(project, on) => model.setInProject('server', name, project, on)}
      {...(own
        ? {
            onKeepOut: (agent: string, out: boolean) => model.keep('server', agent as SyncedAgent, name, out),
            onUseWay: (agent: string) => model.pick('server', name, agent as SyncedAgent),
            // A server's sign-in runs the agent's own command where it is: a window on another computer's workspace has none to open.
            ...(canCall(client, 'SignInToolServer') ? { onSignIn: (agent: string) => model.signIn(agent as SyncedAgent, name) } : {}),
            onRemove,
          }
        : {})}
      removing={removing}
      removeError={removeError}
      headingLevel={2}
      text={{ back: toolText.servers.back }}
    />
  )
}

/** What waits first on a server sorts it first: failed, then what waits on the person, then by name. */
const rankOf = (waits: ReturnType<typeof serverWaits>) => (waits === null ? 2 : waits.tone === 'failed' ? 0 : 1)

/** The person's MCP servers: which roles and projects get each, what each agent's own file says of it, adding and removing one. */
export function ServersSection({ start, workspace }: { start: StartModel; workspace?: string }) {
  const model = useAgentTools({ check: true })
  const { tools } = model
  const people = useToolPeople(start, tools)
  const root = useRef<HTMLDivElement>(null)
  // The server opened in place of the page, by its key, or What it changed.
  const [open, setOpen] = useState<string | null>(null)
  const [adding, setAdding] = useState<{ readonly start: ServerStarter | null } | null>(null)
  const [addError, setAddError] = useState<string | null>(null)
  // A server Remove… was pressed for on its module, asked about before it comes out.
  const [asking, setAsking] = useState<ServerTileModel | null>(null)
  const [removing, setRemoving] = useState(false)
  const [removeError, setRemoveError] = useState<string | null>(null)
  useBackFocus(root, open)
  if (tools !== undefined && !tools.enabled) return <p className={s.quiet}>{text.agentToolsOff}</p>
  const servers = tools?.servers.map(serverTileOf) ?? []
  const sync = tools === undefined ? { on: false, targets: [] } : syncOf(tools.serverSync)
  const back = () => setOpen(null)
  const add = (starter: ServerStarter | null) => {
    setAddError(null)
    setAdding({ start: starter })
  }
  // Takes it out of every agent that has it: the question stays, busy, until it has, and says in it what it couldn't.
  const remove = (server: ServerTileModel, done: () => void) => {
    setRemoving(true)
    setRemoveError(null)
    void model.remove(server.name).then((failed) => {
      setRemoving(false)
      if (failed === null) done()
      else setRemoveError(failed)
    })
  }
  const waitsOf = (server: ServerTileModel) => serverWaits(server, people.agents, sync.on, serverTilesText)
  const sorted = (list: readonly ServerTileModel[]) =>
    list.toSorted((a, b) => rankOf(waitsOf(a)) - rankOf(waitsOf(b)) || a.name.localeCompare(b.name))
  const item = (server: ServerTileModel) => {
    const waits = waitsOf(server)
    const reach = reachLine(server, people.projects)
    return (
      <ToolItem
        key={server.id}
        id={server.id}
        name={server.name}
        picture={toolPicture(server.name, server.brand)}
        {...(waits !== null
          ? { detail: <Waits tone={waits.tone}>{waits.words}</Waits> }
          : reach === ''
            ? { detail: shortRuns(server.runs), mono: true }
            : { detail: <Fact reach={reach} code={shortRuns(server.runs)} /> })}
        holders={holdersOf(server.here, people.agents)}
        agents={people.agents}
        on={server.roles.length > 0}
        onSwitch={(on) => model.setRoles('server', server.name, on ? TOOL_ROLES : [], server.repository)}
        onOpen={() => setOpen(server.id)}
        {...(server.repository === null
          ? {
              onRemove: () => {
                setRemoveError(null)
                setAsking(server)
              },
            }
          : {})}
      />
    )
  }

  const opened = servers.find((one) => one.id === open)
  const yours = sorted(servers.filter((one) => one.repository === null))
  // Those often added the person hasn't, each a press from the form filled in; with none left, the section adds one.
  const have = new Set(yours.map((one) => one.name))
  const starters = SERVER_STARTERS.filter((one) => !have.has(one.name))
  let body
  if (open === CHANGES)
    body = (
      <SyncChanges changes={sync.changes ?? []} agents={people.agents} back={toolText.servers.back} onBack={back} onUndo={model.undo} />
    )
  else if (opened !== undefined)
    body = (
      <ServerOpened
        server={opened}
        back={back}
        model={model}
        people={people}
        sync={sync.on}
        onRemove={() => remove(opened, back)}
        removing={removing}
        removeError={removeError}
      />
    )
  else if (model.loadError !== null) body = <Unread error={text.serversUnread(workspace, model.loadError)} onRetry={model.reload} />
  else if (tools === undefined) body = <PartPending label={pendingText.page} />
  else
    body = (
      <>
        <SettingGroup
          title={toolText.servers.title}
          headingLevel={2}
          {...(starters.length === 0
            ? {
                action: (
                  <Button variant="quiet" size="small" icon="plus" onClick={() => add(null)}>
                    {toolText.servers.add}
                  </Button>
                ),
              }
            : {})}
        >
          {yours.length === 0 ? (
            <ToolsNone
              words={toolText.servers.none}
              about={toolText.servers.where}
              label={toolText.servers.whereLabel}
              agents={people.agents}
              place={(agent) => agent.file}
            />
          ) : (
            <SettingItems label={toolText.servers.title}>{yours.map(item)}</SettingItems>
          )}
          <SameEverywhere
            kind="server"
            sync={sync}
            agents={people.agents}
            onSync={(on, takeBack) => model.setSync('server', on, takeBack)}
            onChanges={() => setOpen(CHANGES)}
          />
        </SettingGroup>
        {starters.length > 0 && (
          <SettingGroup
            title={toolText.servers.starters}
            note={toolText.servers.startersNote}
            headingLevel={2}
            action={
              <Button variant="quiet" size="small" icon="plus" onClick={() => add(null)}>
                {toolText.servers.another}
              </Button>
            }
          >
            <SettingItems label={toolText.servers.starters}>
              {starters.map((starter) => (
                <SettingItem
                  key={starter.name}
                  {...toolPicture(starter.name, starter.brand)}
                  name={starter.name}
                  detail={shortRuns(starter.runs)}
                  mono
                  control={
                    <Button
                      variant="quiet"
                      size="small"
                      icon="plus"
                      aria-label={serverTilesText.addStarter(starter.name)}
                      onClick={() => add(starter)}
                    >
                      {toolText.servers.addOne}
                    </Button>
                  }
                />
              ))}
            </SettingItems>
          </SettingGroup>
        )}
        {repositoriesOf(servers).map((project) => (
          <SettingGroup
            key={project}
            title={toolWordsText.inRepository(projectName(people.projects, project))}
            note={toolText.servers.fileNote}
            headingLevel={2}
          >
            <SettingItems label={toolWordsText.inRepository(projectName(people.projects, project))}>
              {sorted(servers.filter((one) => one.repository === project)).map(item)}
            </SettingItems>
          </SettingGroup>
        ))}
      </>
    )
  const holders = asking === null ? [] : holdersOf(asking.here, people.agents)
  return (
    <div ref={root} className={c.root}>
      {model.error !== null && <Problem className={s.failed}>{model.error}</Problem>}
      <ServersFromThisComputer model={model} agents={people.agents} />
      {body}
      {adding !== null && (
        <AddServerDialog
          start={adding.start}
          sync={sync.on}
          agents={people.agents}
          taken={yours.map((one) => one.name)}
          busy={model.busy}
          error={addError}
          // oxlint-disable-next-line althar/press-at-once -- A dialog the runtime checks (a server's name, what it starts): it stays open, busy, so a refusal lands at its field.
          onAdd={(server: NewServerView, agents) => {
            setAddError(null)
            void model.add(server, agents as ReadonlyArray<SyncedAgent>).then((failed) => {
              if (failed === null) setAdding(null)
              else setAddError(failed)
            })
          }}
          onClose={() => setAdding(null)}
        />
      )}
      {asking !== null && (
        <Dialog
          title={serverSheetText.removeTitle(asking.name)}
          description={holders.length === 0 ? undefined : serverSheetText.removeFrom(and(holders))}
          holding={removing}
          onClose={() => setAsking(null)}
          actions={
            <>
              <Button variant="quiet" onClick={() => setAsking(null)}>
                {serverSheetText.cancel}
              </Button>
              <Button variant="danger" busy={removing} onClick={() => remove(asking, () => setAsking(null))}>
                {serverSheetText.removeConfirm}
              </Button>
            </>
          }
        >
          {removeError !== null && <Problem>{removeError}</Problem>}
        </Dialog>
      )}
    </div>
  )
}

/** What of the person's own setup an agent doesn't load, under its accounts in Settings › Agents; nothing while all of it does. */
export function OwnSetupSection({ agentId }: { agentId: string }) {
  const model = useAgentTools({ setup: true })
  return <OwnSetup parts={ownSetupOf(model.tools, agentId)} />
}

const isFailed = (skill: SkillTileModel) => skill.failed !== undefined && skill.failed !== null

/** What a skill's module says under its name: it didn't load, an update waits, else who gets it where that differs and what it is. */
const skillLine = (skill: SkillTileModel, projects: readonly ToolProjectView[]) =>
  isFailed(skill) ? (
    <Waits tone="failed">{skill.failed?.loads === true ? skillTilesText.frontIgnored : skillTilesText.didntLoad}</Waits>
  ) : skill.update ? (
    <Waits tone="yours">{skillTilesText.updateReady}</Waits>
  ) : (
    <Fact reach={reachLine(skill, projects)} words={skill.about} />
  )

/** The person's skills: a module each, a repository's own in a section of their own, and adding one from GitHub. */
export function SkillsSection({ start, workspace }: { start: StartModel; workspace?: string }) {
  const model = useAgentTools({ setup: true })
  const skills = useSkills({ check: true })
  const { tools } = model
  const people = useToolPeople(start, tools)
  const root = useRef<HTMLDivElement>(null)
  const [open, setOpen] = useState<string | null>(null)
  const [adding, setAdding] = useState(false)
  // A skill Remove… was pressed for on its module, asked about before its links come out.
  const [asking, setAsking] = useState<SkillTileModel | null>(null)
  useBackFocus(root, open)
  // Added, the dialog that found it shuts; the modules read again and show it.
  const seen = useRef(skills.added)
  useEffect(() => {
    if (skills.added === seen.current) return
    seen.current = skills.added
    setAdding(false)
    model.reload()
  }, [skills.added, model])
  if (tools !== undefined && !tools.enabled && !skills.enabled) return <p className={s.quiet}>{text.skillsOff}</p>
  const all = (tools?.skills ?? []).map((row) => skillTileOf(row, skills.available.includes(row.name)))
  const sync = tools === undefined ? { on: false, targets: [] } : syncOf(tools.skillSync)
  // Why the skills couldn't be read: the store's own words, else the agents' settings'.
  const unread = skills.loadError ?? model.loadError
  // Reviewing a newer version, or finding one to add, takes the dialog; it shuts once the skill is added.
  const reviewing = adding || skills.card !== null
  const reload = () => {
    model.reload()
    skills.reload()
  }
  const back = () => setOpen(null)
  // Its links come out of each agent's folder; the store reads again once it is gone, and what couldn't be said is said above.
  const remove = (skill: SkillTileModel) => skills.remove(skill.name)
  const sorted = (list: readonly SkillTileModel[]) =>
    list.toSorted(
      (a, b) => Number(isFailed(b)) - Number(isFailed(a)) || Number(b.update) - Number(a.update) || a.name.localeCompare(b.name),
    )
  const item = (skill: SkillTileModel) => (
    <ToolItem
      key={skill.id}
      id={skill.id}
      name={skill.name}
      picture={{ icon: 'knowledge' }}
      detail={skillLine(skill, people.projects)}
      holders={holdersOf(skill.here, people.agents)}
      agents={people.agents}
      on={skill.roles.length > 0}
      onSwitch={(on) => model.setRoles('skill', skill.name, on ? TOOL_ROLES : [], skill.repository)}
      onOpen={() => setOpen(skill.id)}
      {...(skill.from !== null && skill.repository === null ? { onRemove: () => setAsking(skill) } : {})}
    />
  )

  const opened = all.find((one) => one.id === open)
  const yours = sorted(all.filter((one) => one.repository === null))
  let body
  if (opened !== undefined)
    body = (
      <SkillSheet
        skill={opened}
        agents={people.agents}
        projects={people.projects}
        onBack={back}
        onRoles={(roles) => model.setRoles('skill', opened.name, roles, opened.repository)}
        onProject={(project, on) => model.setInProject('skill', opened.name, project, on)}
        {...(opened.update ? { onUpdate: () => skills.reviewUpdate(opened.name) } : {})}
        {...(opened.from === null
          ? {}
          : {
              onRemove: () => {
                remove(opened)
                back()
              },
            })}
        removing={skills.busy}
        headingLevel={2}
        text={{ back: toolText.skills.back }}
      />
    )
  else if (unread !== null) body = <Unread error={text.skillsUnread(workspace, unread)} onRetry={reload} />
  else if ((tools === undefined && !model.loadFailed) || (!skills.loaded && !skills.loadFailed))
    body = <PartPending label={pendingText.page} />
  else
    body = (
      <>
        <SettingGroup
          title={toolText.skills.title}
          headingLevel={2}
          action={
            <Button
              variant="quiet"
              size="small"
              icon="plus"
              onClick={() => {
                // What went wrong of another, said on the page, isn't this one's.
                skills.cancel()
                setAdding(true)
              }}
            >
              {toolText.skills.add}
            </Button>
          }
        >
          {yours.length === 0 ? (
            <ToolsNone
              words={toolText.skills.none}
              about={toolText.skills.where}
              label={toolText.skills.whereLabel}
              agents={people.agents}
              place={(agent) => agent.folder}
            />
          ) : (
            <SettingItems label={toolText.skills.title}>{yours.map(item)}</SettingItems>
          )}
          <SameEverywhere kind="skill" sync={sync} agents={people.agents} onSync={(on, takeBack) => model.setSync('skill', on, takeBack)} />
        </SettingGroup>
        {repositoriesOf(all).map((project) => (
          <SettingGroup
            key={project}
            title={toolWordsText.inRepository(projectName(people.projects, project))}
            note={toolText.skills.fileNote}
            headingLevel={2}
          >
            <SettingItems label={toolWordsText.inRepository(projectName(people.projects, project))}>
              {sorted(all.filter((one) => one.repository === project)).map(item)}
            </SettingItems>
          </SettingGroup>
        ))}
      </>
    )
  return (
    <div ref={root} className={c.root}>
      {(model.error ?? skills.error) !== null && skills.card === null && !adding && (
        <Problem size="small" className={s.failed}>
          {model.error ?? skills.error}
        </Problem>
      )}
      <SkillsFromThisComputer there={tools?.skills} reload={reload} />
      {body}
      {reviewing && (
        <AddSkillDialog
          found={skills.found}
          busy={skills.busy}
          error={skills.error}
          card={skills.card}
          onFind={skills.find}
          onReview={skills.review}
          onInstall={skills.install}
          onBack={skills.cancel}
          onClose={() => {
            skills.cancel()
            setAdding(false)
          }}
        />
      )}
      {asking !== null && (
        <Dialog
          title={skillSheetText.removeTitle(asking.name)}
          description={skillSheetText.removeWhat}
          onClose={() => setAsking(null)}
          actions={
            <>
              <Button variant="quiet" onClick={() => setAsking(null)}>
                {skillSheetText.cancel}
              </Button>
              <Button
                variant="danger"
                onClick={() => {
                  setAsking(null)
                  remove(asking)
                }}
              >
                {skillSheetText.removeConfirm}
              </Button>
            </>
          }
        />
      )}
    </div>
  )
}
