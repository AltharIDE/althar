import { describe, expect, it } from 'vitest'

import { DRAFT_LINK_PROJECT, DRAFT_LINK_TEXT, draftLinkIn, draftLinkOf } from '../../src/projects/draftLinks'

describe('a link that drafts a task', () => {
  it('reads the project and the task, escaped as a browser or a script escapes them', () => {
    expect(draftLinkIn('althar://new?project=acme/api&text=Fix%20the%20retry%0A%0AIt%20loops.')).toEqual({
      kind: 'draft',
      project: 'acme/api',
      text: 'Fix the retry\n\nIt loops.',
    })
    expect(draftLinkIn('althar://new/?text=Fix+it&project=proj_1')).toEqual({ kind: 'draft', project: 'proj_1', text: 'Fix it' })
    expect(draftLinkIn(' ALTHAR://new?project=https%3A%2F%2Fgithub.com%2Facme%2Fapi ')).toEqual({
      kind: 'draft',
      project: 'https://github.com/acme/api',
      text: '',
    })
    const written = 'Add a “retry” — 3 times, C++ & 50% off\r\nthen\tstop 👩‍💻 می‌خواهم'
    expect(draftLinkIn(draftLinkOf('acme/api', written))).toEqual({
      kind: 'draft',
      project: 'acme/api',
      text: 'Add a “retry” — 3 times, C++ & 50% off\nthen\tstop 👩‍💻 می‌خواهم',
    })
  })

  it('leaves any other address alone: the phone’s pairing link, a page, another app’s', () => {
    for (const other of [
      'althar://pair#1.abc',
      'althar://newer?project=p',
      'althar://new/other?project=p',
      'https://althar.ai/new?project=p',
    ])
      expect(draftLinkIn(other)).toBeNull()
    expect(draftLinkIn('not a link')).toBeNull()
  })

  it('takes out what would show the person one thing and say another', () => {
    const hidden = 'Fix it‮exe.txt​⁦ \u0007and\u{E0041}\u{E0042} go'
    expect(draftLinkIn(draftLinkOf('p', hidden))).toEqual({ kind: 'draft', project: 'p', text: 'Fix itexe.txt and go' })
  })

  it('refuses one that names no project, or says too much', () => {
    expect(draftLinkIn('althar://new?text=Fix%20it')).toEqual({ kind: 'refused', why: 'no-project' })
    expect(draftLinkIn('althar://new?project=%20%20&text=Fix%20it')).toEqual({ kind: 'refused', why: 'no-project' })
    expect(draftLinkIn(draftLinkOf('p', 'a'.repeat(DRAFT_LINK_TEXT)))).toMatchObject({ kind: 'draft' })
    expect(draftLinkIn(draftLinkOf('p', 'a'.repeat(DRAFT_LINK_TEXT + 1)))).toEqual({ kind: 'refused', why: 'too-long' })
    expect(draftLinkIn(draftLinkOf('p'.repeat(DRAFT_LINK_PROJECT + 1), 'Fix it'))).toEqual({ kind: 'refused', why: 'too-long' })
    expect(draftLinkIn(`althar://new?project=p&text=${'%E2%80%94'.repeat(30_000)}`)).toEqual({ kind: 'refused', why: 'too-long' })
  })
})
