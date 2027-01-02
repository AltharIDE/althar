import { ConnectorFailed, SignInEnded } from '@althar/connectors'
import { vectors } from '@althar/testing/vectors'
import { afterAll, assert, describe, it } from '@effect/vitest'
import { Cause } from 'effect'

import {
  CliElsewhere,
  CliSignedOut,
  NotConnected,
  OtherAccount,
  SignInUnavailable,
  WouldLoseReach,
} from '../../src/connections/connections'
import { SecretsUnavailable } from '../../src/connections/secrets'
import { codeOf } from '../../src/kit/errors/errorCodes'
import { CliUnanswered, NotFound } from '../../src/kit/errors/errors'
import { words } from '../../src/store/words/words'

/*
 * What the window is told of a connection's failure, kept for the Rust to say the same
 * (apps/runtime/crates/api/src/errors.rs): each kind, and each of a service's refusals.
 */

const REASONS = ['unauthorized', 'forbidden', 'not_found', 'rate_limited', 'unreachable', 'rejected', 'invalid_response'] as const
const SAID = ['', 'Resource not accessible', 'First line\r\n  the last line  \n\n', 'It ended.', ' \n ']

const failures = [
  ...REASONS.flatMap((reason) =>
    SAID.map((message, at) => new ConnectorFailed({ product: at % 2 === 0 ? 'github' : 'jira_dc', reason, message, status: 400 })),
  ),
  new NotConnected({ product: 'linear', what: 'MER-1' }),
  new NotConnected({ product: 'a newer one', what: 'MER-1' }),
  new SignInUnavailable({ product: 'trello' }),
  new CliUnanswered({ tool: 'gh', message: 'gh didn’t answer (SIGTERM)' }),
  new CliElsewhere({ tool: 'glab', address: 'http://git.halyard.test' }),
  new OtherAccount({ product: 'github', login: 'mate', expected: 'you' }),
  new WouldLoseReach({ product: 'github', message: 'It reaches none of them', install: null }),
  new SignInEnded({ product: 'github', reason: 'denied' }),
  new SecretsUnavailable({ reason: 'The keychain is locked', keyring: true }),
  new SecretsUnavailable({ reason: '', keyring: true }),
  new SecretsUnavailable({ reason: 'EACCES: permission denied' }),
  new NotFound({ kind: 'connection', id: 'conn_1' }),
  new NotFound({ kind: 'sign-in', id: 'flow' }),
]

describe('a connection’s failure, as the window is told it, held for the Rust', () => {
  const kept = vectors(new URL('../../../../apps/runtime/crates/api/tests/vectors/connectionWords.json', import.meta.url))
  afterAll(() => kept.kept())

  it('says each failure', () => {
    for (const [at, failure] of failures.entries()) {
      const said = words(failure, (id) => id)
      const code = codeOf(failure)
      kept.vector(
        `failure ${at + 1}`,
        { ...Object.fromEntries(Object.entries(failure)), message: failure.message },
        { ...said, ...(code === undefined ? {} : { code }) },
      )
    }
  })

  it('says which service isn’t connected in a log, too', () => {
    const logged = (product: string) => Cause.pretty(Cause.fail(new NotConnected({ product, what: 'MER-1' }))).split('\n')[0]
    assert.strictEqual(logged('linear'), "NotConnected: Althar isn't connected to Linear. Connect it, then try again.")
    assert.match(logged('a newer one') ?? '', /^NotConnected: \S/)
  })

  it('names this computer where a tool isn’t signed in', () => {
    const said = words(new CliSignedOut({ tool: 'gh', host: 'github.com' }), (id) => id)
    // Its computer is each system's own word, so it is no vector's.
    kept.vector('gh signed out', {}, { reason: said.reason, message: said.message.replace(/this (Mac|PC|computer)/, '<device>') })
  })
})
