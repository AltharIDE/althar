import { Activity, useEffect, useSyncExternalStore } from 'react'

import { useServices } from '../../data/Services'
import { HomeScreen } from '../home/HomeScreen'
import { ProjectScreen } from '../project/ProjectScreen'
import { TaskScreen } from '../task/TaskScreen'
import { keptStoreOf } from './kept'
import { sayPresence } from './presence'
import { tabsStoreOf } from './store'

/*
 * The home's, projects' and tasks' screens the window keeps, beside the place on
 * show: the one its route shows is visible, the others hidden as they were
 * left. Hidden, a screen does nothing (React's Activity): no listening, no
 * clocks, no measuring, and what it reads changes only in the window's
 * cache, so going back to it shows it at once, and it catches up from there.
 * A project whose tab closed, or that was removed, keeps no screen, nor do
 * its tasks; the home's stays. A task's screen drawn ahead (`prepare`) is drawn
 * hidden from the first, as React draws what is hidden, when nothing else is
 * to be done: shown, it starts as a kept one shows again. Where the person
 * looks, the one on show, is said to the workspace (`sayPresence`).
 */
export function KeptScreens() {
  const { client, feed } = useServices()
  const store = keptStoreOf(client)
  const tabs = tabsStoreOf(client)
  const { screens, shown, ahead } = useSyncExternalStore(store.subscribe, store.get)
  const { kept, threads } = useSyncExternalStore(tabs.subscribe, tabs.get)
  const open = kept?.open
  useEffect(() => sayPresence(client, feed), [client, feed])
  useEffect(() => {
    if (open === undefined) return
    const tabbed = new Set(open)
    store.keepOnly((place) => {
      if (place.kind === 'home') return true
      const projectId = place.kind === 'project' ? place.projectId : threads[place.threadId]
      return projectId === undefined || tabbed.has(projectId)
    })
  }, [store, open, threads, shown])
  return (ahead === null ? screens : [...screens, ahead]).map(({ key, place, visit }) => (
    <Activity key={key} mode={key === shown ? 'visible' : 'hidden'}>
      {place.kind === 'home' ? (
        <HomeScreen chat={place.chat} onLeaveChat={store.leaveHomeChat} />
      ) : place.kind === 'project' ? (
        <ProjectScreen projectId={place.projectId} search={place.search} visit={visit} />
      ) : (
        <TaskScreen threadId={place.threadId} drawnAhead={key === ahead?.key} />
      )}
    </Activity>
  ))
}
