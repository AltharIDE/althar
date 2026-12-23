import type { Meta, StoryObj } from '@storybook/react-vite'
import { useRef, useState } from 'react'
import { expect, fireEvent, fn, screen, userEvent, waitFor, within } from 'storybook/test'

import { Composer } from '../../composer/Composer/Composer'
import { createComposerHistory } from '../../composer/Composer/history'
import { quoteInto } from '../../composer/Composer/quote'
import { OPUS } from '../../fixtures/world/models'
import { HalftoneMark } from '../../foundations/HalftoneMark/HalftoneMark'
import { isMac } from '../../foundations/keys'
import { ThreadFrame } from '../../storybook/ThreadFrame'
import { AsidePill } from '../Asides/Asides'
import { Markdown } from '../Markdown/Markdown'
import { TaskFace } from '../TaskFace/TaskFace'
import { Thread } from '../Thread/Thread'
import { Turn } from '../Turn/Turn'
import { You } from '../You/You'
import { SelectedWords } from './SelectedWords'

const SAID = `There are three ways to keep the retries apart:

1. Back off in the client, as the SDK does.
2. Queue them, and retry from the worker.
3. Both, with the client giving up after two tries.

The third is safest, but it needs the queue's table to know when to try again:

\`\`\`sql
alter table retries add column next_at integer;
\`\`\``

/**
 * A conversation with what its agent said, and, with `composer`, the composer Quote puts the words in, as a screen
 * keeps it: its words and their history, the quote a step of its own, the caret after it.
 */
function Conversation({
  onQuote,
  onAsk,
  composer = false,
  coordinator = false,
}: {
  onQuote?: (words: string) => void
  onAsk?: (words: string) => void
  composer?: boolean
  coordinator?: boolean
}) {
  const conversation = useRef<HTMLDivElement>(null)
  const field = useRef<HTMLTextAreaElement>(null)
  const [value, setValue] = useState('')
  const [history] = useState(createComposerHistory)
  const quote = (words: string) => {
    onQuote?.(words)
    const put = quoteInto(history, value, words)
    setValue(put.text)
    // The caret first, then the focus, which brings it into view, as a screen's composer takes it (DraftComposer).
    requestAnimationFrame(() => {
      field.current?.setSelectionRange(put.start, put.end)
      field.current?.focus()
    })
  }
  return (
    <ThreadFrame>
      <div ref={conversation}>
        <Thread label="Conversation">
          <You at="2m ago">Which way would you keep the retries apart?</You>
          {coordinator ? (
            <Turn voice="Coordinator" mark={<HalftoneMark size={15} rise={false} />} at="2m ago">
              <Markdown source={SAID} />
            </Turn>
          ) : (
            <Turn model={OPUS} at="2m ago">
              <Markdown source={SAID} />
            </Turn>
          )}
        </Thread>
        {composer && (
          <Composer
            value={value}
            onChange={setValue}
            onSubmit={() => setValue('')}
            placeholder="Tell the lead"
            history={history}
            inputRef={field}
          />
        )}
      </div>
      <SelectedWords
        within={conversation}
        {...(composer ? { onQuote: quote } : onQuote === undefined ? {} : { onQuote })}
        {...(onAsk === undefined ? {} : { onAsk })}
      />
    </ThreadFrame>
  )
}

/** What the agent said next, under the person's next words: enough that the thread scrolls in a short pane. */
const LATER = `The worker restarts often enough that its tries would start again each time, so the queue would need to keep its count.

Keeping it in the client is the smaller change, and the SDK already backs off.`

/**
 * An aside, drawn as a task's conversation is: its thread in a box that scrolls it under the conversation bar, and the
 * thread taller than the box, so what is selected is measured by what shows of it, not by the thread.
 */
function UnderTheBar({ onQuote }: { onQuote?: (words: string) => void }) {
  const thread = useRef<HTMLElement>(null)
  return (
    <div style={{ height: 420, display: 'flex', flexDirection: 'column', background: 'var(--paper)' }}>
      <AsidePill
        mark={<HalftoneMark size={15} rise={false} />}
        asides={[{ id: 'a1', title: 'Retry back-off', ago: '2m ago' }]}
        older={[]}
        current="a1"
        onPick={() => {}}
        onNew={() => {}}
      />
      <div style={{ flex: 1, minHeight: 0 }}>
        <TaskFace under composer={<Composer value="" onChange={() => {}} onSubmit={() => {}} placeholder="Tell the lead" />}>
          <Thread ref={thread} label="Conversation">
            <You at="2m ago">Which way would you keep the retries apart?</You>
            <Turn model={OPUS} at="2m ago">
              <Markdown source={SAID} />
            </Turn>
            <You at="1m ago">Why not the worker?</You>
            <Turn model={OPUS} at="1m ago">
              <Markdown source={LATER} />
            </Turn>
          </Thread>
        </TaskFace>
      </div>
      <SelectedWords within={thread} {...(onQuote === undefined ? {} : { onQuote })} />
    </div>
  )
}

/** The next frame, by which a quote has put the caret and the focus in the field. */
const drawn = () => new Promise((frame) => requestAnimationFrame(frame))

/** Selects what an element holds, as the pointer does, and lets go. */
const select = async (element: Element) => {
  const range = document.createRange()
  range.selectNodeContents(element)
  const selection = document.getSelection()
  selection?.removeAllRanges()
  selection?.addRange(range)
  await fireEvent.mouseUp(element)
}

/** The list's third item: the option the person answers. */
const third = (canvasElement: HTMLElement) => within(canvasElement).getByText('Both, with the client giving up after two tries.')

const meta = {
  title: 'Thread/SelectedWords',
  component: Conversation,
  args: { onQuote: fn() },
  parameters: { layout: 'fullscreen' },
} satisfies Meta<typeof Conversation>
export default meta
type Story = StoryObj<typeof meta>

/** Words an agent said, selected: Quote over them, with its key. */
export const Selected: Story = {
  play: async ({ canvasElement, args }) => {
    await select(third(canvasElement))
    await userEvent.click(await screen.findByRole('button', { name: 'Quote' }))
    await expect(args.onQuote).toHaveBeenCalledWith('Both, with the client giving up after two tries.')
    await expect(screen.queryByRole('button', { name: 'Quote' })).toBeNull()
    await select(third(canvasElement))
    await expect(await screen.findByRole('button', { name: 'Quote' })).toHaveAttribute('aria-keyshortcuts', 'Q')
  },
}
export const SelectedDark: Story = { ...Selected, globals: { theme: 'dark' } }

/** In the coordinator's conversation: Quote replies here, and Ask in an aside replies on the side. */
export const InTheCoordinators: Story = {
  args: { coordinator: true, onAsk: fn() },
  play: async ({ canvasElement, args }) => {
    await select(third(canvasElement))
    await userEvent.click(await screen.findByRole('button', { name: 'Ask in an aside' }))
    await expect(args.onAsk).toHaveBeenCalledWith('Both, with the client giving up after two tries.')
    await expect(args.onQuote).not.toHaveBeenCalled()
    await select(third(canvasElement))
    await screen.findByRole('button', { name: 'Ask in an aside' })
    await expect(screen.getByRole('button', { name: 'Quote' })).toBeInTheDocument()
  },
}
export const InTheCoordinatorsDark: Story = { ...InTheCoordinators, globals: { theme: 'dark' } }

/**
 * Quoted into the composer: the words, as a quote, with the caret on the line under them and the composer focused, to
 * answer them there. A second goes where the caret is then, under the answer to the first.
 */
export const Quoted: Story = {
  args: { composer: true },
  play: async ({ canvasElement }) => {
    const field = within(canvasElement).getByRole<HTMLTextAreaElement>('textbox', { name: 'Tell the lead' })
    await select(within(canvasElement).getByText('Queue them, and retry from the worker.'))
    await userEvent.click(await screen.findByRole('button', { name: 'Quote' }))
    const first = '> Queue them, and retry from the worker.\n\n'
    await expect(field).toHaveValue(first)
    await drawn()
    await expect(field).toHaveFocus()
    await expect(field.selectionStart).toBe(first.length)
    await userEvent.type(field, 'Not this one: the worker restarts too often.')
    await select(third(canvasElement))
    await userEvent.click(await screen.findByRole('button', { name: 'Quote' }))
    // The field kept the focus through the press: the caret goes under the second quote as the next frame draws.
    await drawn()
    const second = `${first}Not this one: the worker restarts too often.\n\n> Both, with the client giving up after two tries.\n\n`
    await expect(field.selectionStart).toBe(second.length)
    await userEvent.type(field, 'This, if the migration can wait for Monday.')
    await expect(field).toHaveValue(`${second}This, if the migration can wait for Monday.`)
  },
}
export const QuotedDark: Story = { ...Quoted, globals: { theme: 'dark' } }

/** ⌘Z / Ctrl+Z, as the key the system has. */
const UNDO = isMac ? '{Meta>}z{/Meta}' : '{Control>}z{/Control}'

/** A quote is a step of its own: Undo takes back what was written after it, then the quote, whole. */
export const UndoTakesItBack: Story = {
  args: { composer: true },
  play: async ({ canvasElement }) => {
    const field = within(canvasElement).getByRole<HTMLTextAreaElement>('textbox', { name: 'Tell the lead' })
    await select(third(canvasElement))
    await userEvent.click(await screen.findByRole('button', { name: 'Quote' }))
    await drawn()
    await expect(field).toHaveFocus()
    await userEvent.type(field, 'Yes')
    await userEvent.keyboard(UNDO)
    await expect(field).toHaveValue('> Both, with the client giving up after two tries.\n\n')
    await userEvent.keyboard(UNDO)
    await expect(field).toHaveValue('')
  },
}

/** The box that scrolls a thread drawn by TaskFace: the one inside it that has more than it shows. */
const scrollerIn = (canvasElement: HTMLElement) => {
  const box = [...canvasElement.querySelectorAll<HTMLElement>('[data-floats-host] *')].find(
    (el) => getComputedStyle(el).overflowY === 'auto' && el.scrollHeight > el.clientHeight,
  )
  if (box === undefined) throw new Error('No box scrolls the thread')
  return box
}

/**
 * Words selected in an aside, its thread scrolled until they start above what shows of it: the sheet stays under the
 * top of what shows, clear of the conversation bar, though the thread runs on above. Scrolled past them, it goes, and
 * comes back with them. Needs layout, so it is in BROWSER_ONLY (tests/stories.ts).
 */
export const ScrolledUnderTheBar: Story = {
  render: (args) => <UnderTheBar {...(args.onQuote === undefined ? {} : { onQuote: args.onQuote })} />,
  play: async ({ canvasElement }) => {
    const box = scrollerIn(canvasElement)
    const words = third(canvasElement)
    const top = box.getBoundingClientRect().top
    // Scrolls the thread until the words' line starts `above` over the top of what shows of it.
    const scrollTo = (above: number) => {
      box.scrollTop += words.getBoundingClientRect().top - top + above
    }
    scrollTo(-120)
    await select(words)
    await screen.findByRole('button', { name: 'Quote' })
    // All of them above what shows: the sheet goes.
    scrollTo(words.getBoundingClientRect().height + 4)
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Quote' })).toBeNull())
    // Half above: it is back, under the top of what shows, not up with the thread's.
    scrollTo(words.getBoundingClientRect().height / 2)
    const sheet = (await screen.findByRole('button', { name: 'Quote' })).parentElement!
    await waitFor(() => expect(Number.parseFloat(sheet.style.top)).toBe(top + 40))
  },
}
export const ScrolledUnderTheBarDark: Story = { ...ScrolledUnderTheBar, globals: { theme: 'dark' } }
