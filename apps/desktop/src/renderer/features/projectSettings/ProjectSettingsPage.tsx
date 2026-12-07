import { useState } from 'react'

import type { ConnectionList, ProjectRepository, Runnable } from '@althar/contracts'
import { RemoveProject } from '@althar/ui/chrome'
import { SettingsLayout, SettingsNav } from '@althar/ui/setup'

import { LAST_WITHOUT_INSTRUCTIONS } from '../../../homes/homes'
import { canCall } from '../../data/client'
import { useServices } from '../../data/Services'
import { shortFolder } from '../../shared/words/folders'
import { ConnectDialog, type Opening } from '../connections/ConnectDialog'
import type { ConnectionsModel } from '../connections/useConnections'
import type { Tracker } from '../project/front'
import { RulesSection } from '../rules/RulesSection'
import { ChangedBy } from '../settings/setting/ChangedBy'
import { farText, HomeHolds, type Unshown } from '../homes/HomeHolds'
import { type RulesModel, useRules } from '../rules/useRules'
import { CodeSection } from './CodeSection'
import { GeneralSection } from './GeneralSection'
import { InstructionsSection } from '../../shared/instructions/InstructionsSection'
import { type InstructionsModel, useInstructions } from '../../shared/instructions/useInstructions'
import { NotesSection } from './NotesSection'
import { AgentSettingsPart } from './AgentSettingsPart'
import { ProjectQuickCards } from './ProjectQuickCards'
import { RunningSection } from './RunningSection'
import { TasksSection } from './TasksSection'
import { HEADING, PROJECT_GROUPS, type ProjectSection, projectSectionText } from './sections'
import type { ProjectSettingsModel } from './useProjectSettings'

/*
 * A project's settings, as a view of the project under its header, laid
 * out as Althar's own Settings are: down the side, its sections by what each
 * is about, a violet dot by Code and issues where a connection waits on the
 * person, and at the foot, apart and in red, taking the project out of
 * Althar, which asks first; beside them, the section open, on a sheet of
 * its own. Each change goes out at once, and one that didn't hold says why
 * where it was made. Connecting a code host or tracker opens over the page.
 */

export const text = {
  label: 'Project settings',
  remove: 'Remove from Althar…',
}

/**
 * Each section, where a window on another computer's home can't show it: what isn't shown, and what still holds there.
 * Where it is shown but can't be changed from here, it says so in one line of its own (HomeHolds).
 */
export const unshown = {
  general: { icon: 'gear', title: (home: string) => `This project’s name stays on ${home} for now`, line: farText('it') },
  tasks: {
    icon: 'work',
    title: (home: string) => `How this project’s tasks go stays on ${home} for now`,
    line: `${farText('it')} Its tasks there still go as it’s set.`,
  },
  rules: {
    icon: 'lock',
    title: (home: string) => `This project’s rules stay on ${home} for now`,
    line: `${farText('them')} Its agents there still follow them.`,
  },
  running: { icon: 'play', title: (home: string) => `What this project runs stays on ${home} for now`, line: farText('it') },
  instructions: {
    icon: 'pencil',
    title: (home: string) => `Your instructions for this project stay on ${home} for now`,
    line: `${farText('them')} Its agents there still follow them.`,
  },
  notes: {
    icon: 'quote',
    title: (home: string) => `The coordinator’s notes stay on ${home} for now`,
    line: `${farText('them')} The coordinator still goes by them.`,
  },
} satisfies Record<string, Unshown>

export interface ProjectSettingsPageProps {
  readonly projectId: string
  readonly model: ProjectSettingsModel
  /** The section open. */
  readonly section: ProjectSection
  readonly onSection: (section: ProjectSection) => void
  readonly connections: ConnectionsModel
  /** The trackers its tasks' issues are on, the one most of them name first. */
  readonly trackers: ReadonlyArray<Tracker>
  /** Its repositories, each with the host its work goes to and whether Althar is signed in there, and its setup; null until they are read. */
  readonly repositories: ReadonlyArray<
    Pick<ProjectRepository, 'id' | 'name' | 'path' | 'host' | 'setup' | 'defaultBranch' | 'workToward' | 'branches'>
  > | null
  /** Something its work goes to waits on the person: a dot beside Code and issues. */
  readonly connectionsNeedYou: boolean
  /** What it runs, in its order; null until its coordinator is read. */
  readonly runnables: ReadonlyArray<Runnable> | null
  /** Althar's own settings, at its code hosts and trackers, where connections are managed. */
  readonly onConnections: () => void
  /** Althar's own settings, at the person's instructions for every project. */
  readonly onInstructions?: () => void
}

export function ProjectSettingsPage({
  projectId,
  model,
  section,
  onSection,
  connections,
  trackers,
  repositories,
  connectionsNeedYou,
  runnables,
  onConnections,
  onInstructions,
}: ProjectSettingsPageProps) {
  const [connecting, setConnecting] = useState<Opening | null>(null)
  const { client } = useServices()
  // Here, not in the rules' section, so a change on its way outlasts a look at another section.
  const rules = useRules(projectId)
  // And what the person is writing of its instructions, unsaved.
  const instructions = useInstructions(projectId)
  const open = projectSectionText[section]
  const project = model.project
  return (
    <>
      <SettingsLayout
        section={section}
        title={open.title}
        headingLevel={HEADING.title}
        side={
          <>
            <ProjectQuickCards model={model} onOpen={() => onSection('tasks')} />
            <SettingsNav
              label={text.label}
              groups={PROJECT_GROUPS.map((group) =>
                group.map((id) => ({
                  id,
                  title: projectSectionText[id].title,
                  icon: projectSectionText[id].icon,
                  ...(id === 'code' && connectionsNeedYou ? { yours: true } : {}),
                })),
              )}
              value={section}
              onChange={onSection}
              // Removed only where the home lets this window: another computer's home keeps its projects' removal to itself.
              {...(canCall(client, 'RemoveProject')
                ? { action: { title: text.remove, icon: 'close' as const, danger: true, onSelect: model.askRemove } }
                : {})}
            />
          </>
        }
      >
        <ChangedBy projectId={projectId} section={`project/${section}`} />
        <SectionBody
          section={section}
          projectId={projectId}
          model={model}
          rules={rules}
          trackers={trackers}
          repositories={repositories}
          list={connections.list}
          runnables={runnables}
          onSection={onSection}
          onConnect={setConnecting}
          onConnections={onConnections}
          instructions={instructions}
          {...(onInstructions === undefined ? {} : { onInstructions })}
        />
      </SettingsLayout>
      {connecting !== null && <ConnectDialog model={connections} opening={connecting} onClose={() => setConnecting(null)} />}
      {model.removing && project !== null && (
        <RemoveProject
          project={project.name}
          working={project.working}
          worktrees={project.worktrees === null ? null : shortFolder(project.worktrees)}
          busy={model.busy}
          {...(model.error === null ? {} : { error: model.error })}
          onRemove={() => void model.remove()}
          onClose={model.closeRemove}
        />
      )}
    </>
  )
}

/** What is in the section open. */
function SectionBody({
  section,
  projectId,
  model,
  rules,
  trackers,
  repositories,
  list,
  runnables,
  onSection,
  onConnect,
  onConnections,
  instructions,
  onInstructions,
}: Pick<
  ProjectSettingsPageProps,
  'section' | 'projectId' | 'model' | 'trackers' | 'repositories' | 'runnables' | 'onSection' | 'onConnections' | 'onInstructions'
> & {
  rules: RulesModel
  instructions: InstructionsModel
  list: ConnectionList | null
  onConnect: (opening: Opening) => void
}) {
  switch (section) {
    case 'general':
      return (
        <HomeHolds changes={['RenameProject', 'SetProjectInk']} unshown={unshown.general}>
          <GeneralSection model={model} seed={projectId} />
        </HomeHolds>
      )
    case 'tasks':
      return (
        <HomeHolds reads={['GetProjectRules']} changes={['SetProjectRules']} unshown={unshown.tasks}>
          <TasksSection model={model} seed={projectId} rulesModel={rules} repositories={repositories} onCode={() => onSection('code')} />
        </HomeHolds>
      )
    case 'code':
      return <CodeSection projectId={projectId} trackers={trackers} list={list} onConnect={onConnect} onManage={onConnections} />
    case 'rules':
      return (
        <>
          <HomeHolds reads={['GetProjectRules']} changes={['SetProjectRules']} unshown={unshown.rules}>
            <RulesSection model={rules} />
          </HomeHolds>
          {/* Its own calls: a home that can't read them shows none of it, one that can't change them shows it as it stands. */}
          <HomeHolds changes={['DecideAgentSettings']} unshown={unshown.rules}>
            <AgentSettingsPart projectId={projectId} />
          </HomeHolds>
        </>
      )
    case 'running':
      return (
        <HomeHolds changes={['KeepRunnable', 'DropRunnable', 'OrderRunnables', 'SetRepository']} unshown={unshown.running}>
          <RunningSection
            projectId={projectId}
            project={model.name ?? ''}
            runnables={runnables}
            repositories={repositories}
            worktrees={model.project?.worktrees ?? null}
            {...(model.rules === null ? {} : { worksIn: model.rules.worksIn })}
            onWorksIn={() => onSection('tasks')}
          />
        </HomeHolds>
      )
    case 'instructions':
      return (
        <HomeHolds
          reads={['GetInstructions']}
          changes={['SetInstructions']}
          unshown={unshown.instructions}
          since={LAST_WITHOUT_INSTRUCTIONS}
        >
          <InstructionsSection
            model={instructions}
            project
            headingLevel={HEADING.part}
            {...(onInstructions === undefined ? {} : { onEverywhere: onInstructions })}
          />
        </HomeHolds>
      )
    case 'notes':
      return (
        <HomeHolds reads={['GetProjectNotes']} changes={['EditProjectNote', 'DropProjectNote']} unshown={unshown.notes}>
          <NotesSection model={model} />
        </HomeHolds>
      )
  }
}
