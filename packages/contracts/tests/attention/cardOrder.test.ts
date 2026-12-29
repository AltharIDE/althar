import { describe, expect, it } from 'vitest'

import { byChange, changeKeyOf } from '../../src/index'

const pull = (number: number, slug: string | null, changeId?: string) => ({ number, slug, changeId, repository: 'kestrel/api' })
const order = (...pulls: ReadonlyArray<ReturnType<typeof pull>>) =>
  byChange(pulls, changeKeyOf).map((group) => group.map((one) => one.number))

describe('the order a task’s pull requests stand in', () => {
  it('goes by when each change’s first one opened, one that replaces another in its place', () => {
    expect(order(pull(1, 'api'), pull(2, 'web'), pull(3, 'api'))).toEqual([[1, 3], [2]])
  })

  it('keeps several changes of one repository apart, and one of no known change by its repository', () => {
    expect(order(pull(1, 'api', 'wt_1'), pull(2, 'api', 'wt_2'), pull(3, 'api', 'wt_1'), pull(4, null))).toEqual([[1, 3], [2], [4]])
  })

  it('is none of none', () => {
    expect(order()).toEqual([])
  })
})
