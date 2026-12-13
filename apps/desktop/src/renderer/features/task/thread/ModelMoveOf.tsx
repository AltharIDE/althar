import { useState } from 'react'

import { Problem } from '@althar/ui/primitives'
import { ModelMove } from '@althar/ui/thread'
import { words } from '@althar/words'

import { messageOf } from '../../../data/client'
import { useServices } from '../../../data/Services'
import type { NameModel } from '../../../shared/models/modelNames'
import type { ModelMoveContent } from '../../../shared/thread/thread'
import s from './FastLaneOf.module.css'

/*
 * Auto's line on moving a task's lead to a lighter model (README section 7):
 * Keep turns it back for this task, and Undo puts the move again. What couldn't
 * be done is said under it, in a line.
 */

export function ModelMoveOf({ move, itemId, named }: { move: ModelMoveContent; itemId: string; named: NameModel }) {
  const { client } = useServices()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [choice, setChoice] = useState<boolean | null>(null)
  // A read confirming the choice hands control back to the stored value.
  if (choice !== null && choice === move.kept) setChoice(null)
  const act = (kept: boolean, work: () => Promise<void>) => {
    setChoice(kept)
    setError(null)
    setBusy(true)
    work().then(
      () => setBusy(false),
      (failure: unknown) => {
        setChoice(null)
        setBusy(false)
        setError(messageOf(failure))
      },
    )
  }
  return (
    <>
      <ModelMove
        from={named(move.from.agentId, move.from.model).name}
        to={named(move.to.agentId, move.to.model).name}
        plan={move.why.plan}
        percent={move.why.percent}
        window={move.why.window}
        resetsAt={move.why.resetsAt}
        kept={choice ?? move.kept}
        busy={busy}
        onKeep={() => act(true, () => client.keepTheModel({ itemId }))}
        onUndo={() => act(false, () => client.undoTheModelMove({ itemId }))}
      />
      {error !== null && <Problem className={s.failure}>{words.app.task.modelMove.failed(error)}</Problem>}
    </>
  )
}
