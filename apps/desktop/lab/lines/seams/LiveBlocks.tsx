import { type ComponentProps, useMemo } from 'react'

import type { OutputSoFar } from '../../../src/renderer/shared/items/handed'
import type { Heard } from '../../../src/renderer/shared/items/heard'
import { usePrinted } from '../../../src/renderer/shared/items/useOutputs'
import { useStreaming } from '../../../src/renderer/shared/items/useStreamed'
import { type Block, blocksOf, type Streamed, type ThreadSource } from '../../../src/renderer/shared/thread/thread'
import { ThreadBlocks } from '../../../src/renderer/shared/thread/ThreadBlocks'
import { ago, MINUTE, SECOND, useNow } from '../../../src/renderer/shared/words/time'
import { grouped } from '../group'
import { useLab } from '../state'
import { eventsOf } from '../story'

const agoNow = (iso: string) => ago(iso)

/** The app leaves a merge card still moving to the pill; a line that says the merge itself hears what is in on it already. */
const withCards = (blocks: ReadonlyArray<Block>, items: ThreadSource['items']): ReadonlyArray<Block> => {
  const there = new Set(blocks.map((block) => block.id))
  const cards = items.filter((item) => item.kind === 'merge_line' && !there.has(item.id))
  const last = cards.at(-1)
  if (last?.kind !== 'merge_line') return blocks
  const card: Block = { kind: 'merge_line', id: last.id, line: last.content }
  return (eventsOf(card)?.length ?? 0) === 0 ? blocks : [...blocks, card]
}

/** The app's own LiveBlocks, its blocks grouped as the lab's direction says. */
export function LiveBlocks({
  source,
  streaming,
  outputs,
  ticking,
  ...shown
}: Omit<ComponentProps<typeof ThreadBlocks>, 'blocks'> & {
  readonly source: Omit<ThreadSource, 'outputs'>
  readonly streaming: Heard<Streamed>
  readonly outputs: Heard<OutputSoFar>
  readonly ticking: boolean
}) {
  const { dir } = useLab()
  const words = useStreaming(streaming, source.items)
  const printed = usePrinted(outputs, source.items)
  const now = useNow(true, ticking ? SECOND : MINUTE)
  const blocks = useMemo(() => {
    const own = blocksOf({ ...source, outputs: printed }, words, agoNow, now)
    return dir === 'today' ? own : grouped(withCards(own, source.items), dir)
  }, [source, printed, words, now, dir])
  return <ThreadBlocks {...shown} blocks={blocks} />
}
