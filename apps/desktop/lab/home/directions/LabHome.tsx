import type { ComponentType } from 'react'

import type { HomeProps } from '@althar/ui/screens'

import { usePick } from '../state'
import { Ask } from './a/Ask'
import { Noticed } from './b/Noticed'
import { SayIt } from './c/SayIt'
import { Answers } from './d/Answers'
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
    case 'b':
      return <Noticed props={props} />
    case 'c':
      return <SayIt props={props} />
    case 'd':
      return <Answers props={props} />
    case 'e':
      return <Centred props={props} />
    case 'f':
      return <Centred props={props} above="greeting" />
    case 'g':
      return <Centred props={props} above="mark" />
    case 'h':
      return <Centred props={props} above="printed" />
    case 'i':
      return <Centred props={props} above="hello" />
    case 'j':
      return <Centred props={props} above="examples" />
    case 'k':
      return <Centred props={props} above="pulse" />
    case 'l':
      return <Centred props={props} above="where" />
    case 'm':
      return <Centred props={props} above="starters" />
    case 'o':
      return <Centred props={props} above="sentence" />
    case 'p':
      return <Centred props={props} above="words" />
    case 'r':
      return <Centred props={props} above="ripple" />
    case 's':
      return <Centred props={props} above="horizon" />
    case 'u':
      return <Centred props={props} above="drafted" />
    case 'v':
      return <Centred props={props} above="prism" />
    case 'w':
      return <Centred props={props} above="contours" />
    case 'x':
      return <Centred props={props} above="pressed" />
    case 'y':
      return <Centred props={props} above="window" />
    case 'z':
      return <Centred props={props} above="facets" />
    default:
      return <Real {...props} />
  }
}
