import type { ThreadItem } from '@althar/contracts'
import { MergingPill } from '@althar/ui/composer'
import { type ReactNode, useMemo } from 'react'

import { type EdgeOpen, usePinnedMerges as useOwn } from '../../../src/renderer/shared/merges/pinnedMerges'
import { onEdge } from '../group'
import { Trouble } from '../Lines'
import { useLab } from '../state'
import { clock, nowOf, type Story } from '../story'

export { useEdge } from '../../../src/renderer/shared/merges/pinnedMerges'

/** A story under way as the merging pill draws a pull request: its name, how far it is, and, opened, what led to it. */
function StoryPill({ story, open, onOpenChange }: { story: Story; open: boolean; onOpenChange: (open: boolean) => void }) {
  const now = nowOf(story) ?? ''
  const number = story.events[0]?.on ?? ''
  const [name = now, far = ''] = story.kind === 'merge' ? ['Merging', number] : now.split(', ')
  return (
    <MergingPill
      open={open}
      onOpenChange={onOpenChange}
      text={{ merging: name, state: { checks: `since ${clock(story.from)}` } as never }}
      rows={[
        {
          key: story.id,
          label: far === '' ? `since ${clock(story.from)}` : far,
          title: '',
          url: null,
          state: 'checks',
          once: story.events.map((event) => event.full).join(' '),
        },
      ]}
    />
  )
}

/**
 * The composer's edge. A, B and C say a merge in the thread, so nothing is
 * pinned; D pins whatever runs, and says there what has stopped; E pins
 * merges alone, and says there one that came back, as the app does today.
 */
export function usePinnedMerges(
  items: ReadonlyArray<ThreadItem>,
  edge: EdgeOpen,
  opens: (which: string) => (next: boolean) => void,
): { readonly pills: ReactNode; readonly back: ReactNode } {
  const { dir } = useLab()
  // One that came back is said in the open (Trouble), so its pill doesn't say it a second time.
  const said = useMemo(
    () =>
      dir !== 'd' && dir !== 'e'
        ? items
        : items.map((item) =>
            item.kind === 'merge_line'
              ? { ...item, content: { ...item.content, rows: item.content.rows.filter((row) => row.state !== 'sent_back') } }
              : item,
          ),
    [items, dir],
  )
  const own = useOwn(said, edge, opens)
  if (dir === 'today') return own
  if (dir === 'a' || dir === 'b' || dir === 'c') return { pills: null, back: null }
  const stories = onEdge(items.map((item) => item.id))
  // A merge its thread has no card for, as a task's hasn't, still needs a pill of its own.
  const carded = new Set(items.flatMap((item) => (item.kind === 'merge_line' ? item.content.rows.map((row) => `#${row.number}`) : [])))
  const running = stories.filter(
    (story) => story.stands === 'going' && (story.kind === 'merge' ? !carded.has(story.events[0]?.on ?? '') : dir === 'd'),
  )
  const stopped = stories.filter((story) => story.stands === 'stuck' && (dir === 'd' || story.kind === 'merge'))
  return {
    pills: (
      <>
        {running.map((story) => (
          <StoryPill key={story.id} story={story} open={edge === story.id} onOpenChange={opens(story.id)} />
        ))}
        {own.pills}
      </>
    ),
    back: stopped.length === 0 ? null : stopped.map((story) => <Trouble key={story.id} story={story} />),
  }
}
