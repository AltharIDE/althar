import { readFileSync } from 'node:fs'

import { Effect } from 'effect'

import { nativeAgent } from '../../src/native/agent'
import { copilotProvider, type CopilotSend } from '../../src/native/copilot'
import type { NativeProcessHooks } from '../../src/native/tools'
import { agents } from '../../src/registry/registry'
import { signInCheck, signOut } from '../../src/signIn/signIn'
import { type SignInFlowEvent, startSignInFlow } from '../../src/signIn/signInFlow'
import { readAgentUsage } from '../../src/usage/usage'
import { usageReader } from '../../src/usage/usageRead'
import { readOpenCodeCredentials, readOpenCodeGoUsage } from '../../src/usage/usageSources'
import type { NativeQuestion, Question, SignInQuestion, UsageQuestion } from './bothClients'
import { heardOf } from './heardCases'

/*
 * The TypeScript's end of a question both clients are asked (`bothClients.ts`): a program of its own, on the Node the app
 * runs on and started as the app starts it, so it goes by the proxy and trusts the certificates it is given. The Rust's is
 * `apps/runtime/crates/agents/examples/heard`.
 */

const usage = async (asked: UsageQuestion): Promise<unknown> => {
  if (asked.what === 'channel')
    return readAgentUsage(agents[asked.agent], { home: asked.home ?? {}, timeout: asked.within, now: () => new Date() })
  if (asked.what === 'credentials') return readOpenCodeCredentials(agents[asked.agent], { home: asked.home ?? {} })
  if (asked.what === 'limits') return readOpenCodeGoUsage(agents.opencode, { home: asked.home ?? {}, now: () => new Date() })
  const reads: Array<unknown> = []
  const { source, times, ...account } = asked
  for (let at = 0; at < times; at++) reads.push(await usageReader.read(source, { ...account, named: true }, () => new Date()))
  return reads
}

const signIn = async (asked: SignInQuestion): Promise<unknown> => {
  const agent = agents[asked.agent]
  const home = asked.home ?? {}
  if (asked.what !== 'flow') {
    const answer: Effect.Effect<unknown> = (asked.what === 'check' ? signInCheck : signOut)(agent, undefined, home)
    return Effect.runPromise(answer)
  }
  const said: Array<SignInFlowEvent> = []
  const opened: Array<string> = []
  const does = [...(asked.does ?? [])]
  const over = await new Promise<string>((resolve) => {
    const act = () => {
      if (does[0]?.after !== said.length) return
      const { paste, cancel } = does.shift() ?? {}
      if (paste !== undefined) handle?.paste(paste)
      if (cancel === true) handle?.cancel()
      if (cancel === true) setTimeout(() => resolve('stopped'), asked.listens ?? 0)
    }
    const say = (event: SignInFlowEvent) => {
      said.push(event)
      if (event.kind === 'done' || event.kind === 'failed') return resolve('over')
      act()
    }
    const handle = startSignInFlow(agent, say, {
      way: asked.way,
      home,
      timeout: asked.within,
      openUrl: (url) => void opened.push(url),
    })
    if (handle === null) return resolve('none')
    act()
  })
  return { over, said, opened }
}

/** What Copilot is sent, as the runtime sends it (`packages/runtime/src/agents/accounts/copilot.ts`). */
const send: CopilotSend = (path, input) =>
  fetch(`https://api.githubcopilot.com${path}`, {
    method: input.body === undefined ? 'GET' : 'POST',
    signal: input.signal,
    headers: {
      accept: 'application/json',
      'user-agent': 'Althar/1.2.3',
      authorization: 'Bearer made-up-for-a-test',
      'content-type': 'application/json',
      'X-GitHub-Api-Version': '2026-08-01',
      'Openai-Intent': 'conversation-edits',
      'X-Interaction-Type': input.compaction ? 'conversation-compaction' : 'conversation-agent',
      'x-initiator': input.initiator ?? 'agent',
      ...(input.sessionId ? { 'X-Interaction-Id': input.sessionId } : {}),
      ...(input.vision ? { 'Copilot-Vision-Request': 'true' } : {}),
      ...(path === '/v1/messages' ? { 'anthropic-version': '2023-06-01' } : {}),
    },
    ...(input.body === undefined ? {} : { body: JSON.stringify(input.body) }),
  }).catch(() => {
    throw new Error('GitHub Copilot could not be reached. Check your connection and try again.')
  })

const native = async (asked: NativeQuestion): Promise<unknown> => {
  const recorded: Array<unknown> = []
  let next = 0
  const processes: NativeProcessHooks = {
    starting: async (command) => {
      recorded.push(['starting', command])
      return `child-${(next += 1)}`
    },
    started: async (id, { pid }) => void recorded.push(['started', id, pid > 0]),
    stopped: async (id, report) => void recorded.push(['stopped', id, report?.survivors ?? null]),
  }
  const agent = nativeAgent(copilotProvider(send), { ...asked.options, processes })
  const heard = await Effect.runPromise(heardOf({ ...asked.case, agent: {} }, undefined, agent))
  return { heard, recorded }
}

const answered = (asked: Question) =>
  'usage' in asked ? usage(asked.usage) : 'signIn' in asked ? signIn(asked.signIn) : native(asked.native)

const asked = JSON.parse(readFileSync(0, 'utf8')) as Question
const answer = await answered(asked)
process.stdout.write(JSON.stringify(answer ?? null), () => process.exit(0))
