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
    default:
      return <Real {...props} />
  }
}
