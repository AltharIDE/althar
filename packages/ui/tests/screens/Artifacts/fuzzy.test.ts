import { describe, expect, it } from 'vitest'

import { fuzzy, hitsIn } from '../../../src/screens/Artifacts/fuzzy'

/* Finding an artifact as you type: the letters typed in order, word starts and runs counting most. */

const row = (title: string, by = '', name = '') => ({ title, by, name })

describe('finding an artifact fuzzily', () => {
  it('finds the letters typed in order, at word starts', () => {
    expect([...hitsIn('lpop', 'Load popover')]).toEqual([0, 5, 6, 7])
    expect(fuzzy('lpop', row('Usage lobby'))).toBeNull()
  })

  it('reaches past a word start where that would leave a letter unfound', () => {
    // r, then f at "fits", then t: reaching for "together"'s t is fine; reaching for it after "runtime" would strand the f.
    expect(fuzzy('rft', row('How the runtime fits together'))).not.toBeNull()
  })

  it('ranks word starts and runs over letters strewn about', () => {
    const starts = fuzzy('lo', row('Load popover'))?.score ?? 0
    const strewn = fuzzy('lo', row('Small photo'))?.score ?? 0
    expect(starts).toBeGreaterThan(strewn)
  })

  it('leaves out letters strewn too far apart to mean it', () => {
    expect(fuzzy('rft', row('Empty states, before and after'))).toBeNull()
  })

  it('finds by a word of who made it, or of its name, that begins with what was typed', () => {
    expect(fuzzy('plan', row('Usage lobby', 'Lead of Plan usage'))).not.toBeNull()
    expect(fuzzy('lobby', row('Something else', '', 'usage-lobby'))).not.toBeNull()
    expect(fuzzy('plan', row('Usage lobby', 'Coordinator'))).toBeNull()
  })

  it('needs every word typed found, and nothing typed matches everything', () => {
    expect(fuzzy('load pop', row('Load popover'))).not.toBeNull()
    expect(fuzzy('load zebra', row('Load popover'))).toBeNull()
    expect(fuzzy('  ', row('Load popover'))).toEqual({ score: 0, hits: [] })
  })

  it('always finds what was typed as it is, inside a word too, in the title, its name or who made it', () => {
    expect([...hitsIn('p', 'Mockup')]).toEqual([5])
    expect(fuzzy('p', row('Mockup'))).not.toBeNull()
    expect(fuzzy('rdinator', row('Sign-in page', 'Lead of the Coordinator'))).not.toBeNull()
    expect(fuzzy('sandb', row('Sign-in page', '', 'lab-sandbox'))).not.toBeNull()
  })

  it('counts places in code points, so a title with an emoji is found and marked where it matched', () => {
    expect(fuzzy('a🚀', row('A🚀 launch'))).not.toBeNull()
    expect([...hitsIn('launch', '🚀 launch')]).toEqual([2, 3, 4, 5, 6, 7])
  })

  it('folds what was typed and the title alike: a final sigma, and a letter that lowers to two, marked where it is', () => {
    expect(fuzzy('ΟΣ', row('ΟΣ'))).not.toBeNull()
    expect(fuzzy('ος', row('ΟΣ'))).not.toBeNull()
    expect(fuzzy('İstanbul', row('İstanbul notes'))).not.toBeNull()
    expect([...hitsIn('İs', 'İstanbul notes')]).toEqual([0, 1])
  })
})
