import { type PermissionRequest, permissionRequest } from '../connection/agentConnection'
import { type CallSaid, heardOf, type Said } from '../servers/callSaid'
import type { ToolNames } from '../servers/mcpCalls'

/** The request Althar decides once an agent has said these of one call, the last of them its request: as a connection makes it, with no agent run. */
export const requestSaid = (names: ToolNames | undefined, messages: ReadonlyArray<Said>): PermissionRequest => {
  let heard: CallSaid = {}
  messages.forEach((message, index) => {
    heard = heardOf(heard, message, names, index === messages.length - 1)
  })
  const { title, kind, rawInput, locations } = heard
  const toolCall = { toolCallId: 'call', title, kind, rawInput, locations } as Parameters<typeof permissionRequest>[0]['toolCall']
  return permissionRequest({ sessionId: 'session', toolCall, options: [] }, names, () => true, heard)
}
