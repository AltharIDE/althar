import type { Preset } from '@althar/contracts'
import { setLocale } from '@althar/words'
import { afterEach, describe, expect, it } from 'vitest'

import { presetAbout, presetName, presetNameOf } from '../../../../src/renderer/shared/words/presets'

/*
 * A preset as the app says it: a built-in one by its id in the language in use, the person's own by the name they gave
 * it; what it holds from its parts, as the workspace says it where the workspace names no model the parts name.
 */

afterEach(() => setLocale('en'))

const preset = (over: Partial<Preset>): Preset => ({
  id: 'builtin:small-change',
  name: 'Small change',
  builtin: true,
  projectId: null,
  about: 'as the workspace said it',
  parts: { folder: 'worktree', checked: 'before', shelf: 'board', lead: null, reviewer: null, brief: '' },
  ...over,
})

describe('a preset, as the app says it', () => {
  it('names a built-in one by its id in the language in use, and keeps the person’s own name', () => {
    expect(presetName(preset({}))).toBe('Small change')
    expect(presetName(preset({ id: 'preset_1', name: 'Small change', builtin: false }))).toBe('Small change')
    setLocale('pseudo')
    expect(presetName(preset({}))).toMatch(/^⟦.*⟧$/)
    expect(presetName(preset({ id: 'preset_1', name: 'Mine', builtin: false }))).toBe('Mine')
    expect(presetNameOf('Review a PR')).toMatch(/^⟦.*⟧$/)
    expect(presetNameOf('Mine')).toBe('Mine')
  })

  it('says what it holds as the runtime says it in English, its models as the workspace names them', () => {
    const parts = {
      folder: 'copy' as const,
      checked: 'after' as const,
      end: 'ready' as const,
      shelf: 'board' as const,
      lead: 'claude/opus-5.5',
      effort: 'high',
      reviewer: 'codex/gpt-6.1',
      reviewerEffort: 'medium',
      brief: '',
    }
    expect(presetAbout(preset({ parts, leadName: 'Claude Opus 5.5', reviewerName: 'GPT-6.1' }))).toBe(
      'a copy, reviewed after it merges, a pull request ready for review, led by Claude Opus 5.5 at high effort, reviewed by GPT-6.1 at medium effort',
    )
    expect(presetAbout(preset({}))).toBe('a worktree, reviewed before it ships, ends as the project says, the coordinator picks its lead')
  })

  it('names no model its parts don’t name, whatever names came with them', () => {
    expect(presetAbout(preset({ leadName: 'GPT-5', reviewerName: 'Claude Opus 5.5' }))).toBe(
      'a worktree, reviewed before it ships, ends as the project says, the coordinator picks its lead',
    )
  })

  it('says it as the workspace did where the workspace names no model its parts name', () => {
    expect(presetAbout(preset({ parts: { ...preset({}).parts, lead: 'claude/opus-5.5' } }))).toBe('as the workspace said it')
  })
})
