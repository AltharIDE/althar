import { expect, it } from 'vitest'

import { under } from '../../../src/setup/RepositoryClone/under'

it('puts a name in a place as that computer writes it', () => {
  expect(under('~/code', 'api')).toBe('~/code/api')
  expect(under('~\\code', 'api')).toBe('~\\code\\api')
})
