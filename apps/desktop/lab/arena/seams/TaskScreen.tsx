import type { ComponentProps } from 'react'

import { TaskScreen as AppTaskScreen } from '../../../src/renderer/features/task/TaskScreen'
import { TwoLeads } from '../c/TwoLeads'
import { TASK_THREAD } from '../data'
import { useLab } from '../state'

/** A task's screen: two leads' while neither is chosen (C); then the app's own, on the one chosen. */
export function TaskScreen(props: ComponentProps<typeof AppTaskScreen>) {
  const { d, m } = useLab()
  return d === 'c' && m < 3 && props.threadId === TASK_THREAD ? <TwoLeads /> : <AppTaskScreen {...props} />
}
