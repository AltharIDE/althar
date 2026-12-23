import { cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { README_DIFF } from '../../src/fixtures/thread/diffs'
import { limitsFound, limitsRead } from '../../src/fixtures/thread/code'
import { AttachmentKind } from '../../src/foundations/vocabulary'
import { ChangeView, type ChangeViewProps, type ViewedFile } from '../../src/outputs/ChangeView/ChangeView'
import { CanvasPanel } from '../../src/thread/Canvas/CanvasPanel'
import { type FoundFile, panelMode } from '../../src/thread/Code/code'
import { CodePanel, modesOf } from '../../src/thread/Code/CodeView'
import { FileArtifact } from '../../src/thread/FileArtifact/FileArtifact'
import { ThreadShellProvider } from '../../src/thread/Shell/Shell'
import { You } from '../../src/thread/You/You'

/*
 * Where a file of a kind Althar shows opens: the Changes view, a file named in code, one a turn hands back, and one
 * sent with a message. Each is given the file as its host shows it.
 */

const labels = () => screen.getAllByRole('radio').map((radio) => radio.textContent)

describe('in the Changes view', () => {
  const changed = (path: string, more: Partial<ViewedFile> = {}): ViewedFile => ({ path, status: 'modified', add: 3, del: 1, ...more })
  const open = (file: ViewedFile, more: Partial<ChangeViewProps> = {}) => {
    const viewer = vi.fn((one: ViewedFile) => <p>{`as it looks: ${one.path}`}</p>)
    render(
      <ChangeView
        branch="althar/mer-231"
        files={[file]}
        selected={file.path}
        onSelect={() => {}}
        view={{ state: 'ready', lines: README_DIFF, whole: true }}
        onClose={() => {}}
        viewer={viewer}
        {...more}
      />,
    )
    return screen.getByRole('dialog', { name: 'Changes' })
  }

  it('shows a binary file as it looks, and one git takes for text, with no diff to choose', () => {
    open(changed('report.xlsx', { binary: true }))
    expect(screen.getByText('as it looks: report.xlsx')).toBeInTheDocument()
    expect(screen.queryByRole('radio')).not.toBeInTheDocument()
  })

  it('shows a PDF git takes for text as a PDF', () => {
    open(changed('form.pdf'))
    expect(screen.getByText('as it looks: form.pdf')).toBeInTheDocument()
    expect(screen.queryByRole('radio')).not.toBeInTheDocument()
  })

  it('names a binary file it can’t show', () => {
    open(changed('build.zip', { binary: true }), { viewer: () => null })
    expect(screen.getByText('A binary file. Its contents aren’t shown.')).toBeInTheDocument()
  })

  it('shows a drawing as it looks, with its diff a press away', () => {
    const view = open(changed('logo.svg'))
    expect(labels()).toEqual(['Rendered', 'Source'])
    expect(screen.getByText('as it looks: logo.svg')).toBeInTheDocument()
    fireEvent.keyDown(view, { key: 'm' })
    expect(screen.getByRole('radio', { name: /Source/ })).toBeChecked()
    expect(screen.queryByText('as it looks: logo.svg')).not.toBeInTheDocument()
  })

  it('shows the diff, never the file as it looks, where Source is chosen', async () => {
    for (const path of ['logo.svg', 'refunds.csv', 'refunds.tsv', 'analysis.ipynb']) {
      const view = open(changed(path))
      await userEvent.click(within(view).getByRole('radio', { name: /Rendered|Table/ }))
      expect(within(view).getByText(`as it looks: ${path}`)).toBeInTheDocument()
      await userEvent.click(within(view).getByRole('radio', { name: /Source/ }))
      expect(within(view).queryByText(/as it looks/)).not.toBeInTheDocument()
      expect(view).toHaveTextContent('Limits and reasons')
      cleanup()
    }
  })

  it('shows a table’s diff first, which says what changed in it', () => {
    open(changed('refunds.csv'))
    expect(screen.getByRole('radio', { name: /Source/ })).toBeChecked()
    fireEvent.click(screen.getByRole('radio', { name: /Rendered/ }))
    expect(screen.getByText('as it looks: refunds.csv')).toBeInTheDocument()
  })

  it('has only the diff of a drawing its host doesn’t show', () => {
    open(changed('logo.svg'), { viewer: () => null })
    expect(screen.queryByRole('radio')).not.toBeInTheDocument()
  })
})

describe('where its name is written', () => {
  const { line: _line, end: _end, ...whole } = limitsFound as FoundFile
  const found = (path: string, more: Partial<FoundFile> = {}): FoundFile => ({
    ...whole,
    path,
    since: null,
    changed: null,
    ...more,
  })
  const panel = (one: FoundFile, mode = panelMode(one), shown = true) =>
    render(
      <CodePanel
        found={one}
        mode={mode}
        onMode={() => {}}
        read={limitsRead}
        change={null}
        viewer={shown ? <p>as it looks</p> : undefined}
        onGo={() => {}}
        onClose={() => {}}
      />,
    )

  it('shows a PDF as a PDF, whatever git takes it for, with no ways to choose', () => {
    expect(modesOf(found('form.pdf', { changed: { add: 1, del: 1 } }))).toEqual([])
    panel(found('form.pdf'))
    expect(screen.getByText('as it looks')).toBeInTheDocument()
  })

  it('shows one that isn’t text, and says so where its host shows none', () => {
    const one = found('report.xlsx', { content: 'binary' })
    const { unmount } = panel(one)
    expect(screen.getByText('as it looks')).toBeInTheDocument()
    unmount()
    panel(one, 'now', false)
    expect(screen.getByText('Not text')).toBeInTheDocument()
  })

  it('shows a table as a table first, and its source, or the lines named in it, as text', () => {
    const one = found('refunds.csv')
    expect(panelMode(one)).toBe('rendered')
    expect(panelMode({ ...one, line: 3 })).toBe('now')
    expect(modesOf(one).map((mode) => mode.label)).toEqual(['Rendered', 'Source'])
    expect(modesOf({ ...one, changed: { add: 4, del: 1 } }).map((mode) => mode.label)).toEqual(['Rendered', 'Source', 'Change +4 −1'])
    const { unmount } = panel(one)
    expect(screen.getByText('as it looks')).toBeInTheDocument()
    unmount()
    panel(one, 'now')
    expect(screen.queryByText('as it looks')).not.toBeInTheDocument()
  })
})

describe('handed back by a turn', () => {
  it('opens in the side panel from its card, by where the host reads it', async () => {
    const openFile = vi.fn()
    const { rerender } = render(
      <ThreadShellProvider value={{ openFile }}>
        <FileArtifact path="report.pdf" source="/t/report.pdf" kind="PDF" shows />
      </ThreadShellProvider>,
    )
    await userEvent.click(screen.getByRole('button', { name: 'View' }))
    expect(openFile).toHaveBeenLastCalledWith({ path: 'report.pdf', source: '/t/report.pdf' })
    rerender(
      <ThreadShellProvider value={{ openFile }}>
        <FileArtifact path="report.pdf" kind="PDF" shows />
      </ThreadShellProvider>,
    )
    await userEvent.click(screen.getByRole('button', { name: 'View' }))
    expect(openFile).toHaveBeenLastCalledWith({ path: 'report.pdf' })
  })

  it('has no View where there is no panel, or for a kind Althar doesn’t show', () => {
    const { rerender } = render(<FileArtifact path="report.pdf" kind="PDF" shows />)
    expect(screen.queryByRole('button', { name: 'View' })).not.toBeInTheDocument()
    rerender(
      <ThreadShellProvider value={{ openFile: () => {} }}>
        <FileArtifact path="build.zip" kind="ZIP" />
      </ThreadShellProvider>,
    )
    expect(screen.queryByRole('button', { name: 'View' })).not.toBeInTheDocument()
  })
})

describe('sent with a message', () => {
  it('opens from its chip, and one with nowhere to open has a still chip', async () => {
    const onOpenAttachment = vi.fn()
    const sent = { id: 'a1', kind: AttachmentKind.File, name: 'form.pdf', opens: true } as const
    render(
      <You attach={[sent, { id: 'a2', kind: AttachmentKind.File, name: 'build.zip', opens: false }]} onOpenAttachment={onOpenAttachment}>
        Fill this in.
      </You>,
    )
    await userEvent.click(screen.getByRole('button', { name: 'Open form.pdf' }))
    expect(onOpenAttachment).toHaveBeenCalledWith(sent)
    expect(screen.getByText('build.zip')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Open build.zip' })).not.toBeInTheDocument()
  })
})

describe('as an artifact', () => {
  it('has its chip in a row above a file with a bar of its own', () => {
    const chip = () => screen.getByText('Sign-in form').closest('[class*="chip"]')
    const { rerender } = render(
      <CanvasPanel name="form" title="Sign-in form" version={1} latest={1} onClose={() => {}} chip={{ apart: true }}>
        <p>pages</p>
      </CanvasPanel>,
    )
    expect(chip()?.closest('.chipApart')).not.toBeNull()
    rerender(
      <CanvasPanel name="form" title="Sign-in form" version={1} latest={1} onClose={() => {}} chip={{}}>
        <p>pages</p>
      </CanvasPanel>,
    )
    expect(chip()?.closest('.chipApart')).toBeNull()
  })
})
