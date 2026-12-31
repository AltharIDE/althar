import type { Meta, StoryObj } from '@storybook/react-vite'
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { expect, fn, userEvent, waitFor, within } from 'storybook/test'

import { PageLine, PagePanel } from '../../browser/PagePanel/PagePanel'
import { Behind } from '../../composer/Behind/Behind'
import { Brand } from '../../foundations/brands/brands'
import { Composer } from '../../composer/Composer/Composer'
import { FINDINGS_SETTLED, STEPS, summaryDoc } from '../../fixtures/world/kestrel'
import { LAUNCH_PAGE, REFUNDS_PAGE } from '../../fixtures/thread/scenes'
import { GEMINI_PRO, OPUS, SONNET } from '../../fixtures/world/models'
import { Delivery, StepState, ToolKind, ToolState, Verdict } from '../../foundations/vocabulary'
import { CanvasLine } from '../Canvas/CanvasLine'
import { CanvasPanel } from '../Canvas/CanvasPanel'
import { DocPanel } from '../DocPanel/DocPanel'
import { Document } from '../Document/Document'
import { Review } from '../Review/Review'
import { ThreadShellProvider, type DocRef, type ThreadShell } from '../Shell/Shell'
import { Thread } from '../Thread/Thread'
import { VirtualBlocks } from '../Thread/VirtualBlocks'
import { Tool } from '../Tool/Tool'
import { Prose, Turn } from '../Turn/Turn'
import { You } from '../You/You'
import { TaskFace } from './TaskFace'

interface Said {
  id: number
  you?: boolean
  text: string
  queued?: boolean
}

/*
 * The host a product would write: which panel is open, what sending does.
 * A document opens in the panel; Escape closes it (SidePanel hears Escape
 * first).
 */
function Face({ busy, children, initialDoc }: { busy?: boolean; children: ReactNode; initialDoc?: DocRef }) {
  const [doc, setDoc] = useState<DocRef | null>(initialDoc ?? null)
  const [draft, setDraft] = useState('')
  const [said, setSaid] = useState<Said[]>([])
  const shell = useMemo<ThreadShell>(
    () => ({
      openDoc: setDoc,
      openImage: () => {},
    }),
    [],
  )
  const send = (text: string) => {
    setDraft('')
    setSaid((v) => [
      ...v,
      { id: v.length, you: true, text, queued: busy },
      ...(busy ? [] : [{ id: v.length + 1, text: 'Understood. I’ll take that into what I do next and say here what changed.' }]),
    ])
  }
  const panel = doc ? <DocPanel doc={doc} onClose={() => setDoc(null)} /> : undefined
  return (
    <ThreadShellProvider value={shell}>
      <div style={{ height: '100vh' }}>
        <TaskFace
          panel={panel}
          composer={<Composer value={draft} onChange={setDraft} onSubmit={send} busy={busy} placeholder="Tell the lead" hint="/" />}
        >
          <Thread label="Task 432" busy={busy}>
            {children}
            {said.map((m) =>
              m.you ? (
                <You key={m.id} at="just now" delivery={m.queued ? Delivery.Queued : Delivery.Delivered}>
                  {m.text}
                </You>
              ) : (
                <Turn key={m.id} model={OPUS} at="just now">
                  <Prose>{m.text}</Prose>
                </Turn>
              ),
            )}
          </Thread>
        </TaskFace>
      </div>
    </ThreadShellProvider>
  )
}

const THREAD = (
  <>
    <You at="11:02">Backfill idempotency keys on refunds created before PR 1184. Dry run first.</You>
    <Turn model={OPUS} at="11:40">
      <Prose>The backfill is written and the dry run is clean on 18,402 refunds. Two reviewers are reading it now.</Prose>
      <Document {...summaryDoc} />
    </Turn>
    <Review
      n={3}
      of={6}
      reviewers={[{ model: SONNET }, { model: GEMINI_PRO }]}
      verdict={Verdict.Changes}
      took="4m 20s"
      thread={STEPS.review}
      defaultFindings={FINDINGS_SETTLED}
      state={StepState.Done}
    />
    <Turn model={OPUS} at="11:52">
      <Prose>Fixed both findings the reviewers agreed on and set the third aside, with the reason. Opening the draft PR next.</Prose>
    </Turn>
  </>
)

const meta = {
  title: 'Thread/TaskFace',
  component: TaskFace,
  parameters: { layout: 'fullscreen' },
  args: { children: null, composer: null },
} satisfies Meta<typeof TaskFace>
export default meta
type Story = StoryObj<typeof meta>

/** Sending while the lead is idle: it answers. */
export const Idle: Story = {
  render: () => <Face>{THREAD}</Face>,
}

/** Sending a message, and the lead answering. */
export const Sending: Story = {
  render: () => <Face>{THREAD}</Face>,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.type(c.getByRole('textbox', { name: 'Tell the lead' }), 'Keep the dry run output{Enter}')
    await waitFor(() => expect(c.getByText(/Understood/)).toBeInTheDocument())
  },
}

/** While the lead works, what you send waits at the end of the thread until the lead is done with what it is doing. */
export const Busy: Story = { render: () => <Face busy>{THREAD}</Face> }

/** A document opens beside the thread, not over it. */
export const WithDocument: Story = { render: () => <Face initialDoc={summaryDoc}>{THREAD}</Face> }

/** The end of the thread clears everything on the composer's edge: the chip, a notice and its Keep link. At the bottom, the last message ends above the chip. */
export const LastMessageClearsTheEdge: Story = {
  render: () => (
    <div style={{ height: 420, width: 360 }}>
      <TaskFace
        composer={
          <Composer
            value=""
            onChange={() => {}}
            onSubmit={() => {}}
            placeholder="Tell the lead"
            above={<Behind sources={[{ id: 'pr', mark: Brand.GitHub, label: 'PR 1206', what: 'review comments and checks' }]} />}
            notice={
              <>
                <div role="alert">
                  The agent stopped: the repository moved. <button type="button">Dismiss</button>
                </div>
                <div>
                  GPT-6.1 Sol takes over from Claude Opus 5 when you send. <button type="button">Keep Claude Opus 5</button>
                </div>
              </>
            }
          />
        }
      >
        <Thread label="Task 432">
          {THREAD}
          <Turn model={OPUS} at="12:01">
            <Prose>This is the last message.</Prose>
          </Turn>
        </Thread>
      </TaskFace>
    </div>
  ),
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const host = canvasElement.querySelector<HTMLElement>('[data-floats-host]')!
    await waitFor(() => expect(host.style.getPropertyValue('--composer-floats')).not.toBe(''))
    const last = c.getByText('This is the last message.')
    const chip = canvasElement.querySelector('[data-tray-host] button[aria-expanded]')!
    const alert = c.getByRole('alert')
    const keep = c.getByRole('button', { name: /^Keep/ })
    // Boxes exist only in a browser; jsdom draws none, so the geometry is asserted there alone.
    if (chip.getBoundingClientRect().width === 0) return
    host.querySelector('[class*="scroll"]')?.scrollTo({ top: 1e6 })
    await waitFor(() =>
      expect(last.getBoundingClientRect().bottom).toBeLessThanOrEqual(
        Math.min(chip.getBoundingClientRect().top, alert.getBoundingClientRect().top),
      ),
    )
    await expect(chip.getBoundingClientRect().bottom).toBeLessThanOrEqual(alert.getBoundingClientRect().top)
    await expect(alert.getBoundingClientRect().bottom).toBeLessThanOrEqual(keep.getBoundingClientRect().top)
  },
}

/** At its end the thread sits close to the composer: the last turn's unseen Copy takes its room from the end's, and an empty slot on the composer's edge takes none. */
export const EndSitsClose: Story = {
  render: () => (
    <div style={{ height: 420, width: 640 }}>
      <TaskFace composer={<Composer value="" onChange={() => {}} onSubmit={() => {}} placeholder="Tell the lead" above={<></>} />}>
        <Thread label="Task 432">
          {THREAD}
          <Turn model={OPUS} at="12:01" copy="This is the last message.">
            <Prose>This is the last message.</Prose>
          </Turn>
        </Thread>
      </TaskFace>
    </div>
  ),
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const host = canvasElement.querySelector<HTMLElement>('[data-floats-host]')!
    const last = c.getByText('This is the last message.')
    const composer = canvasElement.querySelector('form')!
    // Boxes exist only in a browser; jsdom draws none, so the geometry is asserted there alone.
    if (composer.getBoundingClientRect().width === 0) return
    await expect(host.style.getPropertyValue('--composer-floats')).toBe('0px')
    await waitFor(() => expect(composer.getBoundingClientRect().top - last.getBoundingClientRect().bottom).toBeLessThanOrEqual(48))
    // Copy, shown on hover, ends inside the scroller, with room under it for its focus ring.
    const scroller = last.closest('[data-thread-column]')!.parentElement!.parentElement!
    const actions = Array.from(canvasElement.querySelectorAll('[data-turn-actions]')).at(-1)!
    await expect(scroller.getBoundingClientRect().bottom - actions.getBoundingClientRect().bottom).toBeGreaterThanOrEqual(3)
  },
}

/** A long thread drawn in part, read from above: Latest brings its last turn down clear of what floats on the composer's edge. */
export const LatestClearsTheEdge: Story = {
  render: () => (
    <div style={{ height: 420, width: 640 }}>
      <TaskFace
        composer={
          <Composer
            value=""
            onChange={() => {}}
            onSubmit={() => {}}
            placeholder="Tell the lead"
            above={<Behind sources={[{ id: 'pr', mark: Brand.GitHub, label: 'PR #317', what: 'review comments and checks' }]} />}
          />
        }
      >
        <Thread label="Task 432">
          <VirtualBlocks
            count={80}
            keyOf={(i) => `block-${i}`}
            holds={() => false}
            stopOf={() => null}
            render={(i) => (
              <Turn model={OPUS} at="12:01" copy="Said.">
                <Prose>{i === 79 ? 'This is the last message.' : `Checked batch ${i + 1} of the refunds: nothing to change.`}</Prose>
              </Turn>
            )}
          />
        </Thread>
      </TaskFace>
    </div>
  ),
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const column = canvasElement.querySelector('[data-thread-column]')!
    const scroller = column.parentElement!.parentElement!
    // Boxes exist only in a browser; jsdom draws none, so the geometry is asserted there alone.
    if (scroller.getBoundingClientRect().width === 0) return
    const chip = () => canvasElement.querySelector('[data-tray-host] button[aria-expanded]')!
    await waitFor(() => expect(c.getByText('This is the last message.')).toBeVisible())
    // Far enough up that the end is no longer drawn.
    await waitFor(async () => {
      scroller.scrollTo({ top: 0 })
      await expect(c.queryByText('This is the last message.')).toBeNull()
    })
    await userEvent.click(await c.findByRole('button', { name: /latest/i }))
    await waitFor(async () => {
      const last = c.getByText('This is the last message.').getBoundingClientRect()
      await expect(chip().getBoundingClientRect().top - last.bottom).toBeGreaterThanOrEqual(0)
      await expect(chip().getBoundingClientRect().top - last.bottom).toBeLessThanOrEqual(48)
    })
  },
}

const LONG = (
  <>
    {THREAD}
    {Array.from({ length: 6 }, (_, i) => (
      <Turn key={i} model={OPUS} at={`12:${10 + i}`}>
        <Prose>Checked another batch of refunds against the keys: nothing to change, the dry run still matches the ledger.</Prose>
      </Turn>
    ))}
  </>
)
const PR_PILL = { id: 'pr', mark: Brand.GitHub, label: 'PR #317', what: 'review comments and checks' }
const TWO_PROCESSES = [
  { id: 'site', name: 'Site dev server', command: 'bun run dev', url: 'localhost:5173', since: '41m' },
  { id: 'sb', name: 'Storybook', command: 'bun run storybook', url: 'localhost:6116', since: '22m' },
]

/* The thread's scroller: the one inside the face that has more to scroll than it shows. */
const scrollerOf = (root: HTMLElement | null) =>
  Array.from(root?.querySelectorAll<HTMLElement>('[data-floats-host] *') ?? []).find(
    (el) => getComputedStyle(el).overflowY === 'auto' && el.scrollHeight > el.clientHeight,
  )

/* Scrolls the thread inside it to the top once it has a size, as a reader scrolling up would. */
function ReadingUp({ children, width = 640 }: { children: ReactNode; width?: number }) {
  const box = useRef<HTMLDivElement>(null)
  useEffect(() => {
    // after the thread has settled at its end, so the following doesn't take the reader back down
    const timer = setTimeout(() => scrollerOf(box.current)?.scrollTo({ top: 0 }), 400)
    return () => clearTimeout(timer)
  }, [])
  return (
    <div ref={box} style={{ height: 520, width }}>
      {children}
    </div>
  )
}

/* The thread scrolled up to read, so the Latest pill shows, over a composer with `above` on its edge (and a notice, if given). */
function scrolledUp(above?: ReactNode, opts: { width?: number; notice?: string } = {}): Story {
  return {
    render: () => (
      <ReadingUp width={opts.width}>
        <TaskFace
          composer={
            <Composer value="" onChange={() => {}} onSubmit={() => {}} placeholder="Tell the lead" above={above} notice={opts.notice} />
          }
        >
          <Thread label="Task 432">{LONG}</Thread>
        </TaskFace>
      </ReadingUp>
    ),
    play: async ({ canvasElement }) => {
      const c = within(canvasElement)
      // Needs layout, so these stories are in BROWSER_ONLY (tests/stories.ts): jsdom draws no boxes.
      const scroller = scrollerOf(canvasElement)
      await expect(scroller).toBeTruthy()
      scroller!.scrollTo({ top: 0 })
      const jump = await c.findByRole('button', { name: /latest/i })
      // What floats on the edge is one box, however its pills wrap; its top is what the pill must clear.
      const floats = canvasElement.querySelector('[class*="floats"]')!
      if (above || opts.notice) {
        await expect(floats).not.toBeNull()
        await expect(floats!.childElementCount).toBeGreaterThan(0)
        await expect(jump.getBoundingClientRect().bottom).toBeLessThan(floats!.getBoundingClientRect().top)
      } else {
        // the composer draws no edge at all when nothing floats on it
        await expect(floats?.childElementCount ?? 0).toBe(0)
      }
    },
  }
}

/** Scrolled up with nothing on the composer's edge: the pill keeps its place just above the composer. */
export const ScrolledUp: Story = scrolledUp()
export const ScrolledUpDark: Story = { ...ScrolledUp, globals: { theme: 'dark' } }

/** One pill on the composer's edge ("Listening to PR #317"): the Latest pill rests above it, not on it. */
export const ScrolledUpWithOnePill: Story = scrolledUp(<Behind sources={[PR_PILL]} />)
export const ScrolledUpWithOnePillDark: Story = { ...ScrolledUpWithOnePill, globals: { theme: 'dark' } }

/** Two pills ("Listening to PR #317", "Running 2 processes"): the Latest pill clears both. */
export const ScrolledUpWithTwoPills: Story = scrolledUp(<Behind sources={[PR_PILL]} processes={TWO_PROCESSES} />)
export const ScrolledUpWithTwoPillsDark: Story = { ...ScrolledUpWithTwoPills, globals: { theme: 'dark' } }

/** Two things on the edge (a PR chip and a processes chip) and a notice, in a narrow composer: the row wraps, grows taller, and the Latest pill still clears it. */
export const ScrolledUpWrapped: Story = scrolledUp(
  <>
    <Behind sources={[PR_PILL]} />
    <Behind processes={TWO_PROCESSES} />
  </>,
  { width: 300, notice: 'Sending hands this to the lead, who takes over from here and reads what you wrote before it carries on.' },
)
export const ScrolledUpWrappedDark: Story = { ...ScrolledUpWrapped, globals: { theme: 'dark' } }

const SIX_LINES = Array.from({ length: 6 }, (_, i) => `${i + 1}. Check batch ${i + 1} of the refunds against the ledger.`).join('\n')

/* A long thread, whole or drawn in part, over a composer that keeps what is written in it. */
function Drafting({ inPart }: { inPart?: boolean }) {
  const [draft, setDraft] = useState(SIX_LINES)
  const turn = (i: number) => (
    <Turn key={i} model={OPUS} at="12:01" copy="Said.">
      <Prose>{`Checked batch ${i + 1} of the refunds: nothing to change.`}</Prose>
    </Turn>
  )
  return (
    <div style={{ height: 520, width: 640 }}>
      <TaskFace composer={<Composer value={draft} onChange={setDraft} onSubmit={() => {}} placeholder="Tell the lead" />}>
        <Thread label="Task 432">
          {inPart ? <VirtualBlocks count={80} keyOf={(i) => `block-${i}`} render={turn} /> : Array.from({ length: 40 }, (_, i) => turn(i))}
        </Thread>
      </TaskFace>
    </div>
  )
}

const typingInADraft: Story['play'] = async ({ canvasElement }) => {
  const c = within(canvasElement)
  // Needs layout, so these stories are in BROWSER_ONLY (tests/stories.ts): jsdom draws no boxes.
  await waitFor(() => expect(scrollerOf(canvasElement)).toBeTruthy())
  const scroller = scrollerOf(canvasElement)!
  const field = c.getByRole<HTMLTextAreaElement>('textbox', { name: 'Tell the lead' })
  const drawn = () => new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done())))
  const toEnd = () => scroller.scrollHeight - scroller.clientHeight - scroller.scrollTop
  await waitFor(() => expect(toEnd()).toBeLessThan(1))
  await drawn()
  // At its bottom, it stays there as the draft is typed in, grows by a line, and shrinks back.
  for (const keys of ['a', 'b', '{Backspace}', '{Enter}', 'c', '{Backspace}', '{Backspace}']) {
    await userEvent.type(field, keys)
    await drawn()
    await expect(toEnd()).toBeLessThan(1)
    await expect(c.queryByRole('button', { name: /latest/i })).toBeNull()
  }
  // Scrolled up, it stays where the reader left it.
  scroller.scrollTo({ top: scroller.scrollTop - 400 })
  await c.findByRole('button', { name: /latest/i })
  await drawn()
  const left = scroller.scrollTop
  for (const keys of ['d', '{Enter}', '{Backspace}', '{Backspace}']) {
    await userEvent.type(field, keys)
    await drawn()
    await expect(Math.abs(scroller.scrollTop - left)).toBeLessThan(1)
  }
  await userEvent.click(c.getByRole('button', { name: /latest/i }))
  await waitFor(() => expect(toEnd()).toBeLessThan(1))
}

/** A draft of several lines typed in under a long thread: at its bottom the thread stays there, a line more or less included; scrolled up, it stays put. */
export const TypingALongDraft: Story = { render: () => <Drafting />, play: typingInADraft }
/** The same under a thread drawn in part. */
export const TypingALongDraftInPart: Story = { render: () => <Drafting inPart />, play: typingInADraft }

/* Dictating over a thread at its end: six lines still arriving, written into the empty draft in one go as it stops. */
function Dictating() {
  const [draft, setDraft] = useState('')
  const dictation = {
    elapsed: draft === '' ? '0:09' : null,
    interim: draft === '' ? SIX_LINES : '',
    kbd: '⌘⇧D',
    inputs: [],
    input: null,
    onChooseInput: () => {},
    onStart: () => {},
    onStop: () => setDraft(SIX_LINES),
  }
  return (
    <div style={{ height: 520, width: 640 }}>
      <TaskFace
        composer={<Composer value={draft} onChange={setDraft} onSubmit={() => {}} placeholder="Tell the lead" dictation={dictation} />}
      >
        <Thread label="Task 432">
          <VirtualBlocks
            count={80}
            keyOf={(i) => `block-${i}`}
            render={(i) => (
              <Turn model={OPUS} at="12:01" copy="Said.">
                <Prose>{`Checked batch ${i + 1} of the refunds: nothing to change.`}</Prose>
              </Turn>
            )}
          />
        </Thread>
      </TaskFace>
    </div>
  )
}

/** Words dictated at the thread's end, written into the draft as it stops: the thread stays at its end. */
export const DictatingALongDraft: Story = {
  render: () => <Dictating />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await waitFor(() => expect(scrollerOf(canvasElement)).toBeTruthy())
    const scroller = scrollerOf(canvasElement)!
    const toEnd = () => scroller.scrollHeight - scroller.clientHeight - scroller.scrollTop
    await waitFor(() => expect(toEnd()).toBeLessThan(1))
    await userEvent.click(c.getByRole('button', { name: /^Stop dictating/ }))
    await expect(c.getByRole('textbox', { name: 'Tell the lead' })).toHaveValue(SIX_LINES)
    await new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done())))
    await expect(toEnd()).toBeLessThan(1)
    await expect(c.queryByRole('button', { name: /latest/i })).toBeNull()
  },
}

/*
 * A task with what it made open beside it, as a person sees it at work: the
 * page a lead drew, on the canvas; the page a task's run serves, in the
 * browser. The page stands in a frame where the window lays its own view.
 */
function Beside({ children, panel, opened }: { children: ReactNode; panel: ReactNode; opened?: string }) {
  return (
    <ThreadShellProvider value={{ openCanvas: fn(), openedCanvas: opened ?? null }}>
      <div style={{ height: '100vh' }}>
        <TaskFace
          panel={panel}
          panelWidth={660}
          composer={<Composer value="" onChange={() => {}} onSubmit={() => {}} placeholder="Tell the lead" hint="/" />}
        >
          <Thread label="Task 438">{children}</Thread>
        </TaskFace>
      </div>
    </ThreadShellProvider>
  )
}

const page = (title: string, source: string) => (
  <iframe title={title} srcDoc={source} style={{ display: 'block', flex: 1, width: '100%', height: '100%', border: 0 }} />
)

const LAUNCH = { canvasId: 'cnv_payouts', name: 'payouts-launch', title: 'Payouts launch page', kind: 'html' } as const

/** A page the lead drew on the canvas, open beside the task at its newest version, after a comment on the one before. */
export const WithACanvas: Story = {
  render: () => (
    <Beside
      opened={LAUNCH.canvasId}
      panel={
        <CanvasPanel {...LAUNCH} version={3} latest={3} onVersion={fn()} onComment={fn()} onReload={fn()} onClose={fn()} fill>
          {page('Payouts launch page', LAUNCH_PAGE)}
        </CanvasPanel>
      }
    >
      <You at="10:12">Draw the launch page for Payouts. Lead with how fast the money lands.</You>
      <Turn model={OPUS} at="10:19">
        <Prose>Here it is: the speed in the headline, and today’s payout on a card, so the page shows it rather than says it twice.</Prose>
        <CanvasLine canvas={{ ...LAUNCH, version: 2 }} action="published" />
      </Turn>
      <You at="10:26">Bigger, bolder headline. It should be the first thing you read.</You>
      <Turn model={OPUS} at="10:27">
        <Prose>Done. The headline is set larger and heavier, and the line under it is shorter, so nothing competes with it.</Prose>
        <CanvasLine canvas={{ ...LAUNCH, version: 3 }} action="published" note="Bigger, bolder headline" />
      </Turn>
    </Beside>
  ),
}

/** The page a task's run serves, open in the browser beside it, with the lead trying the fix on it. */
export const WithTheBrowser: Story = {
  render: () => (
    <Beside
      panel={
        <PagePanel
          address="localhost:5173/refunds"
          full="http://localhost:5173/refunds"
          canBack
          canForward={false}
          onBack={fn()}
          onForward={fn()}
          onReload={fn()}
          onNavigate={fn()}
          keep="until the task is done"
          onClear={fn()}
          viewport="fit"
          viewports={[{ value: 'fit', label: 'Fit the panel' }]}
          onViewport={fn()}
          onComment={fn()}
          docked="beside"
          onDock={fn()}
          onClose={fn()}
          line={<PageLine icon="agents">The lead is at work on this page. A click or key press from you stops the lead.</PageLine>}
        >
          {page('Refunds', REFUNDS_PAGE)}
        </PagePanel>
      }
    >
      <You at="14:20">Retry does nothing on a failed refund. Fix it, and try it on the page.</You>
      <Turn model={OPUS} at="14:31">
        <Tool kind={ToolKind.Search} verb="Searched" target="refunds/retry" state={ToolState.Done} />
        <Tool kind={ToolKind.Read} verb="Read" target="web/src/refunds/RetryButton.tsx" state={ToolState.Done} />
        <Prose>
          Retry still posted to the old refunds endpoint, which answers 404 now, and the page dropped the error. It calls the new one, and
          says what came back.
        </Prose>
        <Tool kind={ToolKind.Edit} verb="Edited" target="web/src/refunds/RetryButton.tsx" meta="+14 −6" state={ToolState.Done} />
        <Tool kind={ToolKind.Edit} verb="Edited" target="web/src/refunds/RetryButton.test.tsx" meta="+22" state={ToolState.Done} />
        <Tool kind={ToolKind.Run} verb="Ran" target="bunx vitest run src/refunds" state={ToolState.Done} />
        <Prose>The tests pass. Trying it on re_3Po, the refund that failed this morning.</Prose>
      </Turn>
    </Beside>
  ),
}
