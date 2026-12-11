import { useNavigate, useRouter } from '@tanstack/react-router'
import { memo, useCallback } from 'react'

import { Room } from '@althar/ui/foundations'

import { useBoard } from '../board/useBoard'
import { useCoordinatorShown } from '../../shared/composer/openCoordinator'
import { useLastRoom } from '../tabs/TabsFrame'
import { useConnections } from '../connections/useConnections'
import { useProjectSettings } from '../projectSettings/useProjectSettings'
import { useSettingsWays } from '../settings/setting/open'
import { ProjectView } from './ProjectView'
import type { ProjectSearch } from './search'
import { useProject } from './useProject'

/**
 * A project's screen, kept while the person is elsewhere (`KeptScreens`):
 * what its address asks, it takes anew at each `visit`.
 */
export const ProjectScreen = memo(function ProjectScreen({
  projectId,
  search: { room, section, automation },
  visit,
}: {
  projectId: string
  search: ProjectSearch
  visit: number
}) {
  const navigate = useNavigate()
  const router = useRouter()
  const ways = useSettingsWays()
  /** The address, changed in place: what a reload opens on. */
  const address = useCallback(
    (change: (was: ProjectSearch) => ProjectSearch) =>
      void navigate({ to: '/projects/$projectId', params: { projectId }, search: change, replace: true }),
    [navigate, projectId],
  )
  // The view it was last on, unless a task's bar, or a way to one of its settings, asked for one.
  const [last, keepView] = useLastRoom(projectId)
  // The automation open in Automations is the address's, so it is open again after a reload; back on the tab, the view last on says.
  // The address follows what the screen shows, whatever address it came by: Automations, with the automation open, while it is
  // on Automations; elsewhere the automation kept for it, and a view it asked for only while the screen is still on it.
  const keepAutomation = useCallback(
    (open: string | null, on: Room) => {
      const wanted = on === Room.Automations || room === on ? on : undefined
      if (open === (automation ?? null) && wanted === room) return
      address(({ automation: _automation, room: _room, ...rest }) => ({
        ...rest,
        ...(wanted === undefined ? {} : { room: wanted }),
        ...(open === null ? {} : { automation: open }),
      }))
    },
    [address, automation, room],
  )
  const opening = room ?? last
  // Removed, the project is gone: back to the home.
  const settings = useProjectSettings(projectId, () => void navigate({ to: '/' }))
  const model = useProject(projectId)
  // Words said to its coordinator from elsewhere wait for it while it is shown, and are given back where it can't take them.
  useCoordinatorShown(projectId, model.coordinator === null && model.error !== null)
  return (
    <ProjectView
      {...(opening === null ? {} : { room: opening })}
      onRoomChange={keepView}
      {...(automation === undefined ? {} : { automation })}
      onAutomationChange={keepAutomation}
      visit={visit}
      ways={ways}
      model={model}
      board={useBoard(projectId)}
      connections={useConnections()}
      onTask={(threadId) => void navigate({ to: '/threads/$threadId', params: { threadId } })}
      onTaskRefused={(threadId) => {
        if (router.history.location.pathname === `/threads/${threadId}`)
          void navigate({ to: '/projects/$projectId', params: { projectId }, search: {} })
      }}
      settings={{
        model: settings,
        ...(section === undefined ? {} : { section }),
        onConnections: ways.connections,
        onInstructions: () => void navigate({ to: '/settings/$section', params: { section: 'instructions' } }),
      }}
    />
  )
})
