import type { Picture, ThreadItem } from '@althar/contracts'
import { ToolKind, ToolState } from '@althar/ui/foundations'
import { describe, expect, it } from 'vitest'

import {
  bytesText,
  editorPath,
  handedBy,
  documentVersions,
  isTable,
  kindOf,
  linesOf,
  LINES_SHOWN,
  NOTHING_HANDED,
  outputsCaughtUp,
  ranOf,
  shownPath,
  wholePath,
  withOutput,
} from '../../../../src/renderer/shared/items/handed'
import { blocksOf } from '../../../../src/renderer/shared/thread/thread'
import { items } from '../../../fixtures'

const at = () => 'just now'
const DIGEST = 'a'.repeat(64)
const OTHER = 'b'.repeat(64)

const picture = (overrides: Partial<Picture> = {}): Picture => ({
  digest: DIGEST,
  mediaType: 'image/png',
  bytes: 212 * 1024,
  width: 1440,
  height: 900,
  name: null,
  unkept: null,
  ...overrides,
})

const turnOf = (thread: ReadonlyArray<ThreadItem>, turnRunning = false, outputs = new Map()) => {
  const turn = blocksOf({ items: thread, turnRunning, worktree: '/w/kestrel', outputs }, new Map(), at).find(
    (block) => block.kind === 'turn',
  )
  if (turn?.kind !== 'turn') throw new Error('Expected a turn')
  return turn
}

describe('what a turn hands back', () => {
  it('gathers its pictures once each, in order, at their smaller and full size, named by what made them', () => {
    const turn = turnOf([
      items.tool({ title: 'Read assets/logo.png', locations: [{ path: '/w/kestrel/assets/logo.png' }], pictures: [picture()] }),
      items.tool({
        title: 'browser_take_screenshot',
        toolKind: 'other',
        pictures: [picture(), picture({ digest: OTHER, name: 'after.png' })],
      }),
      items.hands('Before and after.', { pictures: [picture({ digest: null, unkept: 'too_large', width: null, height: null })] }),
    ])
    expect(turn.handed.pictures).toEqual([
      {
        id: DIGEST,
        name: 'logo.png',
        src: `althar-picture://shot/${DIGEST}`,
        thumb: `althar-picture://shot/${DIGEST}?w=1120`,
        meta: '1440 × 900 · 212 KB',
        width: 1440,
        height: 900,
      },
      expect.objectContaining({ id: OTHER, name: 'after.png' }),
      // One that wasn't kept says why, and doesn't open.
      { id: expect.stringContaining(':0'), name: 'Image 3', status: 'failed', meta: 'Not kept: larger than 20 MB' },
    ])
  })

  it('cards the markdown documents it wrote or pointed at, and other files it pointed at, but not files written in passing', () => {
    const turn = turnOf([
      items.tool({
        title: 'Write docs/plan.md',
        toolKind: 'edit',
        files: [
          { path: '/w/kestrel/docs/plan.md', how: 'wrote', mediaType: null, bytes: null, title: null },
          { path: '/w/kestrel/src/new.ts', how: 'wrote', mediaType: null, bytes: null, title: null },
        ],
      }),
      // A write that was declined wrote nothing.
      items.tool({
        title: 'Write docs/denied.md',
        toolKind: 'edit',
        declined: true,
        status: 'failed',
        files: [{ path: '/w/kestrel/docs/denied.md', how: 'wrote', mediaType: null, bytes: null, title: null }],
      }),
      items.hands('Here.', {
        files: [
          { path: 'file:///w/kestrel/report.csv', how: 'linked', mediaType: 'text/csv', bytes: 48 * 1024, title: null },
          { path: '/w/kestrel/docs/plan.md', how: 'linked', mediaType: 'text/markdown', bytes: null, title: null },
          { path: '/elsewhere/notes', how: 'linked', mediaType: null, bytes: null, title: null },
        ],
      }),
    ])
    expect(turn.handed.documents.map((file) => [file.shown, file.kind])).toEqual([['docs/plan.md', 'Markdown']])
    expect(turn.handed.files.map((file) => [file.shown, file.kind, file.size])).toEqual([
      ['report.csv', 'CSV', '48 KB'],
      ['/elsewhere/notes', 'File', null],
    ])
  })

  it('ignores an agent’s own markdown outside the task, keeps a worktree document, and shows one it pointed at there as a plain file', () => {
    const memory = '/Users/me/.claude/projects/-Users-me-app/memory/value-before-layout.md'
    const mention = (path: string, how: 'wrote' | 'linked') => ({ path, how, mediaType: null, bytes: null, title: null })
    const turn = turnOf([
      items.tool({
        title: 'Write memory',
        toolKind: 'edit',
        files: [mention(memory, 'wrote'), mention('/Users/me/.codex/memories/a.md', 'wrote'), mention('/w/kestrel/docs/plan.md', 'wrote')],
      }),
      items.hands('Notes are at the link.', { files: [mention(memory, 'linked')] }),
    ])
    expect(turn.handed.documents.map((file) => file.shown)).toEqual(['docs/plan.md'])
    // Pointed at from outside: a plain file with no way to open it, never a document card that fails to read.
    expect(turn.handed.files.map((file) => [file.shown, file.local])).toEqual([[memory, null]])
    expect(handedBy([{ id: 'p', pictures: [], files: [mention(memory, 'wrote')] }], '/w/kestrel')).toBe(NOTHING_HANDED)
  })

  it('hands back nothing for a turn that only worked', () => {
    expect(turnOf([items.tool(), items.says('Done.')]).handed).toBe(NOTHING_HANDED)
    expect(handedBy([], null)).toBe(NOTHING_HANDED)
  })
})

describe('a command in its tool call', () => {
  it('streams while it runs, says how much it printed once it ended, and is nothing for a call that isn’t one', () => {
    const running = items.tool({ title: 'npm test', toolKind: 'execute', status: 'in_progress', command: 'npm test' })
    const streamed = new Map([[running.id, { text: ' ✓ a\n ✓ b', dropped: 3 }]])
    const part = turnOf([running], true, streamed).parts[0]
    expect(part).toMatchObject({
      kind: 'tool',
      state: ToolState.Running,
      ran: { kind: 'running', text: ' ✓ a\n ✓ b', dropped: 3 },
    })
    // Before its first line, the cursor waits.
    expect(turnOf([running], true).parts[0]).toMatchObject({ ran: { kind: 'running', text: '', dropped: 0 } })
    const ended = items.tool({
      title: 'npm test',
      toolKind: 'execute',
      status: 'failed',
      output: { kept: true, lines: 2, bytes: 10, dropped: 0, error: null },
      exit: 1,
    })
    expect(turnOf([ended]).parts[0]).toMatchObject({ ran: { kind: 'ended', output: { lines: 2 } }, exit: 1, state: ToolState.Failed })
    // A read isn't a command; nor is a command from before output was kept, once it ended.
    expect(ranOf({ toolKind: 'read', output: null }, ToolState.Running, undefined)).toBeNull()
    expect(ranOf({ toolKind: 'execute', output: null }, ToolState.Done, undefined)).toBeNull()
    // Output heard for a call of another kind still streams.
    expect(ranOf({ toolKind: 'other', output: null }, ToolState.Running, { text: 'x', dropped: 0 })).toEqual({
      kind: 'running',
      text: 'x',
      dropped: 0,
    })
  })

  it('shows its last lines, those before them a click away', () => {
    const many = Array.from({ length: 30 }, (_, i) => `line ${i + 1}`).join('\n')
    const { lines, earlier } = linesOf(`${many}\n`)
    expect(lines).toHaveLength(LINES_SHOWN)
    expect(lines.at(-1)).toBe('line 30')
    expect(earlier).toHaveLength(30 - LINES_SHOWN)
    expect(linesOf('one')).toEqual({ lines: ['one'], earlier: [] })
    expect(linesOf('')).toEqual({ lines: [], earlier: [] })
  })

  it('keeps a command’s output so far until the store has it whole', () => {
    const running = items.tool({ toolKind: 'execute', status: 'in_progress' })
    const outputs = withOutput(new Map(), { itemId: running.id, text: 'a', dropped: 0 })
    expect(outputsCaughtUp(outputs, [running])).toBe(outputs)
    const ended = {
      ...running,
      content: { ...running.content, output: { kept: true, lines: 1, bytes: 1, dropped: 0, error: null } },
    } as ThreadItem
    expect(outputsCaughtUp(outputs, [ended, items.says('x')]).size).toBe(0)
  })
})

describe('files, as people read them', () => {
  it('names paths from the worktree, kinds from their names, and sizes in words', () => {
    expect(shownPath('/w/kestrel/docs/a.md', '/w/kestrel')).toBe('docs/a.md')
    expect(shownPath('file:///w/kestrel/docs/a%20b.md', '/w/kestrel')).toBe('docs/a b.md')
    expect(shownPath('/elsewhere/a.md', '/w/kestrel')).toBe('/elsewhere/a.md')
    expect(shownPath('docs/a.md', null)).toBe('docs/a.md')
    expect([kindOf('a.md'), kindOf('a.MDX'), kindOf('a.parquet'), kindOf('Makefile')]).toEqual(['Markdown', 'MDX', 'PARQUET', 'File'])
    expect([kindOf('a.csv'), kindOf('a.TSV')]).toEqual(['CSV', 'TSV'])
    expect([isTable('a.csv'), isTable('b.TSV'), isTable('c.csv.md'), isTable('csv')]).toEqual([true, true, false, false])
    expect([bytesText(512), bytesText(2048), bytesText(3.5 * 1024 * 1024)]).toEqual(['512 B', '2 KB', '3.5 MB'])
  })

  it('knows a file by its whole path, wherever it was named from', () => {
    expect(wholePath('docs/a.md', '/w/kestrel')).toBe('/w/kestrel/docs/a.md')
    expect(wholePath('file:///t/web/a%20b.md', '/w/kestrel')).toBe('/t/web/a b.md')
    expect(wholePath('/t/web/c.md', null)).toBe('/t/web/c.md')
    expect(wholePath('docs/a.md', null)).toBe('docs/a.md')
  })

  it('opens a file in the editor by its whole path, only inside the task’s folder, where its worktrees are', () => {
    expect(editorPath('docs/a.md', '/t/kestrel/task/api')).toBe('/t/kestrel/task/api/docs/a.md')
    // Another of the task's repositories is beside the first, in the same folder.
    expect(editorPath('/t/kestrel/task/web/b.md', '/t/kestrel/task/api')).toBe('/t/kestrel/task/web/b.md')
    expect(editorPath('file:///t/kestrel/task/web/c%20d.md', '/t/kestrel/task/api')).toBe('/t/kestrel/task/web/c d.md')
    expect(editorPath('/elsewhere/e.md', '/t/kestrel/task/api')).toBeNull()
    expect(editorPath('docs/a.md', null)).toBeNull()
    expect(editorPath('a.md', 'api')).toBeNull()
  })

  it('reads a path of Windows’ as any other', () => {
    const api = 'D:\\t\\kestrel\\task\\api'
    expect(shownPath('D:\\t\\kestrel\\task\\api\\docs\\a.pdf', api)).toBe('docs/a.pdf')
    expect(shownPath('file:///D:/t/kestrel/task/api/a%20b.pdf', api)).toBe('a b.pdf')
    expect(shownPath('docs\\a.pdf', api)).toBe('docs/a.pdf')
    expect(wholePath('docs/a.pdf', api)).toBe('D:/t/kestrel/task/api/docs/a.pdf')
    expect(wholePath('C:\\tmp\\a.pdf', api)).toBe('C:/tmp/a.pdf')
    expect(editorPath('D:\\t\\kestrel\\task\\web\\b.md', api)).toBe('D:/t/kestrel/task/web/b.md')
    expect(editorPath('C:\\tmp\\a.pdf', api)).toBeNull()
    // Elsewhere a name may hold one.
    expect(shownPath('/w/kestrel/a\\b.md', '/w/kestrel')).toBe('a\\b.md')
  })

  it('knows what each document was last changed by: a call that named it, or any command that ended', () => {
    const versionOf = documentVersions(
      [
        { kind: 'tool', id: 'one', state: ToolState.Done, toolKind: ToolKind.Edit, touches: ['/w/kestrel/docs/a.md'] },
        { kind: 'message', id: 'two' },
        { kind: 'tool', id: 'three', state: ToolState.Running, toolKind: ToolKind.Edit, touches: ['docs/a.md', '/w/kestrel/b.ts'] },
        // A command that ended may have rewritten anything; one still running, or refused, nothing yet.
        { kind: 'tool', id: 'four', state: ToolState.Failed, toolKind: ToolKind.Run, touches: [] },
        { kind: 'tool', id: 'five', state: ToolState.Running, toolKind: ToolKind.Run },
        { kind: 'tool', id: 'six', state: ToolState.Declined, toolKind: ToolKind.Run },
      ],
      '/w/kestrel',
    )
    // By which file it is: its whole path.
    expect(versionOf('/w/kestrel/docs/a.md')).toBe('three:running four')
    expect(versionOf('/w/kestrel/b.ts')).toBe('three:running four')
    expect(versionOf('/w/kestrel/c.md')).toBe(' four')
    expect(documentVersions([], null)('/w/a.md')).toBe(' ')
  })
})

it('parts a Windows path at its backslashes', () => {
  const worktree = 'D:\\w\\fix-the-typo\\kestrel'
  expect(shownPath('D:\\w\\fix-the-typo\\kestrel\\docs\\a.md', worktree)).toBe('docs/a.md')
  expect(shownPath('file:///D:/w/fix-the-typo/kestrel/a%20b.md', worktree)).toBe('a b.md')
  expect(shownPath('C:\\else\\a.md', worktree)).toBe('C:/else/a.md')
  expect(wholePath('docs\\a.md', worktree)).toBe('D:/w/fix-the-typo/kestrel/docs/a.md')
  expect(editorPath('docs/a.md', worktree)).toBe('D:/w/fix-the-typo/kestrel/docs/a.md')
  expect(editorPath('C:\\else\\a.md', worktree)).toBeNull()
  // Elsewhere a backslash is a letter of a name.
  expect(shownPath('/w/a\\b.md', '/w')).toBe('a\\b.md')
})
