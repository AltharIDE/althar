import type { ComponentType } from 'react'

import type { HomeProps } from '@althar/ui/screens'

import { usePick } from '../state'
import { Ask } from './a/Ask'
import { Scratch } from './b/Scratch'
import { Day } from './d/Day'
import { Start } from './e/Start'
import { ThisMac } from './f/ThisMac'
import { Greeting } from './g/Greeting'
import { OneByOne } from './h/OneByOne'
import { BlankPage } from './i/BlankPage'
import { Spread } from './j/Spread'
import { Tree } from './k/Tree'
import { Ruler } from './l/Ruler'
import { AskMac } from './m/AskMac'
import { Bento } from './n/Bento'

/** The home as the direction picked draws it, given everything the real home worked out (HomeView). */
export function LabHome({ Real, onTask, ...props }: HomeProps & { Real: ComponentType<HomeProps>; onTask: (threadId: string) => void }) {
  const pick = usePick()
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
    case 'g':
      return <Greeting props={props} onTask={onTask} />
    case 'h':
      return <OneByOne props={props} onTask={onTask} />
    case 'i':
      return <BlankPage props={props} />
    case 'j':
      return <Spread props={props} onTask={onTask} />
    case 'k':
      return <Tree props={props} onTask={onTask} />
    case 'l':
      return <Ruler props={props} onTask={onTask} />
    case 'm':
      return <AskMac props={props} />
    case 'n':
      return <Bento props={props} onTask={onTask} />
    default:
      return <Real {...props} />
  }
}
