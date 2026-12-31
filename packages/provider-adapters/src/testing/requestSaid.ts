import { type PermissionRequest, permissionRequest } from '../connection/agentConnection'
import { type CallSaid, heardOf, type Said } from '../servers/callSaid'
import type { ToolNames } from '../servers/mcpCalls'

/**
 * The request Althar decides once an agent has said these of one call, the last of them its request, and those at `asked` requests
 * before it: as a connection makes it, with no agent run. `offered`, whether Althar offered the session a tool, any unless said.
 */
export const requestSaid = (
  names: ToolNames | undefined,
  messages: ReadonlyArray<Said>,
  asked: ReadonlyArray<number> = [],
  offered: (tool: string) => boolean = () => true,
): PermissionRequest => {
  let heard: CallSaid = {}
  messages.forEach((message, index) => {
    heard = heardOf(heard, message, names, index === messages.length - 1 || asked.includes(index))
  })
  const { title, kind, rawInput, locations } = heard
  const toolCall = { toolCallId: 'call', title, kind, rawInput, locations } as Parameters<typeof permissionRequest>[0]['toolCall']
  return permissionRequest({ sessionId: 'session', toolCall, options: [] }, names, offered, heard)
}
