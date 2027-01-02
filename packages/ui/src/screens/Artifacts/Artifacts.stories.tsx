import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { Artifacts } from './Artifacts'

/* A project's artifacts as one table: filtered by kind, searched and sorted; narrow; and none yet, wide and narrow. As cards: each with a picture of it or a drawing of its kind, where it is saved, narrowed by Filter. */

const meta = {
  title: 'Screens/Artifacts',
  component: Artifacts,
  parameters: { layout: 'fullscreen' },
  args: {
    layout: 'list',
    onOpen: fn(),
    canvases: [
      {
        id: 'cnv_a',
        name: 'sign-in',
        title: 'Sign-in, three directions',
        kind: 'markdown',
        version: 3,
        by: 'Lead of Redesign sign-in',
        when: '4m ago',
        at: '2026-11-10T14:32:00.000Z',
        openComments: 1,
      },
      {
        id: 'cnv_b',
        name: 'sign-in-page',
        title: 'Sign-in page',
        kind: 'html',
        version: 2,
        by: 'Lead of Build sign-in',
        when: '46m ago',
        at: '2026-11-10T13:50:00.000Z',
        openComments: 0,
      },
      {
        id: 'cnv_c',
        name: 'architecture',
        title: 'How the runtime fits together',
        kind: 'mermaid',
        version: 5,
        by: 'Coordinator',
        when: '2h ago',
        at: '2026-11-10T12:20:00.000Z',
        openComments: 0,
      },
      {
        id: 'cnv_d',
        name: 'checkout-funnel',
        title: 'Checkout funnel',
        kind: 'svg',
        version: 1,
        by: 'Lead of Funnel report',
        when: '8 Nov',
        at: '2026-11-08T09:12:00.000Z',
        openComments: 2,
      },
      {
        id: 'cnv_e',
        name: 'empty-states',
        title: 'Empty states, before and after',
        kind: 'picture',
        version: 1,
        by: 'Lead of Redesign sign-in',
        when: 'Yesterday',
        at: '2026-11-09T16:44:00.000Z',
        openComments: 0,
      },
    ],
  },
  decorators: [
    (Story) => (
      <div style={{ height: '100vh', background: 'var(--n-2)' }}>
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof Artifacts>
export default meta
type Story = StoryObj<typeof meta>

const names = (canvas: HTMLElement) =>
  within(canvas)
    .getAllByRole('row')
    .slice(1)
    .map((row) => within(row).queryAllByRole('button')[0]?.textContent ?? row.textContent)

/** Newest first; a row opens its artifact. */
export const Some: Story = {
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await expect(names(canvasElement)).toEqual([
      'Sign-in, three directions',
      'Sign-in page',
      'How the runtime fits together',
      'Empty states, before and after',
      'Checkout funnel',
    ])
    await userEvent.click(c.getByRole('button', { name: 'Sign-in page' }))
    await expect(args.onOpen).toHaveBeenCalledWith(expect.objectContaining({ id: 'cnv_b' }))
  },
}

/** One new since it was last looked at, marked on its glyph; and what went wrong with the last thing done here, under the title. */
export const NewAndRefused: Story = {
  args: {
    error: 'Althar couldn’t delete Sign-in page. Check you’re online.',
    canvases: meta.args.canvases.map((one, at) => (at === 0 ? { ...one, fresh: true } : one)),
  },
}

/** Saved in git, being saved, and one whose last save failed, as each card's foot says. */
export const CardsInGit: Story = {
  args: {
    layout: 'cards',
    canvases: meta.args.canvases.map((one, at) => ({
      ...one,
      saved: at > 2 ? null : { repository: 'web', path: 'docs/artifacts', state: (['saved', 'saving', 'failed'] as const)[at] ?? 'saved' },
    })),
  },
}

/** The reads haven't answered: card-shaped placeholders, never the empty state. */
export const Loading: Story = {
  args: { canvases: [], loading: true },
  play: async ({ canvasElement }) => {
    await expect(canvasElement.querySelector('[data-testid="artifacts-loading"]')?.children.length).toBe(4)
    await expect(within(canvasElement).queryByText('No artifacts yet')).toBeNull()
  },
}

/** A kind chosen, then words searched for, then sorted by name, and words that match nothing. */
export const Narrowed: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const page = within(document.body)
    await userEvent.click(c.getByRole('button', { name: 'All kinds' }))
    await userEvent.click(await page.findByRole('menuitemradio', { name: /^Documents/ }))
    await expect(names(canvasElement)).toEqual(['Sign-in, three directions'])
    // No bare count beside the search: the rows say how many there are.
    await expect(c.queryByText('1 of 5')).toBeNull()
    await userEvent.click(c.getByRole('button', { name: 'Documents' }))
    await userEvent.click(await page.findByRole('menuitemradio', { name: /^All kinds/ }))
    await userEvent.type(c.getByRole('combobox', { name: 'Find an artifact' }), 'sign')
    await userEvent.click(c.getByRole('button', { name: 'Name' }))
    await expect(c.getByRole('columnheader', { name: /Name/ })).toHaveAttribute('aria-sort', 'ascending')
    await expect(names(canvasElement)).toEqual(['Empty states, before and after', 'Sign-in page', 'Sign-in, three directions'])
    await userEvent.clear(c.getByRole('combobox', { name: 'Find an artifact' }))
    await userEvent.type(c.getByRole('combobox', { name: 'Find an artifact' }), 'invoice')
    await expect(c.getByText('Nothing matches “invoice”.')).toBeInTheDocument()
  },
}

/** As cards, found fuzzily: the best matches drop under the field, the letters typed marked, and Return opens the one lit. */
export const Found: Story = {
  args: { layout: 'cards' },
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await userEvent.type(c.getByRole('combobox', { name: 'Find an artifact' }), 'rft')
    const found = c.getByRole('listbox', { name: 'Best matches' })
    await expect(within(found).getAllByRole('option')[0]).toHaveTextContent('How the runtime fits together')
    await userEvent.keyboard('{Enter}')
    await expect(args.onOpen).toHaveBeenCalledWith(expect.objectContaining({ title: 'How the runtime fits together' }))
  },
}

/** Sorted by open comments, most first. */
export const ByComments: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Comments' }))
    await expect(names(canvasElement)[0]).toBe('Checkout funnel')
  },
}

/** Narrow: what it is, its comments and when stay. */
export const Narrow: Story = {
  decorators: [
    (Story) => (
      <div style={{ width: 560 }}>
        <Story />
      </div>
    ),
  ],
}

/** One kind only: no filter to choose from. */
export const OneKind: Story = {
  args: {
    canvases: [
      {
        id: 'cnv_a',
        name: 'sign-in',
        title: 'Sign-in, three directions',
        kind: 'markdown',
        version: 3,
        by: 'Lead of Redesign sign-in',
        when: '4m ago',
        at: '2026-11-10T14:32:00.000Z',
        openComments: 1,
      },
    ],
  },
}

/** None yet: a wall of faint drawings where the table will be, and what will be here where it fades. */
export const None: Story = {
  args: { canvases: [] },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('No artifacts yet')).toBeInTheDocument()
    await expect(c.queryByRole('table')).toBeNull()
  },
}

/** None yet, narrow: the wall is cut by the view's edges and still fades into them. */
export const NoneNarrow: Story = {
  args: { canvases: [] },
  decorators: Narrow.decorators,
}

/** As cards: a picture of each (a drawing of its kind where there is none yet), its facts, and where it is saved. */
export const Cards: Story = {
  args: {
    layout: 'cards',
    canvases: [
      {
        id: 'cnv_g',
        name: 'gift-a-class',
        title: 'Gift a class',
        kind: 'boards',
        version: 4,
        by: 'Lead of Gift a class',
        when: '12m ago',
        at: '2026-11-21T12:00:00.000Z',
        openComments: 2,
        saved: { repository: 'kiln', path: 'design/gift-a-class/', state: 'saved' },
      },
      {
        id: 'cnv_f',
        name: 'booking-flow',
        title: 'Booking flow',
        kind: 'mermaid',
        version: 1,
        by: 'Coordinator',
        when: '2h ago',
        at: '2026-11-21T10:00:00.000Z',
        openComments: 0,
        saved: { repository: 'kiln', path: 'docs/flows/booking/', state: 'saving' },
      },
      {
        id: 'cnv_r',
        name: 'receipt',
        title: 'Receipt, email and page',
        kind: 'html',
        version: 2,
        by: 'Lead of Gift a class',
        when: 'yesterday',
        at: '2026-11-20T10:00:00.000Z',
        openComments: 0,
      },
      {
        id: 'cnv_n',
        name: 'notes',
        title: 'What we learned from five interviews',
        kind: 'markdown',
        version: 3,
        by: 'Lead of Research the gift flow',
        when: '3d ago',
        at: '2026-11-18T10:00:00.000Z',
        openComments: 1,
      },
    ],
  },
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await expect(c.getByText('In git at kiln/design/gift-a-class/')).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: /^Booking flow/ }))
    await expect(args.onOpen).toHaveBeenCalledWith(expect.objectContaining({ id: 'cnv_f' }))
  },
}

/** As cards, narrowed to those with open comments. */
export const CardsFiltered: Story = {
  args: { ...Cards.args, filter: { saved: false, commented: true } },
}

/** As cards, and nothing is what is looked for. */
export const CardsNoMatch: Story = {
  args: Cards.args,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.type(c.getByRole('combobox', { name: 'Find an artifact' }), 'invoice')
    await expect(await c.findByText('Nothing matches “invoice”.')).toBeInTheDocument()
  },
}

/** As cards, with one its own chat is still drawing the first version of, first. */
export const CardsDrawing: Story = {
  args: {
    ...Cards.args,
    canvases: [
      {
        id: 'task_mood',
        name: '',
        title: 'Mood board for the spring classes',
        kind: 'boards',
        version: 0,
        by: '',
        when: 'just now',
        at: '2026-11-21T12:20:00.000Z',
        openComments: 0,
        drawing: true,
      },
      ...(Cards.args?.canvases ?? []),
    ],
  },
  play: async ({ canvasElement }) => {
    const card = within(canvasElement).getByRole('button', { name: /^Mood board for the spring classes/ })
    await expect(within(card).getByText('Drawing the first version')).toBeVisible()
  },
}

/** As cards, two new to you: what is new says so in violet, where the versions are, until each is opened. */
export const CardsNew: Story = {
  args: {
    ...Cards.args,
    canvases: (Cards.args?.canvases ?? []).map((one, i) => (i < 2 ? { ...one, fresh: true } : one)),
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('v4 new')).toBeVisible()
  },
}

/** ⋯ on a card: open it, save it to a repository, download it, mark one new to you as seen, or delete it. */
export const CardMenu: Story = {
  args: { ...CardsNew.args, onSaveTo: fn(), onDownload: fn(), onSeen: fn(), onDelete: fn() },
  play: async ({ canvasElement }) => {
    const [first] = within(canvasElement).getAllByRole('listitem')
    if (first === undefined) throw new Error('No card')
    await userEvent.click(within(first).getByRole('button', { name: 'More' }))
  },
}

/** ⋯'s Delete asks first, saying what goes, that it can't be undone, and that what is in git stays. */
export const CardDelete: Story = {
  args: { ...CardsNew.args, onDelete: fn() },
  play: async ({ canvasElement }) => {
    const [first] = within(canvasElement).getAllByRole('listitem')
    if (first === undefined) throw new Error('No card')
    await userEvent.click(within(first).getByRole('button', { name: 'More' }))
    await userEvent.click(await within(document.body).findByRole('menuitem', { name: 'Delete…' }))
  },
}
