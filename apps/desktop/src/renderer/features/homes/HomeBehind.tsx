import { useEffect, useState } from 'react'

import { homeWelcomeText, UpdateHome } from '@althar/ui/screens'
import { words } from '@althar/words'

import { LAST_WITHOUT_SETTING_UP } from '../../../homes/homes'
import { useHomeName, useHomeUpdating } from './useHomes'

/*
 * Where a window on an older home would offer what that home refuses it (its
 * agents' sign-ins, its code hosts, its own settings), what's needed instead,
 * once, at the head of the section: a strip flat on the section's sheet,
 * saying what the home's update brings, with the update itself, run from here
 * where the window can, else its command; or, where no release brings it yet,
 * that it comes with the next one, quietly, with Check again.
 */

/** What an older home's update brings, by what the section can't do: offered, and where no release brings it yet. */
export interface Behind {
  readonly update: (home: string) => string
  readonly coming: (home: string) => string
}

export const behindText = words.app.connections.homeBehind

export function HomeBehind({ line, since = LAST_WITHOUT_SETTING_UP }: { line: Behind; since?: string }) {
  const { name } = useHomeName()
  const updating = useHomeUpdating(true, undefined, since)
  const [copied, setCopied] = useState(false)
  useEffect(() => {
    if (!copied) return
    const done = setTimeout(() => setCopied(false), 1600)
    return () => clearTimeout(done)
  }, [copied])
  const update = homeWelcomeText.update
  return (
    <UpdateHome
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
        unreleased: { ...homeWelcomeText.unreleased, title: line.coming(name), line: behindText.unreleased },
      }}
    />
  )
}
