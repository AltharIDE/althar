import { Children, type ComponentProps, isValidElement } from 'react'

import { WorkedFor as Own, WorkNow } from '@althar/ui/thread'

import { heldIn } from '../group'
import { InWork } from '../Lines'

export * from '@althar/ui/thread'

/** What a step of the trail holds of what happened while the turn ran, where it is one the lab put there. */
const heldOf = (child: unknown) => {
  if (!isValidElement(child)) return null
  const { step, part } = child.props as { step?: unknown; part?: unknown }
  return heldIn(step ?? part)
}

/** The kit's own WorkedFor: its header says what happened while the turn ran, where its longest part stands, and its work holds it. */
export function WorkedFor({ children, most, now, ...rest }: ComponentProps<typeof Own>) {
  const trail = Children.toArray(children)
  const held = trail.flatMap((child) => heldOf(child) ?? [])
  if (held.length === 0)
    return (
      <Own {...rest} {...(most === undefined ? {} : { most })} now={now}>
        {children}
      </Own>
    )
  const said = held.flatMap((one) => one.header ?? []).join(', ')
  const waits = held.at(-1)?.now ?? null
  return (
    <Own
      {...rest}
      {...(said === '' ? {} : { most: said })}
      now={waits === null ? now : waits === '' ? null : <WorkNow icon="offline">{waits}</WorkNow>}
    >
      {trail.map((child) => {
        const one = heldOf(child)
        return one === null ? child : <InWork key={one.id} held={one} />
      })}
    </Own>
  )
}
