import { describe, expect, it } from 'vitest'

import { thisDevice } from '../../../src/store/words/device'
import {
  BUILT_IN,
  describe as describeParts,
  partsOfPlan,
  plainName,
  presetOf,
  presetOfPlan,
  type PresetParts,
} from '../../../src/agents/models/presets'

/* How a preset's parts are said: the name an offered preset starts with, its description, and the preset a plan is. */

const parts = (more: Partial<PresetParts> = {}): PresetParts => ({
  folder: 'worktree',
  checked: 'before',
  shelf: 'board',
  lead: null,
  reviewer: null,
  brief: '',
  ...more,
})

describe('a preset’s name in plain words', () => {
  it('says how it differs from Change, two things at most', () => {
    expect(plainName(parts({ folder: 'local', checked: 'none', end: 'ready' }))).toBe('Local, no review')
    expect(plainName(parts({ folder: 'copy', checked: 'after', end: 'none' }))).toBe('In a copy, reviewed after merge')
    expect(plainName(parts({ end: 'none' }))).toBe('No PR')
    expect(plainName(parts({ end: 'here' }))).toBe('Not pushed')
    expect(plainName(parts())).toBe('My change')
  })
})

describe('a preset described', () => {
  it('says where it works, how it’s checked and ends, and each effort the person set', () => {
    const said = describeParts(
      parts({ folder: 'copy', checked: 'after', end: 'ready', effort: 'high', reviewer: 'codex/gpt-6.1', reviewerEffort: 'medium' }),
    )
    expect(said).toContain('a copy, reviewed after it merges, a pull request ready for review')
    expect(said).toContain('the coordinator picks its lead, at high effort')
    expect(said).toContain('at medium effort')
    expect(describeParts(parts({ end: 'here' }))).toContain(`reviewed before it ships, kept on ${thisDevice()}, nothing pushed`)
  })
})

describe('a preset saved from a plan', () => {
  it('keeps its ending on this Mac where the person chose it', () => {
    const steps = [{ key: 'implement', agentId: 'codex', model: null, skipped: false }]
    expect(partsOfPlan({ steps, end: null, here: true, endChosen: true, worksIn: 'worktree' }, null, '').end).toBe('here')
    expect(partsOfPlan({ steps, end: 'none', endChosen: true }, null, '').end).toBe('none')
  })
})

describe('the preset a plan is', () => {
  it('names a built-in one Althar no longer has by its own parts', () => {
    const gone = { id: 'builtin:gone', name: 'Gone', builtin: true, projectId: null, parts: parts({ folder: 'local' }) }
    expect(presetOf([gone], parts({ folder: 'local' }))).toBe('Gone')
    expect(presetOf([gone], parts())).toBe('Change')
  })

  it('names a task made a Chat as its work stays in its copy, and one whose work goes up by what it is then', () => {
    const steps = [{ key: 'implement', agentId: 'codex', model: null, skipped: false }]
    const named = (end: string | null) =>
      presetOfPlan(BUILT_IN, {
        recorded: 'Chat',
        small: false,
        parts: partsOfPlan({ steps, end, here: true, endChosen: true }, 'scratch', ''),
      })
    expect([named(null), named('none'), named('draft')]).toEqual(['Chat', 'Chat', 'Change'])
  })
})
