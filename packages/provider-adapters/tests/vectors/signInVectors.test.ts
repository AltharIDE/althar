import { vectors } from '@althar/testing/vectors'
import { describe, it } from 'vitest'

import { claudeWho, signInFailureOf, signInSaid } from '../../src/signIn/signInFlow'

/*
 * What a failed sign-in is told as, and who Claude Code says it signed in as, for the Rust to read the same
 * (apps/runtime/crates/agents/tests/agents/vectors/sign_in.rs).
 */

const FILE = new URL('../../../../apps/runtime/crates/agents/tests/vectors/signIn.json', import.meta.url)

/** What agents, their providers and the systems beneath them say, one for each word a failure is known by, and beside it. */
const RAW = [
  'Internal error: SUBSCRIPTION_REQUIRED',
  'subscription_required',
  'account Ineligible for it',
  'onboarding failed: access_denied',
  'OAuth error: access_denied',
  'the user denied access',
  'Login was cancelled',
  'canceled',
  'Not approved by an admin: connection refused',
  'listen EADDRINUSE: address already in use 127.0.0.1:1455',
  'Port 127.0.0.1:1455 is already in use',
  'Codex stopped signing in.',
  'It stopped listening while signing in.',
  'It stopped.',
  'Token exchange failed: error sending request for url (https://auth.example/oauth/token)',
  'Couldn’t reach it',
  "couldn't be reached",
  'could not reach the server',
  'Could not be reached',
  ...['ECONNRESET', 'ENOTFOUND', 'EAI_AGAIN', 'ETIMEDOUT', 'EHOSTUNREACH', 'ENETUNREACH'].map((code) => `connect ${code} 192.0.2.1:443`),
  'Login failed: network',
  'DNS lookup failed',
  'operation timed out',
  'Request timed out',
  'connection closed before message completed',
  'connection lost',
  'login timed out after 300s',
  'Device code login timed out',
  'Device code expired',
  'It wasn’t done in time',
  'Timeout',
  'timed\u2028out',
  'Token exchange failed: token endpoint returned status 401 Unauthorized',
  'Internal error\nThe listener on port 8085 closed',
  'Not logged in',
  '',
]

const STATUS = [
  { email: 'you@example.com', subscriptionType: 'pro' },
  { email: 'you@example.com', subscriptionType: 'max_20x' },
  { email: 'you@example.com', subscriptionType: 'éa team' },
  { email: '', subscriptionType: '' },
  { email: 7, subscriptionType: null },
  { loggedIn: true },
  [],
  null,
  'text',
  3,
]

describe('what a sign-in says, for the Rust', () => {
  it('is what the TypeScript makes of it', () => {
    const { vector, kept } = vectors(FILE)
    for (const [name, said] of Object.entries(signInSaid))
      vector(`said: ${name}`, { what: 'said', name }, typeof said === 'function' ? said('{agent}') : said)
    for (const raw of RAW) vector(`failed: ${raw}`, { what: 'signInFailureOf', agent: 'Codex', raw }, signInFailureOf('Codex', raw))
    for (const output of [...STATUS.map((status) => JSON.stringify(status)), '', 'not json', ' {"email":"a"} \n', '{"email":"a"} b'])
      vector(`who: ${output}`, { what: 'claudeWho', output }, claudeWho(output))
    kept()
  })
})
