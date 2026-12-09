import type { ComponentType } from 'react'

import type { HomeProps } from '@althar/ui/screens'

import { usePick } from '../state'
import { Ask } from './a/Ask'
import { Scratch } from './b/Scratch'
import { Day } from './d/Day'
import { Start } from './e/Start'
import { ThisMac } from './f/ThisMac'

/** The home as the direction picked draws it, given everything the real home worked out (HomeView). */
export function LabHome({ Real, onTask, ...props }: HomeProps & { Real: ComponentType<HomeProps>; onTask: (threadId: string) => void }) {
  const pick = usePick()
  void onTask
  switch (pick) {
    case 'a':
      return <Ask props={props} />
    case 'b':
      return <Scratch props={props} Real={Real} />
    case 'd':
      return <Day props={props} />
    case 'e':
      return <Start props={props} />
    case 'f':
      return <ThisMac props={props} />
    default:
      return <Real {...props} />
  }
}
