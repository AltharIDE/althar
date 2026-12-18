import type { QueryClient } from '@tanstack/react-query'
import { HoverCardProvider } from '@althar/ui/primitives'
import { createRootRouteWithContext, Outlet, useNavigate, useRouter } from '@tanstack/react-router'
import { useEffect } from 'react'

import type { Client } from './data/client'
import type { Synced } from './data/synced'
import { useReadOnIntent } from './data/intent'
import { useServices } from './data/Services'
import { staysInPlace } from './features/project/asked'
import { useOrigins } from './features/task/origin'
import { FeatureFlagsMenu } from './features/featureFlags/FeatureFlagsMenu'
import { KeptScreens } from './features/tabs/KeptScreens'
import { TabsFrame } from './features/tabs/TabsFrame'

/*
 * The route every feature's routes hang from, under the window's tabs, with
 * the workspace's, projects' and tasks' screens the window keeps beside them: the
 * home's, a project's or a task's route says which shows. A notification the person clicked
 * opens its thread, wherever the window was. One provider for every
 * tooltip in the window: the first waits, and the next, while the pointer
 * moves along a row of them, shows at once. In a build from source, the
 * Feature flags menu, by its shortcut.
 */
function Root() {
  const { host } = useServices()
  const navigate = useNavigate()
  // Where each task is opened from, for its way back.
  useOrigins(useRouter())
  // A task the person reaches for is read as they do.
  useReadOnIntent()
  useEffect(
    () =>
      host.onOpen((threadId, asked) => {
        // A prompt an aside raised shows where the aside is open: the window came forward, and stays where it was.
        if (asked && staysInPlace(threadId)) return
        void navigate({ to: '/threads/$threadId', params: { threadId } })
      }),
    [host, navigate],
  )
  return (
    <HoverCardProvider>
      <TabsFrame>
        <Outlet />
        <KeptScreens />
      </TabsFrame>
      {/* A build from source's own: the feature flags, by ⌘⌥⇧F. */}
      <FeatureFlagsMenu />
    </HoverCardProvider>
  )
}

/** What each route reads with before it shows: the runtime's client, the window's cache of what it read, and its store. */
export interface RouterContext {
  readonly client: Client
  readonly cache: QueryClient
  readonly synced: Synced
}

export const rootRoute = createRootRouteWithContext<RouterContext>()({ component: Root })
