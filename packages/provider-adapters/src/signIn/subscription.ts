import { createHash } from 'node:crypto'

/*
 * Which subscription a sign-in is on, where the agent itself says who is signed in and on what plan, so two accounts, or the
 * same one signed in again, can be told to share one plan's usage. It is a fingerprint: what it is made of never leaves here.
 * Where an agent says too little to tell one subscription from another, there is none, and each sign-in counts on its own.
 */

const fingerprint = (maker: string, parts: ReadonlyArray<string>) =>
  `${maker}:${createHash('sha256').update(JSON.stringify(parts)).digest('hex').slice(0, 32)}`

const text = (value: unknown) => (typeof value === 'string' && value !== '' ? value : undefined)

/** Claude Code's, from `claude auth status`: the person, the organization that pays and its plan; none for a key, or a status that leaves one out. */
export const claudeSubscription = (output: string): string | undefined => {
  try {
    const status: unknown = JSON.parse(output)
    if (typeof status !== 'object' || status === null) return undefined
    const said = status as Record<string, unknown>
    const [email, organization, plan] = [text(said.email), text(said.orgId), text(said.subscriptionType)]
    if (said.authMethod !== 'claude.ai' || email === undefined || organization === undefined || plan === undefined) return undefined
    return fingerprint('anthropic', [email.toLowerCase(), organization, plan, text(said.planTier) ?? ''])
  } catch {
    return undefined
  }
}

/** The plans of ChatGPT's one person has one of: a workspace's says nothing of which workspace, and one person may be in several. */
const PERSONAL = ['free', 'go', 'plus', 'pro']

/** Codex's, from the account it signed in to: the person and their own plan. */
export const chatGptSubscription = (account: { readonly email?: unknown; readonly planType?: unknown } | null): string | undefined => {
  const [email, plan] = [text(account?.email), text(account?.planType)?.toLowerCase()]
  return email === undefined || plan === undefined || !PERSONAL.includes(plan)
    ? undefined
    : fingerprint('openai', [email.toLowerCase(), plan])
}
