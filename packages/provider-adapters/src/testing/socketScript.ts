import { createServer, connect, type Socket } from 'node:net'
import { join } from 'node:path'
import { createInterface } from 'node:readline'

import type { FakeAgentOptions } from './fakeAgent'
import { type Act, type Playing, playing, type Role, type Script, type ToolInput, type Turn } from './script'

/*
 * A script played by fake agents in processes of their own (fakeAgentMain.ts), whichever runtime started them: the test
 * serves it on a local socket, which `ALTHAR_FAKE_SCRIPT` names, and each agent asks it for its next turn and tells it
 * what it was given and answered. A call whose input the test makes of the prompt is asked for as the act comes, so
 * `script({ … })` reads the same as with the fake in the test's own process.
 *
 * A message is a line of JSON: the agent's `{ id, do, … }`, answered by the test's `{ id, value }`.
 */

/** The variable that names the socket a fake agent's process takes its script from. */
export const FAKE_SCRIPT = 'ALTHAR_FAKE_SCRIPT'

/** Where a script is served from a folder of the test's own: a socket in it, or on Windows, whose sockets are pipes, one named after it. */
export const scriptSocket = (folder: string) =>
  process.platform === 'win32' ? `\\\\.\\pipe\\${folder.replaceAll(/[\\/:]/g, '-')}` : join(folder, 's')

/** What the agents of a script received beside their turns, in the order it came. */
export interface Received {
  /** Every prompt, scripted or not, as the agent read it. */
  readonly prompts: Array<string>
  /** What each session was asked to start with: its added directories and `_meta` among it. */
  readonly sessions: Array<unknown>
  /** Each role's tools, as its first session was offered them. */
  readonly tools: Partial<Record<Role, ReadonlyArray<unknown>>>
}

type Asked =
  | { readonly do: 'take'; readonly role: Role; readonly prompt: string }
  | { readonly do: 'input'; readonly turn: number; readonly act: number; readonly given: string }
  | { readonly do: 'given' | 'answered' | 'wrong' | 'prompt' | 'session'; readonly one: unknown }
  | { readonly do: 'waits'; readonly waiting: boolean }
  | { readonly do: 'starts' }
  | { readonly do: 'tools'; readonly role: Role; readonly tools: ReadonlyArray<unknown> }

/** A turn on its way to the agent: its acts, those whose input the test makes marked `made`. */
interface Sent {
  readonly turn: number
  readonly acts: ReadonlyArray<Act & { readonly made?: true }>
}

const lines = (socket: Socket, each: (line: string) => void) => {
  const gone = () => void socket.destroy()
  socket.on('error', gone)
  // The reader says its input's error again as its own: an agent killed with an answer unread resets the socket.
  createInterface({ input: socket }).on('line', each).on('error', gone)
}

/**
 * Serves `script` to fake agents on the socket at `path`, until closed: what they received beside their turns, how many of
 * them now wait for words in one, and a hold on their sessions as they start.
 */
export const serveScript = async (script: Script, path: string) => {
  const here = playing(script)
  const taken: Array<Turn> = []
  const received: Received = { prompts: [], sessions: [], tools: {} }
  const waiting = new Set<Socket>()
  /** The sessions held as they start, while they are: each goes on once it is let. */
  let starting: Array<() => void> | undefined
  const answer = async (asked: Asked, from: Socket): Promise<unknown> => {
    switch (asked.do) {
      case 'take': {
        const turn = await here.take(asked.role, asked.prompt)
        if (turn === undefined) return null
        const acts = turn.map((act) =>
          'call' in act && typeof act.input === 'function' ? { ...act, input: {}, made: true as const } : act,
        )
        return { turn: taken.push(turn) - 1, acts } satisfies Sent
      }
      case 'input': {
        const act = taken[asked.turn]?.[asked.act]
        if (act === undefined || !('call' in act) || typeof act.input !== 'function') throw new Error('No input to make for that act')
        return act.input(asked.given)
      }
      case 'given':
        return void script.given.push(asked.one as Script['given'][number])
      case 'answered':
        return void script.answered.push(asked.one as Script['answered'][number])
      case 'wrong':
        return void script.wrong.push(asked.one as string)
      case 'prompt':
        return void received.prompts.push(asked.one as string)
      case 'session':
        return void received.sessions.push(asked.one)
      case 'waits':
        return void (asked.waiting ? waiting.add(from) : waiting.delete(from))
      case 'starts': {
        const held = starting
        return held === undefined ? undefined : new Promise<void>((resolve) => void held.push(resolve))
      }
      case 'tools':
        return void (received.tools[asked.role] ??= asked.tools)
    }
  }
  const agents = new Set<Socket>()
  const server = createServer((socket) => {
    agents.add(socket)
    socket.once('close', () => {
      agents.delete(socket)
      waiting.delete(socket)
    })
    lines(socket, (line) => {
      const { id, ...asked } = JSON.parse(line) as Asked & { readonly id: number }
      void answer(asked as Asked, socket).then(
        (value) => socket.write(`${JSON.stringify({ id, value: value ?? null })}\n`),
        (error: unknown) => {
          script.wrong.push(`The test couldn't answer the agent's ${asked.do}: ${String(error)}`)
          socket.destroy()
        },
      )
    })
  })
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject)
    server.listen(path, resolve)
  })
  return {
    received,
    waiting: () => waiting.size,
    /** From now on a session that starts waits, until they are let go. */
    holdStarts: () => void (starting ??= []),
    /** How many have come to start since, and wait. */
    starting: () => starting?.length ?? 0,
    letStart: () => {
      const held = starting ?? []
      starting = undefined
      for (const start of held) start()
    },
    close: () =>
      new Promise<void>((resolve) => {
        server.close(() => resolve())
        for (const agent of agents) agent.destroy()
      }),
  }
}

/** The script another process serves at `path`, as the options of a fake agent that plays it. */
export const scriptAt = async (
  path: string,
): Promise<Pick<FakeAgentOptions, 'promptAsked' | 'beforeNewSession' | 'sessionAsked' | 'offered'> & { readonly script: Playing }> => {
  const socket = connect(path)
  await new Promise<void>((resolve, reject) => {
    socket.once('connect', resolve)
    socket.once('error', reject)
  })
  let asks = 0
  const waiting = new Map<number, { readonly resolve: (value: unknown) => void; readonly reject: (error: Error) => void }>()
  lines(socket, (line) => {
    const { id, value } = JSON.parse(line) as { readonly id: number; readonly value: unknown }
    waiting.get(id)?.resolve(value)
    waiting.delete(id)
  })
  socket.once('close', () => {
    for (const { reject } of waiting.values()) reject(new Error('The test stopped serving the script'))
    waiting.clear()
  })
  const ask = (asked: Asked) =>
    new Promise<unknown>((resolve, reject) => {
      const id = ++asks
      waiting.set(id, { resolve, reject })
      socket.write(`${JSON.stringify({ id, ...asked })}\n`)
    })
  const telling = new Set<Promise<unknown>>()
  const tell = (asked: Asked) => {
    const told = ask(asked).catch(() => undefined)
    telling.add(told)
    void told.then(() => telling.delete(told))
    return told
  }
  const script: Playing = {
    take: async (role, prompt) => {
      const sent = (await ask({ do: 'take', role, prompt })) as Sent | null
      return sent?.acts.map((act, at): Act => {
        if (act.made !== true) return act
        const input = async (given: string) => (await ask({ do: 'input', turn: sent.turn, act: at, given })) as ToolInput
        return { ...(act as Extract<Act, { readonly call: string }>), input }
      })
    },
    given: { push: (one) => void tell({ do: 'given', one }) },
    answered: { push: (one) => void tell({ do: 'answered', one }) },
    wrong: { push: (one) => void tell({ do: 'wrong', one }) },
    waits: async (waiting) => void (await tell({ do: 'waits', waiting })),
    kept: async () => void (await Promise.all(telling)),
  }
  return {
    script,
    beforeNewSession: async () => void (await tell({ do: 'starts' })),
    promptAsked: async (one) => void (await tell({ do: 'prompt', one })),
    sessionAsked: (one) => void tell({ do: 'session', one }),
    offered: (role, tools) => void tell({ do: 'tools', role, tools }),
  }
}
