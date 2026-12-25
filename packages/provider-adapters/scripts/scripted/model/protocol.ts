/*
 * What the stand-in model speaks. A protocol is one vendor's wire format: it reads a request into the form a script
 * decides by, the same whatever the wire, and writes a script's reply back the way that vendor's API would. OpenAI's
 * chat completions is the first (`chatCompletions.ts`); Anthropic's Messages and OpenAI's Responses, for Claude Code
 * and Codex, are each one more of these and nothing else changes.
 */
import type { ServerResponse } from 'node:http'

/** A tool the agent offers its model, as its request says it: never a name or an argument a script made up. */
export interface OfferedTool {
  readonly name: string
  readonly description: string
  /** Its input, as JSON Schema. */
  readonly parameters: Readonly<Record<string, unknown>>
}

/** One thing said in the conversation the request carries. */
export type Said =
  | {
      readonly role: 'system' | 'user' | 'assistant'
      readonly text: string
      /** The tools an assistant's turn called. */
      readonly calls?: ReadonlyArray<{ readonly id: string; readonly name: string; readonly arguments: string }>
    }
  | { readonly role: 'tool'; readonly id: string; readonly text: string }

/** A request to the model, read out of its wire format. */
export interface ModelRequest {
  readonly protocol: string
  readonly path: string
  /** The model the agent asked for, as it named it. */
  readonly model: string
  readonly stream: boolean
  readonly tools: ReadonlyArray<OfferedTool>
  readonly messages: ReadonlyArray<Said>
}

export interface ToolCall {
  readonly id: string
  readonly name: string
  readonly arguments: Readonly<Record<string, unknown>>
}

/** What the model answers. */
export type Reply =
  /** Words, and the turn is over. */
  | { readonly kind: 'text'; readonly text: string }
  /** Calls to tools the agent offered. */
  | { readonly kind: 'tools'; readonly calls: ReadonlyArray<ToolCall> }
  /** Words that never end, a few at a time, until the agent hangs up: a turn to interrupt. */
  | { readonly kind: 'stall'; readonly text: string }
  /** A refusal, as the vendor's API says one: its status, its headers and its body. */
  | { readonly kind: 'error'; readonly status: number; readonly headers?: Readonly<Record<string, string>>; readonly body: unknown }

export interface Protocol {
  readonly name: string
  /** Whether a request to this path is this protocol's. */
  readonly serves: (method: string, path: string) => boolean
  readonly read: (body: unknown, path: string) => ModelRequest
  /** Writes a reply, streamed where the request asked for a stream. Resolves once it is all written, or the agent hung up. */
  readonly write: (response: ServerResponse, request: ModelRequest, reply: Reply) => Promise<void>
}

/** Waits, or until the response is closed: true where it closed. */
export const pause = (response: ServerResponse, ms: number): Promise<boolean> =>
  new Promise((resolve) => {
    if (response.destroyed || response.writableEnded) return resolve(true)
    const timer = setTimeout(() => {
      response.off('close', closed)
      resolve(false)
    }, ms)
    const closed = () => {
      clearTimeout(timer)
      resolve(true)
    }
    response.once('close', closed)
  })

/** A text in the few pieces a model would stream it in, none of them split inside a word. */
export const pieces = (text: string): ReadonlyArray<string> => text.match(/\s*\S+\s*/g) ?? [text]
