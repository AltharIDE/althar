import { useQuery } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { memo } from 'react'

import { words } from '@althar/words'

import { reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { settingsSearch } from '../project/search'
import { useSettingsWays } from '../settings/setting/open'
import { useWhenRemoved } from '../projectSettings/useProjectSettings'
import { useVisit } from '../tabs/TabsFrame'
import { type Origin, useOrigin } from './origin'
import { TaskView } from './TaskView'
import { useTask } from './useTask'

const text = words.app.task.screen

/** What a project's address asks, to go back where a task was opened from. */
const placeOf = (origin: Extract<Origin, { kind: 'project' }>) => ({
  ...(origin.room === undefined ? {} : { room: origin.room }),
  ...(origin.automation === undefined ? {} : { automation: origin.automation }),
})

/**
 * One task's screen: everything it reads is its own, from the first render, and it is kept while the person is elsewhere
 * (`KeptScreens`); or drawn ahead, hidden, as they reach for it, until it shows (`drawnAhead`).
 */
export const TaskScreen = memo(function TaskScreen({ threadId, drawnAhead = false }: { threadId: string; drawnAhead?: boolean }) {
  const navigate = useNavigate()
  const model = useTask(threadId)
  const ways = useSettingsWays()
  const project = model.snapshot?.project
  useVisit(threadId, project?.id)
  // Its project removed, from here or another window: home.
  useWhenRemoved(project?.id, () => void navigate({ to: '/' }))
  // Back where it was opened from: the home, or a project, on the view it was on then (and its automation); else its own project,
  // on the view it was last on.
  const origin = useOrigin(threadId)
  const projects = useQuery(reads(useServices().client).projects()).data?.projects
  // A project removed since it was opened from there is no way back: its own project, then.
  const gone = origin?.kind === 'project' && projects !== undefined && !projects.some((one) => one.id === origin.projectId)
  const to = origin?.kind === 'project' && !gone ? origin.projectId : origin?.kind === 'home' ? undefined : project?.id
  const back = () =>
    void (to === undefined
      ? navigate({ to: '/' })
      : navigate({
          to: '/projects/$projectId',
          params: { projectId: to },
          search: origin?.kind === 'project' && to === origin.projectId ? placeOf(origin) : {},
        }))
  const backTo =
    origin?.kind === 'home' ? text.home : to === undefined || to === project?.id ? undefined : projects?.find((one) => one.id === to)?.name
  // Its project's rules are a section of the project's settings.
  const rules =
    project === undefined
      ? {}
      : {
          onRules: () => void navigate({ to: '/projects/$projectId', params: { projectId: project.id }, search: settingsSearch('rules') }),
        }
  return (
    <TaskView
      model={model}
      onBack={back}
      {...(backTo === undefined ? {} : { backTo })}
      {...rules}
      onSignIn={ways.signIn}
      onInstall={ways.agents}
      onConnections={ways.connections}
      onOpenWorker={(workerId) =>
        void navigate({ to: '/settings/$section', params: { section: 'computers' }, search: { worker: workerId } })
      }
      onOpenTask={(other) => void navigate({ to: '/threads/$threadId', params: { threadId: other } })}
      drawnAhead={drawnAhead}
    />
  )
})
