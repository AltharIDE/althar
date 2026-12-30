import { useCallback } from 'react'

import type { AgentTelemetrySetting } from '@althar/contracts'

import { canCall } from '../../../data/client'
import { useServices } from '../../../data/Services'
import { useSetting } from '../setting/useSetting'

/*
 * Whether the agents may send their makers telemetry, as Settings › Agents
 * shows and changes it: off unless the person turns it on. A change shows at
 * once; if the runtime can't keep it, and it is still the latest, the view
 * reads again what the runtime kept, and says so.
 */

export interface AgentTelemetryModel extends AgentTelemetrySetting {
  /** The last change couldn't be kept. */
  readonly failed: boolean
  readonly set: (on: boolean) => void
}

/** Null until the settings are read, on a workspace older than the switch, and in a window on another computer's workspace, which keeps it. */
export const useAgentTelemetry = (): AgentTelemetryModel | null => {
  const { client } = useServices()
  const { settings, failed, change } = useSetting()
  const set = useCallback(
    (on: boolean) =>
      change(
        (was) => (was.agentTelemetry === undefined ? was : { ...was, agentTelemetry: { ...was.agentTelemetry, on } }),
        () => client.setAgentTelemetry({ on }),
      ),
    [change, client],
  )
  const telemetry = settings?.agentTelemetry
  // Sending is the person's own consent, so only their workspace's own window gives it.
  return telemetry === undefined || !canCall(client, 'SetAgentTelemetry') ? null : { ...telemetry, failed, set }
}
