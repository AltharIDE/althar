import { LinkRefused } from '@althar/ui/chrome'

import { useLinkDrafts } from './useLinkDrafts'

/** Links that draft a task in a project (althar://new): said over the window where one can't be followed as it is. */
export function LinkDrafts({ onNewProject }: { onNewProject: () => void }) {
  const links = useLinkDrafts(onNewProject)
  if (links.refusal === null) return null
  return (
    <LinkRefused
      refusal={links.refusal}
      onClose={links.close}
      onNewProject={links.newProject}
      onProject={links.draftIn}
      onTryAgain={links.tryAgain}
    />
  )
}
