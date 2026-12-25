import { fireEvent, render, screen, within } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { type ArtifactRow, Artifacts, filtered } from '../../../src/screens/Artifacts/Artifacts'
import { BoardsControls, type BoardsTool, type BoardsView } from '../../../src/thread/Canvas/BoardsControls'
import { CanvasPagePlace, CanvasPanel } from '../../../src/thread/Canvas/CanvasPanel'

/*
 * A canvas of boards' own bar (ADR-104): its pages, every board or one at a
 * time with a step through them, its tools and its zoom, each press told at
 * once. The panel's room for what an artifact offers, its bar and a way
 * back, and its comments numbered as their pins. The Artifacts view as
 * cards, narrowed by Filter, sorted, and shown as the table again.
 */

const PAGES = [
  { name: 'Directions', boards: [{ name: 'A present first' }, { name: 'The card leads' }, { name: 'Phone' }] },
  { name: 'Receipt', boards: [{ name: 'Desktop' }] },
]

function Bar({ onZoom = () => {}, onPage = () => {} }: { onZoom?: (zoom: unknown) => void; onPage?: (page: number) => void }) {
  const [view, setView] = useState<BoardsView>('every')
  const [tool, setTool] = useState<BoardsTool>('point')
  const [board, setBoard] = useState({ page: 0, board: 0 })
  const all = PAGES.flatMap((page, p) => page.boards.map((_, b) => ({ page: p, board: b })))
  return (
    <BoardsControls
      pages={PAGES}
      view={view}
      page={0}
      board={board}
      zoom={0.183}
      tool={tool}
      onView={setView}
      onPage={onPage}
      onStep={(step) => {
        const at = all.findIndex((one) => one.page === board.page && one.board === board.board)
        setBoard(all[at + step] ?? board)
      }}
      onZoom={onZoom}
      onTool={setTool}
    />
  )
}

describe('a canvas of boards’ bar', () => {
  it('shows every board or one at a time, steps through every page’s boards, and says its zoom', async () => {
    render(<Bar />)
    expect(screen.getByRole('button', { name: 'Zoom: 18%' })).toBeInTheDocument()
    expect(screen.queryByText('1 of 4')).toBeNull()
    await userEvent.click(screen.getByRole('radio', { name: 'One board at a time' }))
    expect(screen.getByText('1 of 4')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Board before' })).toBeDisabled()
    for (const name of ['The card leads', 'Phone', 'Desktop']) {
      await userEvent.click(screen.getByRole('button', { name: 'Next board' }))
      expect(screen.getByText(name)).toBeInTheDocument()
    }
    expect(screen.getByText('4 of 4')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Next board' })).toBeDisabled()
  })

  it('picks a tool, a page or every page, and a zoom', async () => {
    const onZoom = vi.fn()
    const onPage = vi.fn()
    render(<Bar onZoom={onZoom} onPage={onPage} />)
    const tools = screen.getByRole('toolbar', { name: 'Tools' })
    await userEvent.click(within(tools).getByRole('button', { name: 'Move around' }))
    expect(within(tools).getByRole('button', { name: 'Move around' })).toHaveAttribute('aria-pressed', 'true')
    expect(within(tools).getByRole('button', { name: 'Point at a part' })).toHaveAttribute('aria-pressed', 'false')

    await userEvent.click(screen.getByRole('button', { name: 'Pages: Directions' }))
    await userEvent.click(await screen.findByRole('menuitemradio', { name: /Every page/ }))
    expect(onPage).toHaveBeenLastCalledWith(-1)

    for (const [item, zoom] of [
      ['Zoom in', 'in'],
      ['Zoom out', 'out'],
      ['Fit every board', 'fit'],
      ['50%', 0.5],
      ['100%', 1],
      ['200%', 2],
    ] as const) {
      await userEvent.click(screen.getByRole('button', { name: 'Zoom: 18%' }))
      await userEvent.click(await screen.findByRole('menuitem', { name: new RegExp(`^${item}`) }))
      expect(onZoom).toHaveBeenLastCalledWith(zoom)
    }
  })

  it('names no pages where a canvas has only one', () => {
    render(
      <BoardsControls
        pages={[PAGES[0]!]}
        view="one"
        page={0}
        board={{ page: 0, board: 1 }}
        zoom={1}
        tool="use"
        onView={() => {}}
        onPage={() => {}}
        onStep={() => {}}
        onZoom={() => {}}
        onTool={() => {}}
      />,
    )
    expect(screen.queryByRole('button', { name: /^Pages/ })).toBeNull()
    expect(screen.getByText('2 of 3')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Use the boards' })).toHaveAttribute('aria-pressed', 'true')
  })
})

describe('a canvas’s panel', () => {
  it('holds what the artifact offers, its own bar, a way back, and its comments numbered as their pins', async () => {
    const onBack = vi.fn()
    const onPick = vi.fn()
    render(
      <CanvasPanel
        name="gift-a-class"
        title="Gift a class"
        version={2}
        latest={2}
        onClose={() => {}}
        onBack={onBack}
        onCommentPick={onPick}
        extra={<button type="button">Save to repo</button>}
        bar={<div role="toolbar" aria-label="The boards’ own" />}
        fill
        comments={[
          { id: 'c1', version: 2, body: 'Bigger', place: 'h1 on Desktop', answered: false, n: 1 },
          { id: 'c2', version: 1, body: 'Calmer', place: 'Whole canvas', answered: true, answer: 'Done' },
        ]}
      >
        <CanvasPagePlace canvas="cnv_1">
          <p>Over the canvas</p>
        </CanvasPagePlace>
      </CanvasPanel>,
    )
    expect(screen.getByRole('button', { name: 'Save to repo' })).toBeInTheDocument()
    expect(screen.getByRole('toolbar', { name: 'The boards’ own' })).toBeInTheDocument()
    expect(screen.getByText('Over the canvas')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Pin 1' }))
    expect(onPick).toHaveBeenCalledWith('c1')
    expect(screen.queryByRole('button', { name: 'Pin 2' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: /back/i }))
    expect(onBack).toHaveBeenCalled()
  })

  it('beside a conversation, has no head of its own: what it is floats on it, its name opening the artifact', async () => {
    const onOpen = vi.fn()
    const onClose = vi.fn()
    const { rerender } = render(
      <CanvasPanel name="flow" title="Sign-in flow" version={1} latest={1} onClose={onClose} onComment={() => {}} chip={{ onOpen }}>
        <p>The words</p>
      </CanvasPanel>,
    )
    const panel = screen.getByRole('complementary', { name: 'Sign-in flow' })
    expect(within(panel).queryByRole('heading')).toBeNull()
    await userEvent.click(within(panel).getByRole('button', { name: 'Open Sign-in flow' }))
    expect(onOpen).toHaveBeenCalled()
    expect(within(panel).getByRole('button', { name: 'Comment' })).toBeInTheDocument()
    await userEvent.click(within(panel).getByRole('button', { name: 'Close the panel' }))
    expect(onClose).toHaveBeenCalled()
    // A canvas whose own view draws it (a page, a canvas of boards) has none drawn over it here.
    rerender(
      <CanvasPanel name="flow" title="Sign-in flow" version={1} latest={1} onClose={onClose} chip={{ onOpen, drawnByView: true }} fill>
        <CanvasPagePlace canvas="cnv_1" />
      </CanvasPanel>,
    )
    expect(screen.queryByRole('button', { name: 'Open Sign-in flow' })).toBeNull()
  })

  it('in an artifact’s room, has no head of its own: its versions and actions are in the row it is given', async () => {
    const row = document.createElement('div')
    document.body.append(row)
    const onVersion = vi.fn()
    render(
      <CanvasPanel
        name="gift-a-class"
        title="Gift a class"
        version={2}
        latest={3}
        newer={3}
        onVersion={onVersion}
        onClose={() => {}}
        actionsIn={row}
        extra={<button type="button">Save to repo</button>}
        fill
      >
        <CanvasPagePlace canvas="cnv_1" />
      </CanvasPanel>,
    )
    const panel = screen.getByRole('complementary', { name: 'Gift a class' })
    // No head, no close: the room's row is the artifact's.
    expect(within(panel).queryByRole('button', { name: 'Close the panel' })).toBeNull()
    expect(within(panel).queryByText('gift-a-class')).toBeNull()
    expect(within(row).getByRole('button', { name: 'Save to repo' })).toBeInTheDocument()
    expect(within(row).getByText('v2 of 3')).toBeInTheDocument()
    // A newer version than the one shown is still said, over the canvas, with Show.
    expect(within(panel).getByText('v3 is out')).toBeInTheDocument()
    await userEvent.click(within(row).getByRole('button', { name: /Newer version/ }))
    expect(onVersion).toHaveBeenCalledWith(3)
    row.remove()
  })

  it('shows a pin’s number without pressing where nothing listens', () => {
    render(
      <CanvasPanel
        name="n"
        title="T"
        version={1}
        latest={1}
        onClose={() => {}}
        comments={[{ id: 'c1', version: 1, body: 'B', place: 'p', answered: false, n: 3 }]}
      />,
    )
    expect(screen.getByLabelText('Pin 3').tagName).toBe('SPAN')
  })
})

const row = (over: Partial<ArtifactRow> & Pick<ArtifactRow, 'id' | 'title'>): ArtifactRow => ({
  name: over.id,
  kind: 'boards',
  version: 1,
  by: 'Lead of Gift a class',
  when: '2h ago',
  at: '2026-11-21T10:00:00.000Z',
  openComments: 0,
  ...over,
})

const ROWS = [
  row({ id: 'gift', title: 'Gift a class', version: 4, openComments: 2, at: '2026-11-21T12:00:00.000Z' }),
  row({
    id: 'flow',
    title: 'Booking flow',
    kind: 'mermaid',
    saved: { repository: 'kiln', path: 'docs/flows/booking/', state: 'saved' },
    at: '2026-11-21T11:00:00.000Z',
  }),
  row({
    id: 'shot',
    title: 'A calmer checkout',
    kind: 'picture',
    picture: 'data:image/png;base64,AAAA',
    saved: { repository: 'kiln', path: 'design/calmer/', state: 'failed' },
  }),
  row({ id: 'new', title: 'Receipt', kind: 'html', saved: { repository: 'kiln', path: 'design/receipt/', state: 'saving' } }),
]

describe('the Artifacts view as cards', () => {
  it('shows a card each, with a picture or a drawing of its kind and its facts, and opens one pressed', async () => {
    const onOpen = vi.fn()
    render(<Artifacts canvases={ROWS} onOpen={onOpen} />)
    await userEvent.click(screen.getByRole('radio', { name: 'Cards' }))
    const cards = screen.getByRole('list', { name: 'The project’s artifacts' })
    expect(within(cards).getAllByRole('listitem')).toHaveLength(4)
    expect(within(cards).getByText('In git at kiln/docs/flows/booking/')).toBeInTheDocument()
    expect(within(cards).getByText('Saving failed')).toBeInTheDocument()
    expect(within(cards).getByText('Saving to kiln/design/receipt/')).toBeInTheDocument()
    expect(within(cards).getByLabelText('2 open comments')).toBeInTheDocument()
    expect(cards.querySelector('img[src="data:image/png;base64,AAAA"]')).not.toBeNull()
    await userEvent.click(within(cards).getByRole('button', { name: /^Booking flow/ }))
    expect(onOpen).toHaveBeenCalledWith(ROWS[1])
  })

  it('says which are new to you, in the card and the table, and never who made it on a card', async () => {
    const rows = [
      row({ id: 'gift', title: 'Gift a class', version: 4, fresh: true }),
      row({ id: 'flow', title: 'Booking flow', version: 1, fresh: true }),
      row({ id: 'old', title: 'Receipt' }),
    ]
    render(<Artifacts canvases={rows} onOpen={() => {}} />)
    await userEvent.click(screen.getByRole('radio', { name: 'Cards' }))
    const cards = screen.getByRole('list', { name: 'The project’s artifacts' })
    expect(within(cards).getByText('v4 new')).toBeInTheDocument()
    expect(
      within(cards)
        .getAllByText('New')
        .filter((one) => one.getAttribute('aria-hidden') !== 'true'),
    ).toHaveLength(1)
    // What was new and its versions share one place, one showing: the other is hidden from assistive technology.
    expect(within(cards).getByText('4 versions')).toHaveAttribute('aria-hidden', 'true')
    expect(within(cards).queryByText('Lead of Gift a class')).toBeNull()
    await userEvent.click(screen.getByRole('radio', { name: 'List' }))
    expect(screen.getByRole('button', { name: 'Gift a class, v4 new' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Receipt' })).toBeInTheDocument()
  })

  it('says one whose chat stopped before a first version isn’t drawn yet', async () => {
    render(<Artifacts canvases={[row({ id: 'a', title: 'Widgets', drawing: true, stalled: true })]} onOpen={() => {}} />)
    await userEvent.click(screen.getByRole('radio', { name: 'Cards' }))
    expect(screen.getByText('Not drawn yet')).toBeInTheDocument()
    expect(screen.queryByText('Drawing the first version')).toBeNull()
    await userEvent.click(screen.getByRole('radio', { name: 'List' }))
    expect(screen.getByText('Not drawn yet')).toBeInTheDocument()
  })

  it('deletes only once the warning is answered, saying what stays in git', async () => {
    const onDelete = vi.fn()
    const saved = { repository: 'kiln', path: 'design/gift/', state: 'saved' as const }
    const rows = [row({ id: 'gift', title: 'Gift a class', saved })]
    render(<Artifacts canvases={rows} onOpen={() => {}} onDelete={onDelete} />)
    await userEvent.click(screen.getByRole('radio', { name: 'Cards' }))
    const ask = async () => {
      await userEvent.click(screen.getByRole('button', { name: 'More' }))
      await userEvent.click(await screen.findByRole('menuitem', { name: 'Delete…' }))
      return screen.findByRole('dialog', { name: 'Delete “Gift a class”?' })
    }
    const dialog = await ask()
    expect(dialog.textContent).toContain('This can’t be undone.')
    expect(dialog.textContent).toContain('The copy in kiln/design/gift/ stays in git.')
    await userEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }))
    expect(onDelete).not.toHaveBeenCalled()
    await userEvent.click(within(await ask()).getByRole('button', { name: 'Delete' }))
    expect(onDelete).toHaveBeenCalledWith(rows[0])
  })

  it('offers what else a card can be asked from ⋯, or pressing it with the other button', async () => {
    const onOpen = vi.fn()
    const onSaveTo = vi.fn()
    const onDownload = vi.fn()
    const onSeen = vi.fn()
    const rows = [row({ id: 'gift', title: 'Gift a class', version: 2, fresh: true }), row({ id: 'old', title: 'Receipt' })]
    render(<Artifacts canvases={rows} onOpen={onOpen} onSaveTo={onSaveTo} onDownload={onDownload} onSeen={onSeen} />)
    await userEvent.click(screen.getByRole('radio', { name: 'Cards' }))
    const [gift, old] = within(screen.getByRole('list', { name: 'The project’s artifacts' })).getAllByRole('listitem')
    await userEvent.click(within(gift!).getByRole('button', { name: 'More' }))
    const menu = await screen.findByRole('menu', { name: 'More' })
    expect(
      within(menu)
        .getAllByRole('menuitem')
        .map((one) => one.textContent),
    ).toEqual(['Open', 'Save to repo…', 'Download…', 'Mark as seen'])
    await userEvent.click(within(menu).getByRole('menuitem', { name: 'Mark as seen' }))
    expect(onSeen).toHaveBeenCalledWith(rows[0])
    expect(onOpen).not.toHaveBeenCalled()

    // Seen already, it has nothing to mark; the other button opens the same menu.
    await userEvent.pointer({ keys: '[MouseRight]', target: within(old!).getByRole('button', { name: /^Receipt/ }) })
    const again = await screen.findByRole('menu', { name: 'More' })
    expect(within(again).queryByRole('menuitem', { name: 'Mark as seen' })).toBeNull()
    await userEvent.click(within(again).getByRole('menuitem', { name: 'Save to repo…' }))
    expect(onSaveTo).toHaveBeenCalledWith(rows[1])
  })

  it('narrows by Filter, sorts, says when nothing matches, and shows as the table again', async () => {
    render(<Artifacts canvases={ROWS} onOpen={() => {}} />)
    await userEvent.click(screen.getByRole('radio', { name: 'Cards' }))
    const titles = () =>
      within(screen.getByRole('list', { name: 'The project’s artifacts' }))
        .getAllByRole('button')
        .filter((one) => one.getAttribute('aria-haspopup') === null)
        .map((one) => one.textContent ?? '')

    await userEvent.click(screen.getByRole('button', { name: 'Updated' }))
    await userEvent.click(await screen.findByRole('menuitemradio', { name: 'Name' }))
    await userEvent.keyboard('{Escape}')
    expect(titles().map((one) => one.split(/(?=Boards|Diagram|Picture|Page)/)[0])).toEqual([
      'A calmer checkout',
      'Booking flow',
      'Gift a class',
      'Receipt',
    ])

    await userEvent.click(screen.getByRole('button', { name: 'Name' }))
    await userEvent.click(await screen.findByRole('menuitemcheckbox', { name: 'With open comments' }))
    await userEvent.keyboard('{Escape}')
    expect(titles()).toHaveLength(1)
    // No bare count beside the search: the rows say how many there are.
    expect(screen.queryByText('1 of 4')).toBeNull()

    await userEvent.type(screen.getByRole('combobox', { name: 'Find an artifact' }), 'nothing like it')
    // Said once, where the cards are: no matches drop under the field.
    expect(screen.getByText('Nothing matches “nothing like it”.')).toBeInTheDocument()
    expect(screen.queryByRole('listbox')).toBeNull()
    await userEvent.clear(screen.getByRole('combobox', { name: 'Find an artifact' }))
    await userEvent.click(screen.getByRole('button', { name: 'Name · 1 filter' }))
    await userEvent.click(await screen.findByRole('menuitemcheckbox', { name: 'With open comments' }))
    await userEvent.keyboard('{Escape}')

    await userEvent.click(screen.getByRole('radio', { name: 'List' }))
    expect(screen.getByRole('table', { name: 'The project’s artifacts' })).toBeInTheDocument()
    expect(screen.queryByRole('list', { name: 'The project’s artifacts' })).toBeNull()
  })

  it('names who made each in the list, leaving the cell empty where that goes without saying', async () => {
    render(
      <Artifacts
        canvases={[
          row({ id: 'own', title: 'Drawn in its chat', by: '' }),
          row({ id: 'lead', title: 'Drawn by a lead' }),
          row({ id: 'coordinator', title: 'Drawn by the coordinator', by: 'Coordinator' }),
        ]}
        onOpen={() => {}}
      />,
    )
    await userEvent.click(screen.getByRole('radio', { name: 'List' }))
    const table = screen.getByRole('table', { name: 'The project’s artifacts' })
    const column = within(table)
      .getAllByRole('columnheader')
      .findIndex((one) => one.textContent?.includes('Made by'))
    const madeBy = (title: string) =>
      within(within(table).getByRole('row', { name: new RegExp(title) })).getAllByRole('cell')[column]?.textContent
    expect(madeBy('Drawn in its chat')).toBe('')
    expect(madeBy('Drawn by a lead')).toBe('Lead of Gift a class')
    expect(madeBy('Drawn by the coordinator')).toBe('Coordinator')
  })

  it('while typed, offers Best match beside the orders: another order picked orders the cards found', async () => {
    const rows = [
      row({ id: 'b', title: 'Load popover', at: '2026-11-21T09:00:00.000Z' }),
      row({ id: 'a', title: 'A long popover list', at: '2026-11-21T12:00:00.000Z' }),
    ]
    render(<Artifacts canvases={rows} onOpen={() => {}} />)
    await userEvent.click(screen.getByRole('radio', { name: 'Cards' }))
    await userEvent.type(screen.getByRole('combobox', { name: 'Find an artifact' }), 'pop')
    const titles = () =>
      within(screen.getByRole('list', { name: 'The project’s artifacts' }))
        .getAllByRole('listitem')
        .map((one) => one.textContent)
    await userEvent.click(screen.getByRole('button', { name: 'Best match' }))
    expect(screen.getByRole('menuitemradio', { name: 'Best match' })).toHaveAttribute('aria-checked', 'true')
    await userEvent.click(screen.getByRole('menuitemradio', { name: 'Name' }))
    expect(screen.getByRole('button', { name: 'Name' })).toBeInTheDocument()
    expect(titles()).toEqual([expect.stringContaining('A long popover list'), expect.stringContaining('Load popover')])
  })

  it('leaves the keys to an input method while it composes: Return confirms its word, opening nothing', async () => {
    const onOpen = vi.fn()
    render(<Artifacts canvases={[row({ id: 'pop', title: 'Load popover' })]} onOpen={onOpen} />)
    const field = screen.getByRole('combobox', { name: 'Find an artifact' })
    await userEvent.type(field, 'pop')
    fireEvent.keyDown(field, { key: 'Enter', isComposing: true })
    expect(onOpen).not.toHaveBeenCalled()
    fireEvent.keyDown(field, { key: 'Enter' })
    expect(onOpen).toHaveBeenCalledTimes(1)
  })

  it('finds fuzzily as you type: the best matches under the field, the cards narrowed and marked, opened by key', async () => {
    const onOpen = vi.fn()
    const rows = [
      row({ id: 'pop', title: 'Load popover', at: '2026-11-21T09:00:00.000Z' }),
      row({ id: 'lobby', title: 'Usage lobby', by: 'Lead of Plan usage', at: '2026-11-21T12:00:00.000Z' }),
      row({ id: 'list', title: 'Long list of options', at: '2026-11-21T11:00:00.000Z' }),
    ]
    render(<Artifacts canvases={rows} onOpen={onOpen} />)
    await userEvent.click(screen.getByRole('radio', { name: 'Cards' }))
    const field = screen.getByRole('combobox', { name: 'Find an artifact' })
    await userEvent.type(field, 'lpop')
    expect(field).toHaveAttribute('aria-expanded', 'true')
    const found = screen.getByRole('listbox', { name: 'Best matches' })
    expect(
      within(found)
        .getAllByRole('option')
        .map((one) => one.textContent),
    ).toEqual([expect.stringContaining('Load popover')])
    // The cards behind narrow, the best first, the letters typed marked; and while typed, the order says so.
    const cards = screen.getByRole('list', { name: 'The project’s artifacts' })
    expect(within(cards).getAllByRole('listitem')).toHaveLength(1)
    expect([...cards.querySelectorAll('mark')].map((one) => one.textContent).join('')).toBe('Lpop')
    expect(screen.getByRole('button', { name: 'Best match' })).toBeInTheDocument()

    // Who made it finds it too, by a word that begins with what was typed.
    await userEvent.clear(field)
    await userEvent.type(field, 'plan')
    expect(within(screen.getByRole('listbox')).getAllByRole('option')).toHaveLength(1)

    // ↓ and ↑ move through the matches; Return opens the one lit.
    await userEvent.clear(field)
    await userEvent.type(field, 'lo')
    const options = () => within(screen.getByRole('listbox')).getAllByRole('option')
    expect(options()[0]).toHaveAttribute('aria-selected', 'true')
    await userEvent.keyboard('{ArrowDown}')
    expect(options()[1]).toHaveAttribute('aria-selected', 'true')
    expect(field).toHaveAttribute('aria-activedescendant', options()[1]!.id)
    await userEvent.keyboard('{Enter}')
    expect(onOpen).toHaveBeenCalledTimes(1)

    // Escape puts the matches away, keeping the words; again, it clears them.
    await userEvent.keyboard('{Escape}')
    expect(screen.queryByRole('listbox')).toBeNull()
    expect(field).toHaveValue('lo')
    await userEvent.keyboard('{Escape}')
    expect(field).toHaveValue('')
    expect(within(cards).getAllByRole('listitem')).toHaveLength(3)
  })

  it('opens the match moved to where another takes its place', async () => {
    const onOpen = vi.fn()
    const rows = [row({ id: 'a', title: 'Plan', at: '2026-03-03T10:00:00Z' }), row({ id: 'b', title: 'Plan', at: '2026-03-02T10:00:00Z' })]
    const { rerender } = render(<Artifacts canvases={rows} onOpen={onOpen} />)
    await userEvent.type(screen.getByRole('combobox'), 'Plan')
    await userEvent.keyboard('{ArrowDown}')
    rerender(<Artifacts canvases={[row({ id: 'c', title: 'Plan', at: '2026-03-04T10:00:00Z' }), ...rows]} onOpen={onOpen} />)
    await userEvent.keyboard('{Enter}')
    expect(onOpen).toHaveBeenCalledWith(expect.objectContaining({ id: 'b' }))
  })

  it('narrows by kind from its menu, each kind with how many it has', async () => {
    const rows = [row({ id: 'a', title: 'Gift a class' }), row({ id: 'b', title: 'Booking flow', kind: 'mermaid' })]
    render(<Artifacts canvases={rows} onOpen={() => {}} />)
    await userEvent.click(screen.getByRole('button', { name: 'All kinds' }))
    await userEvent.click(await screen.findByRole('menuitemradio', { name: /^Diagrams/ }))
    expect(screen.getByRole('button', { name: 'Diagrams' })).toBeInTheDocument()
    expect(within(screen.getByRole('list', { name: 'The project’s artifacts' })).getAllByRole('listitem')).toHaveLength(1)
  })

  it('keeps those saved, those commented on, or both', () => {
    expect(filtered(ROWS, { saved: true, commented: false }).map((one) => one.id)).toEqual(['flow', 'shot', 'new'])
    expect(filtered(ROWS, { saved: false, commented: true }).map((one) => one.id)).toEqual(['gift'])
    expect(filtered(ROWS, { saved: true, commented: true })).toEqual([])
  })
})
