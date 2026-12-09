import { useEffect, useState } from 'react'

import { workspaceWelcomeText, UpdateWorkspace } from '@althar/ui/screens'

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

export const behindText = {
  agents: {
    update: (workspace: string) => `Update ${workspace} to sign its agents in from here`,
    coming: (workspace: string) => `Signing ${workspace}’s agents in from here comes with its next update`,
  },
  hosts: {
    update: (workspace: string) => `Update ${workspace} to connect GitHub or GitLab there from here`,
    coming: (workspace: string) => `Connecting GitHub or GitLab on ${workspace} from here comes with its next update`,
  },
  servers: {
    update: (workspace: string) => `Update ${workspace} to show its MCP servers here`,
    coming: (workspace: string) => `${workspace}’s MCP servers show here with its next update`,
  },
  skills: {
    update: (workspace: string) => `Update ${workspace} to show its skills here`,
    coming: (workspace: string) => `${workspace}’s skills show here with its next update`,
  },
  instructions: {
    update: (workspace: string) => `Update ${workspace} to show your instructions here`,
    coming: (workspace: string) => `Your instructions on ${workspace} show here with its next update`,
  },
  settings: {
    update: (workspace: string) => `Update ${workspace} to change these from here`,
    coming: (workspace: string) => `Changing these from here comes with ${workspace}’s next update`,
  },
  editor: {
    update: (workspace: string) => `Update ${workspace} to open its files in an editor here`,
    coming: (workspace: string) => `Opening ${workspace}’s files in an editor here comes with its next update`,
  },
  /** A part of a project's settings the workspace doesn't show this window yet. */
  shown: {
    update: (workspace: string) => `Update ${workspace} to show this here`,
    coming: (workspace: string) => `This shows here with ${workspace}’s next update`,
  },
  /** Under the title, where no release brings it yet. */
  unreleased: (workspace: string) => `No Althar host release has it yet. Once one does, update ${workspace} here.`,
} satisfies Record<string, Behind | ((workspace: string) => string)>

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
