import { useState } from 'react'

import type { ConnectionList, ProjectRepository, Runnable } from '@althar/contracts'
import { RemoveProject } from '@althar/ui/chrome'
import { SettingsLayout, SettingsNav } from '@althar/ui/setup'
import { words } from '@althar/words'

import { LAST_WITHOUT_INSTRUCTIONS } from '../../../workspaces/workspaces'
import { canCall } from '../../data/client'
import { useServices } from '../../data/Services'
import { shortFolder } from '../../shared/words/folders'
import { ConnectDialog, type Opening } from '../connections/ConnectDialog'
import type { ConnectionsModel } from '../connections/useConnections'
import type { Tracker } from '../project/front'
import { RulesSection } from '../rules/RulesSection'
import { ChangedBy } from '../settings/setting/ChangedBy'
import { farText, WorkspaceHolds, type Unshown, useHomePlace } from '../workspaces/WorkspaceHolds'
import { type RulesModel, useRules } from '../rules/useRules'
import { CodeSection } from './CodeSection'
import { GeneralSection } from './GeneralSection'
import { InstructionsSection } from '../../shared/instructions/InstructionsSection'
import { type InstructionsModel, useInstructions } from '../../shared/instructions/useInstructions'
import { NotesSection } from './NotesSection'
import { AgentSettingsPart } from './AgentSettingsPart'
import { RunningSection } from './RunningSection'
import { TasksSection } from './TasksSection'
import { HEADING, PROJECT_GROUPS, type ProjectSection, projectSectionText } from './sections'
import type { ProjectSettingsModel } from './useProjectSettings'

/*
 * A project's settings, as a view of the project under its header, laid
 * out as Althar's own Settings are: down the side, its sections by what each
 * is about, a violet dot by Code and issues where a connection waits on the
 * person, and at the foot, apart and in red, taking the project out of
 * Althar, which asks first; beside them, the section open. No quick
 * cards above them: those are Althar's own. Each change goes out at once, and one that didn't hold says why
 * where it was made. Connecting a code host or tracker opens over the page.
 */

const w = words.app.settings.projectPage

export const text = {
  label: w.label,
  remove: w.remove,
}

/**
 * Each section, where a window on another computer's workspace can't show it: what isn't shown, and what still holds there.
 * Where it is shown but can't be changed from here, it says so in one line of its own (WorkspaceHolds).
 */
export const unshown = {
  general: { icon: 'gear', title: w.unshown.general, line: farText('it') },
  tasks: { icon: 'work', title: w.unshown.tasks, line: w.unshown.tasksLine(farText('it')) },
  rules: { icon: 'lock', title: w.unshown.rules, line: w.unshown.rulesLine(farText('them')) },
  running: { icon: 'play', title: w.unshown.running, line: farText('it') },
  instructions: { icon: 'pencil', title: w.unshown.instructions, line: w.unshown.instructionsLine(farText('them')) },
  notes: { icon: 'quote', title: w.unshown.notes, line: w.unshown.notesLine(farText('them')) },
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
            // Removed only where the workspace lets this window: another computer's workspace keeps its projects' removal to itself.
            {...(canCall(client, 'RemoveProject')
              ? { action: { title: text.remove, icon: 'close' as const, danger: true, onSelect: model.askRemove } }
              : {})}
          />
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
  // Where the project is kept, as General says it.
  const home = useHomePlace()
  switch (section) {
    case 'general':
      return (
        <WorkspaceHolds changes={['RenameProject', 'SetProjectInk']} unshown={unshown.general}>
          <GeneralSection model={model} seed={projectId} home={home} />
        </WorkspaceHolds>
      )
    case 'tasks':
      return (
        <WorkspaceHolds reads={['GetProjectRules']} changes={['SetProjectRules']} unshown={unshown.tasks}>
          <TasksSection model={model} seed={projectId} rulesModel={rules} repositories={repositories} onCode={() => onSection('code')} />
        </WorkspaceHolds>
      )
    case 'code':
      return <CodeSection projectId={projectId} trackers={trackers} list={list} onConnect={onConnect} onManage={onConnections} />
    case 'rules':
      return (
        <>
          <WorkspaceHolds reads={['GetProjectRules']} changes={['SetProjectRules']} unshown={unshown.rules}>
            <RulesSection model={rules} />
          </WorkspaceHolds>
          {/* Its own calls: a workspace that can't read them shows none of it, one that can't change them shows it as it stands. */}
          <WorkspaceHolds changes={['DecideAgentSettings']} unshown={unshown.rules}>
            <AgentSettingsPart projectId={projectId} />
          </WorkspaceHolds>
        </>
      )
    case 'running':
      return (
        <WorkspaceHolds changes={['KeepRunnable', 'DropRunnable', 'OrderRunnables', 'SetRepository']} unshown={unshown.running}>
          <RunningSection
            projectId={projectId}
            project={model.name ?? ''}
            runnables={runnables}
            repositories={repositories}
            worktrees={model.project?.worktrees ?? null}
            {...(model.rules === null ? {} : { worksIn: model.rules.worksIn })}
            onWorksIn={() => onSection('tasks')}
          />
        </WorkspaceHolds>
      )
    case 'instructions':
      return (
        <WorkspaceHolds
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
        </WorkspaceHolds>
      )
    case 'notes':
      return (
        <WorkspaceHolds reads={['GetProjectNotes']} changes={['EditProjectNote', 'DropProjectNote']} unshown={unshown.notes}>
          <NotesSection model={model} />
        </WorkspaceHolds>
      )
  }
}
