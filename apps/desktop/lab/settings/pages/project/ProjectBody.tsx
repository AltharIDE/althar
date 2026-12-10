import type { ConnectionList, ProjectRepository, Runnable } from '@althar/contracts'
import { type ComponentType, useEffect } from 'react'

import type { Opening } from '../../../../src/renderer/features/connections/ConnectDialog'
import type { Tracker } from '../../../../src/renderer/features/project/front'
import type { ProjectSettingsModel } from '../../../../src/renderer/features/projectSettings/useProjectSettings'
import type { RulesModel } from '../../../../src/renderer/features/rules/useRules'
import type { InstructionsModel } from '../../../../src/renderer/shared/instructions/useInstructions'
import type { Look } from '../../state.ts'
import { Code } from './Code'
import { General, setLabInk } from './General'
import { inkById } from './inks'
import { Rules } from './Rules'
import { Running } from './Running'
import { Tasks } from './Tasks'

/*
 * A project's settings page, as the system draws it: General, Code and issues, Tasks, Rules and Running drawn again on
 * the system's parts, on the real models; Instructions and Notes are today's pages, whose kit parts the system draws.
 */

export type Section = 'general' | 'code' | 'tasks' | 'rules' | 'running' | 'instructions' | 'notes'

export interface BodyProps {
  readonly section: Section
  readonly projectId: string
  readonly model: ProjectSettingsModel
  readonly rules: RulesModel
  readonly trackers: ReadonlyArray<Tracker>
  readonly repositories: ReadonlyArray<
    Pick<ProjectRepository, 'id' | 'name' | 'path' | 'host' | 'setup' | 'defaultBranch' | 'workToward' | 'branches'>
  > | null
  readonly list: ConnectionList | null
  readonly runnables: ReadonlyArray<Runnable> | null
  readonly onSection: (section: Section) => void
  readonly onConnect: (opening: Opening) => void
  readonly onConnections: () => void
  readonly instructions: InstructionsModel
  readonly onInstructions?: () => void
}

export function LabProjectBody({
  look,
  Today,
  onConnectLab: _,
  ...props
}: BodyProps & {
  readonly look: Look
  readonly Today: ComponentType<BodyProps>
  readonly onConnectLab: (opening: Opening) => void
}) {
  // The project's colour, for what takes it up while its settings show (C's nav and switches); Althar's own have none.
  const ink = props.model.ink === null ? null : (inkById(props.model.ink)?.hex ?? null)
  useEffect(() => {
    setLabInk(ink)
    return () => setLabInk(null)
  }, [ink])
  if (look === 'today') return <Today {...props} />
  switch (props.section) {
    case 'general':
      return <General {...props} />
    case 'code':
      return <Code {...props} />
    case 'tasks':
      return <Tasks {...props} />
    case 'rules':
      return <Rules {...props} />
    case 'running':
      return <Running {...props} />
    default:
      return <Today {...props} />
  }
}
