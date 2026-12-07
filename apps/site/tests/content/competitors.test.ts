import { describe, expect, it } from 'vite-plus/test'

import { ALTHAR } from '../../src/content/competitors/althar'
import { BY_KIND, COMPETITORS, competitor, familyOf } from '../../src/content/competitors/competitors'
import { type Competitor, Feature, FEATURES, Status } from '../../src/content/competitors/model'

/*
 * The comparison pages say what this database says, so it holds to its
 * schema beyond what the types catch: one entry per id, every fact sourced
 * and dated, notes short enough for a matrix cell, and a reason given for any
 * product that is closing.
 */

const EVERYONE: readonly Competitor[] = [ALTHAR, ...COMPETITORS]
const SLUG = /^[a-z0-9]+(?:-[a-z0-9]+)*$/

describe('the competitors database', () => {
  it('has each product once, with an id fit for an address', () => {
    const ids = EVERYONE.map((one) => one.id)
    expect(new Set(ids).size).toBe(ids.length)
    for (const id of ids) expect(id, id).toMatch(SLUG)
  })

  it('files each product under its own kind', () => {
    for (const [kind, ones] of Object.entries(BY_KIND)) for (const one of ones) expect(one.kind, one.id).toBe(kind)
  })

  it('names a family only where the family is in it', () => {
    for (const one of COMPETITORS) if (one.family !== undefined) expect(competitor(one.family), `${one.id}'s family`).toBeDefined()
    for (const one of COMPETITORS) if (one.family !== undefined) expect(familyOf(one.family)).toContain(one)
  })

  it('marks every feature, with notes short enough for a cell', () => {
    for (const one of EVERYONE)
      for (const feature of Object.values(Feature)) {
        const mark = one.features[feature]
        expect(mark, `${one.id}: ${feature}`).toBeDefined()
        if (mark.note !== undefined) {
          expect(mark.note.length, `${one.id}: ${feature}`).toBeGreaterThan(0)
          expect(mark.note.length, `${one.id}: ${feature}`).toBeLessThanOrEqual(90)
          expect(mark.note, `${one.id}: ${feature}`).not.toMatch(/\.$/)
        }
      }
    expect(Object.keys(FEATURES).sort()).toEqual(Object.values(Feature).sort())
  })

  it('sources every product on https, and dates the check', () => {
    for (const one of EVERYONE) {
      expect(one.sources.length, one.id).toBeGreaterThanOrEqual(2)
      for (const source of [one.url, one.repo, ...one.sources.map((s) => s.url)])
        if (source !== undefined) expect(source, one.id).toMatch(/^https:\/\//)
      expect(one.checked, one.id).toMatch(/^\d{4}-\d{2}-\d{2}$/)
      expect(Number.isNaN(Date.parse(one.checked)), one.id).toBe(false)
    }
  })

  it('says why a product is closing or closed to new users', () => {
    for (const one of COMPETITORS)
      if ([Status.WindingDown, Status.Discontinued, Status.Waitlist].includes(one.status)) expect(one.statusNote, one.id).toBeTruthy()
  })

  it('sets each competitor apart from Althar in more than one way', () => {
    for (const one of COMPETITORS) expect(one.differences.length, one.id).toBeGreaterThanOrEqual(2)
  })

  it("names Paradev's pages by their slugs", () => {
    for (const one of EVERYONE) for (const slug of one.paradev) expect(slug, one.id).toMatch(SLUG)
  })
})
