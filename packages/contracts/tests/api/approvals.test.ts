import { describe, expect, it } from 'vitest'

import { approverPrint } from '../../src/api/approvals'

/* An approver's fingerprint as the window and the phone both show it, for the person to compare. */

describe('an approver’s print', () => {
  it('is the fingerprint’s first sixteen hex digits, in capitals, in fours', () => {
    expect(approverPrint(`3f2a91c07b4ed215${'0'.repeat(48)}`)).toBe('3F2A 91C0 7B4E D215')
  })
})
