import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { CodeFound, ThreadItem, ThreadSnapshot } from '@althar/contracts'

import { fileUrl } from '../../../../src/main/files/fileAddress'
import { TaskView } from '../../../../src/renderer/features/task/TaskView'
import { useTask } from '../../../../src/renderer/features/task/useTask'
import { useOwnApp } from '../../../../src/renderer/shared/files/ownApp'
import { artifactKind, showsFile, viewedCanvas, viewedFile } from '../../../../src/renderer/shared/files/shown'
import { change, fakeClient, items, snapshot } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * A file opened in the window's viewer, wherever the thread has one: handed back by a turn, sent with a message, changed
 * by the task, or named in what its lead says. Pictures stand for the rest here, as the browser reads one by its
 * address; what each kind shows as is the kit's and the documents package's own tests.
 */

const device = vi.hoisted(() => ({ platform: 'darwin' }))
vi.mock('../../../../src/renderer/shared/words/device', async (actual) => ({
  ...(await actual<typeof import('../../../../src/renderer/shared/words/device')>()),
  get platform() {
    return device.platform
  },
}))

function Task() {
  return <TaskView model={useTask('th1')} onBack={vi.fn()} />
}

type MessageFile = Extract<ThreadItem, { kind: 'agent_message' | 'agent_thought' }>['content']['files'][number]
const linked = (path: string, bytes = 2048): MessageFile => ({ path, how: 'linked', mediaType: null, bytes, title: null })
const onWorker = (): Partial<ThreadSnapshot> => ({ task: { ...snapshot().task, workerId: 'wrk_1' } })

const handing = (files: ReadonlyArray<MessageFile>, more: Partial<ThreadSnapshot> = {}) =>
  fakeClient({ getThread: vi.fn(async () => snapshot({ items: [items.you('Make it'), items.hands('Here.', { files })], ...more })) })

describe('which files the window shows', () => {
  it('are those the viewer does, a phone’s photo only where the system can draw it', () => {
    expect(showsFile('report.pdf')).toBe(true)
    expect(showsFile('build.zip')).toBe(false)
    expect(showsFile('photo.heic')).toBe(true)
    expect(viewedFile({ threadId: 'th1', path: 'a/photo.heic' })).toEqual({
      name: 'photo.heic',
      url: fileUrl({ threadId: 'th1', path: 'a/photo.heic', jpeg: true }),
    })
    device.platform = 'linux'
    expect(showsFile('photo.heic')).toBe(false)
    expect(showsFile('photo.png')).toBe(true)
    device.platform = 'darwin'
  })

  it('tells an artifact that is a file from one that is a picture', () => {
    expect(artifactKind({ kind: 'picture', entry: 'plan.pdf' })).toBe('file')
    expect(artifactKind({ kind: 'picture', entry: 'plan.png' })).toBe('picture')
    expect(artifactKind({ kind: 'picture' })).toBe('picture')
    expect(artifactKind({ kind: 'markdown', entry: 'plan.md' })).toBe('markdown')
    expect(viewedCanvas('cnv_1', { number: 2, entry: 'q3/plan.pdf' }).name).toBe('plan.pdf')
  })
})

describe('a file a turn hands back', () => {
  it('opens beside the thread as what it is, from its card, and in its own app', async () => {
    const { client } = handing([linked('/w/kestrel/art/logo.avif')])
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Open in its app' }))
    expect(client.openCode).toHaveBeenCalledWith({ threadId: 'th1', editor: 'app', path: '/w/kestrel/art/logo.avif' })

    await userEvent.click(screen.getByRole('button', { name: 'View' }))
    const panel = await screen.findByRole('complementary', { name: 'logo.avif' })
    const picture = await within(panel).findByRole('img', { name: 'logo.avif' })
    expect(picture.getAttribute('src')).toContain(fileUrl({ threadId: 'th1', path: '/w/kestrel/art/logo.avif' }))
    await userEvent.click(within(panel).getByRole('button', { name: 'Open in its app' }))
    expect(client.openCode).toHaveBeenCalledTimes(2)
    await userEvent.click(within(panel).getByRole('button', { name: /^Close/ }))
    await waitFor(() => expect(screen.queryByRole('complementary', { name: 'logo.avif' })).toBeNull())
  })

  it('says where its own app didn’t open, until it is asked for again', async () => {
    const { client } = handing([linked('/w/kestrel/art/logo.avif')])
    const opened = vi.fn(async () => false)
    withServices(<Task />, Object.assign(client, { openCode: opened }))
    const said = 'No app on this computer opened it.'
    await userEvent.click(await screen.findByRole('button', { name: 'Open in its app' }))
    expect(await screen.findByText(said)).toBeTruthy()
    opened.mockResolvedValue(true)
    await userEvent.click(screen.getByRole('button', { name: 'Open in its app' }))
    await waitFor(() => expect(screen.queryByText(said)).toBeNull())

    opened.mockResolvedValue(false)
    await userEvent.click(screen.getByRole('button', { name: 'View' }))
    const panel = await screen.findByRole('complementary', { name: 'logo.avif' })
    await userEvent.click(within(panel).getByRole('button', { name: 'Open in its app' }))
    expect((await within(panel).findByRole('alert')).textContent).toContain(said)
  })

  it('opens a drawing in the editor, as a browser is the app it has', async () => {
    const { client } = handing([linked('/w/kestrel/art/logo.svg')])
    withServices(<Task />, client)
    expect(await screen.findByRole('button', { name: 'View' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Open in its app' })).toBeNull()
  })

  it('opens from a worker too, with no app here to open it in', async () => {
    const { client } = handing([linked('/w/kestrel/art/logo.avif')], onWorker())
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'View' }))
    const panel = await screen.findByRole('complementary', { name: 'logo.avif' })
    expect(await within(panel).findByRole('img', { name: 'logo.avif' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Open in its app' })).toBeNull()
  })

  it('keeps a plain card for a kind the window doesn’t show', async () => {
    const { client } = handing([linked('/w/kestrel/build.zip')])
    withServices(<Task />, client)
    expect(await screen.findByText('build.zip')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'View' })).toBeNull()
  })
})

describe('a file sent with a message', () => {
  it('opens beside the thread by Althar’s copy of it, which no app opens', async () => {
    const you = items.you('Like this')
    const sent = {
      ...you,
      content: {
        ...you.content,
        files: [
          { id: 'f1', name: 'sketch.png', kind: 'file', bytes: 10 },
          { id: 'f2', name: 'all.zip', kind: 'file', bytes: 10 },
        ],
      },
    }
    const { client } = fakeClient({ getThread: vi.fn(async () => snapshot({ items: [sent as typeof you] })) })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Open sketch.png' }))
    const panel = await screen.findByRole('complementary', { name: 'sketch.png' })
    const picture = await within(panel).findByRole('img', { name: 'sketch.png' })
    expect(picture.getAttribute('src')).toMatch(/side=sent.*name=sketch\.png/)
    expect(within(panel).queryByRole('button', { name: 'Open in its app' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Open all.zip' })).toBeNull()
  })
})

describe('a file the task changed', () => {
  const file = (path: string, more: Partial<ThreadSnapshot['task']['files'][number]> = {}) => ({
    path,
    from: null,
    status: 'modified' as const,
    add: 0,
    del: 0,
    binary: true,
    uncommitted: false,
    ...more,
  })
  const open = async (path: string, files: ReturnType<typeof file>[], task: Partial<ThreadSnapshot['task']> = {}) => {
    const { client } = fakeClient({
      getFileDiff: vi.fn(async (asked: { path: string }) => ({
        file: files.find((one) => one.path === asked.path)!,
        lines: [],
        truncated: false,
        whole: true,
      })),
      getThread: vi.fn(async () =>
        snapshot({ task: { ...snapshot().task, branch: 'althar/logo', baseRef: 'origin/main', changes: [change()], files, ...task } }),
      ),
    })
    withServices(<Task />, client)
    await userEvent.keyboard('o')
    await userEvent.click(await screen.findByRole('button', { name: `Open the diff of ${path}` }))
    return { client, view: await screen.findByRole('dialog', { name: 'Changes' }) }
  }
  const srcOf = async (view: HTMLElement, name: string) => (await within(view).findByRole('img', { name })).getAttribute('src')

  it('shows as it was before and as it is after, by the name it had', async () => {
    const { view } = await open('art/logo.avif', [file('art/logo.avif', { status: 'renamed', from: 'logo.avif' })])
    expect(await srcOf(view, 'logo.avif')).not.toMatch(/side=/)
    await userEvent.click(within(view).getByRole('radio', { name: 'Before' }))
    await waitFor(async () =>
      expect(await srcOf(view, 'logo.avif')).toContain(fileUrl({ threadId: 'th1', path: 'logo.avif', side: 'before' })),
    )
  })

  it('shows one it added only as it is, and one it deleted only as it was', async () => {
    const { view, client } = await open('new.avif', [file('new.avif', { status: 'added' }), file('old.avif', { status: 'deleted' })])
    expect(await srcOf(view, 'new.avif')).not.toMatch(/side=/)
    expect(within(view).queryByRole('radio')).toBeNull()
    fireEvent.error(within(view).getByRole('img', { name: 'new.avif' }))
    await userEvent.click(await within(view).findByRole('button', { name: 'Open in its app' }))
    expect(client.openCode).toHaveBeenCalledWith({ threadId: 'th1', editor: 'app', path: 'new.avif' })
    await userEvent.keyboard('j')
    expect(await srcOf(view, 'old.avif')).toMatch(/side=before/)
    fireEvent.error(within(view).getByRole('img', { name: 'old.avif' }))
    await within(view).findByRole('button', { name: 'Try again' })
    expect(within(view).queryByRole('button', { name: 'Open in its app' })).toBeNull()
  })

  it('only names a binary file the viewer doesn’t show', async () => {
    const { view } = await open('build.zip', [file('build.zip')])
    expect(await within(view).findByText('A binary file. Its contents aren’t shown.')).toBeTruthy()
  })
})

describe('a file a lead names', () => {
  const found: CodeFound = {
    kind: 'file',
    name: 'art/logo.svg',
    path: 'art/logo.svg',
    byName: false,
    bytes: 40,
    lines: 1,
    content: 'text',
    changed: null,
    since: null,
  }
  const naming = (one: CodeFound, task: Partial<ThreadSnapshot> = {}) =>
    fakeClient({
      getThread: vi.fn(async () => snapshot({ items: [items.you('Draw it'), items.says(`It is in \`${one.name}\`.`)], ...task })),
      findCode: vi.fn(async () => ({
        place: { kind: 'task' as const, repositories: [{ slug: 'kestrel', name: 'kestrel', branch: 'althar/logo' }] },
        messages: [{ found: [one] }],
      })),
      readCode: vi.fn(async ({ path }: { path: string }) => ({ path, text: '<svg/>', from: 1, total: 1, cut: false })),
      getFileDiff: vi.fn(async ({ path }: { path: string }) => ({
        file: { path, from: 'logo.svg', status: 'renamed' as const, add: 1, del: 1, binary: false, uncommitted: false },
        lines: [],
        truncated: false,
        whole: true,
      })),
    })

  it('shows a drawing as it looks, and its source a key away', async () => {
    const { client } = naming(found)
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Open art/logo.svg' }))
    const panel = await screen.findByRole('complementary', { name: 'logo.svg' })
    expect((await within(panel).findByRole('img', { name: 'logo.svg' })).getAttribute('src')).toContain('logo.svg')
    expect(within(panel).getByRole('button', { name: /^Open in Zed/ })).toBeTruthy()
    fireEvent.keyDown(panel, { key: 'm' })
    await waitFor(() => expect(panel.textContent).toContain('<svg/>'))
    expect(within(panel).queryByRole('img', { name: 'logo.svg' })).toBeNull()
  })

  it('shows one the task changed as it was too, and opens a picture in its own app', async () => {
    const { client } = naming({ ...found, name: 'art/logo.png', path: 'art/logo.png', content: 'binary', changed: { add: 0, del: 0 } })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Open art/logo.png' }))
    const panel = await screen.findByRole('complementary', { name: 'logo.png' })
    await userEvent.click(await within(panel).findByRole('radio', { name: 'Before' }))
    await waitFor(() =>
      expect(within(panel).getByRole('img', { name: 'logo.svg' }).getAttribute('src')).toContain(
        fileUrl({ threadId: 'th1', path: 'logo.svg', side: 'before' }),
      ),
    )
    await userEvent.click(within(panel).getByRole('button', { name: 'Open in its app' }))
    expect(client.openCode).toHaveBeenCalledWith({ threadId: 'th1', editor: 'app', path: 'art/logo.png' })
  })

  it('has no app to open one in where the task is on a worker', async () => {
    const { client } = naming({ ...found, name: 'art/logo.png', path: 'art/logo.png', content: 'binary' }, onWorker())
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Open art/logo.png' }))
    const panel = await screen.findByRole('complementary', { name: 'logo.png' })
    expect(await within(panel).findByRole('img', { name: 'logo.png' })).toBeTruthy()
    expect(within(panel).queryByRole('button', { name: 'Open in its app' })).toBeNull()
  })
})

describe('a file’s own app', () => {
  it('is none in a window on another computer’s workspace, nor without a thread, and one that won’t open throws nothing', async () => {
    const seen: Array<ReturnType<typeof useOwnApp>> = []
    function Asks({ threadId }: { threadId: string | null }) {
      seen.push(useOwnApp(threadId))
      return null
    }
    const { client } = fakeClient({ openCode: vi.fn(() => Promise.reject(new Error('gone'))) })
    withServices(<Asks threadId={null} />, client)
    expect(seen.at(-1)).toBeUndefined()
    withServices(<Asks threadId="th1" />, client)
    expect(seen.at(-1)!.opens('logo.svg')).toBeUndefined()
    act(() => seen.at(-1)!.opens('a.pdf')!())
    await waitFor(() => expect(seen.at(-1)!.unopened('a.pdf')).toBe(true))
    expect(seen.at(-1)!.unopened('b.pdf')).toBe(false)
    withServices(<Asks threadId="th1" />, Object.assign(Object.create(client) as typeof client, { connection: {} }))
    expect(seen.at(-1)).toBeUndefined()
  })
})
