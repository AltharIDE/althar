import { ConnectorFailed } from '@althar/connectors'
import { assert, describe, it } from '@effect/vitest'

import { DraftUntitled, IssueTargetNeeded, refusedDraft } from '../../src/coordinator/issueDrafts'

const said = (error: unknown) => (refusedDraft(error) as { message: string }).message

const needed = (over: {
  reason?:
    | 'no_tracker'
    | 'tracker_needed'
    | 'unknown_tracker'
    | 'container_needed'
    | 'unknown_container'
    | 'tracker_gone'
    | 'tracker_signed_out'
  named?: string | null
  tracker?: string | null
  choices?: ReadonlyArray<string>
}) => new IssueTargetNeeded({ reason: 'no_tracker', named: null, tracker: null, choices: [], ...over })

describe('why a draft can’t be made, in words its agent can act on', () => {
  it('asks for a title, says a tracker couldn’t be asked, and passes on anything else', () => {
    assert.strictEqual(said(new DraftUntitled({ draftId: null })), 'Give the issue a title.')
    assert.strictEqual(
      said(new ConnectorFailed({ product: 'linear', reason: 'rejected', message: 'Linear refused.' })),
      "Althar couldn't ask the tracker where issues go: Linear refused.",
    )
    const other = new Error('Something else')
    assert.strictEqual(refusedDraft(other), other)
  })

  it('says when no tracker is connected, or which one to name', () => {
    assert.include(said(needed({})), 'The person has no tracker connected')
    assert.strictEqual(
      said(needed({ reason: 'tracker_needed', choices: ['Linear', 'Jira'] })),
      'Say which tracker it goes on, as tracker: Linear, Jira.',
    )
    assert.strictEqual(
      said(needed({ reason: 'unknown_tracker', named: 'Notion', choices: ['Linear'] })),
      'No tracker called Notion is connected. Connected: Linear.',
    )
  })

  it('says when a project’s tracker is gone or signed out, naming another where there is one', () => {
    assert.include(
      said(needed({ reason: 'tracker_gone', tracker: 'Linear' })),
      "This project's issues go to Linear, which is no longer connected.",
    )
    assert.include(said(needed({ reason: 'tracker_gone', tracker: 'Linear', choices: ['Jira'] })), ', as tracker: Jira.')
    assert.include(
      said(needed({ reason: 'tracker_signed_out', tracker: 'Jira' })),
      `This project's issues go to Jira, which needs signing in again.`,
    )
    assert.include(said(needed({ reason: 'tracker_signed_out', tracker: 'Jira', choices: ['Linear'] })), ', as tracker: Linear.')
  })

  it('asks where it goes, and says what a tracker can’t find or file', () => {
    assert.strictEqual(
      said(needed({ reason: 'container_needed', tracker: 'Linear', choices: ['Meridian'] })),
      'Say where on Linear it goes, as container: Meridian.',
    )
    assert.strictEqual(
      said(needed({ reason: 'unknown_container', named: 'Nowhere', choices: ['Meridian'] })),
      'No connected tracker has anywhere called Nowhere for issues. They have: Meridian.',
    )
    assert.strictEqual(
      said(needed({ reason: 'unknown_container', tracker: 'Linear', named: 'Nowhere' })),
      "This account can't file issues anywhere on Linear.",
    )
    assert.strictEqual(
      said(needed({ reason: 'unknown_container', tracker: 'Linear', named: 'Nowhere', choices: ['Meridian'] })),
      'Linear has nowhere called Nowhere for issues. It has: Meridian.',
    )
  })
})
