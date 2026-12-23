import { assert, describe, it } from '@effect/vitest'

import { contentOf, storedOf } from '../../../src/store/threads/itemContent'
import { itemOf } from '../../../src/read/queries/items'

const saved = (kind: string, content: unknown) =>
  itemOf({
    id: 'stored-item',
    sequence: 7,
    kind,
    content: JSON.stringify(content),
    agentId: null,
    inputState: null,
    disposition: null,
    decision: null,
    createdAt: '2026-10-01T10:00:00.000Z',
  })

describe('thread entries kept by earlier versions', () => {
  it('keeps the refusal on the tool and the preset on its card without duplicating their old notices', () => {
    const notice = { source: 'runtime', severity: 'info' }
    assert.isUndefined(saved('notice', { ...notice, title: 'Resumed after a rejection.' }))
    assert.isUndefined(saved('notice', { ...notice, title: 'Consider Change', offer: { kind: 'preset', name: 'Change' } }))
    assert.isUndefined(
      saved('notice', {
        ...notice,
        title: 'Denied the call',
        description: 'By the coordinator: did not fit the brief.',
        about: 'permission',
      }),
    )
    assert.strictEqual(saved('notice', { ...notice, title: 'Denied the request', description: 'The repository declined.' })?.kind, 'notice')
    assert.strictEqual(
      saved('notice', { ...notice, title: 'Denied team access', description: 'By the coordinator: original message.', about: 'access' })
        ?.kind,
      'notice',
    )
  })

  it('reads the canvas’s first version from before its version was recorded, and an artifact still waiting for its first drawing', () => {
    const canvas = { canvasId: 'canvas-1', name: 'flow', title: 'Checkout flow', canvasKind: 'mermaid', action: 'opened' }
    assert.deepInclude(saved('canvas', canvas)?.content, { version: 1, canvasKind: 'mermaid', action: 'opened' })
    // Nor the file it draws first: the window then knows it by its kind alone.
    assert.notProperty(saved('canvas', canvas)?.content, 'entry')
    const related = { taskId: 'task-1', threadId: 'thread-1', projectId: 'project-1', title: 'Checkout flow' }
    assert.deepStrictEqual(saved('artifact', related)?.content, { ...related, version: null })
    assert.deepStrictEqual(saved('artifact', { ...related, version: 2 })?.content, { ...related, version: 2 })
  })

  it('reads a field kept of another shape as absent, an entry of a list that doesn’t read as left out, and content that isn’t an object as empty', () => {
    const call = saved('tool_call', {
      title: 'Run the tests',
      kind: 3,
      status: 'completed',
      exit: '1',
      locations: [{ path: 'src/a.ts', line: 2 }, null, { line: 4 }],
    })
    assert.deepInclude(call?.content, {
      title: 'Run the tests',
      toolKind: 'other',
      status: 'completed',
      exit: null,
      locations: [{ path: 'src/a.ts', line: 2 }],
    })
    const step = saved('step_result', { step: 'review', round: '2', summary: 'Fine.', verdict: 'pass', model: 7 })
    assert.deepInclude(step?.content, { step: 'review', round: 0, summary: 'Fine.', verdict: 'pass' })
    assert.notProperty(step?.content, 'model')
    assert.deepInclude(saved('notice', { source: 'runtime', severity: 'loud', title: 'Merged.', description: 5 })?.content, {
      source: 'runtime',
      severity: 'info',
      title: 'Merged.',
      description: null,
    })
    assert.deepInclude(saved('run', { launchId: 'launch-1', command: 'bun dev', ended: 'soon' })?.content, {
      launchId: 'launch-1',
      command: 'bun dev',
      ended: null,
    })
    assert.deepInclude(saved('agent_message', 'Said.')?.content, { text: '', pictures: [], files: [] })
  })

  it('writes back as it was kept what it read otherwise, unless its writer changes it', () => {
    const kept = {
      title: 'Run the tests',
      kind: 'execute',
      status: 'in_progress',
      exit: '1',
      locations: [{ path: 'src/a.ts', line: '3' }, 5],
      skill: { names: ['testing', 2], reported: true },
      cut: ['output', 1],
    }
    const read = contentOf('tool_call', JSON.stringify(kept)) ?? {}
    // Read as the old readers read it: a list without what isn't a name.
    assert.deepInclude(read, { skill: { names: ['testing'], reported: true }, cut: ['output'], locations: [{ path: 'src/a.ts' }] })
    assert.notProperty(read, 'exit')
    assert.deepStrictEqual(JSON.parse(storedOf('tool_call', { ...read, status: 'completed' })), { ...kept, status: 'completed' })
    assert.deepInclude(JSON.parse(storedOf('tool_call', { ...read, cut: ['input'] })), { cut: ['input'], exit: '1' })
  })

  it('keeps explicit answers, a subagent’s model and the skills a call reported using', () => {
    assert.deepInclude(saved('agent_message', { text: 'Answer', answer: true })?.content, { text: 'Answer', answer: true })
    assert.deepInclude(saved('agent_thought', { text: 'Still thinking', answer: false })?.content, {
      text: 'Still thinking',
      answer: false,
    })
    const item = saved('tool_call', {
      title: 'Read the design notes',
      skill: { names: ['design', 'accessibility'], reported: true },
      subAgent: { label: 'Read UI decisions', type: 'research', model: 'large', said: 'Read the notes.' },
    })
    assert.deepInclude(item?.content, {
      skill: { names: ['design', 'accessibility'], reported: true },
      subAgent: { label: 'Read UI decisions', type: 'research', model: 'large', said: 'Read the notes.' },
    })
    assert.notProperty(saved('tool_call', { skill: { names: [] } })?.content, 'skill')
  })
})
