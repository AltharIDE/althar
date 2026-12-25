import { useEffect, useEffectEvent } from 'react'

import type { AppLink, LinkHunt } from '@althar/contracts'
import { LinkRefused } from '@althar/ui/chrome'

import { useServices } from '../../data/Services'
import { useLinkDrafts } from './useLinkDrafts'
import { useLinkTasks } from './useLinkTasks'

/**
 * Links that open Althar (althar://new drafts a task in a project, althar://task opens a task), as the window follows them:
 * said over the window where one can't be followed as it is. Each link is handed to the part that follows its kind, and
 * what the other said before it is let go.
 */
export function LinkDrafts({ onNewProject }: { onNewProject: () => void }) {
  const { host } = useServices()
  const drafts = useLinkDrafts(onNewProject)
  const tasks = useLinkTasks()
  const followed = useEffectEvent((link: AppLink, hunt?: LinkHunt) => {
    if (link.kind === 'task' || link.kind === 'task-refused') {
      drafts.close()
      tasks.follow(link, hunt)
    } else {
      tasks.close()
      drafts.follow(link)
    }
  })
  useEffect(() => host.onLink?.(followed), [host])
  const refusal = tasks.refusal ?? drafts.refusal
  if (refusal === null) return null
  const ofTask = tasks.refusal !== null
  return (
    <LinkRefused
      refusal={refusal}
      onClose={ofTask ? tasks.close : drafts.close}
      onNewProject={drafts.newProject}
      onProject={drafts.draftIn}
      onTryAgain={ofTask ? tasks.tryAgain : drafts.tryAgain}
      onBoard={tasks.openBoard}
    />
  )
}
