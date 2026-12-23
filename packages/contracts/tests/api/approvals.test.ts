import { describe, expect, it } from 'vitest'

import { appAttestation, approverPrint } from '../../src/api/approvals'

/* An approver's fingerprint as the window and the phone both show it, for the person to compare. */

describe('an approver’s print', () => {
  it('is the fingerprint’s first sixteen hex digits, in capitals, in fours', () => {
    expect(approverPrint(`3f2a91c07b4ed215${'0'.repeat(48)}`)).toBe('3F2A 91C0 7B4E D215')
  })
})

describe('an iPhone’s attestation', () => {
  it('says its App Attest key’s id, base64 as Apple gives it, in base64url without its padding', () => {
    expect(appAttestation('ab+/cd==', 'object')).toEqual(['ab-_cd', 'object'])
    expect(appAttestation('abcd', 'object')).toEqual(['abcd', 'object'])
  })

  it('reads a long run of padding at once', () => {
    expect(appAttestation(`a${'='.repeat(100_000)}`, 'object')).toEqual(['a', 'object'])
  })
})
