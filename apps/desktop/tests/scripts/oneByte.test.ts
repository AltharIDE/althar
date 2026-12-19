import { describe, expect, it } from 'vitest'

import { pastLatin1 } from '../../scripts/oneByte'

/* A chunk V8 keeps a byte a character: every character Latin-1, or the build fails, naming where (scripts/oneByte.ts). */
describe('a chunk past Latin-1', () => {
  it('passes ASCII, and Latin-1 beside it, which V8 keeps a byte a character too', () => {
    expect(pastLatin1('const said = "Hello"\n')).toEqual([])
    expect(pastLatin1('/* © Althar */ const café = "\\u2026"\n')).toEqual([])
  })

  it('finds each character past it, with its line and what the line says', () => {
    expect(pastLatin1('const a = 1\nconst cut = `snippet(…)`\nconst b = "’"\n')).toEqual([
      { line: 2, text: 'const cut = `snippet(…)`', character: '…' },
      { line: 3, text: 'const b = "’"', character: '’' },
    ])
  })

  it('stops at the most it is asked for', () => {
    expect(pastLatin1('’’’’', 2)).toHaveLength(2)
  })

  it('says a character outside the first plane whole, not half of it', () => {
    expect(pastLatin1('const mark = "🎄"; const next = "…"').map(({ character }) => character)).toEqual(['🎄', '…'])
  })
})
