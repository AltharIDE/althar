import { describe, expect, it } from 'vitest'

import {
  appLinkIn,
  DRAFT_LINK_PROJECT,
  DRAFT_LINK_TEXT,
  draftLinkIn,
  draftLinkOf,
  TASK_LINK_LENGTH,
  taskLinkIn,
  taskLinkOf,
} from '../../src/projects/draftLinks'

describe('a link that drafts a task', () => {
  it('reads the project and the task, escaped as a browser or a script escapes them', () => {
    expect(draftLinkIn('althar://new?project=acme/api&text=Fix%20the%20retry%0A%0AIt%20loops.')).toEqual({
      kind: 'draft',
      project: 'acme/api',
      text: 'Fix the retry\n\nIt loops.',
    })
    expect(draftLinkIn('althar://new/?text=Fix+it&project=proj_1')).toEqual({ kind: 'draft', project: 'proj_1', text: 'Fix it' })
    // What else it says, as a link that would start, pick an agent or a model, is never read.
    expect(draftLinkIn('althar://new?project=p&text=t&start=now&agent=x&model=y&when=now')).toEqual({
      kind: 'draft',
      project: 'p',
      text: 't',
    })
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
    const hidden = 'Fix it\u202Eexe.txt\u200B\u2066 \u0007and\u{E0041}\u{E0042} go'
    expect(draftLinkIn(draftLinkOf('p', hidden))).toEqual({ kind: 'draft', project: 'p', text: 'Fix itexe.txt and go' })
    // Its project too, which the window shows: reversed, `ipa/emca` would show as acme/api.
    expect(draftLinkIn('althar://new?project=%E2%80%AEipa%2Femca&text=Hi')).toEqual({ kind: 'draft', project: 'ipa/emca', text: 'Hi' })
    expect(draftLinkIn('althar://new?project=acme%2Fapi%0A%09proj_2')).toEqual({ kind: 'draft', project: 'acme/apiproj_2', text: '' })
  })

  it('refuses words a composer would do as a command rather than send', () => {
    for (const command of ['/model haiku', '/clear', '/interrupt\nnow', '/MODEL haiku', '/', '/the', '  /compact'])
      expect(draftLinkIn(draftLinkOf('p', command))).toEqual({ kind: 'refused', why: 'command' })
    for (const words of ['/api/users returns 500', '/etc/hosts is wrong', 'Run /compact once it ends', '/ is the root'])
      expect(draftLinkIn(draftLinkOf('p', words))).toEqual({ kind: 'draft', project: 'p', text: words })
  })

  it('refuses one that names no project, or says too much', () => {
    expect(draftLinkIn('althar://new?text=Fix%20it')).toEqual({ kind: 'refused', why: 'no-project' })
    expect(draftLinkIn('althar://new?project=%20%20&text=Fix%20it')).toEqual({ kind: 'refused', why: 'no-project' })
    expect(draftLinkIn(draftLinkOf('p', 'a'.repeat(DRAFT_LINK_TEXT)))).toMatchObject({ kind: 'draft' })
    expect(draftLinkIn(draftLinkOf('p', 'a'.repeat(DRAFT_LINK_TEXT + 1)))).toEqual({ kind: 'refused', why: 'too-long' })
    expect(draftLinkIn(draftLinkOf('p'.repeat(DRAFT_LINK_PROJECT + 1), 'Fix it'))).toEqual({ kind: 'refused', why: 'too-long' })
    expect(draftLinkIn(`althar://new?project=p&text=${'%E2%80%94'.repeat(50_000)}`)).toEqual({ kind: 'refused', why: 'too-long' })
    // Counted as a person counts them: an emoji is one character, however it is escaped.
    expect(draftLinkIn(draftLinkOf('p', '😀'.repeat(DRAFT_LINK_TEXT)))).toMatchObject({ kind: 'draft' })
    expect(draftLinkIn(draftLinkOf('p', '😀'.repeat(DRAFT_LINK_TEXT + 1)))).toEqual({ kind: 'refused', why: 'too-long' })
  })
})

const TASK = `task_${'a1'.repeat(16)}`
const PROJECT = `proj_${'0f'.repeat(16)}`

describe('a link that opens a task', () => {
  it('reads the task and its project, as the link Copy link makes', () => {
    expect(taskLinkIn(taskLinkOf(TASK, PROJECT))).toEqual({ kind: 'task', task: TASK, project: PROJECT })
    expect(taskLinkIn(`althar://task?id=${TASK}&project=${PROJECT}`)).toEqual({ kind: 'task', task: TASK, project: PROJECT })
    expect(taskLinkIn(` ALTHAR://task/?project=${PROJECT}&id=${TASK} `)).toEqual({ kind: 'task', task: TASK, project: PROJECT })
    // Its project is only the way on where the task isn't found, so a link without one still opens the task.
    expect(taskLinkIn(`althar://task?id=${TASK}`)).toEqual({ kind: 'task', task: TASK, project: null })
    expect(appLinkIn(taskLinkOf(TASK, PROJECT))).toEqual({ kind: 'task', task: TASK, project: PROJECT })
    expect(appLinkIn('althar://new?project=p&text=t')).toEqual({ kind: 'draft', project: 'p', text: 't' })
  })

  it('leaves any other address alone: another scheme, the phone’s pairing link, a draft, a page', () => {
    for (const other of [
      `https://althar.ai/task?id=${TASK}`,
      `http://task?id=${TASK}`,
      'althar://pair#1.abc',
      `althar://tasks?id=${TASK}`,
      `althar://task/other?id=${TASK}`,
      `althar://new?project=${PROJECT}`,
    ])
      expect(taskLinkIn(other)).toBeNull()
    expect(taskLinkIn('not a link')).toBeNull()
    expect(appLinkIn('althar://pair#1.abc')).toBeNull()
  })

  it('refuses a link with anything in it but the two ids, said once', () => {
    const unreadable = { kind: 'task-refused', why: 'unreadable' }
    for (const given of [
      `althar://task?id=${TASK}&project=${PROJECT}&text=Fix%20it`,
      `althar://task?id=${TASK}&project=${PROJECT}&start=now`,
      `althar://task?id=${TASK}&id=${TASK}`,
      `althar://task?id=${TASK}#comment`,
      'althar://task',
      'althar://task?project=' + PROJECT,
      'althar://task?id=task_1',
      `althar://task?id=${TASK}x`,
      `althar://task?id=${TASK.toUpperCase()}`,
      `althar://task?id=${TASK}&project=acme/api`,
      `althar://task?id=${PROJECT}`,
      `althar://task?id=%E2%80%AE${TASK}`,
    ])
      expect(taskLinkIn(given), given).toEqual(unreadable)
  })

  it('refuses a link longer than two ids need, before reading it', () => {
    expect(taskLinkIn(`althar://task?id=${TASK}&project=${PROJECT}&${'x'.repeat(TASK_LINK_LENGTH)}=1`)).toEqual({
      kind: 'task-refused',
      why: 'too-long',
    })
    expect(taskLinkIn(`althar://task?id=${TASK}&project=${PROJECT}`)!.kind).toBe('task')
  })
})
