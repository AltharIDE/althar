import type { ComponentType } from 'react'

import type { HomeProps } from '@althar/ui/screens'

import { usePick } from '../state'
import { Ask } from './a/Ask'
import { Foot } from './b/Foot'
import { Recent } from './c/Recent'
import { Sheet } from './d/Sheet'

/** The home as the direction picked draws it, given everything the real home worked out (HomeView). */
export function LabHome({
  Real,
  onTask: _task,
  ...props
}: HomeProps & { Real: ComponentType<HomeProps>; onTask: (threadId: string) => void }) {
  const pick = usePick()
  switch (pick) {
    case 'a':
      return <Ask props={props} />
    case 'b':
      return <Foot props={props} />
    case 'c':
      return <Recent props={props} />
    case 'd':
      return <Sheet props={props} />
    default:
      return <Real {...props} />
  }
}
