import { useQuery } from '@tanstack/react-query'
import { useCallback, useState } from 'react'

import type { Instructions } from '@althar/contracts'

import { canCall, messageOf } from '../../data/client'
import { usePress } from '../../data/press'
import { keys, reads } from '../../data/reads'
import { useServices } from '../../data/Services'

/*
 * The person's own instructions (docs/decisions/the-persons-setup.md, "The
 * person's instructions"): those for every project, in Settings, or a
 * project's, in its settings, with every project's beside them to read.
 * What the person writes is held here until it is saved, so a look at
 * another section loses nothing: the page holds the hook, not the section.
 * A save shows at once (data/press.ts); where the runtime can't keep it,
 * what they wrote comes back into the field, saying why, unless they have
 * gone on writing there, and what is kept is read again.
 */

export interface InstructionsModel {
  /** Every project's, as kept; undefined until read. */
  readonly everywhere: string | undefined
  /** The set changed here as kept: every project's, or the project's; undefined until read. */
  readonly kept: string | undefined
  /** What is in the field: what the person is writing, or what is kept. */
  readonly value: string
  /** What is in the field differs from what is kept. */
  readonly changed: boolean
  readonly write: (value: string) => void
  readonly save: () => void
  readonly cancel: () => void
  /** Why the last save didn't hold. */
  readonly failed: string | null
}

/** Their words as the runtime keeps them, so what is shown at once is what it will keep. */
const said = (body: string) => body.replace(/\r\n?/g, '\n').trim()

/** The person's instructions for every project, or, where a project is named, that project's. */
export const useInstructions = (projectId: string | null): InstructionsModel => {
  const { client, cache } = useServices()
  const sets = useQuery({ ...reads(client).instructions(projectId), enabled: canCall(client, 'GetInstructions') }).data
  const [draft, setDraft] = useState<string | null>(null)
  const [failed, setFailed] = useState<string | null>(null)
  // Saves change one set: only the latest that fails comes back.
  const press = usePress({ latest: true })
  const scope: Instructions['scope'] = projectId === null ? 'everywhere' : 'project'
  const everywhere = sets?.find((set) => set.scope === 'everywhere')?.body
  const kept = sets?.find((set) => set.scope === scope)?.body ?? (sets === undefined ? undefined : '')
  const value = draft ?? kept ?? ''

  const save = useCallback(() => {
    if (draft === null) return
    const body = said(draft)
    void press({
      show: () => {
        cache.setQueryData<ReadonlyArray<Instructions>>(keys.instructions(projectId), (was) =>
          was?.map((set) => (set.scope === scope ? { ...set, body } : set)),
        )
        setDraft(null)
        setFailed(null)
      },
      send: () => client.setInstructions({ ...(projectId === null ? {} : { projectId }), body }),
      back: (failure) => {
        // What they wrote, back where they wrote it, unless they have gone on writing there; and what is kept read again.
        setDraft((now) => now ?? draft)
        setFailed(messageOf(failure))
        void cache.invalidateQueries({ queryKey: keys.instructions(projectId) })
      },
    })
  }, [cache, client, draft, press, projectId, scope])

  return {
    everywhere,
    kept,
    value,
    changed: draft !== null && said(draft) !== said(kept ?? ''),
    write: (next) => {
      setDraft(next)
      setFailed(null)
    },
    save,
    cancel: () => {
      setDraft(null)
      setFailed(null)
    },
    failed,
  }
}
