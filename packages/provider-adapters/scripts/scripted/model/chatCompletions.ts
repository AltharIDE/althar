/*
 * OpenAI's chat completions (`POST …/chat/completions`), as OpenCode, Qwen Code and Copilot CLI speak it to a provider
 * of the person's own: a stream of `chat.completion.chunk`s ending in `[DONE]`, or one `chat.completion` where no
 * stream was asked for; tool calls as `tool_calls` deltas; a refusal as the status and `error` body OpenAI answers.
 */
import type { ServerResponse } from 'node:http'

import { type ModelRequest, type OfferedTool, pause, pieces, type Protocol, type Reply, type Said } from './protocol'

const isRecord = (value: unknown): value is Readonly<Record<string, unknown>> => typeof value === 'object' && value !== null
const textOf = (value: unknown): string => (typeof value === 'string' ? value : '')

/** A message's words: a string, or the text parts of its content. */
const contentOf = (content: unknown): string =>
  typeof content === 'string'
    ? content
    : Array.isArray(content)
      ? content.map((part) => (isRecord(part) && typeof part.text === 'string' ? part.text : '')).join('')
      : ''

const said = (message: unknown): ReadonlyArray<Said> => {
  if (!isRecord(message)) return []
  const role = textOf(message.role)
  if (role === 'tool') return [{ role, id: textOf(message.tool_call_id), text: contentOf(message.content) }]
  if (role === 'assistant') {
    const calls = (Array.isArray(message.tool_calls) ? message.tool_calls : []).flatMap((call) =>
      isRecord(call) && isRecord(call.function)
        ? [{ id: textOf(call.id), name: textOf(call.function.name), arguments: textOf(call.function.arguments) }]
        : [],
    )
    return [{ role, text: contentOf(message.content), ...(calls.length === 0 ? {} : { calls }) }]
  }
  // `developer` is what newer clients call the system's words.
  return [{ role: role === 'user' ? 'user' : 'system', text: contentOf(message.content) }]
}

const offered = (tool: unknown): ReadonlyArray<OfferedTool> =>
  isRecord(tool) && isRecord(tool.function)
    ? [
        {
          name: textOf(tool.function.name),
          description: textOf(tool.function.description),
          parameters: isRecord(tool.function.parameters) ? tool.function.parameters : {},
        },
      ]
    : []

const read = (body: unknown, path: string): ModelRequest => {
  const request = isRecord(body) ? body : {}
  return {
    protocol: 'openai-chat-completions',
    path,
    model: textOf(request.model),
    stream: request.stream === true,
    tools: (Array.isArray(request.tools) ? request.tools : []).flatMap(offered),
    messages: (Array.isArray(request.messages) ? request.messages : []).flatMap(said),
  }
}

const USAGE = { prompt_tokens: 12, completion_tokens: 6, total_tokens: 18 }

const write = async (response: ServerResponse, request: ModelRequest, reply: Reply): Promise<void> => {
  if (reply.kind === 'error') {
    response.writeHead(reply.status, { 'content-type': 'application/json', ...reply.headers })
    response.end(JSON.stringify(reply.body))
    return
  }
  const base = { id: 'chatcmpl-scripted', created: 1, model: request.model }
  const toolCalls =
    reply.kind === 'tools'
      ? reply.calls.map((call, index) => ({
          index,
          id: call.id,
          type: 'function' as const,
          function: { name: call.name, arguments: JSON.stringify(call.arguments) },
        }))
      : []
  if (!request.stream) {
    const message =
      reply.kind === 'tools'
        ? { role: 'assistant', content: null, tool_calls: toolCalls.map(({ index: _index, ...call }) => call) }
        : { role: 'assistant', content: reply.text }
    response.writeHead(200, { 'content-type': 'application/json' })
    response.end(
      JSON.stringify({
        ...base,
        object: 'chat.completion',
        choices: [{ index: 0, message, finish_reason: reply.kind === 'tools' ? 'tool_calls' : 'stop' }],
        usage: USAGE,
      }),
    )
    return
  }
  response.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache', connection: 'keep-alive' })
  const chunk = (delta: unknown, finish: string | null = null) =>
    response.write(
      `data: ${JSON.stringify({ ...base, object: 'chat.completion.chunk', choices: [{ index: 0, delta, finish_reason: finish }] })}\n\n`,
    )
  chunk({ role: 'assistant', content: '' })
  if (reply.kind === 'stall') {
    // A few words at a time for two minutes at most: an agent that never hangs up is held no longer.
    for (let sent = 0; sent < 800; sent += 1) {
      chunk({ content: `${reply.text} ` })
      if (await pause(response, 150)) return
    }
  } else if (reply.kind === 'tools') {
    // As OpenAI streams a call: its id and name first, then its arguments.
    for (const call of toolCalls) {
      chunk({ tool_calls: [{ index: call.index, id: call.id, type: call.type, function: { name: call.function.name, arguments: '' } }] })
      chunk({ tool_calls: [{ index: call.index, function: { arguments: call.function.arguments } }] })
    }
  } else for (const piece of pieces(reply.text)) chunk({ content: piece })
  chunk({}, reply.kind === 'tools' ? 'tool_calls' : 'stop')
  response.write(`data: ${JSON.stringify({ ...base, object: 'chat.completion.chunk', choices: [], usage: USAGE })}\n\n`)
  response.end('data: [DONE]\n\n')
}

export const chatCompletions: Protocol = {
  name: 'openai-chat-completions',
  serves: (method, path) => method === 'POST' && path.endsWith('/chat/completions'),
  read,
  write,
}
