import { readFileSync } from 'node:fs'

import { Effect } from 'effect'

import { agents } from '../../src/registry/registry'
import { signInCheck, signOut } from '../../src/signIn/signIn'
import { type SignInFlowEvent, startSignInFlow } from '../../src/signIn/signInFlow'
import { readAgentUsage } from '../../src/usage/usage'
import { usageReader } from '../../src/usage/usageRead'
import { readOpenCodeCredentials, readOpenCodeGoUsage } from '../../src/usage/usageSources'
import type { Question, SignInQuestion, UsageQuestion } from './bothClients'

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

const asked = JSON.parse(readFileSync(0, 'utf8')) as Question
const answer = 'usage' in asked ? await usage(asked.usage) : await signIn(asked.signIn)
process.stdout.write(JSON.stringify(answer ?? null), () => process.exit(0))
