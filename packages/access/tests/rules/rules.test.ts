import { describe, expect, it } from 'vitest'

import { authorize, higherAccess, type Index, indexList, teamsOf, verifyAccessList } from '../../src'
import { restart } from '../../src/rules/rules'
import { NOW, northbank, P, PROJ, T } from '../fixtures'

const ana = { actor: { kind: 'person', id: P.ana }, permission: 'project.view', project: PROJ.fx, now: NOW } as const

describe('the rules as WebAssembly', () => {
  it('indexes a list again when the module has started again since', () => {
    const index = indexList(northbank)
    expect(authorize(index, ana)).toEqual({ allowed: true })
    restart()
    expect(authorize(index, ana)).toEqual({ allowed: true })
    expect(new Set(teamsOf(index, index.people.get(P.ana)!))).toEqual(new Set([T.fx, T.markets]))
  })

  it('answers only of an index it made', () => {
    const copy = { ...indexList(northbank) } satisfies Index
    expect(() => authorize(copy, ana)).toThrow('an index is made by indexList')
  })

  it('throws, saying why, on a request the rules can’t read', () => {
    const index = indexList(northbank)
    expect(() => authorize(index, { ...ana, permission: 'project.fly' as never })).toThrow("@althar/access couldn't read the request")
    expect(() => indexList({ ...northbank, home: 'nowhere' })).toThrow('home')
  })

  it('takes nothing JSON can’t carry as a signed list', () => {
    const expected = { home: northbank.home, keys: new Map(), now: NOW }
    expect(verifyAccessList({ revision: 1n }, expected)).toEqual({ ok: false, reason: 'malformed' })
    expect(verifyAccessList(undefined, expected)).toEqual({ ok: false, reason: 'malformed' })
  })
})

describe('project access', () => {
  it('takes the higher of two', () => {
    expect(higherAccess('view', 'maintain')).toBe('maintain')
    expect(higherAccess('admin', 'contribute')).toBe('admin')
    expect(higherAccess(undefined, 'view')).toBe('view')
    expect(higherAccess('view', undefined)).toBe('view')
  })
})
