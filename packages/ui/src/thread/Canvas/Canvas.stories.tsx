import type { Decorator, Meta, StoryObj } from '@storybook/react-vite'
import { useState, type ReactNode } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { STORE_SHOTS } from '../../fixtures/thread/artifacts'
import { Button } from '../../primitives/Button/Button'
import { Popover } from '../../primitives/Popover/Popover'
import { Markdown } from '../Markdown/Markdown'
import { ThreadShellProvider } from '../Shell/Shell'
import { ArtifactHead } from './ArtifactHead'
import { BoardsControls, type BoardsTool, type BoardsView } from './BoardsControls'
import { CanvasLine } from './CanvasLine'
import { CanvasPagePlace, CanvasPanel } from './CanvasPanel'
import { SaveToRepo } from './SaveToRepo'
import s from './Canvas.module.css'

/*
 * One of the project's canvases (ADR-104): its line in the turn that drew it,
 * and its panel beside the conversation at each kind.
 */

const meta = {
  title: 'Thread/Canvas',
  component: CanvasPanel,
  parameters: { layout: 'fullscreen' },
  args: {
    name: 'sign-in',
    title: 'Sign-in, three directions',
    version: 3,
    latest: 3,
    onVersion: fn(),
    onComment: fn(),
    onClose: fn(),
  },
} satisfies Meta<typeof CanvasPanel>
export default meta
type Story = StoryObj<typeof meta>

/* Where the panel lives: a column beside the thread, as wide as a page's. */
const beside: Decorator = (Story) => (
  <div style={{ display: 'grid', gridTemplateColumns: '1fr 600px', height: '100vh' }}>
    <div />
    <Story />
  </div>
)

const plan = `## Sign in

Three directions for the sign-in page, as the person asked: each keeps the email first and the provider buttons under it.

\`\`\`mermaid
flowchart LR
  Open[Open Althar] --> Email{Email known?}
  Email -- yes --> Code[Send a code]
  Email -- no --> Make[Make an account]
  Code --> In[Signed in]
  Make --> In
\`\`\`

- **A, quiet:** one field, one button, the providers folded.
- **B, split:** the field beside a picture of the app.
- **C, guided:** a step at a time, with a progress line.
`

/** A document, with a diagram drawn in it, at reading width. */
export const ADocument: Story = {
  args: { children: <Markdown source={plan} size="panel" /> },
  decorators: [beside],
}

/** An older version: the bar says a newer one is out, with Show. */
export const AnOlderVersion: Story = {
  args: { version: 2, latest: 3, newer: 3, children: <Markdown source={plan} size="panel" /> },
  decorators: [beside],
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await expect(c.getByText('v3 is out')).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'Show' }))
    await expect(args.onVersion).toHaveBeenCalledWith(3)
  },
}

const page = `<!doctype html><html><head><style>
  body { margin: 0; font: 14px Inter, system-ui, sans-serif; background: #f4f2ec; color: #141417; display: grid; place-items: center; height: 100vh }
  .card { width: 320px; padding: 28px; border-radius: 14px; background: #fff; box-shadow: 0 1px 2px rgba(60,50,30,.06), 0 10px 24px -12px rgba(60,50,30,.14) }
  h1 { font-size: 18px; margin: 0 0 4px } p { margin: 0 0 18px; color: #63636b }
  input { box-sizing: border-box; width: 100%; padding: 9px 11px; border: 1px solid #85858b; border-radius: 8px; font: inherit; margin-bottom: 10px }
  button { width: 100%; padding: 9px; border: 0; border-radius: 8px; background: #141417; color: #fff; font: inherit; font-weight: 600 }
</style></head><body><div class="card"><h1>Sign in to Althar</h1><p>We’ll send a code to your email.</p>
<input placeholder="you@company.com"><button>Send a code</button></div></body></html>`

/** A page: drawn edge to edge, by a view of its own the window lays over its place; here, a frame stands in. */
export const APage: Story = {
  args: {
    title: 'Sign-in page',
    fill: true,
    onReload: fn(),
    children: <iframe title="Sign-in page" className={s.page} style={{ border: 0, width: '100%' }} srcDoc={page} />,
  },
  decorators: [beside],
}

/* The page as it was, as its view gives it: a picture as large as its place, however that is shaped. */
const STILL = STORE_SHOTS.replace(encodeURIComponent('viewBox'), `${encodeURIComponent('preserveAspectRatio="none" ')}viewBox`)

/** A page with something of the window's over it: its view is aside, and a picture of it stands in its place. */
export const APageAside: Story = {
  args: {
    title: 'Sign-in page',
    fill: true,
    onReload: fn(),
    children: <CanvasPagePlace canvas="cnv_b" still={STILL} />,
  },
  decorators: [beside],
}

/** A picture, at its own size on the page's ground. */
export const APicture: Story = {
  args: {
    title: 'Checkout funnel',
    name: 'checkout-funnel',
    version: 1,
    latest: 1,
    fill: true,
    children: (
      <div className={s.picture}>
        <svg xmlns="http://www.w3.org/2000/svg" width="360" height="200" viewBox="0 0 360 200" role="img" aria-label="Checkout funnel">
          <rect width="360" height="200" fill="#fff" />
          {[180, 132, 90, 54].map((width, at) => (
            <g key={width}>
              <rect
                x={40}
                y={24 + at * 40}
                width={width * 1.5}
                height={28}
                rx={6}
                fill={['#2b3bff', '#5563ff', '#8a94ff', '#bcc2ff'][at]}
              />
              <text x={48} y={43 + at * 40} fill="#fff" fontSize="12" fontFamily="Inter, sans-serif">
                {['Visited', 'Basket', 'Paid', 'Came back'][at]}
              </text>
            </g>
          ))}
        </svg>
      </div>
    ),
  },
  decorators: [beside],
}

/** Writing a comment on the words selected; the comments sent on it under the canvas. */
export const Commenting: Story = {
  args: {
    selected: 'B, split',
    comments: [
      {
        id: 'c1',
        version: 2,
        body: 'The providers should stay visible, not folded.',
        place: 'Whole canvas',
        answered: true,
        answer: 'Unfolded in v3.',
      },
      { id: 'c2', version: 3, body: 'C feels slow for people who know their email.', place: '“C, guided”', answered: false },
    ],
    children: <Markdown source={plan} size="panel" />,
  },
  decorators: [beside],
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Comment' }))
    const field = c.getByPlaceholderText('Comment on “B, split”')
    await userEvent.type(field, 'Try the picture on the left')
    await userEvent.click(c.getByRole('button', { name: 'Add to message' }))
    await expect(args.onComment).toHaveBeenCalledWith('Try the picture on the left', 'B, split')
  },
}

/** Still being read, and one that couldn't be. */
export const Loading: Story = { args: { loading: true }, decorators: [beside] }
export const ReadFailed: Story = { args: { error: 'Its files aren’t in Althar’s store on this computer.' }, decorators: [beside] }

/** A canvas's line in the turn that drew it, and one an agent opened; pressed, it opens beside the conversation. */
export const InTheThread: StoryObj<typeof CanvasLine> = {
  render: () => {
    const openCanvas = fn()
    return (
      <ThreadShellProvider value={{ openCanvas, openedCanvas: 'cnv_b' }}>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 14, maxWidth: 560, padding: 24 }}>
          <CanvasLine
            canvas={{ canvasId: 'cnv_a', name: 'sign-in', title: 'Sign-in, three directions', kind: 'markdown', version: 3 }}
            action="published"
            note="Tighter spacing, as asked"
          />
          <CanvasLine
            canvas={{ canvasId: 'cnv_b', name: 'sign-in-page', title: 'Sign-in page', kind: 'html', version: 1 }}
            action="opened"
          />
        </div>
      </ThreadShellProvider>
    )
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('button', { name: 'Open Sign-in page beside the conversation' })).toHaveAttribute('aria-pressed', 'true')
  },
}

const BOARDS = [
  { name: 'Directions', boards: [{ name: 'A present first' }, { name: 'The card leads' }, { name: 'Pick the class' }, { name: 'Phone' }] },
  { name: 'Receipt', boards: [{ name: 'Desktop' }, { name: 'Email' }] },
]

/** A canvas of boards: drawn on Althar's ground by a view of its own (here, a frame stands in), its controls floating over its boards, and its comments numbered as their pins. */
export const ABoardsCanvas: Story = {
  args: {
    title: 'Gift a class',
    name: 'gift-a-class',
    fill: true,
    onReload: fn(),
    onCommentPick: fn(),
    comments: [
      { id: 'c1', version: 3, body: 'Say what happens: Send Ana her class.', place: 'button.go on A present first', answered: false, n: 1 },
      {
        id: 'c2',
        version: 2,
        body: 'The card should lead.',
        place: 'div.card on The card leads',
        answered: true,
        answer: 'Moved it first, in v3.',
        n: 2,
      },
    ],
    children: (
      <div className={s.page} style={{ background: 'var(--n-1)' }}>
        <BoardsControls
          pages={BOARDS}
          view="every"
          page={0}
          board={{ page: 0, board: 0 }}
          zoom={0.18}
          tool="point"
          onView={fn()}
          onPage={fn()}
          onStep={fn()}
          onZoom={fn()}
          onTool={fn()}
        />
      </div>
    ),
  },
  decorators: [beside],
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('toolbar', { name: 'Tools' })).toBeInTheDocument()
    await expect(c.getByRole('button', { name: 'Pin 1' })).toBeInTheDocument()
  },
}

/** Beside a conversation it has no head: its name, the way to its room and the way out are among the boards' controls. */
export const BoardsBesideAChat: Story = {
  args: {
    ...ABoardsCanvas.args,
    comments: [],
    children: (
      <div className={s.page} style={{ background: 'var(--n-1)' }}>
        <BoardsControls
          pages={BOARDS}
          view="every"
          page={0}
          board={{ page: 0, board: 0 }}
          zoom={0.18}
          tool="point"
          chip={{ title: 'Gift a class', onOpen: fn(), onClose: fn(), onComment: fn() }}
          onView={fn()}
          onPage={fn()}
          onStep={fn()}
          onZoom={fn()}
          onTool={fn()}
        />
      </div>
    ),
  },
  decorators: [beside],
}

/** One board at a time, stepped through every page's boards. */
export const OneBoardAtATime: Story = {
  args: {
    ...ABoardsCanvas.args,
    comments: [],
    children: (
      <div className={s.page} style={{ background: 'var(--n-1)' }}>
        <BoardsControls
          pages={BOARDS}
          view="one"
          page={0}
          board={{ page: 0, board: 1 }}
          zoom={0.62}
          tool="hand"
          onView={fn()}
          onPage={fn()}
          onStep={fn()}
          onZoom={fn()}
          onTool={fn()}
        />
      </div>
    ),
  },
  decorators: [beside],
}

interface DemoBoard {
  readonly name: string
  readonly size: string
  readonly width: number
  readonly accent: string
  readonly bg: string
  readonly dark?: boolean
  readonly tag: string
  readonly heading: string
  readonly sub: string
  readonly cta: string
  readonly cardFirst?: boolean
}

const GIFT_BOARDS: readonly DemoBoard[] = [
  {
    name: 'A present first',
    size: '1280 × 800',
    width: 204,
    accent: '#c25934',
    bg: '#fbf8f2',
    tag: 'Kiln Studio · Gift',
    heading: 'Give someone a morning at the wheel.',
    sub: 'Six Saturdays of clay, glaze and firing, wrapped in a note they open today.',
    cta: 'Send Ana her class',
  },
  {
    name: 'The card leads',
    size: '1280 × 800',
    width: 204,
    accent: '#23594a',
    bg: '#f5f7f4',
    tag: 'For Ana · From Marco',
    heading: 'One Beginner Wheel session, paid in full.',
    sub: 'Pick any Saturday cohort in spring. Tools, stoneware and firing included.',
    cta: 'Choose a cohort',
    cardFirst: true,
  },
  {
    name: 'Pick the class',
    size: '1280 × 800',
    width: 204,
    accent: '#2b3bff',
    bg: '#ffffff',
    tag: 'Spring cohorts',
    heading: 'Three classes to give as a gift.',
    sub: 'Wheel throwing, handbuilding, or weekend raku, each with four open seats.',
    cta: 'Continue to note',
  },
  {
    name: 'Phone',
    size: '402 × 874',
    width: 118,
    accent: '#f0efe9',
    bg: '#191816',
    dark: true,
    tag: 'Voucher',
    heading: 'Your Saturday at Kiln.',
    sub: 'Tap to pick your start date.',
    cta: 'Book wheel',
  },
]

function GiftBoardFrame({ board, single, chosen }: { board: DemoBoard; single: boolean; chosen: boolean }) {
  const ink = board.dark === true ? '#f4f1ea' : '#171614'
  const muted = board.dark === true ? 'rgba(244, 241, 234, 0.68)' : '#5c5850'
  const surface = board.dark === true ? '#252320' : '#ffffff'
  const border = board.dark === true ? 'rgba(255, 255, 255, 0.12)' : 'rgba(20, 20, 28, 0.09)'
  const w = single ? (board.dark === true ? 250 : 380) : board.width
  const h = single ? (board.dark === true ? 290 : 254) : 214

  const voucherCard: ReactNode = (
    <div
      style={{
        padding: single ? '11px 13px' : '7px 9px',
        borderRadius: 7,
        background: surface,
        border: `1px solid ${border}`,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'space-between',
        gap: 6,
      }}
    >
      <div style={{ minWidth: 0 }}>
        <div style={{ fontSize: single ? 10.5 : 7.8, fontWeight: 600, color: board.accent, letterSpacing: '0.02em' }}>6-WEEK VOUCHER</div>
        <div
          style={{
            fontSize: single ? 12 : 8.8,
            fontWeight: 550,
            color: ink,
            whiteSpace: 'nowrap',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
          }}
        >
          Saturdays · 10:00
        </div>
      </div>
      <span
        style={{
          flex: 'none',
          font: `600 ${single ? 12 : 9}px/1 var(--mono)`,
          color: ink,
          padding: '3.5px 6px',
          borderRadius: 5,
          background: board.dark === true ? 'rgba(255,255,255,0.08)' : 'rgba(20,20,28,0.05)',
        }}
      >
        €240
      </span>
    </div>
  )

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 6, flex: 'none' }}>
      <div
        style={{
          display: 'flex',
          alignItems: 'baseline',
          justifyContent: 'space-between',
          gap: 6,
          width: w,
          fontSize: 11,
          color: chosen ? 'var(--signal)' : 'var(--t-2)',
        }}
      >
        <span style={{ fontWeight: 550, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{board.name}</span>
        {(!board.dark || single) && <span style={{ font: '10px var(--mono)', color: 'var(--t-4)', flex: 'none' }}>{board.size}</span>}
      </div>
      <div
        style={{
          position: 'relative',
          width: w,
          height: h,
          borderRadius: 8,
          background: board.bg,
          color: ink,
          padding: single ? '18px 20px' : '12px 12px',
          display: 'flex',
          flexDirection: 'column',
          justifyContent: 'space-between',
          boxShadow: chosen ? '0 0 0 2px var(--signal), var(--lift-2)' : '0 0 0 1px var(--line-2), var(--lift-card)',
          overflow: 'visible',
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', fontSize: single ? 11 : 8, color: muted }}>
          <span style={{ fontWeight: 650, color: ink, letterSpacing: '-0.02em' }}>kiln</span>
          <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{board.tag}</span>
        </div>

        {board.cardFirst === true && voucherCard}

        <div style={{ display: 'flex', flexDirection: 'column', gap: single ? 6 : 3.5 }}>
          <div
            style={{
              fontSize: single ? 18 : board.dark === true ? 12 : 12.5,
              fontWeight: 700,
              lineHeight: 1.14,
              letterSpacing: '-0.025em',
              color: ink,
            }}
          >
            {board.heading}
          </div>
          <div
            style={{
              fontSize: single ? 12 : 8.8,
              lineHeight: 1.38,
              color: muted,
              display: '-webkit-box',
              WebkitLineClamp: 2,
              WebkitBoxOrient: 'vertical',
              overflow: 'hidden',
            }}
          >
            {board.sub}
          </div>
        </div>

        {board.cardFirst !== true && !board.dark && voucherCard}

        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
          <span
            style={{
              display: 'inline-flex',
              alignItems: 'center',
              padding: single ? '6.5px 13px' : '4.5px 8.5px',
              borderRadius: 999,
              background: board.accent,
              color: board.dark === true ? '#181715' : '#ffffff',
              fontSize: single ? 12 : 8.8,
              fontWeight: 600,
              whiteSpace: 'nowrap',
            }}
          >
            {board.cta}
          </span>
          {!board.dark && (
            <span style={{ fontSize: single ? 10.5 : 8, color: muted, fontVariantNumeric: 'tabular-nums', flex: 'none' }}>Spring ’27</span>
          )}
        </div>
      </div>
    </div>
  )
}

function InteractiveBoardsRoom() {
  const [actionsSlot, setActionsSlot] = useState<HTMLSpanElement | null>(null)
  const [version, setVersion] = useState(3)
  const [view, setView] = useState<BoardsView>('every')
  const [page, setPage] = useState(0)
  const [boardAt, setBoardAt] = useState({ page: 0, board: 0 })
  const [tool, setTool] = useState<BoardsTool>('point')
  const [saveOpen, setSaveOpen] = useState(false)
  const [inGit, setInGit] = useState(false)

  const allBoards = BOARDS.flatMap((p, pi) => p.boards.map((_, bi) => ({ page: pi, board: bi })))
  const stepBoard = (delta: -1 | 1) => {
    const idx = allBoards.findIndex((b) => b.page === boardAt.page && b.board === boardAt.board)
    const next = allBoards[Math.max(0, Math.min(allBoards.length - 1, idx + delta))]
    if (next !== undefined) setBoardAt(next)
  }

  const shownSingle = GIFT_BOARDS[boardAt.board] ?? GIFT_BOARDS[0]!

  const saveControl = (
    <Popover
      label="Save to repo"
      open={saveOpen}
      onOpenChange={setSaveOpen}
      align="end"
      padded={false}
      trigger={
        inGit ? (
          <Button variant="quiet" size="small" icon="commit" title="kiln/design/gift-a-class/">
            In git
          </Button>
        ) : (
          <Button variant="quiet" size="small" icon="branch">
            Save to repo
          </Button>
        )
      }
    >
      <SaveToRepo
        title="Gift a class"
        name="gift-a-class"
        version={version}
        repositories={[
          { id: 'repo_kiln', name: 'kiln' },
          { id: 'repo_design', name: 'kiln-design' },
        ]}
        place={{ repositoryId: 'repo_kiln', repository: 'kiln', folder: 'design/', why: 'Where kiln keeps its designs' }}
        first={!inGit}
        rule="A pull request of its own, a commit each version"
        saved={
          inGit
            ? {
                repositoryId: 'repo_kiln',
                repository: 'kiln',
                path: 'design/gift-a-class/',
                version,
                commit: '8f3c12a',
                pullRequest: { number: 48, url: 'https://github.com/kiln/kiln/pull/48' },
                state: 'saved',
                problem: null,
              }
            : null
        }
        folders={['apps/', 'design/', 'docs/']}
        onRepository={fn()}
        onSave={() => {
          setInGit(true)
          setSaveOpen(false)
        }}
        onStop={() => setInGit(false)}
        onSettings={fn()}
      />
    </Popover>
  )

  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100vh', background: 'var(--paper)' }}>
      <ArtifactHead
        current="cnv_g"
        title="Gift a class"
        by="Lead of Gift a class"
        artifacts={[
          { id: 'cnv_g', title: 'Gift a class' },
          { id: 'cnv_f', title: 'Booking flow' },
          { id: 'cnv_s', title: 'Sign-in, three directions' },
        ]}
        onPick={fn()}
        onBack={fn()}
        end={<span ref={setActionsSlot} style={{ display: 'inline-flex', alignItems: 'center' }} />}
      />
      <div style={{ flex: 1, minHeight: 0, display: 'flex', flexDirection: 'column' }}>
        <CanvasPanel
          name="gift-a-class"
          title="Gift a class"
          version={version}
          latest={3}
          onVersion={setVersion}
          actionsIn={actionsSlot}
          extra={saveControl}
          onComment={fn()}
          onClose={fn()}
          fill
        >
          <div
            className={s.page}
            style={{
              background: 'var(--n-2)',
              display: 'grid',
              placeItems: 'center',
              padding: '64px 24px 68px',
              overflow: 'hidden',
            }}
          >
            {view === 'every' ? (
              <div
                style={{
                  display: 'flex',
                  flexWrap: 'nowrap',
                  justifyContent: 'center',
                  alignItems: 'flex-start',
                  gap: 14,
                }}
              >
                {GIFT_BOARDS.map((board) => (
                  <GiftBoardFrame key={board.name} board={board} single={false} chosen={false} />
                ))}
              </div>
            ) : (
              <GiftBoardFrame board={shownSingle} single chosen />
            )}
            <BoardsControls
              pages={BOARDS}
              view={view}
              page={page}
              board={boardAt}
              zoom={view === 'every' ? 0.36 : 0.72}
              tool={tool}
              onView={setView}
              onPage={setPage}
              onStep={stepBoard}
              onZoom={fn()}
              onTool={setTool}
            />
          </div>
        </CanvasPanel>
      </div>
    </div>
  )
}

/** An artifact's room on a canvas of boards: side-by-side directions with pins, single-board stepping, and saving to git. */
/** An artifact's room on a canvas of boards: side-by-side directions with pins, single-board stepping, and saving to git. */
export const BoardsInRoom: Story = {
  render: () => <InteractiveBoardsRoom />,
}
