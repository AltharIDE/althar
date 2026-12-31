import { describe, expect, it } from 'vitest'

import { chatGptSubscription, claudeSubscription } from '../../src/signIn/subscription'

/*
 * Two sign-ins are on one subscription only where their agent says enough to tell: the fingerprint is the same for the same
 * person, organization and plan, another for any other, none where something is missing, and never shows what it is made of.
 */

const claude = (more: Readonly<Record<string, unknown>> = {}) =>
  claudeSubscription(
    JSON.stringify({ loggedIn: true, authMethod: 'claude.ai', email: 'one@example.com', orgId: 'org-1', subscriptionType: 'max', ...more }),
  )

describe('which subscription a sign-in is on', () => {
  it('is the same for the same person, organization and plan, and another for any other', () => {
    expect(claude()).toBe(claude({ email: 'One@Example.com' }))
    const others = [
      claude({ email: 'two@example.com' }),
      claude({ orgId: 'org-2' }),
      claude({ subscriptionType: 'pro' }),
      claude({ planTier: '20x' }),
    ]
    expect(new Set([claude(), ...others]).size).toBe(5)
    expect(claude()).toMatch(/^anthropic:[0-9a-f]{32}$/)
  })

  it('isn’t known for a key, or a status that leaves something out or can’t be read', () => {
    for (const more of [{ authMethod: 'api_key' }, { email: null }, { orgId: '' }, { subscriptionType: undefined }])
      expect(claude(more)).toBeUndefined()
    for (const output of ['', 'not json', 'null', '"text"']) expect(claudeSubscription(output)).toBeUndefined()
  })

  it('is known of a ChatGPT plan of one’s own, never of a workspace’s, which doesn’t say which', () => {
    const plus = chatGptSubscription({ email: 'one@example.com', planType: 'plus' })
    expect(plus).toBe(chatGptSubscription({ email: 'ONE@example.com', planType: 'Plus' }))
    expect(plus).not.toBe(chatGptSubscription({ email: 'one@example.com', planType: 'pro' }))
    for (const account of [null, {}, { email: 'one@example.com' }, { email: 'one@example.com', planType: 'business' }])
      expect(chatGptSubscription(account)).toBeUndefined()
  })
})
