import { fireEvent, render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { DiffLineKind } from '../../../src/foundations/vocabulary'
import { NEW_README_DIFF, README_DIFF } from '../../../src/fixtures/thread/diffs'
import { ChangeView, type ChangeViewProps, type ViewedFile } from '../../../src/outputs/ChangeView/ChangeView'

/*
 * A task's change over the whole window: the files down the side, the one
 * you're on beside them, and j and k to go through them.
 */

const FILES: ViewedFile[] = [
  { path: 'src/charges/limit.ts', status: 'modified', add: 14, del: 3 },
  { path: 'src/refunds/router.ts', status: 'modified', add: 12, del: 1 },
]

const open = (more: Partial<ChangeViewProps> = {}) => {
  const onSelect = vi.fn()
  render(
    <ChangeView
      branch="althar/mer-231-rate-limit-refunds"
      files={FILES}
      selected="src/refunds/router.ts"
      onSelect={onSelect}
      view={{ state: 'ready', lines: [] }}
      onClose={() => {}}
      {...more}
    />,
  )
  return { onSelect, view: screen.getByRole('dialog', { name: 'Changes' }) }
}

describe('the change over the whole window', () => {
  it('names the branch alone where it has nowhere to go yet, and counts a single file', () => {
    open({ files: FILES.slice(0, 1), selected: null })
    expect(screen.getByText('althar/mer-231-rate-limit-refunds')).toBeInTheDocument()
    expect(screen.getByText('1 file')).toBeInTheDocument()
  })

  it('says nothing has changed in a file whose diff is empty', () => {
    open()
    expect(screen.getByText('Nothing has changed yet.')).toBeInTheDocument()
  })

  it('says why a diff could not be read, with no way to try again where none is given', () => {
    open({ view: { state: 'failed', message: 'The worktree is gone.' } })
    expect(screen.getByRole('alert')).toHaveTextContent('The worktree is gone.')
    expect(screen.queryByRole('button', { name: 'Try again' })).not.toBeInTheDocument()
  })
})

describe('going through the files from the keyboard', () => {
  it('stops at the last file, and takes no keys held with a modifier or meant for something else', () => {
    const { onSelect, view } = open()
    fireEvent.keyDown(view, { key: 'j' })
    fireEvent.keyDown(view, { key: 'k', metaKey: true })
    fireEvent.keyDown(view, { key: 'x' })
    expect(onSelect).not.toHaveBeenCalled()
    fireEvent.keyDown(view, { key: 'ArrowUp' })
    expect(onSelect).toHaveBeenCalledWith('src/charges/limit.ts')
  })

  it('has nothing to go through when nothing changed', () => {
    const { onSelect, view } = open({ files: [], selected: null })
    fireEvent.keyDown(view, { key: 'j' })
    expect(onSelect).not.toHaveBeenCalled()
  })
})

describe('a markdown file in the change', () => {
  const MARKDOWN: ViewedFile[] = [
    { path: 'README.md', status: 'modified', add: 36, del: 7 },
    { path: 'docs/two.md', status: 'modified', add: 1, del: 0 },
    { path: 'src/refunds/router.ts', status: 'modified', add: 12, del: 1 },
  ]
  const page = (more: Partial<ChangeViewProps> = {}) =>
    open({ files: MARKDOWN, selected: 'README.md', view: { state: 'ready', lines: README_DIFF, whole: true }, ...more })

  it('opens as a page, with what changed marked, the page as it is and Source a click away', () => {
    page()
    expect(screen.getAllByRole('radio').map((radio) => radio.textContent)).toEqual(['Rendered', 'Changes', 'Source'])
    expect(screen.getByRole('radio', { name: /Changes/ })).toBeChecked()
    expect(screen.getByRole('heading', { name: 'Limits and reasons' })).toBeInTheDocument()
    expect(screen.getAllByRole('group', { name: 'Added' }).length).toBeGreaterThan(0)
    expect(screen.getAllByRole('group', { name: 'Removed' }).length).toBeGreaterThan(0)
    // Rendered is the page as it is now: nothing marked, and nothing it took out.
    fireEvent.click(screen.getByRole('radio', { name: /Rendered/ }))
    expect(screen.getByRole('heading', { name: 'Limits and reasons' })).toBeInTheDocument()
    expect(screen.queryByRole('group', { name: 'Added' })).toBeNull()
    expect(screen.queryByRole('group', { name: 'Removed' })).toBeNull()
    fireEvent.click(screen.getByRole('radio', { name: /Source/ }))
    expect(screen.queryByRole('heading', { name: 'Limits and reasons' })).toBeNull()
    expect(screen.getByRole('group', { name: 'README.md' })).toBeInTheDocument()
  })

  it('goes through the three on M, and keeps the choice for that file only', () => {
    const { view } = page()
    fireEvent.keyDown(view, { key: 'm' })
    expect(screen.getByRole('radio', { name: /Source/ })).toBeChecked()
    fireEvent.keyDown(view, { key: 'm', metaKey: true })
    expect(screen.getByRole('radio', { name: /Source/ })).toBeChecked()
    fireEvent.keyDown(view, { key: 'm' })
    expect(screen.getByRole('radio', { name: /Rendered/ })).toBeChecked()
    fireEvent.keyDown(view, { key: 'm' })
    expect(screen.getByRole('radio', { name: /Changes/ })).toBeChecked()
  })

  it('has no Changes for a markdown file that is new, which has nothing to mark', () => {
    page({ view: { state: 'ready', lines: NEW_README_DIFF, whole: true } })
    expect(screen.getAllByRole('radio').map((radio) => radio.textContent)).toEqual(['Rendered', 'Source'])
    expect(screen.getByRole('radio', { name: /Rendered/ })).toBeChecked()
  })

  it('has no two ways for a file that is not markdown, one in hunks, or one with nothing to show', () => {
    const { view } = open({ view: { state: 'ready', lines: README_DIFF } })
    expect(screen.queryByRole('radio', { name: /Rendered/ })).toBeNull()
    fireEvent.keyDown(view, { key: 'm' })
    expect(screen.queryByRole('radio')).toBeNull()
  })

  it('stays a diff for a markdown file read in hunks, cut short, or with no lines', () => {
    page({ view: { state: 'ready', lines: README_DIFF, truncated: true } })
    expect(screen.queryByRole('radio', { name: /Rendered/ })).toBeNull()
    expect(screen.getByRole('group', { name: 'README.md' })).toBeInTheDocument()
  })

  it('stays a diff where the host does not say its lines are the whole file, though they start at its first line', () => {
    page({ view: { state: 'ready', lines: README_DIFF } })
    expect(screen.queryByRole('radio', { name: /Rendered/ })).toBeNull()
    expect(screen.getByRole('group', { name: 'README.md' })).toBeInTheDocument()
  })

  it('goes to the source for a finding, after the page was chosen', () => {
    const finding = (id: string, line: number) => ({
      id,
      path: 'README.md',
      line,
      weight: 'major' as const,
      state: 'open' as const,
      title: `Finding ${id}`,
      claim: 'It says limits.',
      reason: null,
      commit: null,
    })
    const props = {
      files: MARKDOWN,
      selected: 'README.md',
      onSelect: () => {},
      view: { state: 'ready' as const, lines: README_DIFF, whole: true },
      onClose: () => {},
      findings: [finding('f1', 3), finding('f2', 9)],
    }
    const { rerender } = render(<ChangeView branch="b" {...props} finding={null} />)
    // The page, as it opens with no finding being looked at; the person keeps it as the page.
    fireEvent.click(screen.getByRole('radio', { name: /Source/ }))
    fireEvent.click(screen.getByRole('radio', { name: /Rendered/ }))
    expect(screen.getByRole('radio', { name: /Rendered/ })).toBeChecked()
    // Going to a finding, as [ and ] do, shows the source, where its note sits under its line.
    rerender(<ChangeView branch="b" {...props} finding="f2" />)
    expect(screen.getByRole('radio', { name: /Source/ })).toBeChecked()
  })

  it('goes to a file the markdown links to: a file of the change is picked, another is the host’s to open', () => {
    const hostOpen = vi.fn()
    const { onSelect } = page({
      view: {
        state: 'ready',
        whole: true,
        lines: [{ kind: DiffLineKind.Context, old: 1, new: 1, text: '[two](docs/two.md) and [code](src/other.ts)' }],
      },
      markdown: { open: hostOpen },
    })
    fireEvent.click(screen.getByRole('button', { name: 'two' }))
    expect(onSelect).toHaveBeenCalledWith('docs/two.md')
    fireEvent.click(screen.getByRole('button', { name: 'code' }))
    expect(hostOpen).toHaveBeenCalledWith('src/other.ts')
  })

  it('draws a picture the host gives it, from the file’s folder', () => {
    page({
      files: [{ path: 'docs/guide.md', status: 'added', add: 1, del: 0 }],
      selected: 'docs/guide.md',
      view: { state: 'ready', whole: true, lines: [{ kind: DiffLineKind.Added, new: 1, text: '![flow](img/flow.png)' }] },
      markdown: { image: ({ path, alt }) => <img src={`x://${path}`} alt={alt} /> },
    })
    expect(within(screen.getByRole('region', { name: 'docs/guide.md' })).getByRole('img', { name: 'flow' })).toHaveAttribute(
      'src',
      'x://docs/img/flow.png',
    )
  })

  it('opens at the source where a finding’s note is in the file, which sits under a line', () => {
    page({
      findings: [
        {
          id: 'f1',
          path: 'README.md',
          line: 3,
          weight: 'major',
          state: 'open',
          title: 'The heading is wrong',
          claim: 'It says limits.',
          reason: null,
          commit: null,
        },
      ],
      finding: 'f1',
    })
    expect(screen.getByRole('radio', { name: /Source/ })).toBeChecked()
  })
})

describe('a diff since a point', () => {
  const LINES = [
    { kind: DiffLineKind.Hunk, text: '@@ -1,2 +1,2 @@' },
    { kind: DiffLineKind.Removed, old: 1, text: 'const wait = 100' },
    { kind: DiffLineKind.Added, new: 1, text: 'const wait = 250' },
    { kind: DiffLineKind.Context, old: 2, new: 2, text: 'export { wait }' },
  ] as const
  const since = { value: 'seen', seen: { when: '14:02' }, when: '14:02', earlier: 3, onChange: vi.fn() }

  it('takes a comment on the file as it is now, but not on lines only taken out, numbered as the file was then', () => {
    const onComment = vi.fn()
    open({ view: { state: 'ready', lines: [...LINES] }, onComment, range: since })
    fireEvent.click(screen.getByRole('button', { name: 'Comment on removed line 1' }))
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Comment on line 1' }))
    expect(screen.getByRole('textbox', { name: 'Comment on line 1' })).toBeInTheDocument()
  })

  it('puts a comment made on the whole change on lines it took out above the file, its numbers being the base’s', () => {
    open({
      view: { state: 'ready', lines: [...LINES] },
      range: since,
      comments: [
        {
          id: 'item_1:1',
          path: 'src/refunds/router.ts',
          side: 'old',
          start: 1,
          end: 1,
          under: 0,
          code: [{ kind: 'removed', text: 'const wait = 100' }],
          note: 'Keep the old wait.',
          state: 'sent',
          line: 1,
        },
      ],
    })
    expect(screen.getByText('On lines the whole change took out.')).toBeInTheDocument()
    expect(screen.getByText('Keep the old wait.')).toBeInTheDocument()
  })

  it('says nothing changed since then, and opens the whole change from there', () => {
    const onChange = vi.fn()
    open({ files: [], selected: null, range: { ...since, onChange } })
    expect(screen.getByText('Nothing changed since then.')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: '3 more changed earlier' }))
    expect(onChange).toHaveBeenCalledWith('base')
  })

  it('offers no choice where there is only the base, and says why where it was asked', () => {
    open({ range: { value: 'base', onChange: vi.fn() } })
    expect(screen.queryByRole('button', { name: 'since the base' })).not.toBeInTheDocument()
    expect(screen.getByText('2 files')).toBeInTheDocument()
  })
})

describe('a comment being written on a file’s lines', () => {
  const lineOf = (text: string, at: number) => ({ kind: DiffLineKind.Added, text, new: at }) as const
  const read = (...texts: string[]) => ({ state: 'ready' as const, lines: texts.map((text, at) => lineOf(text, at + 1)) })
  const field = () => screen.queryByRole<HTMLTextAreaElement>('textbox', { name: /^Comment on line/ })
  const writing = (more: Partial<ChangeViewProps> = {}) => {
    const onComment = vi.fn()
    const element = (view: ChangeViewProps['view']) => (
      <ChangeView
        branch="althar/mer-231"
        files={FILES}
        selected="src/refunds/router.ts"
        onSelect={vi.fn()}
        onClose={vi.fn()}
        onComment={onComment}
        view={view}
        {...more}
      />
    )
    const { rerender } = render(element(read('a', 'b', 'c')))
    return { onComment, again: (view: ChangeViewProps['view']) => rerender(element(view)) }
  }
  const write = (note: string) => fireEvent.change(field() as HTMLElement, { target: { value: note } })

  it('stays as the diff is read again, under its lines where they are now', () => {
    const { onComment, again } = writing()
    fireEvent.click(screen.getByRole('button', { name: 'Comment on line 2' }))
    write('Rename it')
    again({ state: 'loading' })
    expect(field()?.value).toBe('Rename it')
    expect(field()).toHaveFocus()
    again(read('new', 'a', 'b', 'c'))
    expect(screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Comment on line 3' }).value).toBe('Rename it')
    fireEvent.keyDown(field() as HTMLElement, { key: 'Enter' })
    expect(onComment).toHaveBeenCalledWith(expect.objectContaining({ note: 'Rename it', start: 3, end: 3 }))
    expect(field()).toBeNull()
  })

  it('stands over the file where its lines are gone, and is of those it showed', () => {
    const { onComment, again } = writing()
    fireEvent.click(screen.getByRole('button', { name: 'Comment on line 2' }))
    write('Rename it')
    again(read('a', 'other', 'c'))
    expect(field()?.value).toBe('Rename it')
    fireEvent.keyDown(field() as HTMLElement, { key: 'Enter' })
    expect(onComment).toHaveBeenCalledWith(expect.objectContaining({ note: 'Rename it', start: 2, code: [{ kind: 'added', text: 'b' }] }))
  })

  it('stands over a diff since a point where it is on lines the whole change took out, by the numbers they have in the base', () => {
    const onComment = vi.fn()
    const taken = (old: number) => ({
      state: 'ready' as const,
      lines: [
        { kind: DiffLineKind.Removed, old, text: 'gone' },
        { kind: DiffLineKind.Added, new: 1, text: 'here' },
      ] as const,
    })
    const shown = (value: string, view: ChangeViewProps['view']) => (
      <ChangeView
        branch="b"
        files={FILES}
        selected="src/refunds/router.ts"
        onSelect={vi.fn()}
        onClose={vi.fn()}
        onComment={onComment}
        range={{ value, seen: { when: '14:02' }, when: '14:02', onChange: vi.fn() }}
        view={view}
      />
    )
    const { rerender } = render(shown('base', taken(4)))
    fireEvent.click(screen.getByRole('button', { name: 'Comment on removed line 4' }))
    const box = () => screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Comment on removed line 4' })
    fireEvent.change(box(), { target: { value: 'Keep it' } })
    rerender(shown('seen', taken(9)))
    expect(box().value).toBe('Keep it')
    // The same line there, numbered as the file was then, takes no comment and doesn't move the one being written.
    fireEvent.click(screen.getByRole('button', { name: 'Comment on removed line 9' }))
    expect(box().value).toBe('Keep it')
    fireEvent.keyDown(box(), { key: 'Enter' })
    expect(onComment).toHaveBeenCalledWith(expect.objectContaining({ note: 'Keep it', side: 'old', start: 4, end: 4 }))
  })

  it('goes with its words to the lines it is taken to, and starts empty once put away', () => {
    writing()
    fireEvent.click(screen.getByRole('button', { name: 'Comment on line 1' }))
    write('Rename them')
    fireEvent.click(screen.getByRole('button', { name: 'Comment on line 3' }), { shiftKey: true })
    expect(screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Comment on lines 1–3' }).value).toBe('Rename them')
    expect(field()).toHaveFocus()
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    fireEvent.click(screen.getByRole('button', { name: 'Comment on line 1' }))
    expect(field()?.value).toBe('')
  })

  it('is there on coming back from another file, each file with its own', () => {
    const ROUTER = 'src/refunds/router.ts'
    const LIMIT = 'src/charges/limit.ts'
    const shown = (selected: string) => (
      <ChangeView
        branch="b"
        files={FILES}
        selected={selected}
        onSelect={vi.fn()}
        onClose={vi.fn()}
        onComment={vi.fn()}
        view={selected === ROUTER ? read('a', 'b', 'c') : read('x', 'y')}
      />
    )
    const { rerender } = render(shown(ROUTER))
    fireEvent.click(screen.getByRole('button', { name: 'Comment on line 2' }))
    write('Rename it')
    rerender(shown(LIMIT))
    expect(field()).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Comment on line 1' }))
    write('Why?')
    rerender(shown(ROUTER))
    expect(screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Comment on line 2' }).value).toBe('Rename it')
    fireEvent.keyDown(field() as HTMLElement, { key: 'Escape' })
    rerender(shown(LIMIT))
    expect(field()?.value).toBe('Why?')
    // Put away, or with nothing written, there is none to come back to.
    rerender(shown(ROUTER))
    expect(field()).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Comment on line 3' }))
    rerender(shown(LIMIT))
    rerender(shown(ROUTER))
    expect(field()).toBeNull()
  })

  it('is there on opening what changed again, until it is put away', () => {
    const open = () =>
      render(
        <ChangeView
          memory="changes:1"
          branch="b"
          files={FILES}
          selected="src/refunds/router.ts"
          onSelect={vi.fn()}
          onClose={vi.fn()}
          onComment={vi.fn()}
          view={read('a', 'b', 'c')}
        />,
      )
    const first = open()
    fireEvent.click(screen.getByRole('button', { name: 'Comment on line 2' }))
    write('Rename it')
    first.unmount()
    const again = open()
    expect(screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Comment on line 2' }).value).toBe('Rename it')
    fireEvent.keyDown(field() as HTMLElement, { key: 'Escape' })
    again.unmount()
    open()
    expect(field()).toBeNull()
  })

  it('keeps what one gathered before is changed to, though its lines are gone', () => {
    const one = { id: 'c1', path: 'src/refunds/router.ts', note: 'Was', state: 'draft', side: 'new', start: 2, end: 2, n: 1 } as const
    const code = [{ kind: 'added', text: 'b' }] as const
    const shown = (line: number | null, view: ChangeViewProps['view']) => (
      <ChangeView
        branch="b"
        files={FILES}
        selected="src/refunds/router.ts"
        onSelect={vi.fn()}
        onClose={vi.fn()}
        onComment={vi.fn()}
        onEditComment={vi.fn()}
        comments={[{ ...one, code, line }]}
        view={view}
      />
    )
    const { rerender } = render(shown(2, read('a', 'b')))
    fireEvent.click(screen.getByRole('button', { name: 'Edit' }))
    write('Is')
    rerender(shown(2, { state: 'loading' }))
    expect(field()?.value).toBe('Is')
    rerender(shown(null, read('a')))
    expect(field()?.value).toBe('Is')
    rerender(shown(1, read('b')))
    expect(field()?.value).toBe('Is')
  })
})
