import { useQuery } from '@tanstack/react-query'

import type { CommandOutput as Kept } from '@althar/contracts'
import { Terminal } from '@althar/ui/thread'
import { words } from '@althar/words'

import { messageOf } from '../../data/client'
import { reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { linesOf, type Ran } from '../items/handed'

/*
 * A command's output in its tool call, as the kit's Terminal: while it runs,
 * what it has printed so far (useOutputs), the line being written ending in the cursor;
 * once it ends, what was kept, read when the person opens the call, never
 * before. Its last lines show, those before them a click away, and lines
 * Althar didn't keep are counted.
 */

export const text = words.app.conversation.commandOutput

export interface CommandOutputProps {
  readonly threadId: string
  readonly itemId: string
  readonly ran: Ran
  /** How it ended, where it says. */
  readonly exit: number | null
  /** The command, where the tool call's row names it by a label instead. */
  readonly command?: string
  /** The command that ran, to lay its output out by (a count wc pads), whether or not it's shown. */
  readonly printedBy?: string
}

export function CommandOutput({ threadId, itemId, ran, exit, command, printedBy }: CommandOutputProps) {
  const shown = { ...(command === undefined ? {} : { command }), ...(printedBy === undefined ? {} : { printedBy }) }
  const ended = exit === null ? {} : { exit }
  if (ran.kind === 'running') return <Running shown={shown} text={ran.text} dropped={ran.dropped} />
  // What the tool said of a failure or a stop, after what it printed.
  const failed = ran.output.error === null ? {} : { failure: ran.output.error }
  if (!ran.output.kept)
    return <Terminal {...shown} {...ended} {...failed} lines={[]} {...(ran.output.lines > 0 ? { error: text.notKept } : {})} />
  return <KeptOutput threadId={threadId} itemId={itemId} output={ran.output} shown={shown} ended={{ ...ended, ...failed }} />
}

/** What a running command has printed so far: the line still being written ends in the cursor. */
function Running({
  shown,
  text,
  dropped,
}: {
  shown: { readonly command?: string; readonly printedBy?: string }
  text: string
  dropped: number
}) {
  const lines = text.split('\n')
  // What follows the last newline is the line still being written.
  const live = lines.pop() ?? ''
  const { lines: last, earlier } = linesOf(lines.join('\n'))
  return <Terminal {...shown} lines={[...last]} earlier={[...earlier]} omitted={dropped} live={live} />
}

function KeptOutput({
  threadId,
  itemId,
  output,
  shown,
  ended,
}: {
  threadId: string
  itemId: string
  output: Kept
  shown: { readonly command?: string; readonly printedBy?: string }
  ended: { readonly exit?: number; readonly failure?: string }
}) {
  const { client } = useServices()
  const read = useQuery(reads(client).output(threadId, itemId))
  if (read.isPending) return <Terminal {...shown} lines={[]} loading />
  if (read.isError) return <Terminal {...shown} {...ended} lines={[]} error={messageOf(read.error)} />
  const { lines, earlier } = linesOf(read.data.text)
  return <Terminal {...shown} {...ended} lines={[...lines]} earlier={[...earlier]} omitted={read.data.dropped || output.dropped} />
}
