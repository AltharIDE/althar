import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { type ReactNode, useRef } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { OPUS } from '../../../src/fixtures/world/models'
import { Markdown } from '../../../src/thread/Markdown/Markdown'
import { Reasoning } from '../../../src/thread/Reasoning/Reasoning'
import { SelectedWords, type SelectedWordsProps } from '../../../src/thread/SelectedWords/SelectedWords'
import { SELECTED_LENGTH, wordsSelected } from '../../../src/thread/SelectedWords/selected'
import { Prose, Turn } from '../../../src/thread/Turn/Turn'
import { You } from '../../../src/thread/You/You'

/*
 * Words an agent said, selected in a conversation: only its words, as
 * Markdown a reply quotes, and what can be done with them over them.
 */

afterEach(() => document.getSelection()?.removeAllRanges())

/** Selects from one place to another, each a node and an offset in it, as the pointer does. */
const selectFrom = (start: Node, from: number, end: Node, to: number) => {
  const range = document.createRange()
  range.setStart(start, from)
  range.setEnd(end, to)
  const selection = document.getSelection()!
  selection.removeAllRanges()
  selection.addRange(range)
  return selection
}

/** Selects what a node holds. */
const selectAll = (node: Node) => {
  const range = document.createRange()
  range.selectNodeContents(node)
  const selection = document.getSelection()!
  selection.removeAllRanges()
  selection.addRange(range)
  return selection
}

/** The text node that says `words`, in the document. */
const textOf = (words: string): Text => {
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
  for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) if (node.textContent?.includes(words)) return node as Text
  throw new Error(`No text says ${words}`)
}

/** A conversation of turns, as the thread draws them, inside the element words count in. */
const conversation = (children: ReactNode) => {
  const view = render(
    <>
      <div data-testid="conversation">{children}</div>
      <Turn model={OPUS}>
        <Prose>Another conversation’s words.</Prose>
      </Turn>
    </>,
  )
  return { ...view, root: screen.getByTestId('conversation') }
}

describe('what an agent said, as it is selected', () => {
  it('is the words selected in a message, from inside one to inside another', () => {
    const { root } = conversation(
      <Turn model={OPUS}>
        <Markdown source={'It retries in two places.\n\nThe client waits, and so does the queue.'} />
      </Turn>,
    )
    expect(wordsSelected(selectFrom(textOf('two places'), 3, textOf('two places'), 10), root)).toBe('retries')
    expect(wordsSelected(selectFrom(textOf('two places'), 14, textOf('The client'), 10), root)).toBe('two places.\n\nThe client')
  })

  it('holds the words of each message and turn it spans, a blank line apart, and none of what was done or said by the person', () => {
    const { root } = conversation(
      <>
        <Turn model={OPUS} at="2m ago">
          <Markdown source="First, I read the client." />
          <p>Read client.ts</p>
          <Markdown source="It backs off already." />
        </Turn>
        <You>And the queue?</You>
        <Turn model={OPUS}>
          <Prose>The queue retries at once.</Prose>
        </Turn>
      </>,
    )
    const selection = selectFrom(textOf('First, I read'), 0, textOf('The queue retries'), 9)
    expect(wordsSelected(selection, root)).toBe('First, I read the client.\n\nIt backs off already.\n\nThe queue')
    // Only what was done, or only what the person said: nothing an agent said.
    expect(wordsSelected(selectAll(textOf('Read client.ts')), root)).toBeNull()
    expect(wordsSelected(selectAll(textOf('And the queue?')), root)).toBeNull()
    expect(wordsSelected(selectAll(screen.getAllByText('2m ago')[0]!), root)).toBeNull()
  })

  it('keeps a block of code one, fenced, and code in a line in its backticks', () => {
    const { root } = conversation(
      <Turn model={OPUS}>
        <Markdown source={'Add the column to `retries`:\n\n```sql\nalter table retries\n  add column next_at integer;\n```'} />
      </Turn>,
    )
    expect(wordsSelected(selectAll(textOf('alter table')), root)).toBe('```\nalter table retries\n  add column next_at integer;\n```')
    expect(wordsSelected(selectFrom(textOf('alter table'), 6, textOf('alter table'), 11), root)).toBe('```\ntable\n```')
    expect(wordsSelected(selectFrom(textOf('Add the column'), 0, textOf('alter table'), 11), root)).toBe(
      'Add the column to `retries`:\n\n```\nalter table\n```',
    )
    expect(wordsSelected(selectAll(screen.getByText('retries')), root)).toBe('`retries`')
  })

  it('fences code that holds a fence of its own longer, and code in a line that holds a backtick in two', () => {
    const { root } = conversation(
      <Turn model={OPUS}>
        <Markdown source={'Use ``a`b`` here.\n\n````md\n```\nnested\n```\n````'} />
      </Turn>,
    )
    expect(wordsSelected(selectAll(screen.getByText('a`b')), root)).toBe('`` a`b ``')
    expect(wordsSelected(selectAll(textOf('nested')), root)).toBe('````\n```\nnested\n```\n````')
  })

  it('keeps a list’s items a line each, numbered as the list numbers them, and a table’s rows, its cells apart', () => {
    const { root } = conversation(
      <Turn model={OPUS}>
        <Markdown
          source={'3. Back off.\n4. Queue it:\n   - from the worker\n\n- Neither.\n\n| Way | Tries |\n| --- | --- |\n| Client | 2 |'}
        />
      </Turn>,
    )
    // What is under a numbered item stands as far in as its number, so Markdown nests it there again.
    expect(wordsSelected(selectFrom(textOf('Back off.'), 0, textOf('from the worker'), 15), root)).toBe(
      '3. Back off.\n4. Queue it:\n   - from the worker',
    )
    expect(wordsSelected(selectAll(textOf('Neither.')), root)).toBe('Neither.')
    expect(wordsSelected(selectFrom(textOf('Neither.'), 0, textOf('Client'), 6), root)).toBe('- Neither.\n\nWay | Tries\nClient')
  })

  it('keeps a quote the agent made a quote, and leaves out what only a screen reader hears', () => {
    const { root } = conversation(
      <Turn model={OPUS}>
        <Markdown source={'> The docs say twice.\n> At most.\n\nSee [the docs](https://example.com/retries) for more.'} />
      </Turn>,
    )
    expect(wordsSelected(selectFrom(textOf('The docs say'), 0, textOf(' for more.'), 9), root)).toBe(
      '> The docs say twice.\n> At most.\n\nSee the docs for more',
    )
  })

  it('leaves out thinking folded away, though it was opened once and a selection over it holds it', async () => {
    const { root } = conversation(
      <Turn model={OPUS}>
        <Markdown source="It retries in two places." />
        <Reasoning took="4s" summary="Retries" source="Maybe the queue retries as well, so twice." />
        <Markdown source="The client backs off." />
      </Turn>,
    )
    const thought = screen.getByRole('button', { name: /Thought for 4s/ })
    await userEvent.click(thought)
    const across = () => selectFrom(textOf('It retries'), 0, textOf('The client backs off.'), 21)
    expect(wordsSelected(across(), root)).toBe(
      'It retries in two places.\n\nMaybe the queue retries as well, so twice.\n\nThe client backs off.',
    )
    await userEvent.click(thought)
    expect(textOf('Maybe the queue').parentElement?.closest('[inert]')).not.toBeNull()
    expect(wordsSelected(across(), root)).toBe('It retries in two places.\n\nThe client backs off.')
    expect(wordsSelected(selectAll(textOf('Maybe the queue')), root)).toBeNull()
  })

  it('is nothing where nothing is selected, or the selection reaches out of the conversation', () => {
    const { root } = conversation(
      <Turn model={OPUS}>
        <Prose>It retries in two places.</Prose>
      </Turn>,
    )
    expect(wordsSelected(null, root)).toBeNull()
    expect(wordsSelected(selectFrom(textOf('two places'), 3, textOf('two places'), 3), root)).toBeNull()
    expect(wordsSelected(selectAll(textOf('two places')), null)).toBeNull()
    expect(wordsSelected(selectAll(textOf('Another conversation')), root)).toBeNull()
    expect(wordsSelected(selectFrom(textOf('two places'), 0, textOf('Another conversation'), 7), root)).toBeNull()
  })

  it('is cut at its length, with an ellipsis, a fence the cut left open closed again', () => {
    const long = 'A'.repeat(SELECTED_LENGTH + 100)
    const code = 'B'.repeat(SELECTED_LENGTH + 100)
    const { root } = conversation(
      <Turn model={OPUS}>
        <Markdown source={long} />
        <Markdown source={`Run it:\n\n\`\`\`\n${code}\n\`\`\``} />
      </Turn>,
    )
    expect(wordsSelected(selectAll(textOf(long)), root)).toBe(`${'A'.repeat(SELECTED_LENGTH)}…`)
    const head = 'Run it:\n\n```\n'
    expect(wordsSelected(selectFrom(textOf('Run it:'), 0, textOf(code), code.length), root)).toBe(
      `${head}${'B'.repeat(SELECTED_LENGTH - head.length)}…\n\`\`\``,
    )
  })
})

/** A conversation with the buttons over what is selected in it; `scrolled`, its thread in a box that scrolls it, as a task's is. */
function Selecting({ scrolled = false, ...props }: Omit<SelectedWordsProps, 'within'> & { scrolled?: boolean }) {
  const within = useRef<HTMLDivElement>(null)
  const thread = (
    <div ref={within} data-testid="conversation">
      <Turn model={OPUS}>
        <Prose>It retries in two places.</Prose>
      </Turn>
      <textarea aria-label="Tell the lead" />
    </div>
  )
  return (
    <>
      {scrolled ? (
        <div data-testid="scroller" style={{ overflowY: 'auto' }}>
          {thread}
        </div>
      ) : (
        thread
      )}
      <SelectedWords within={within} {...props} />
    </>
  )
}

/** Selects the agent's words and lets go, as the pointer does. */
const letGo = () => {
  selectAll(textOf('two places'))
  fireEvent.mouseUp(document)
}

describe('what can be done with words selected', () => {
  it('quotes them, and lets the selection go', async () => {
    const onQuote = vi.fn()
    render(<Selecting onQuote={onQuote} />)
    letGo()
    const quote = await screen.findByRole('button', { name: 'Quote' })
    expect(quote).toHaveAttribute('aria-keyshortcuts', 'Q')
    expect(screen.queryByRole('button', { name: 'Ask in an aside' })).toBeNull()
    // Pressed, the selection stays until the quote takes it.
    expect(fireEvent.mouseDown(quote)).toBe(false)
    await userEvent.click(quote)
    expect(onQuote).toHaveBeenCalledExactlyOnceWith('It retries in two places.')
    expect(document.getSelection()?.rangeCount).toBe(0)
    expect(screen.queryByRole('button', { name: 'Quote' })).toBeNull()
  })

  it('quotes them with Q, but not while the person types, with a modifier, or with nothing of an agent’s selected', async () => {
    const onQuote = vi.fn()
    render(
      <>
        <Selecting onQuote={onQuote} />
        <div role="dialog" aria-label="Rename">
          <button type="button">Keep</button>
        </div>
        <div role="menu" aria-label="More">
          <div role="menuitem" tabIndex={-1}>
            Copy
          </div>
        </div>
      </>,
    )
    letGo()
    await screen.findByRole('button', { name: 'Quote' })
    fireEvent.keyDown(screen.getByRole('textbox'), { key: 'q' })
    fireEvent.keyDown(screen.getByRole('textbox'), { key: 'q', isComposing: true })
    fireEvent.keyDown(window, { key: 'q', isComposing: true })
    // A dialog or a menu open over the thread has the key, though words behind it are still selected.
    fireEvent.keyDown(screen.getByRole('button', { name: 'Keep' }), { key: 'q' })
    fireEvent.keyDown(screen.getByRole('menuitem'), { key: 'q' })
    fireEvent.keyDown(window, { key: 'q', metaKey: true })
    fireEvent.keyDown(window, { key: 'q', repeat: true })
    expect(onQuote).not.toHaveBeenCalled()
    fireEvent.keyDown(document.body, { key: 'Q', shiftKey: true })
    expect(onQuote).toHaveBeenCalledExactlyOnceWith('It retries in two places.')
    expect(document.getSelection()?.rangeCount).toBe(0)
    fireEvent.keyDown(document.body, { key: 'q' })
    expect(onQuote).toHaveBeenCalledOnce()
  })

  it('offers an aside beside the quote, or alone, and nothing with neither', async () => {
    const onAsk = vi.fn()
    const { rerender } = render(<Selecting onAsk={onAsk} />)
    letGo()
    await userEvent.click(await screen.findByRole('button', { name: 'Ask in an aside' }))
    expect(onAsk).toHaveBeenCalledExactlyOnceWith('It retries in two places.')
    // No quote here, so Q does nothing.
    letGo()
    await screen.findByRole('button', { name: 'Ask in an aside' })
    expect(screen.queryByRole('button', { name: 'Quote' })).toBeNull()
    fireEvent.keyDown(document.body, { key: 'q' })
    expect(document.getSelection()?.rangeCount).toBe(1)
    rerender(<Selecting />)
    letGo()
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Ask in an aside' })).toBeNull())
  })

  it('follows the words as the conversation scrolls, under its top, and goes once they are out of its sight or unselected', async () => {
    render(<Selecting onQuote={vi.fn()} />)
    const root = screen.getByTestId('conversation')
    root.getBoundingClientRect = () => new DOMRect(0, 100, 600, 400)
    const measure = vi.spyOn(Range.prototype, 'getBoundingClientRect')
    const at = (top: number, height = 20) => measure.mockReturnValue(new DOMRect(50, top, 100, height))
    const sheet = () => screen.queryByRole('button', { name: 'Quote' })?.parentElement ?? null
    try {
      at(300)
      letGo()
      await waitFor(() => expect(sheet()).toHaveStyle({ left: '100px', top: '300px' }))
      // Started above the conversation's top, the words keep the sheet under it.
      at(60, 80)
      fireEvent.scroll(root)
      await waitFor(() => expect(sheet()).toHaveStyle({ top: '140px' }))
      at(40)
      fireEvent.scroll(root)
      await waitFor(() => expect(sheet()).toBeNull())
      at(300)
      fireEvent.keyUp(document)
      await waitFor(() => expect(sheet()).not.toBeNull())
      document.getSelection()?.removeAllRanges()
      fireEvent.keyUp(document)
      await waitFor(() => expect(sheet()).toBeNull())
    } finally {
      measure.mockRestore()
    }
  })

  it('follows them within what shows of a thread scrolled in a box smaller than it, as a task’s is', async () => {
    render(<Selecting scrolled onQuote={vi.fn()} />)
    const scroller = screen.getByTestId('scroller')
    // The thread is as tall as all it holds; the box scrolls it, and shows from 100 to 500.
    screen.getByTestId('conversation').getBoundingClientRect = () => new DOMRect(0, -2000, 600, 4000)
    scroller.getBoundingClientRect = () => new DOMRect(0, 100, 600, 400)
    Object.defineProperty(scroller, 'scrollHeight', { configurable: true, value: 4000 })
    Object.defineProperty(scroller, 'clientHeight', { configurable: true, value: 400 })
    const measure = vi.spyOn(Range.prototype, 'getBoundingClientRect')
    const at = (top: number, height = 20) => measure.mockReturnValue(new DOMRect(50, top, 100, height))
    const sheet = () => screen.queryByRole('button', { name: 'Quote' })?.parentElement ?? null
    try {
      at(300)
      letGo()
      await waitFor(() => expect(sheet()).toHaveStyle({ left: '100px', top: '300px' }))
      // Started above the box's top, the words keep the sheet under it, not under the thread's.
      at(60, 80)
      fireEvent.scroll(scroller)
      await waitFor(() => expect(sheet()).toHaveStyle({ top: '140px' }))
      // Scrolled up past it, or down under it, they are out of sight, and so is the sheet; back in sight, it is back.
      at(40)
      fireEvent.scroll(scroller)
      await waitFor(() => expect(sheet()).toBeNull())
      at(300)
      fireEvent.scroll(scroller)
      await waitFor(() => expect(sheet()).toHaveStyle({ top: '300px' }))
      at(520)
      fireEvent.scroll(scroller)
      await waitFor(() => expect(sheet()).toBeNull())
    } finally {
      measure.mockRestore()
    }
  })

  it('reads the words as the selection settles, and a scroll only moves the sheet', async () => {
    const onQuote = vi.fn()
    render(<Selecting onQuote={onQuote} />)
    letGo()
    const quote = await screen.findByRole('button', { name: 'Quote' })
    // Reading the words walks what the selection holds; measuring it doesn't.
    const read = vi.spyOn(Range.prototype, 'intersectsNode')
    const measure = vi.spyOn(Range.prototype, 'getBoundingClientRect')
    try {
      fireEvent.scroll(screen.getByTestId('conversation'))
      await waitFor(() => expect(measure).toHaveBeenCalled())
      expect(read).not.toHaveBeenCalled()
      expect(screen.getByRole('button', { name: 'Quote' })).toBe(quote)
    } finally {
      read.mockRestore()
      measure.mockRestore()
    }
    await userEvent.click(quote)
    expect(onQuote).toHaveBeenCalledExactlyOnceWith('It retries in two places.')
  })

  it('stops watching once its conversation goes', async () => {
    const onQuote = vi.fn()
    render(
      <Turn model={OPUS}>
        <Prose>Words of a conversation still here.</Prose>
      </Turn>,
    )
    const view = render(<Selecting onQuote={onQuote} />)
    letGo()
    await screen.findByRole('button', { name: 'Quote' })
    view.unmount()
    selectAll(textOf('still here'))
    fireEvent.mouseUp(document)
    fireEvent.keyDown(document.body, { key: 'q' })
    expect(onQuote).not.toHaveBeenCalled()
    expect(screen.queryByRole('button', { name: 'Quote' })).toBeNull()
  })
})
