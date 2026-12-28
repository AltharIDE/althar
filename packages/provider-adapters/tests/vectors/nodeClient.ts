import { readFileSync } from 'node:fs'

import { agents } from '../../src/registry/registry'
import { readAgentUsage } from '../../src/usage/usage'
import { usageReader } from '../../src/usage/usageRead'
import { readOpenCodeCredentials, readOpenCodeGoUsage } from '../../src/usage/usageSources'
import type { Question, UsageQuestion } from './bothClients'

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

const asked = JSON.parse(readFileSync(0, 'utf8')) as Question
process.stdout.write(JSON.stringify((await usage(asked.usage)) ?? null), () => process.exit(0))
