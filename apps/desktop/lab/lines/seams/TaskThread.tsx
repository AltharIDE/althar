import { type ComponentProps, useMemo } from 'react'

import { TaskThread as Own } from '../../../src/renderer/features/task/thread/TaskThread'
import { grouped } from '../group'
import { useLab } from '../state'

export { workStepText } from '../../../src/renderer/features/task/thread/TaskThread'

/** The app's own task thread, its rounds and lines grouped as the lab's direction says. */
export function TaskThread({ rounds, ...shown }: ComponentProps<typeof Own>) {
  const { dir } = useLab()
  const drawn = useMemo(() => grouped(rounds, dir), [rounds, dir])
  return <Own {...shown} rounds={drawn} />
}
