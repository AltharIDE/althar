import { useQueryClient } from '@tanstack/react-query'
import { useCallback } from 'react'

import type { CanvasDetail, CanvasSummary } from '@althar/contracts'

import { keys } from '../../data/reads'
import { useServices } from '../../data/services'

/*
 * Which artifacts are new to the person: one whose latest version came after
 * the version they last opened (the runtime's `seen`). Opening one sees it,
 * in its room or beside a conversation, at once in every place the window
 * shows it, and the runtime catches up behind; a refusal reads it again.
 */

/** Its latest version is new to the person; never where the runtime doesn't say what they've seen. */
export const isNew = (summary: CanvasSummary): boolean =>
  summary.seen !== undefined && !summary.archived && summary.latest.number > (summary.seen ?? 0)

/** Sees a canvas up to a version, at once, unless that is seen already. */
export function useSeeCanvas() {
  const { client } = useServices()
  const cache = useQueryClient()
  return useCallback(
    (summary: CanvasSummary, version: number) => {
      if (summary.seen === undefined || (summary.seen ?? 0) >= version) return
      const list = keys.canvases(summary.projectId)
      const one = keys.canvas(summary.id)
      // A read under way would bring back what was seen before: it is dropped, and read again once the runtime has it.
      void cache.cancelQueries({ queryKey: list })
      void cache.cancelQueries({ queryKey: one })
      const seen = (canvas: CanvasSummary): CanvasSummary =>
        canvas.id === summary.id ? { ...canvas, seen: Math.max(canvas.seen ?? 0, version) } : canvas
      cache.setQueryData<ReadonlyArray<CanvasSummary>>(list, (all) => all?.map(seen))
      cache.setQueryData<CanvasDetail>(one, (detail) => (detail === undefined ? detail : { ...detail, summary: seen(detail.summary) }))
      void client.seeCanvas({ canvasId: summary.id, version }).catch(() => {
        void cache.invalidateQueries({ queryKey: list })
        void cache.invalidateQueries({ queryKey: one })
      })
    },
    [client, cache],
  )
}
