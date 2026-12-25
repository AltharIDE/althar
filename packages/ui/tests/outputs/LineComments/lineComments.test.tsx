import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { DiffLineKind } from '../../../src/foundations/vocabulary'
import type { DiffLine } from '../../../src/thread/Diff/Diff'
import {
  CommentExcerpt,
  LineCommentBox,
  LineCommentNote,
  pickedAgain,
  pickedLines,
  QUOTED_LINE_TEXT,
  QUOTED_LINES,
  type ViewedComment,
} from '../../../src/outputs/LineComments/LineComments'

const line = (kind: DiffLine['kind'], text: string, at: number): DiffLine => {
  if (kind === DiffLineKind.Hunk) return { kind, text }
  if (kind === DiffLineKind.Removed) return { kind, old: at, text }
  if (kind === DiffLineKind.Added) return { kind, new: at, text }
  return { kind, old: at, new: at + 10, text }
}

const comment = (more: Partial<ViewedComment> = {}): ViewedComment => ({
  id: 'c1',
  path: 'src/app.ts',
  note: 'Rename it',
  state: 'draft',
  side: 'new',
  start: 4,
  end: 4,
  line: 4,
  n: 2,
  code: [{ kind: 'context', text: 'const a = 1' }],
  ...more,
})

describe('comments on lines of a diff', () => {
  it('quotes the new file’s lines where the stretch has any, and the old file’s where it only took lines out', () => {
    const lines = [
      line(DiffLineKind.Hunk, '@@', 0),
      line(DiffLineKind.Context, 'kept', 3),
      line(DiffLineKind.Removed, 'old', 4),
      line(DiffLineKind.Added, 'new', 8),
    ]
    expect(pickedLines(lines, { from: 0, to: 0 })).toBeNull()
    expect(pickedLines(lines, { from: 3, to: 1 })).toMatchObject({ side: 'new', start: 8, end: 13 })
    const gone = pickedLines(
      [line(DiffLineKind.Context, 'before', 2), line(DiffLineKind.Removed, 'a', 9), line(DiffLineKind.Removed, 'b', 11)],
      { from: 1, to: 2 },
    )
    expect(gone).toMatchObject({ side: 'old', start: 9, end: 11, under: 12 })
    expect(pickedLines([line(DiffLineKind.Removed, 'a', 3), line(DiffLineKind.Removed, 'b', 4)], { from: 0, to: 1 })).toMatchObject({
      side: 'old',
      under: 0,
    })
    const long = 'x'.repeat(QUOTED_LINE_TEXT + 25)
    const many = Array.from({ length: QUOTED_LINES + 2 }, (_, index) => line(DiffLineKind.Added, index === 0 ? long : 'y', index + 1))
    const quoted = pickedLines(many, { from: 0, to: many.length - 1 })
    expect(quoted?.code).toHaveLength(QUOTED_LINES)
    expect(quoted?.code[0]?.text).toHaveLength(QUOTED_LINE_TEXT)
  })

  it('finds the lines picked in lines read again, the nearest of those alike, and says where they are gone', () => {
    const was = [line(DiffLineKind.Hunk, '@@', 0), line(DiffLineKind.Added, 'a', 1), line(DiffLineKind.Added, 'b', 2)]
    const now = [line(DiffLineKind.Hunk, '@@ more', 0), line(DiffLineKind.Added, 'new', 1), ...was.slice(1), ...was.slice(1)]
    expect(pickedAgain(was, { from: 1, to: 2 }, now)).toEqual({ from: 2, to: 3 })
    expect(pickedAgain(was, { from: 0, to: 0 }, now)).toEqual({ from: 0, to: 0 })
    expect(pickedAgain(was, { from: 1, to: 2 }, was.slice(0, 2))).toBeNull()
    expect(pickedAgain(was, { from: 1, to: 2 }, [])).toBeNull()
  })

  it('adds a comment on Enter, keeps a shifted line, and leaves on Escape', () => {
    const onSubmit = vi.fn()
    const onCancel = vi.fn()
    const onRemove = vi.fn()
    render(<LineCommentBox lines="Lines 4–6" n={2} existing onSubmit={onSubmit} onCancel={onCancel} onRemove={onRemove} />)
    const field = screen.getByRole('textbox', { name: 'Comment on lines 4–6' })
    fireEvent.keyDown(field, { key: 'Enter' })
    expect(onSubmit).not.toHaveBeenCalled()
    fireEvent.change(field, { target: { value: '  Say this  ' } })
    fireEvent.keyDown(field, { key: 'Enter', shiftKey: true })
    expect(onSubmit).not.toHaveBeenCalled()
    fireEvent.keyDown(field, { key: 'Enter', isComposing: true })
    expect(onSubmit).not.toHaveBeenCalled()
    fireEvent.keyDown(field, { key: 'Enter' })
    expect(onSubmit).toHaveBeenCalledWith('Say this')
    fireEvent.keyDown(field, { key: 'Escape' })
    expect(onCancel).toHaveBeenCalledOnce()
    fireEvent.click(screen.getByRole('button', { name: 'Remove' }))
    expect(onRemove).toHaveBeenCalledOnce()
    expect(screen.getByRole('button', { name: 'Save' })).toBeTruthy()
  })

  it('says where a comment stands, and opens its place in the diff', () => {
    const onEdit = vi.fn()
    const onRemove = vi.fn()
    const onOpen = vi.fn()
    const { rerender } = render(<LineCommentNote comment={comment({ line: null })} current showPath onEdit={onEdit} onRemove={onRemove} />)
    expect(screen.getByText('On an earlier version')).toBeTruthy()
    expect(screen.getByText(/src\/app\.ts/)).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Edit' }))
    fireEvent.click(screen.getByRole('button', { name: 'Remove' }))
    expect(onEdit).toHaveBeenCalledOnce()
    expect(onRemove).toHaveBeenCalledOnce()
    rerender(<LineCommentNote comment={comment({ state: 'sent', sentAt: '2m', n: undefined })} />)
    expect(screen.getByText('2m')).toBeTruthy()
    rerender(<LineCommentNote comment={comment({ state: 'addressed' })} />)
    expect(screen.getByText('Addressed')).toBeTruthy()

    const shown = {
      id: 'c1',
      path: 'src/dir/app.ts',
      note: 'Rename it',
      side: 'old' as const,
      start: 3,
      end: 5,
      code: [
        { kind: 'removed' as const, text: 'old' },
        { kind: 'added' as const, text: 'new' },
        { kind: 'context' as const, text: 'kept' },
      ],
    }
    rerender(<CommentExcerpt comment={shown} most={1} onOpen={onOpen} />)
    expect(screen.getByRole('button', { name: /Open src\/dir\/app\.ts/ })).toBeTruthy()
    expect(screen.getByText('2 more lines')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: /Open/ }))
    expect(onOpen).toHaveBeenCalledOnce()
    rerender(<CommentExcerpt comment={{ ...shown, note: '', side: 'new', start: 3, end: 3, path: 'alone.ts' }} most={2} />)
    expect(screen.queryByRole('button')).toBeNull()
    expect(screen.getByText('1 more line')).toBeTruthy()
    expect(screen.queryByText('Rename it')).toBeNull()
  })
})
