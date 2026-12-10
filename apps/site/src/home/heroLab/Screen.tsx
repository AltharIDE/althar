import type { ModelInfo } from '@althar/ui/primitives'
import { type RefObject, useEffect, useState } from 'react'

import { useStill } from '../../lib/browser'
import { CANVAS_STORY, CanvasAtWork } from '../bodies/kit/CanvasAtWork'
import { roundOf } from '../bodies/kit/loop'
import { useInView } from '../bodies/kit/seen'
import { CODEX, OPUS } from '../bodies/kit/world'
import { CALM_STORY, CalmProject } from './CalmProject'

/*
 * PROTOTYPE (heroLab): what the window shows, live, drawn by the app's own
 * components: a project (the plan, the board, the merge; CalmProject) or a
 * canvas (the sign-in page the lead draws; CanvasAtWork). Each starts at its
 * beginning when it is chosen.
 */

export type View = 'project' | 'canvas'

/** One round of each, in ms: as long as a chapter stays before the next, where the picker turns them by itself. */
export const ROUND: Record<View, number> = { project: roundOf(CALM_STORY), canvas: roundOf(CANVAS_STORY, 150) }

export function Screen({ view, lead }: { view: View; lead?: ModelInfo }) {
  // Another lab reviews: Codex, unless Codex leads, when Claude does.
  return view === 'project' ? (
    <CalmProject key={`project-${lead?.id ?? ''}`} {...(lead ? { lead, reviewer: lead.id === CODEX.id ? OPUS : CODEX } : {})} />
  ) : (
    <CanvasAtWork key="canvas" />
  )
}

/**
 * Chapters that turn by themselves: each stays one round of its view, then the next comes. `box` is what must be in
 * sight for it to turn; with motion reduced, nothing turns. `on` is the chapter shown, `started` when it began (to draw
 * its progress), `pick` chooses one, starting it over.
 */
export function useChapters<T extends string>(box: RefObject<Element | null>, chapters: readonly T[], length: (one: T) => number) {
  const [on, setOn] = useState<T>(chapters[0]!)
  const [turn, setTurn] = useState(0)
  const seen = useInView(box, 0.2)
  const still = useStill()
  const turning = seen && !still && chapters.length > 1
  useEffect(() => {
    if (!turning) return
    const id = window.setTimeout(() => {
      setOn((was) => chapters[(chapters.indexOf(was) + 1) % chapters.length]!)
      setTurn((n) => n + 1)
    }, length(on))
    return () => clearTimeout(id)
  }, [turning, on, turn, chapters, length])
  const pick = (one: T) => {
    setOn(one)
    setTurn((n) => n + 1)
  }
  return { on, turn, turning, pick }
}
