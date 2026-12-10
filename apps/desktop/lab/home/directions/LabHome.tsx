import type { ComponentType } from 'react'

import type { HomeProps } from '@althar/ui/screens'

import { usePick } from '../state'
import { Ask } from './a/Ask'
import { Centred } from './e/Centred'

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
    case 'e':
      return <Centred props={props} />
    case 'f':
      return <Centred props={props} above="greeting" />
    case 'm':
      return <Centred props={props} above="ideas" />
    case 'u':
      return <Centred props={props} above="drafted" />
    case 'g':
      return <Centred props={props} above="sheet" />
    case 'h':
      return <Centred props={props} above="pencil" />
    case 'i':
      return <Centred props={props} above="blueprint" />
    case 'y':
      return <Centred props={props} above="window" />
    case 'j':
      return <Centred props={props} above="paper" />
    case 'k':
      return <Centred props={props} above="screen" />
    case 'l':
      return <Centred props={props} above="glow" />
    default:
      return <Real {...props} />
  }
}
