import { useEffect, useState } from 'react'

import { workspaceWelcomeText, UpdateWorkspace } from '@althar/ui/screens'
import { words } from '@althar/words'

import { LAST_WITHOUT_SETTING_UP } from '../../../workspaces/workspaces'
import { useWorkspaceName, useWorkspaceUpdating } from './useWorkspaces'

/*
 * Where a window on an older workspace would offer what that workspace refuses it (its
 * agents' sign-ins, its code hosts, its own settings), what's needed instead,
 * once, at the head of the section: a strip flat on the section's sheet,
 * saying what the workspace's update brings, with the update itself, run from here
 * where the window can, else its command; or, where no release brings it yet,
 * that it comes with the next one, quietly, with Check again.
 */

/** What an older workspace's update brings, by what the section can't do: offered, and where no release brings it yet. */
export interface Behind {
  readonly update: (workspace: string) => string
  readonly coming: (workspace: string) => string
}

export const behindText = words.app.connections.workspaceBehind

export function WorkspaceBehind({ line, since = LAST_WITHOUT_SETTING_UP }: { line: Behind; since?: string }) {
  const { name } = useWorkspaceName()
  const updating = useWorkspaceUpdating(true, undefined, since)
  const [copied, setCopied] = useState(false)
  useEffect(() => {
    if (!copied) return
    const done = setTimeout(() => setCopied(false), 1600)
    return () => clearTimeout(done)
  }, [copied])
  const update = workspaceWelcomeText.update
  return (
    <UpdateWorkspace
      layout="strip"
      name={name}
      update={updating.offer}
      onUpdate={updating.onUpdate}
      onCancelUpdate={updating.onCancelUpdate}
      onCheckAgain={updating.onCheckAgain}
      copied={copied}
      onCopy={() => {
        void navigator.clipboard.writeText(updating.offer.command).catch(() => undefined)
        setCopied(true)
      }}
      // Its title says what the update brings, in place of a line over a card of its own.
      text={{
        update: { ...update, title: line.update(name), there: line.update },
        unreleased: { ...workspaceWelcomeText.unreleased, title: line.coming(name), line: behindText.unreleased },
      }}
    />
  )
}
