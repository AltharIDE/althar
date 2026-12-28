import { vectors } from '@althar/testing/vectors'
import { describe, it } from '@effect/vitest'

import { BUILT_IN, type Preset, type PresetParts, partsOfPlan, presetOfPlan } from '../../../src/agents/models/presets'

/*
 * What a plan's parts are as a preset, as the row of one saved from its task keeps them, and the preset its card names it by:
 * kept for the Rust to say the same (apps/runtime/crates/read/tests/presets.rs), on plans of every part a card tells them
 * apart by.
 */

/** The same numbers every time: a plan's parts are picked by them. */
const picking = (seed: number) => {
  let at = seed
  return <T>(from: ReadonlyArray<T>): T => {
    at = (Math.imul(at, 1_103_515_245) + 12_345) >>> 0
    return from[(at >>> 16) % from.length]!
  }
}

const parts = (more: Partial<PresetParts>): PresetParts => ({
  folder: 'worktree',
  checked: 'before',
  shelf: 'board',
  lead: null,
  reviewer: null,
  brief: '',
  ...more,
})

/** The person's own: of a lead, of a reviewer, kept on this computer, and one called as one built in is. */
const OWN: ReadonlyArray<Preset> = [
  { name: 'Codex’s', parts: parts({ lead: 'codex/default' }) },
  { name: 'Unread 🙂', parts: parts({ checked: 'none', end: 'here', folder: 'copy' }) },
  { name: 'Read later', parts: parts({ checked: 'after', reviewer: 'claude/opus', end: 'ready' }) },
  { name: 'CHAT', parts: parts({ folder: 'local', checked: 'none' }) },
].map((one, at) => ({ ...one, id: `pst_${at}`, builtin: false, projectId: null }))

const BRIEFS = ['', '  Say “why”.  ', 'One\ntwo 🙂 \n\nfour', '\n\n\nlate', 'tab\there\u00a0']

describe('presets, kept for the Rust', () => {
  it('names a plan’s parts, and the preset it is, as here', () => {
    const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/read/tests/vectors/planPresets.json', import.meta.url))
    const pick = picking(20_261_228)
    for (let at = 0; at < 240; at++) {
      const on = (field: string) => pick([{}, {}, { [field]: true }, { [field]: false }])
      const step = (key: string) => ({
        key,
        agentId: pick(['codex', 'claude']),
        model: pick([null, 'opus', 'default']),
        skipped: pick([true, false]),
      })
      const plan: Record<string, unknown> = {
        steps: pick([[], [step('implement')], [step('implement'), step('review')], [step('implement'), step('review')]]),
        ...pick([{}, { end: null }, { end: 'draft' }, { end: 'ready' }, { end: 'none' }]),
        ...on('endChosen'),
        ...on('here'),
        ...on('reads'),
        ...on('reviewAfterMerge'),
        ...pick([{}, {}, {}, {}, { smallChange: true }]),
        ...pick([{}, { worksIn: 'worktree' }, { worksIn: 'checkout' }]),
        ...pick([
          {},
          {},
          { preset: ' prototype ' },
          { preset: 'Change' },
          { preset: 'chat' },
          { preset: 'small change' },
          { preset: 'gone' },
        ]),
      }
      const shelf = pick([null, null, 'scratch'])
      const brief = pick(BRIEFS)
      const given = plan as unknown as Parameters<typeof partsOfPlan>[0]
      const recorded = typeof plan.preset === 'string' ? { recorded: plan.preset } : {}
      // A card reads the plan's fields itself (read/queries/standing.ts): an ending the plan doesn't say, as none, reads as ''.
      const shown = partsOfPlan({ ...given, end: given.end ?? '' }, shelf, '')
      vector(
        `plan ${at}`,
        { parameters: JSON.stringify(plan), shelf, brief },
        {
          parts: JSON.stringify(partsOfPlan(given, shelf, brief)),
          name: presetOfPlan([...BUILT_IN, ...OWN], { ...recorded, small: plan.smallChange === true, parts: shown }),
        },
      )
    }
    vector(
      'the person’s own presets',
      null,
      OWN.map((one) => [one.name, one.parts]),
    )
    kept()
  })
})
