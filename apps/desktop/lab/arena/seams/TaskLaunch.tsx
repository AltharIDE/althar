import type { ComponentProps } from 'react'

import { TaskLaunch as KitTaskLaunch } from '@althar/ui/coordinator'

import { SIDES, makerOf, useLab } from '../state'
import { MODEL } from '../takes'

/** The kit's coordinator parts, as the app's card takes them, with C's plan led by two models: a row each, as the kit draws a step several agents run. */
export * from '@althar/ui/coordinator'

export function TaskLaunch(props: ComponentProps<typeof KitTaskLaunch>) {
  const s = useLab()
  const steps =
    s.d !== 'c'
      ? props.steps
      : props.steps?.map((step) =>
          step.id === 'implement'
            ? { ...step, agents: SIDES.map((side) => MODEL[makerOf(s, side)]) }
            : { ...step, agents: [], optional: false },
        )
  return (
    <KitTaskLaunch {...props} steps={steps} {...(s.d === 'c' ? { text: { ...props.text, open: 'Whichever you don’t choose' } } : {})} />
  )
}
