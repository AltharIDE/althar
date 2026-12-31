import { assert, describe, it } from '@effect/vitest'

import { presetModels } from '../../../src/agents/models/presetModels'
import { BUILT_IN, describe as describePreset, planFromPreset, reviewerOfPreset, type PresetPlan } from '../../../src/agents/models/presets'
import type { UsableModel } from '../../../src/agents/models/usableModels'

/*
 * What a preset's plan takes of the models Althar can use: a model the preset names as its agent lists it, and a reviewer where
 * the preset needs one and names none, from another maker than the lead's, never the lead's own model.
 */

const model = (
  name: string,
  maker: string,
  intelligence: number,
  agentId: string,
  id: string,
  room: number | null = null,
): UsableModel => ({
  name,
  maker,
  fact: { slug: `${maker.toLowerCase()}/${id}`, intelligence, coding: null, agentic: null, price: null, context: null },
  routes: [
    {
      agentId,
      agentName: agentId,
      model: id,
      plan: true,
      efforts: [],
      effort: null,
      defaultEffort: null,
      room: room === null ? null : ({ agentId, accountId: 'a', leftPercent: room } as never),
    },
  ],
})

const OPUS = model('Claude Opus 5.5', 'Anthropic', 60, 'claude-code', 'claude-opus-5')
const SONNET = model('Claude Sonnet 5.5', 'Anthropic', 56, 'claude-code', 'claude-sonnet-5')
const SOL = model('GPT-6.1 Sol', 'OpenAI', 62, 'codex', 'gpt-6-1-sol')
const TERRA = model('GPT-6.1 Terra', 'OpenAI', 50, 'codex', 'gpt-6-1-terra')
const GLM = model('GLM-5.3', 'Z.ai', 44, 'opencode', 'opencode-go/glm-5.3')

/** Through OpenCode Zen, whose sign-in refused work lately, paid per use: the strongest, and no way Althar starts by itself. */
const CARBON: UsableModel = {
  ...model('Gemini 4 Carbon', 'Google', 70, 'opencode', 'opencode/gemini-4-carbon'),
  routes: [{ ...model('', '', 0, 'opencode', 'opencode/gemini-4-carbon').routes[0]!, plan: false, refusedProvider: 'OpenCode Zen' }],
}
/** Paid per use, and the strongest that can start. */
const KEYED: UsableModel = {
  ...model('Gemini 4 Pro', 'Google', 66, 'opencode', 'opencode/gemini-4-pro'),
  routes: [{ ...model('', '', 0, 'opencode', 'opencode/gemini-4-pro').routes[0]!, plan: false }],
}

const prototype = BUILT_IN.find((preset) => preset.name === 'Prototype')!.parts
const change = BUILT_IN.find((preset) => preset.name === 'Change')!.parts
const LEAD = { key: 'implement' as const, agentId: 'claude-code', model: 'claude-opus-5', skipped: false }
const proposed = (plan: PresetPlan): PresetPlan => plan

describe('the built-in Prototype preset', () => {
  it('has no review and ends with its branch, so a plan from it shows Implement and no review row', () => {
    assert.strictEqual(prototype.checked, 'none')
    assert.strictEqual(prototype.end, 'none')
    assert.strictEqual(prototype.reviewer, null)
    assert.include(describePreset(prototype), 'no review')
    assert.strictEqual(describePreset(prototype, presetModels([OPUS])), 'a worktree, no review, ends here, the coordinator picks its lead')
    const plan = planFromPreset(proposed({ steps: [LEAD], end: 'draft' }), prototype, presetModels([OPUS, SOL]))
    assert.deepStrictEqual(plan.steps, [LEAD])
    assert.strictEqual(plan.end, 'none')
    assert.isUndefined(plan.reviewAfterMerge)
  })

  it('drops a review a plan already had, so switching a reviewed plan to it leaves no review row', () => {
    const REVIEW = { key: 'review' as const, agentId: 'codex', model: 'gpt-6-1-sol', skipped: false }
    const plan = planFromPreset(
      proposed({ steps: [LEAD, REVIEW], end: 'ready', reviewAfterMerge: true }),
      prototype,
      presetModels([OPUS, SOL]),
    )
    assert.deepStrictEqual(plan.steps, [LEAD])
    assert.isUndefined(plan.reviewAfterMerge)
  })

  it('names no model or agent: the lead the plan was given stays, whoever it is', () => {
    for (const preset of BUILT_IN) {
      assert.isNull(preset.parts.lead, `${preset.name} names a lead`)
      assert.isNull(preset.parts.reviewer, `${preset.name} names a reviewer`)
      assert.isUndefined(preset.parts.effort, `${preset.name} names an effort`)
    }
    const sol = { ...LEAD, agentId: 'codex', model: 'gpt-6-1-sol' }
    assert.deepStrictEqual(planFromPreset(proposed({ steps: [sol] }), prototype, presetModels([OPUS, SOL])).steps, [sol])
  })

  it('tuned by the person, takes their lead and effort, named as the agent lists the model', () => {
    const tuned = { ...prototype, lead: 'claude-code/claude-opus-5-5', effort: 'xhigh' }
    const [step] = planFromPreset(
      proposed({ steps: [{ ...LEAD, agentId: 'codex', model: 'gpt-6-1-sol', effort: 'low' }] }),
      tuned,
      presetModels([OPUS, SOL]),
    ).steps
    assert.deepInclude(step, { agentId: 'claude-code', model: 'claude-opus-5', effort: 'xhigh' })
    assert.strictEqual(
      describePreset(tuned, presetModels([OPUS])),
      'a worktree, no review, ends here, led by Claude Opus 5.5 at xhigh effort',
    )
    // Tuned to another model with no effort: the old model's effort goes, so it runs at its default; the same model keeps it.
    const [fresh] = planFromPreset(
      proposed({ steps: [{ ...LEAD, agentId: 'codex', model: 'large', effort: 'high' }] }),
      { ...prototype, lead: 'claude-code/default' },
      presetModels([OPUS, SOL]),
    ).steps
    assert.deepInclude(fresh, { agentId: 'claude-code', model: null, effort: null })
    const [same] = planFromPreset(
      proposed({ steps: [{ ...LEAD, agentId: 'codex', model: 'large', effort: 'high' }] }),
      { ...prototype, lead: 'codex/large' },
      presetModels([OPUS, SOL]),
    ).steps
    assert.deepInclude(same, { agentId: 'codex', model: 'large', effort: 'high' })
    // One the agent doesn't list stays as the preset names it.
    const [kept] = planFromPreset(proposed({ steps: [LEAD] }), tuned, presetModels([SOL])).steps
    assert.deepInclude(kept, { agentId: 'claude-code', model: 'claude-opus-5-5' })
    // A tuned reviewer and its effort, on a preset that's reviewed.
    const review = planFromPreset(
      proposed({ steps: [LEAD] }),
      { ...change, reviewer: 'codex/gpt-6-1-terra', reviewerEffort: 'medium' },
      presetModels([OPUS, SOL, TERRA]),
    ).steps.find((one) => one.key === 'review')
    assert.deepInclude(review, { agentId: 'codex', model: 'gpt-6-1-terra', effort: 'medium', skipped: false })
  })
})

describe('a reviewer a preset needs and doesn’t name', () => {
  const reviewerOf = (steps: PresetPlan['steps'], usable: ReadonlyArray<UsableModel>, parts = change) =>
    planFromPreset(proposed({ steps }), parts, presetModels(usable)).steps.find((step) => step.key === 'review')

  it('is the strongest model of another maker than the lead’s, never the lead’s own', () => {
    const review = reviewerOf([LEAD], [OPUS, SONNET, SOL, TERRA, GLM])
    assert.deepInclude(review, { agentId: 'codex', model: 'gpt-6-1-sol', skipped: false })
  })

  it('keeps Small change’s reviewer before Ship; an explicitly after-merge preset still defers it', () => {
    const small = BUILT_IN.find((preset) => preset.name === 'Small change')!.parts
    assert.deepInclude(reviewerOf([LEAD], [OPUS, SOL], small), { agentId: 'codex', model: 'gpt-6-1-sol', skipped: false })
    assert.deepInclude(reviewerOf([LEAD], [OPUS, SOL], { ...small, checked: 'after' }), { skipped: true })
  })

  it('keeps the plan’s own with its effort, another maker’s than the lead’s or the same, saying nothing', () => {
    const own = { key: 'review' as const, agentId: 'opencode', model: 'opencode-go/glm-5.3', effort: 'high', skipped: false }
    assert.deepInclude(reviewerOf([LEAD, own], [OPUS, SOL, GLM]), { agentId: 'opencode', model: 'opencode-go/glm-5.3', effort: 'high' })
    const same = { key: 'review' as const, agentId: 'claude-code', model: 'claude-sonnet-5', effort: 'high', skipped: false }
    assert.deepInclude(reviewerOf([LEAD, same], [OPUS, SONNET, SOL]), { agentId: 'claude-code', model: 'claude-sonnet-5', effort: 'high' })
    assert.notProperty(planFromPreset(proposed({ steps: [LEAD, same] }), change, presetModels([OPUS, SONNET, SOL])), 'reviewerNote')
  })

  it('keeps Claude Opus reviewing a Claude Sonnet lead, as planned, over a stronger model of another maker that is signed out', () => {
    // As it went wrong: Sonnet leads, Opus reviews, from Change; Gemini on OpenCode scores higher, needs Zen signed in again
    // and is paid per use. The plan's reviewer stays.
    const sonnet = { key: 'implement' as const, agentId: 'claude-code', model: 'claude-sonnet-5', skipped: false }
    const opus = { key: 'review' as const, agentId: 'claude-code', model: 'claude-opus-5', skipped: false }
    const plan = planFromPreset(proposed({ steps: [sonnet, opus] }), change, presetModels([OPUS, SONNET, CARBON]))
    assert.deepInclude(plan.steps[1], { agentId: 'claude-code', model: 'claude-opus-5', skipped: false })
    assert.notProperty(plan, 'reviewerNote')
  })

  it('goes to another model of the lead’s maker where it is the only one, and to nobody where only the lead’s can be used', () => {
    assert.deepInclude(reviewerOf([LEAD], [OPUS, SONNET]), { agentId: 'claude-code', model: 'claude-sonnet-5', skipped: false })
    assert.deepInclude(reviewerOf([LEAD], [OPUS]), { skipped: true })
  })

  it('goes elsewhere where the best is nearly out of usage, and a preset’s own reviewer wins', () => {
    assert.deepInclude(reviewerOf([LEAD], [OPUS, model('GPT-6.1 Sol', 'OpenAI', 62, 'codex', 'gpt-6-1-sol', 2), GLM]), {
      model: 'opencode-go/glm-5.3',
    })
    const named = { ...change, reviewer: 'codex/gpt-6-1-terra' }
    assert.deepInclude(reviewerOf([LEAD], [OPUS, SOL, TERRA], named), { agentId: 'codex', model: 'gpt-6-1-terra' })
  })
})

describe('a reviewer Althar picks by itself', () => {
  const pick = (usable: ReadonlyArray<UsableModel>, planned?: { agentId: string; model: string | null }, off: string[] = []) =>
    presetModels(usable, off).reviewerFor({ agentId: 'claude-code', model: 'claude-opus-5' }, planned)

  it('is never one it can’t start now: its provider refused the sign-in', () => {
    assert.deepStrictEqual(pick([OPUS, CARBON, SOL]), { agentId: 'codex', model: 'gpt-6-1-sol' })
    // Only that one of another maker: another of the lead’s own, which can start, before it.
    assert.deepStrictEqual(pick([OPUS, CARBON, SONNET]), { agentId: 'claude-code', model: 'claude-sonnet-5' })
    assert.isNull(pick([OPUS, CARBON]))
  })

  it('takes one a plan pays for before a stronger one paid per use, even of the lead’s own maker', () => {
    assert.deepStrictEqual(pick([OPUS, KEYED, SOL]), { agentId: 'codex', model: 'gpt-6-1-sol' })
    assert.deepStrictEqual(pick([OPUS, KEYED, SONNET]), { agentId: 'claude-code', model: 'claude-sonnet-5' })
    // Per use only where nothing a plan pays for can review.
    assert.deepStrictEqual(pick([OPUS, KEYED]), { agentId: 'opencode', model: 'opencode/gemini-4-pro' })
  })

  it('takes a planned reviewer on an agent turned off another way, and says why where it puts another on', () => {
    const codexSol: UsableModel = { ...SOL, routes: [{ ...SOL.routes[0]!, agentId: 'opencode', model: 'opencode-go/gpt-6-1-sol' }] }
    assert.deepStrictEqual(pick([OPUS, codexSol], { agentId: 'codex', model: 'gpt-6-1-sol' }, ['codex']), {
      agentId: 'opencode',
      model: 'opencode-go/gpt-6-1-sol',
    })
    const swapped = pick([OPUS, SOL, TERRA], { agentId: 'opencode', model: 'opencode-go/glm-5.3' }, ['opencode'])
    assert.deepInclude(swapped, { agentId: 'codex', model: 'gpt-6-1-sol' })
    assert.strictEqual(swapped?.note, 'Instead of glm-5.3: its agent is off')
  })

  it('takes no refused way to an off agent’s model, putting another reviewer on and saying why', () => {
    const zen: UsableModel = {
      ...SOL,
      routes: [{ ...SOL.routes[0]!, agentId: 'opencode', model: 'opencode/gpt-6-1-sol', refusedProvider: 'OpenCode Zen' }],
    }
    const swapped = pick([OPUS, zen, TERRA], { agentId: 'codex', model: 'gpt-6-1-sol' }, ['codex'])
    assert.deepStrictEqual(swapped, { agentId: 'codex', model: 'gpt-6-1-terra', note: 'Instead of GPT-6.1 Sol: its agent is off' })
    // Named by a preset, it stays as named where no way to it can start.
    assert.deepStrictEqual(presetModels([OPUS, zen], ['codex']).named({ agentId: 'codex', model: 'gpt-6-1-sol' }), {
      agentId: 'codex',
      model: 'gpt-6-1-sol',
    })
  })

  it('keeps a reviewer the plan names though its way can’t start now, saying on the card what it needs', () => {
    assert.deepStrictEqual(pick([OPUS, CARBON, SOL], { agentId: 'opencode', model: 'opencode/gemini-4-carbon' }), {
      agentId: 'opencode',
      model: 'opencode/gemini-4-carbon',
      note: 'Needs OpenCode Zen signed in again before it can review',
    })
    const planned = { key: 'review' as const, agentId: 'opencode', model: 'opencode/gemini-4-carbon', skipped: false }
    assert.deepStrictEqual(planFromPreset(proposed({ steps: [LEAD, planned] }), change, presetModels([OPUS, CARBON, SOL])).reviewerNote, {
      agentId: 'opencode',
      model: 'opencode/gemini-4-carbon',
      why: 'Needs OpenCode Zen signed in again before it can review',
    })
    // Not listed at all, it stays as named, with nothing known to say.
    assert.deepStrictEqual(pick([OPUS, SOL], { agentId: 'opencode', model: 'unlisted' }), { agentId: 'opencode', model: 'unlisted' })
  })

  it('puts another on where the plan had the lead’s own model review, and the plan says so for its card while it reviews', () => {
    const itself = { key: 'review' as const, agentId: 'claude-code', model: 'claude-opus-5', skipped: false }
    const plan = planFromPreset(proposed({ steps: [LEAD, itself] }), change, presetModels([OPUS, SOL]))
    assert.deepInclude(plan.steps[1], { agentId: 'codex', model: 'gpt-6-1-sol' })
    assert.deepStrictEqual(plan.reviewerNote, {
      agentId: 'codex',
      model: 'gpt-6-1-sol',
      why: 'Instead of Claude Opus 5.5, which leads it too',
    })
    // Another preset keeping that reviewer keeps the line; one that puts another on drops it.
    const again = planFromPreset(plan, BUILT_IN.find((preset) => preset.name === 'Small change')!.parts, presetModels([OPUS, SOL]))
    assert.deepStrictEqual(again.reviewerNote, plan.reviewerNote)
    assert.notProperty(
      planFromPreset(plan, { ...change, reviewer: 'codex/gpt-6-1-terra' }, presetModels([OPUS, SOL, TERRA])),
      'reviewerNote',
    )
  })
})

describe('a model a preset names on an agent turned off', () => {
  it('goes the same model’s way that can start now', () => {
    const both: UsableModel = {
      ...SOL,
      routes: [
        { ...SOL.routes[0]!, agentId: 'opencode', model: 'opencode/gpt-6-1-sol', refusedProvider: 'OpenCode Zen' },
        { ...SOL.routes[0]!, agentId: 'cursor', model: 'gpt-6-1-sol' },
      ],
    }
    assert.deepStrictEqual(presetModels([OPUS, both], ['codex']).named({ agentId: 'codex', model: 'gpt-6-1-sol' }), {
      agentId: 'cursor',
      model: 'gpt-6-1-sol',
    })
  })
})

describe('a review a preset needs where nobody but the lead’s own model can give it', () => {
  it('has no reviewer to pick, which applying the preset refuses rather than skipping its review', () => {
    assert.isNull(reviewerOfPreset(proposed({ steps: [LEAD] }), change, presetModels([OPUS])))
    assert.isNull(reviewerOfPreset(proposed({ steps: [LEAD] }), change, presetModels([])))
    assert.isNull(reviewerOfPreset(proposed({ steps: [LEAD] }), prototype, presetModels([OPUS, SOL])))
  })
})

describe('a preset or project that keeps the work on this Mac', () => {
  it('plans it to stay here, in its own worktree, until the person ships it', () => {
    const kept = planFromPreset(proposed({ steps: [LEAD], end: 'draft' }), { ...prototype, end: 'here' }, presetModels([OPUS]))
    assert.deepInclude(kept, { end: null, here: true, worksIn: 'worktree', endChosen: true })
    // Change has no ending of its own: the project's rule keeps it here, as the person didn't choose.
    const ruled = planFromPreset(proposed({ steps: [LEAD], end: 'draft' }), change, presetModels([OPUS, SOL]), 'here')
    assert.deepInclude(ruled, { end: null, here: true, worksIn: 'worktree' })
    assert.isUndefined(ruled.endChosen)
    // Another ending lets it go up again.
    assert.isUndefined(planFromPreset(kept, { ...prototype, end: 'ready' }, presetModels([OPUS])).here)
  })
})

describe('a reviewer on an agent that can’t review', () => {
  const added = (one: UsableModel): UsableModel => ({ ...one, routes: [{ ...one.routes[0]!, agentId: 'acp-example' }] })
  const best = added(model('Example Max', 'Example', 90, 'acp-example', 'max'))

  it('is never picked, nor kept from the plan, though the same agent may lead', () => {
    const models = presetModels([best, SOL, OPUS], [], ['acp-example'])
    const lead = { agentId: 'acp-example', model: 'max' }
    assert.deepStrictEqual(models.named(lead), lead)
    assert.strictEqual(models.reviewerFor({ agentId: 'claude-code', model: 'claude-opus-5' }, undefined)?.agentId, 'codex')
    assert.deepStrictEqual(models.reviewerFor({ agentId: 'claude-code', model: 'claude-opus-5' }, lead), {
      agentId: 'codex',
      model: 'gpt-6-1-sol',
      note: 'Instead of Example Max: its agent can’t review',
    })
    assert.isNull(
      presetModels([best, OPUS], [], ['acp-example']).reviewerFor({ agentId: 'claude-code', model: 'claude-opus-5' }, undefined),
    )
    // The same model through one that can.
    const both = { ...SOL, routes: [...added(SOL).routes, ...SOL.routes] }
    assert.deepStrictEqual(
      presetModels([both, OPUS], [], ['acp-example']).reviewerFor(
        { agentId: 'claude-code', model: 'claude-opus-5' },
        { agentId: 'acp-example', model: 'gpt-6-1-sol' },
      ),
      { agentId: 'codex', model: 'gpt-6-1-sol' },
    )
  })

  it('is passed over for a preset’s own reviewer whose agent is off, though its way to that model comes first', () => {
    const zen = { ...SOL.routes[0]!, agentId: 'opencode', model: 'opencode-go/gpt-6-1-sol' }
    const both = { ...SOL, routes: [...added(SOL).routes, zen] }
    const reviewed = { ...change, reviewer: 'codex/gpt-6-1-sol' }
    const reviewerIn = (usable: ReadonlyArray<UsableModel>) =>
      planFromPreset(proposed({ steps: [LEAD] }), reviewed, presetModels(usable, ['codex'], ['acp-example'])).steps.find(
        ({ key }) => key === 'review',
      )
    assert.deepInclude(reviewerIn([OPUS, both]), { agentId: 'opencode', model: 'opencode-go/gpt-6-1-sol', skipped: false })
    // With no way but that one, it stays as the preset names it. A lead may go that way.
    assert.deepInclude(reviewerIn([OPUS, added(SOL)]), { agentId: 'codex', model: 'gpt-6-1-sol' })
    const [lead] = planFromPreset(
      proposed({ steps: [LEAD] }),
      { ...change, lead: 'codex/gpt-6-1-sol' },
      presetModels([OPUS, both], ['codex'], ['acp-example']),
    ).steps
    assert.strictEqual(lead?.agentId, 'acp-example')
  })
})
