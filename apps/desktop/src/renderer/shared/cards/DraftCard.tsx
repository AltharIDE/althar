import { useState } from 'react'

import type { IssueChangeLine, IssuePriority, IssueDraftState as State } from '@althar/contracts'
import { IssueDraft } from '@althar/ui/coordinator'
import { IssueDraftState } from '@althar/ui/foundations'
import { Markdown } from '@althar/ui/thread'
import { words } from '@althar/words'

import { productBrand } from '../words/products'
import type { IssueDraftContent } from '../thread/thread'
import { clock } from '../words/time'

/*
 * An issue the coordinator or a task's lead drafted, in their thread: the tracker and where
 * it goes there, what it says and what else it is filed with, and where it
 * stands. Nothing is filed until the person files it here; they can change
 * it first, or discard it; or file it and every later one at once, which
 * the coordinator keeps as a note. Once filed, its key and its link, and
 * what its tracker left off; filed at once, a way to be asked first again.
 * Filed and waiting for its tracker, its turn or the time the tracker said.
 * Not filed, why, and filing it again; perhaps filed, its answer lost, a
 * word to look on the tracker before filing again.
 */

export interface DraftActions {
  /**
   * Files it as its card shows it: the draft's revision, which the runtime refuses where it changed since; `atOnce`, and
   * once it went, the rest at once from now on.
   */
  readonly onFile: (draftId: string, revision?: number, atOnce?: boolean) => void
  readonly onChange: (
    draftId: string,
    edit: { readonly title: string; readonly body: string; readonly labels: ReadonlyArray<string> },
    /** Called where it didn't go through, for the form to stay on what the person wrote. */
    refused?: () => void,
  ) => Promise<void>
  readonly onDiscard: (draftId: string) => void
  /** Issues filed and changed at once from now on, or each on a card first: said to the coordinator. */
  readonly onPrefer: (atOnce: boolean) => void
}

/** What else an issue is filed with, as its card says it: Project: Q4 launch, Assignees: Sam, Ana. */
export const detailOf = (line: IssueChangeLine): string => {
  const said = words.app.conversation.draftCard
  if ('add' in line) return said.detail(line.field === 'labels' ? said.names.labels : said.names.assignees, said.values(line.add))
  const named: Partial<Record<IssueChangeLine['field'], string>> = said.names
  return said.detail(named[line.field] ?? line.field, line.to ?? said.none)
}

/** A priority as trackers show it; none shows nothing. */
const PRIORITIES: Readonly<Record<IssuePriority, string | null>> = { ...words.app.conversation.draftCard.priorities, none: null }

/** The kit's state, from the runtime's. */
const STATES: Readonly<Record<State, IssueDraftState>> = {
  pending: IssueDraftState.Pending,
  waiting: IssueDraftState.Waiting,
  filing: IssueDraftState.Filing,
  filed: IssueDraftState.Filed,
  failed: IssueDraftState.Failed,
  uncertain: IssueDraftState.Uncertain,
  discarded: IssueDraftState.Discarded,
}

export function DraftCard({ draft, actions }: { draft: IssueDraftContent; actions: DraftActions }) {
  // A change saved shows as saving until the runtime has it; its card then reads it back.
  const [saving, setSaving] = useState(false)
  // Where it didn't take it, the form stays on what the person wrote.
  const [refused, setRefused] = useState(false)
  return (
    <IssueDraft
      mark={productBrand(draft.product)}
      source={draft.tracker}
      container={draft.container}
      title={draft.title}
      body={draft.body}
      bodyView={<Markdown source={draft.body} />}
      labels={draft.labels}
      {...(draft.priority === null || PRIORITIES[draft.priority] === null ? {} : { priority: PRIORITIES[draft.priority] ?? '' })}
      details={(draft.fields ?? []).map(detailOf)}
      leftOff={draft.leftOff ?? []}
      direct={draft.direct === true}
      state={STATES[draft.state]}
      {...(draft.error === null ? {} : { error: draft.error })}
      {...(draft.waitingUntil == null ? {} : { waitingUntil: clock(draft.waitingUntil) })}
      {...(draft.issue === null ? {} : { issue: { key: draft.issue.key, href: draft.issue.url } })}
      onFile={() => actions.onFile(draft.draftId, draft.revision)}
      onChange={(edit) => {
        setSaving(true)
        setRefused(false)
        void actions.onChange(draft.draftId, edit, () => setRefused(true)).finally(() => setSaving(false))
      }}
      onDiscard={() => actions.onDiscard(draft.draftId)}
      // Filed at once from now on: this one too, and the rest only once it went.
      onAlwaysAtOnce={() => actions.onFile(draft.draftId, draft.revision, true)}
      onAlwaysAsk={() => actions.onPrefer(false)}
      memory={`issue:${draft.draftId}`}
      saving={saving}
      refused={refused}
    />
  )
}
