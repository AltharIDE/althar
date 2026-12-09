import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { ApiError, type Picture, type ThreadSnapshot } from '@althar/contracts'

import { useBoard } from '../../../../src/renderer/features/board/useBoard'
import { useConnections } from '../../../../src/renderer/features/connections/useConnections'
import { ProjectView } from '../../../../src/renderer/features/project/ProjectView'
import { useProject } from '../../../../src/renderer/features/project/useProject'
import { TaskView } from '../../../../src/renderer/features/task/TaskView'
import { useTask } from '../../../../src/renderer/features/task/useTask'
import { text as outputText } from '../../../../src/renderer/shared/thread/CommandOutput'
import { changed, coordinatorSnapshot, fakeClient, items, snapshot } from '../../../fixtures'
import { useSettingsOf, withServices } from '../../../render'

/*
 * What an agent hands back, on a task's screen: a command's output in its
 * tool call, streaming while it runs and read once opened after; the turn's
 * screenshots, which open in the lightbox; the document it wrote, read from
 * the worktree, which opens beside the thread; another file's card; and Copy
 * on what it said.
 */

function Task() {
  return <TaskView model={useTask('th1')} onBack={vi.fn()} />
}

function Coordinator() {
  return (
    <ProjectView
      model={useProject('p1')}
      board={useBoard('p1')}
      connections={useConnections()}
      settings={useSettingsOf('p1')}
      onTask={vi.fn()}
    />
  )
}

const session = {
  id: 'sc',
  agentId: 'claude-code',
  agentName: 'Claude Code',
  state: 'active',
  model: null,
  account: null,
  effort: null,
  models: [],
  turnRunning: false,
  turnStartedAt: null,
  turnEndedAt: null,
  held: true,
  context: null,
  background: [],
}

const picture = (digest: string, name: string | null = null): Picture => ({
  digest,
  mediaType: 'image/png',
  bytes: 1201,
  width: 480,
  height: 300,
  name,
  unkept: null,
})

const handing = (overrides: Partial<ThreadSnapshot> = {}) =>
  snapshot({
    items: [
      items.you('Check the page and write it up'),
      items.tool({
        title: 'npm test',
        toolKind: 'execute',
        command: 'npm test',
        status: 'completed',
        output: { kept: true, lines: 2, bytes: 40, dropped: 0, error: null },
        exit: 0,
      }),
      items.tool({
        title: 'npm run lint',
        toolKind: 'execute',
        command: 'npm run lint',
        status: 'failed',
        output: { kept: false, lines: 3, bytes: 60, dropped: 0, error: null },
        exit: 1,
      }),
      items.tool({ title: 'browser_take_screenshot', toolKind: 'other', pictures: [picture('a'.repeat(64), 'before.png')] }),
      items.tool({
        title: 'Write docs/notes.md',
        toolKind: 'edit',
        locations: [{ path: '/w/kestrel/docs/notes.md' }],
        files: [{ path: '/w/kestrel/docs/notes.md', how: 'wrote', mediaType: null, bytes: null, title: null }],
      }),
      items.hands('Here it is.\n\n| Endpoint | Budget |\n| --- | --: |\n| charges | 600 |', {
        pictures: [picture('b'.repeat(64), 'after.png')],
        files: [{ path: '/w/kestrel/report.csv', how: 'linked', mediaType: 'text/csv', bytes: 2048, title: null }],
      }),
    ],
    ...overrides,
  })

describe('what an agent hands back, on a task', () => {
  it('shows a command’s output in its tool call only once opened, its last lines and its end', async () => {
    const user = userEvent.setup()
    const { client } = fakeClient({ getThread: vi.fn(async () => handing()) })
    withServices(<Task />, client)
    await user.click(await screen.findByRole('button', { name: /orked (for )?\d/ }))
    expect(client.readOutput).not.toHaveBeenCalled()
    await user.click(screen.getByRole('button', { name: /Ran npm test/ }))
    expect(await screen.findByText(/refunds\/router/)).toBeTruthy()
    expect(client.readOutput).toHaveBeenCalledWith({ threadId: 'th1', itemId: expect.any(String) })
    // What wasn't kept says so; its exit shows on the row, as a failure does.
    await user.click(screen.getByRole('button', { name: /Ran npm run lint/ }))
    expect(await screen.findByText(outputText.notKept)).toBeTruthy()
    expect(screen.getByText('exit 1')).toBeTruthy()
  })

  it('shows what a stopped command printed, and what the tool said of it after', async () => {
    const user = userEvent.setup()
    const stopped = snapshot({
      items: [
        items.you('Build it'),
        items.tool({
          title: 'npm run build',
          toolKind: 'execute',
          command: 'npm run build',
          status: 'failed',
          output: { kept: true, lines: 2, bytes: 30, dropped: 0, error: 'Tool execution aborted' },
          exit: null,
        }),
      ],
    })
    const { client } = fakeClient({
      getThread: vi.fn(async () => stopped),
      readOutput: vi.fn(async () => ({ text: 'compiling\nwarning: unused import\n', dropped: 0 })),
    })
    withServices(<Task />, client)
    await user.click(await screen.findByRole('button', { name: /orked (for )?\d/ }))
    await user.click(screen.getByRole('button', { name: /Ran npm run build/ }))
    expect(await screen.findByText('warning: unused import')).toBeTruthy()
    expect(screen.getByText('Tool execution aborted')).toBeTruthy()
  })

  it('says why what a command printed couldn’t be read', async () => {
    const user = userEvent.setup()
    const { client } = fakeClient({
      getThread: vi.fn(async () => handing()),
      readOutput: vi.fn(async () => Promise.reject(new ApiError({ reason: 'NotFound', message: "That output isn't there any more." }))),
    })
    withServices(<Task />, client)
    await user.click(await screen.findByRole('button', { name: /orked (for )?\d/ }))
    await user.click(screen.getByRole('button', { name: /Ran npm test/ }))
    expect(await screen.findByText("That output isn't there any more.")).toBeTruthy()
  })

  it('streams a running command’s output into its tool call, open, as it comes', async () => {
    const run = items.tool({ title: 'npm test', toolKind: 'execute', command: 'npm test', status: 'in_progress' })
    const base = snapshot({ items: [items.you('Run it'), run] })
    const live = { ...base, session: base.session === null ? null : { ...base.session, turnRunning: true } }
    const { client, emit } = fakeClient({ getThread: vi.fn(async () => live) })
    withServices(<Task />, client)
    await screen.findByRole('button', { name: /Working for / })
    await userEvent.click(screen.getByRole('button', { name: /Working for / }))
    act(() => emit({ _tag: 'Output', threadId: 'th1', itemId: run.id, text: ' ✓ charges/limit (14)\n ⋯ webhooks', dropped: 0 }))
    expect(await screen.findByText(/charges\/limit/)).toBeTruthy()
    expect(screen.getByText(/⋯ webhooks/)).toBeTruthy()
    // Another thread's output isn't this one's.
    act(() => emit({ _tag: 'Output', threadId: 'th2', itemId: run.id, text: 'elsewhere', dropped: 0 }))
    expect(screen.queryByText('elsewhere')).toBeNull()
  })

  it('reads what a running command printed before the window looked, until more streams in', async () => {
    const run = items.tool({ title: 'npm run dev', toolKind: 'execute', command: 'npm run dev', status: 'in_progress' })
    const base = snapshot({ items: [items.you('Start it'), run] })
    const live = { ...base, session: base.session === null ? null : { ...base.session, turnRunning: true } }
    const { client, emit } = fakeClient({
      getThread: vi.fn(async () => live),
      readOutput: vi.fn(async () => ({ text: 'ready in 12 ms\n', dropped: 0 })),
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: /Working for / }))
    expect(await screen.findByText(/ready in 12 ms/)).toBeTruthy()
    expect(client.readOutput).toHaveBeenCalledWith({ threadId: 'th1', itemId: run.id })
    act(() => emit({ _tag: 'Output', threadId: 'th1', itemId: run.id, text: 'ready in 12 ms\nlistening on 4000\n', dropped: 0 }))
    expect(await screen.findByText(/listening on 4000/)).toBeTruthy()
  })

  it('reads a running command’s output again whenever the watch starts again, though it had heard some', async () => {
    const run = items.tool({ title: 'npm run dev', toolKind: 'execute', command: 'npm run dev', status: 'in_progress' })
    const base = snapshot({ items: [items.you('Start it'), run] })
    const live = { ...base, session: base.session === null ? null : { ...base.session, turnRunning: true } }
    const readOutput = vi.fn().mockResolvedValue({ text: 'ready\n', dropped: 0 })
    const { client, emit, rewatch } = fakeClient({ getThread: vi.fn(async () => live), readOutput })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: /Working for / }))
    expect(await screen.findByText(/^ready$/)).toBeTruthy()
    act(() => emit({ _tag: 'Output', threadId: 'th1', itemId: run.id, text: 'ready\ncompiled\n', dropped: 0 }))
    expect(await screen.findByText(/^compiled$/)).toBeTruthy()
    // The watch broke while it printed more, then went quiet: listening again, it reads what it missed.
    readOutput.mockResolvedValue({ text: 'ready\ncompiled\nlistening on 4000\n', dropped: 0 })
    act(() => rewatch())
    expect(await screen.findByText(/^listening on 4000$/)).toBeTruthy()
  })

  it('keeps what it heard over a read that began before it', async () => {
    const run = items.tool({ title: 'npm run dev', toolKind: 'execute', command: 'npm run dev', status: 'in_progress' })
    const base = snapshot({ items: [items.you('Start it'), run] })
    const live = { ...base, session: base.session === null ? null : { ...base.session, turnRunning: true } }
    let answer: (value: { text: string; dropped: number }) => void = () => {}
    const readOutput = vi.fn(() => new Promise<{ text: string; dropped: number }>((resolve) => (answer = resolve)))
    const { client, emit } = fakeClient({ getThread: vi.fn(async () => live), readOutput })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: /Working for / }))
    await waitFor(() => expect(readOutput).toHaveBeenCalled())
    act(() => emit({ _tag: 'Output', threadId: 'th1', itemId: run.id, text: 'older\nnewer\n', dropped: 0 }))
    expect(await screen.findByText(/^newer$/)).toBeTruthy()
    // The read answers late, with less: what was heard after it began stands.
    await act(async () => answer({ text: 'older\n', dropped: 0 }))
    expect(screen.getByText(/^newer$/)).toBeTruthy()
  })

  it('opens what the lead shows large in the lightbox, focus coming back, and what it looked at small under the step that read it', async () => {
    const user = userEvent.setup()
    const { client } = fakeClient({ getThread: vi.fn(async () => handing()) })
    withServices(<Task />, client)
    // What it means the person to see stands with what it said, large.
    const open = await screen.findByRole('button', { name: 'View after.png full size' })
    expect(within(open).getByRole('img', { name: 'after.png' }).getAttribute('src')).toBe(`althar-picture://shot/${'b'.repeat(64)}?w=1120`)
    await user.click(open)
    const dialog = await screen.findByRole('dialog', { name: 'after.png' })
    expect(within(dialog).getByRole('img', { name: 'after.png' }).getAttribute('src')).toBe(`althar-picture://shot/${'b'.repeat(64)}`)
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    await waitFor(() => expect(document.activeElement).toBe(open))
    // What it looked at as it worked stays with its work, under the step.
    expect(screen.queryByRole('button', { name: 'View before.png full size' })).toBeNull()
    await user.click(screen.getByRole('button', { name: /^Worked/ }))
    await user.click(await screen.findByRole('button', { name: 'View before.png full size' }))
    expect(await screen.findByRole('dialog', { name: 'before.png' })).toBeTruthy()
  })

  it('reads the document the lead wrote from its worktree, and opens it beside the thread', async () => {
    const user = userEvent.setup()
    const { client } = fakeClient({ getThread: vi.fn(async () => handing()) })
    withServices(<Task />, client)
    const card = await screen.findByRole('article', { name: 'notes.md' })
    expect(await within(card).findByText(/Refunds share the partner budget/)).toBeTruthy()
    expect(client.readDocument).toHaveBeenCalledWith({ threadId: 'th1', path: '/w/kestrel/docs/notes.md' })
    await user.click(within(card).getByRole('button', { name: 'Open in editor' }))
    expect(client.openInEditor).toHaveBeenLastCalledWith(expect.objectContaining({ path: '/w/kestrel/docs/notes.md' }))
    await user.click(within(card).getByRole('button', { name: 'Read in the panel' }))
    const panel = await screen.findByRole('complementary', { name: 'notes.md' })
    expect(within(panel).getByText('docs/notes.md')).toBeTruthy()
    // It opens in the editor files open in, at the file.
    await user.click(within(panel).getByRole('button', { name: 'Open in editor' }))
    expect(client.openInEditor).toHaveBeenCalledWith(expect.objectContaining({ path: '/w/kestrel/docs/notes.md' }))
    await user.click(within(panel).getByRole('button', { name: /Close the panel/ }))
    await waitFor(() => expect(screen.queryByRole('complementary', { name: 'notes.md' })).toBeNull())
  })

  /** A card for a markdown file written at `written`, which the task's place names `named`; it links to the guide beside it. */
  const changedDocument = async (written: string, named: string, others: ReadonlyArray<string> = []) => {
    const user = userEvent.setup()
    const folder = named.slice(0, named.lastIndexOf('/'))
    const readDocument = vi.fn(async ({ path }: { path: string }) => ({
      path,
      body: '# Notes\n\nRefunds share the partner budget, see [the guide](guide.md).\n',
      bytes: 60,
      lines: 3,
    }))
    const getFileDiff = vi.fn(async ({ path }: { path: string }) => ({
      file: { path, from: null, status: 'modified' as const, add: 1, del: 1, binary: false, uncommitted: false },
      lines: [
        { kind: 'hunk' as const, text: '@@ -1,3 +1,3 @@' },
        { kind: 'context' as const, old: 1, new: 1, text: '# Notes' },
        { kind: 'context' as const, old: 2, new: 2, text: '' },
        { kind: 'removed' as const, old: 3, text: 'Refunds are paid by hand.' },
        { kind: 'added' as const, new: 3, text: 'Refunds share the partner budget, see [the guide](guide.md).' },
      ],
      truncated: false,
      whole: true,
    }))
    const fileFound = (name: string, path: string, changed: { add: number; del: number } | null) => ({
      kind: 'file' as const,
      name,
      path,
      byName: false,
      bytes: 20,
      lines: 3,
      content: 'text' as const,
      changed,
      since: null,
    })
    const findCode = vi.fn(async ({ messages }: { messages: ReadonlyArray<{ readonly names: ReadonlyArray<string> }> }) => ({
      place: {
        kind: 'task' as const,
        repositories: [
          { slug: 'kestrel', name: 'kestrel', branch: 'althar/retry-the-checkout' },
          ...others.map((slug) => ({ slug, name: slug, branch: 'althar/retry-the-checkout' })),
        ],
      },
      messages: messages.map((message) => ({
        found: message.names.flatMap((name) =>
          name === written
            ? [fileFound(name, named, { add: 1, del: 1 })]
            : name === `${folder}/guide.md`
              ? [fileFound(name, name, null)]
              : [],
        ),
      })),
    }))
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        snapshot({
          items: [
            items.you('Write it up'),
            items.hands('Here it is.', { files: [{ path: written, how: 'wrote', mediaType: null, bytes: null, title: null }] }),
          ],
        }),
      ),
      readDocument,
      getFileDiff,
      findCode,
      readCode: vi.fn(async ({ path }: { path: string }) => ({ path, text: '# The guide\n', from: 1, total: 1, cut: false })),
    })
    withServices(<Task />, client)
    const card = await screen.findByRole('article', { name: 'notes.md' })
    await user.click(await within(card).findByRole('button', { name: 'Read in the panel' }))
    const panel = await screen.findByRole('complementary', { name: 'notes.md' })
    return { user, panel, getFileDiff, findCode }
  }

  it('opens a changed markdown document with its change marked, its source a key away, and a file it links to on top of it', async () => {
    const { user, panel, getFileDiff } = await changedDocument('/w/kestrel/docs/notes.md', 'docs/notes.md')
    // What the task changed in it, marked on the page.
    expect(await within(panel).findByRole('group', { name: 'Added' })).toBeTruthy()
    expect(within(panel).getByRole('group', { name: 'Removed' }).textContent).toContain('Refunds are paid by hand.')
    expect(getFileDiff).toHaveBeenCalledWith({ taskId: 't1', path: 'docs/notes.md' })
    // Source is a key away, and is what the task changed, as a diff; the page is another key.
    await user.keyboard('m')
    await waitFor(() =>
      expect(
        within(panel)
          .getByRole('radio', { name: /Source/ })
          .getAttribute('aria-checked'),
      ).toBe('true'),
    )
    expect(within(panel).queryByRole('group', { name: 'Added' })).toBeNull()
    expect(panel.textContent).toContain('Refunds are paid by hand.')
    await user.keyboard('m')
    // A file it links to opens in the panel on top of it, from the document's folder, with Back.
    await user.click(await within(panel).findByRole('button', { name: 'the guide' }))
    const guide = await screen.findByRole('complementary', { name: 'guide.md' })
    expect(await within(guide).findByRole('heading', { name: 'The guide' })).toBeTruthy()
  })

  it('names a document in a task of several repositories by its repository, for its change and the files it links to', async () => {
    // The card is for a file in the second repository's worktree, so it shows the path whole.
    const { user, panel, getFileDiff, findCode } = await changedDocument('/w/web/docs/notes.md', 'web/docs/notes.md', ['web'])
    expect(await within(panel).findByRole('group', { name: 'Added' })).toBeTruthy()
    expect(getFileDiff).toHaveBeenCalledWith({ taskId: 't1', path: 'web/docs/notes.md' })
    await user.click(await within(panel).findByRole('button', { name: 'the guide' }))
    await screen.findByRole('complementary', { name: 'guide.md' })
    expect(findCode.mock.calls.flatMap(([{ messages }]) => messages.flatMap((message) => message.names))).toContain('web/docs/guide.md')
  })

  it('reads a document by the whole path it was written at, in the card and the panel, and opens that one in the editor', async () => {
    const user = userEvent.setup()
    // A task of two repositories: the lead wrote the first one's docs/notes.md; the second has one too.
    const two = handing({
      task: { ...handing().task, worktree: '/t/kestrel/task/api' },
      items: [
        items.you('Write it up'),
        items.tool({
          title: 'Write docs/notes.md',
          toolKind: 'edit',
          locations: [{ path: '/t/kestrel/task/api/docs/notes.md' }],
          files: [{ path: '/t/kestrel/task/api/docs/notes.md', how: 'wrote', mediaType: null, bytes: null, title: null }],
        }),
        items.says('Done.'),
      ],
    })
    const readDocument = vi.fn(async ({ path }: { path: string }) =>
      path === '/t/kestrel/task/api/docs/notes.md'
        ? { path, body: '# The api’s notes\n', bytes: 18, lines: 1 }
        : { path, body: '# The web’s notes\n', bytes: 18, lines: 1 },
    )
    const { client } = fakeClient({ getThread: vi.fn(async () => two), readDocument })
    withServices(<Task />, client)
    const card = await screen.findByRole('article', { name: 'notes.md' })
    expect(await within(card).findByText('The api’s notes')).toBeTruthy()
    expect(readDocument.mock.calls.map(([{ path }]) => path)).toEqual(['/t/kestrel/task/api/docs/notes.md'])
    // The panel reads it by the same path, again as it opens.
    await user.click(within(card).getByRole('button', { name: 'Read in the panel' }))
    const panel = await screen.findByRole('complementary', { name: 'notes.md' })
    expect(within(panel).getByText('The api’s notes')).toBeTruthy()
    expect(new Set(readDocument.mock.calls.map(([{ path }]) => path))).toEqual(new Set(['/t/kestrel/task/api/docs/notes.md']))
    await user.click(within(panel).getByRole('button', { name: 'Open in editor' }))
    expect(client.openInEditor).toHaveBeenLastCalledWith(expect.objectContaining({ path: '/t/kestrel/task/api/docs/notes.md' }))
  })

  it('reads its documents again when a command ends, which may have rewritten one without naming it', async () => {
    const readDocument = vi
      .fn()
      .mockResolvedValueOnce({ path: '/w/kestrel/docs/notes.md', body: '# Notes\n\nFirst.\n', bytes: 16, lines: 3 })
      .mockResolvedValue({ path: '/w/kestrel/docs/notes.md', body: '# Notes\n\nRewritten by a script.\n', bytes: 30, lines: 3 })
    const thread = handing()
    // A script rewrites the document: the command says no file it touched. It comes after the thread's last item,
    // however far the fixtures' shared numbering has gone.
    const script = {
      ...items.tool({ title: 'python3 tidy.py', toolKind: 'execute', command: 'python3 tidy.py', status: 'completed' }),
      id: 'i-script',
      sequence: Math.max(...thread.items.map((item) => item.sequence)) + 1,
    }
    let now = thread
    const { client, emit } = fakeClient({ getThread: vi.fn(async () => now), readDocument })
    withServices(<Task />, client)
    const card = await screen.findByRole('article', { name: 'notes.md' })
    expect(await within(card).findByText('First.')).toBeTruthy()
    // The workspace's thread has it, as the store reads it.
    now = { ...thread, items: [...thread.items, script] }
    act(() => emit(changed('thread_item', 'i-script')))
    expect(await within(card).findByText('Rewritten by a script.')).toBeTruthy()
    expect(readDocument).toHaveBeenCalledTimes(2)
  })

  it('reads a document again as its panel opens', async () => {
    const user = userEvent.setup()
    const readDocument = vi
      .fn()
      .mockResolvedValueOnce({ path: '/w/kestrel/docs/notes.md', body: '# Notes\n\nFirst.\n', bytes: 16, lines: 3 })
      .mockResolvedValue({ path: '/w/kestrel/docs/notes.md', body: '# Notes\n\nAs it is now.\n', bytes: 22, lines: 3 })
    const { client } = fakeClient({ getThread: vi.fn(async () => handing()), readDocument })
    withServices(<Task />, client)
    const card = await screen.findByRole('article', { name: 'notes.md' })
    expect(await within(card).findByText('First.')).toBeTruthy()
    await user.click(within(card).getByRole('button', { name: 'Read in the panel' }))
    const panel = await screen.findByRole('complementary', { name: 'notes.md' })
    expect(await within(panel).findByText('As it is now.')).toBeTruthy()
    expect(readDocument).toHaveBeenCalledTimes(2)
  })

  it('says a document couldn’t be read, in the card', async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () => handing()),
      readDocument: vi.fn(async () =>
        Promise.reject(
          new ApiError({ reason: 'DocumentRefused', message: 'This document is too large to show here. Open it in your editor.' }),
        ),
      ),
    })
    withServices(<Task />, client)
    const card = await screen.findByRole('article', { name: 'notes.md' })
    expect(await within(card).findByText(/too large to show here/)).toBeTruthy()
    expect(within(card).queryByRole('button', { name: 'Read in the panel' })).toBeNull()
  })

  it('cards another file it pointed at, and draws the table in what it said, which Copy takes', async () => {
    const user = userEvent.setup()
    const { client } = fakeClient({ getThread: vi.fn(async () => handing()) })
    withServices(<Task />, client)
    const card = await screen.findByRole('article', { name: 'report.csv' })
    expect(within(card).getByText(/CSV · 2 KB/)).toBeTruthy()
    await user.click(within(card).getByRole('button', { name: 'Open in editor' }))
    expect(client.openInEditor).toHaveBeenCalledWith(expect.objectContaining({ path: '/w/kestrel/report.csv' }))
    expect(screen.getByRole('columnheader', { name: 'Budget' })).toBeTruthy()
    // The document's card copies its markdown; the round's own Copy, after it, what the lead said last.
    const turn = screen.getAllByRole('article').find((article) => article.textContent?.includes('Here it is.'))
    expect(within(turn ?? document.body).getAllByRole('button', { name: 'Copy' })).toHaveLength(2)
  })
})

describe('a CSV an agent hands back', () => {
  const REPORT = '/w/kestrel/report.csv'
  // Where the thread's agent works, the report is a file it can read as written.
  const finding = vi.fn(async ({ messages }: { messages: ReadonlyArray<{ readonly names: ReadonlyArray<string> }> }) => ({
    place: { kind: 'task' as const, repositories: [{ slug: 'kestrel', name: 'kestrel', branch: 'althar/retry-the-checkout' }] },
    messages: messages.map(({ names }) => ({
      found: names.includes(REPORT)
        ? [
            {
              kind: 'file' as const,
              name: REPORT,
              path: 'report.csv',
              byName: false,
              bytes: 2048,
              lines: 3,
              content: 'text' as const,
              changed: null,
              since: null,
            },
          ]
        : [],
    })),
  }))
  const source = vi.fn(async ({ path }: { path: string }) => ({
    path,
    text: 'day,refunds\n2026-11-02,14\n2026-11-03,"9\n',
    from: 1,
    total: 3,
    cut: false,
  }))

  it('shows its first rows on its card, opens beside the thread as a table, and reads its source only once it is asked for', async () => {
    const user = userEvent.setup()
    const { client } = fakeClient({ getThread: vi.fn(async () => handing()), findCode: finding, readCode: source })
    withServices(<Task />, client)
    const card = await screen.findByRole('article', { name: 'report.csv' })
    expect(await within(card).findByRole('columnheader', { name: 'day' })).toBeTruthy()
    expect(within(card).getByRole('cell', { name: '2026-11-03' })).toBeTruthy()
    expect(client.readTable).toHaveBeenCalledWith({ threadId: 'th1', path: REPORT })
    // Its first page is the whole of it: nothing is counted apart.
    expect(client.countTableRows).not.toHaveBeenCalled()
    await user.click(within(card).getByRole('button', { name: 'Read in the panel' }))
    const panel = await screen.findByRole('complementary', { name: 'report.csv' })
    expect(within(panel).getByText('2 rows')).toBeTruthy()
    expect(within(panel).getByRole('columnheader', { name: 'refunds' }).style.textAlign).toBe('right')
    expect(client.readCode).not.toHaveBeenCalled()
    await user.click(within(panel).getByRole('radio', { name: 'Source' }))
    expect(await within(panel).findByText(/2026-11-02,14/)).toBeTruthy()
    expect(client.readCode).toHaveBeenCalledWith({ threadId: 'th1', path: 'report.csv' })
  })

  it('reads a long one a page at a time as the panel nears the end of its rows, and counts them apart', async () => {
    const user = userEvent.setup()
    const readTable = vi.fn(async ({ path, after }: { path: string; after?: { byte: number; line: number } }) =>
      after === undefined
        ? { path, bytes: 2_400_000, head: ['id'], rows: [['re_1'], ['re_2']], next: { byte: 18, line: 4 } }
        : { path, bytes: 2_400_000, head: ['id'], rows: [['re_3']], next: null },
    )
    const { client } = fakeClient({ getThread: vi.fn(async () => handing()), readTable, countTableRows: vi.fn(async () => ({ rows: 3 })) })
    withServices(<Task />, client)
    const card = await screen.findByRole('article', { name: 'report.csv' })
    expect(await within(card).findByText('1 more row')).toBeTruthy()
    expect(within(card).getByText(/2\.3 MB/)).toBeTruthy()
    await user.click(within(card).getByRole('button', { name: 'Read in the panel' }))
    const panel = await screen.findByRole('complementary', { name: 'report.csv' })
    expect(await within(panel).findByText('3 rows')).toBeTruthy()
    expect(within(panel).queryByRole('cell', { name: 're_3' })).toBeNull()
    // Scrolled within a screen of the end of the rows read: the next page is read, from where the first ended.
    const rows = within(panel).getByRole('region', { name: 'report.csv' })
    Object.defineProperty(rows, 'scrollHeight', { configurable: true, value: 1200 })
    Object.defineProperty(rows, 'clientHeight', { configurable: true, value: 600 })
    rows.scrollTop = 200
    act(() => {
      rows.dispatchEvent(new Event('scroll'))
    })
    expect(await within(panel).findByRole('cell', { name: 're_3' })).toBeTruthy()
    expect(readTable).toHaveBeenLastCalledWith({ threadId: 'th1', path: REPORT, after: { byte: 18, line: 4 } })
  })

  it('says plainly where it doesn’t read as a table, and opens to its source under that', async () => {
    const user = userEvent.setup()
    const broken = new ApiError({
      reason: 'TableRefused',
      message: 'This file stops reading as a table at line 3.',
      code: { _tag: 'TableRefused', why: 'broken', line: 3 },
    })
    const { client } = fakeClient({
      getThread: vi.fn(async () => handing()),
      readTable: vi.fn(async () => Promise.reject(broken)),
      findCode: finding,
      readCode: source,
    })
    withServices(<Task />, client)
    const card = await screen.findByRole('article', { name: 'report.csv' })
    expect(await within(card).findByText('This file stops reading as a table at line 3.')).toBeTruthy()
    expect(within(card).queryByRole('table')).toBeNull()
    await user.click(within(card).getByRole('button', { name: 'Read in the panel' }))
    const panel = await screen.findByRole('complementary', { name: 'report.csv' })
    expect(await within(panel).findByText('This file stops reading as a table at line 3.')).toBeTruthy()
    expect(await within(panel).findByText(/"9/)).toBeTruthy()
    expect(within(panel).queryByRole('radiogroup')).toBeNull()
  })

  it('is a plain file line where it can’t be read at all', async () => {
    const gone = new ApiError({ reason: 'NotFound', message: 'That file isn’t there any more.', code: { _tag: 'NotFound', what: 'file' } })
    const { client } = fakeClient({ getThread: vi.fn(async () => handing()), readTable: vi.fn(async () => Promise.reject(gone)) })
    withServices(<Task />, client)
    const card = await screen.findByRole('article', { name: 'report.csv' })
    await waitFor(() => expect(client.readTable).toHaveBeenCalled())
    await waitFor(() => expect(within(card).queryByRole('table')).toBeNull())
    expect(within(card).getByText(/CSV · 2 KB/)).toBeTruthy()
    expect(within(card).queryByText(/isn’t there/)).toBeNull()
    expect(within(card).queryByRole('button', { name: 'Read in the panel' })).toBeNull()
  })
})

describe('what an agent hands back, elsewhere', () => {
  it('in the coordinator’s thread: a command streams, and a picture opens in the lightbox, with no panel to open documents in', async () => {
    const user = userEvent.setup()
    const run = items.tool({ title: 'git log', toolKind: 'execute', command: 'git log', status: 'in_progress' })
    const live = coordinatorSnapshot({
      session: { ...session, turnRunning: true },
      items: [
        items.you('What changed lately?'),
        items.hands('Here is the page.', {
          pictures: [picture('c'.repeat(64), 'page.png')],
          files: [{ path: '/w/kestrel/docs/history.md', how: 'linked', mediaType: 'text/markdown', bytes: null, title: null }],
        }),
        run,
      ],
    })
    const { client, emit } = fakeClient({ getCoordinator: vi.fn(async () => live) })
    withServices(<Coordinator />, client)
    await user.click(await screen.findByRole('button', { name: /Working for/ }))
    act(() => emit({ _tag: 'Output', threadId: 'thc', itemId: run.id, text: 'a1b2c3 Add a retry\n', dropped: 0 }))
    expect(await screen.findByText(/a1b2c3 Add a retry/)).toBeTruthy()
    act(() => emit({ _tag: 'Output', threadId: 'other', itemId: run.id, text: 'elsewhere', dropped: 0 }))
    expect(screen.queryByText('elsewhere')).toBeNull()
    await user.click(screen.getByRole('button', { name: 'View page.png full size' }))
    expect(await screen.findByRole('dialog', { name: 'page.png' })).toBeTruthy()
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    // The coordinator writes no documents, so its card has no panel to open in, and no editor.
    const card = await screen.findByRole('article', { name: 'history.md' })
    expect(within(card).queryByRole('button', { name: 'Read in the panel' })).toBeNull()
    expect(within(card).queryByRole('button', { name: 'Open in editor' })).toBeNull()
  })

  it('without an editor on this Mac, a document opens beside the thread with nothing to open it in, and follows its edits', async () => {
    const user = userEvent.setup()
    const readDocument = vi
      .fn()
      .mockResolvedValueOnce({ path: 'docs/notes.md', body: '# Notes\n\nFirst.\n', bytes: 16, lines: 3 })
      .mockRejectedValue(new ApiError({ reason: 'NotFound', message: "That document isn't there any more." }))
    const edit = {
      ...items.tool({ title: 'Delete docs/notes.md', toolKind: 'delete', locations: [{ path: '/w/kestrel/docs/notes.md' }] }),
      id: 'i-edit',
      sequence: 1_000,
    }
    const { client, emit } = fakeClient({
      getThread: vi.fn(async () => handing()),
      listEditors: vi.fn(async () => []),
      readDocument,
      getThreadItem: vi.fn(async () => edit),
    })
    withServices(<Task />, client)
    const card = await screen.findByRole('article', { name: 'notes.md' })
    expect(await within(card).findByText('First.')).toBeTruthy()
    expect(within(card).queryByRole('button', { name: 'Open in editor' })).toBeNull()
    await user.click(within(card).getByRole('button', { name: 'Read in the panel' }))
    const panel = await screen.findByRole('complementary', { name: 'notes.md' })
    expect(within(panel).queryByRole('button', { name: 'Open in editor' })).toBeNull()
    // The lead touches it again: the panel reads it again, and says it has gone.
    act(() => emit(changed('thread_item', 'i-edit')))
    expect(await within(panel).findByText("That document isn't there any more.")).toBeTruthy()
    // A file outside the worktree has no editor to open in either.
    expect(within(screen.getByRole('article', { name: 'report.csv' })).queryByRole('button', { name: 'Open in editor' })).toBeNull()
  })

  it('shows a markdown file it pointed at outside the worktree as a plain line, whole, and opens it in no editor', async () => {
    const outside = snapshot({
      items: [
        items.you('Write it up'),
        items.hands('Written.', {
          files: [{ path: '/elsewhere/notes.md', how: 'linked', mediaType: 'text/markdown', bytes: null, title: null }],
        }),
      ],
    })
    const readDocument = vi.fn()
    const { client } = fakeClient({ getThread: vi.fn(async () => outside), readDocument })
    withServices(<Task />, client)
    const card = await screen.findByRole('article', { name: 'notes.md' })
    expect(within(card).getByText(/\/elsewhere\//)).toBeTruthy()
    expect(within(card).queryByRole('button', { name: 'Open in editor' })).toBeNull()
    // Never read, so never a card with an error, and nothing to open in the panel.
    expect(within(card).queryByRole('button', { name: 'Read in the panel' })).toBeNull()
    expect(readDocument).not.toHaveBeenCalled()
  })

  it('shows a document it can’t read, gone or not in a worktree, as a plain line and not a card with an error', async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () => handing()),
      readDocument: vi.fn(async () =>
        Promise.reject(new ApiError({ reason: 'DocumentRefused', message: 'This file isn’t in the task’s worktree.' })),
      ),
    })
    withServices(<Task />, client)
    const card = await screen.findByRole('article', { name: 'notes.md' })
    await waitFor(() => expect(within(card).queryByRole('button', { name: 'Read in the panel' })).toBeNull())
    expect(screen.queryByText(/isn’t in the task’s worktree/)).toBeNull()
  })
})
