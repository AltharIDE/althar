import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { SHOT_AFTER, SHOT_BEFORE, SHOT_RUN } from '../../../src/fixtures/thread/shots'
import { Shots } from '../../../src/thread/Shots/Shots'
import { ImageView, Lightbox } from '../../../src/thread/Lightbox/Lightbox'
import { ThreadShellProvider, type ImageRef } from '../../../src/thread/Shell/Shell'

/* A thread's host, as an app has one: Shots opens the Lightbox with the set it came from. */
function Host({ items }: { items: ReadonlyArray<ImageRef & { id: string }> }) {
  const [open, setOpen] = useState<{ set: readonly ImageRef[]; at: number } | null>(null)
  return (
    <ThreadShellProvider value={{ openImage: (image, set = [image]) => setOpen({ set, at: set.indexOf(image) }) }}>
      <button type="button">Before the screenshots</button>
      <Shots items={items} />
      {open && <Lightbox images={open.set} defaultIndex={open.at} onClose={() => setOpen(null)} />}
    </ThreadShellProvider>
  )
}

describe('Lightbox', () => {
  it('gives the picture the height its caption leaves, as the caption stands, and stops watching as it closes', () => {
    let resized = () => {}
    const disconnect = vi.fn()
    vi.stubGlobal(
      'ResizeObserver',
      class {
        constructor(callback: () => void) {
          resized = callback
        }
        observe = () => resized()
        disconnect = disconnect
      },
    )
    vi.stubGlobal('requestAnimationFrame', (run: () => void) => (run(), 1))
    vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(96)
    const { unmount } = render(<Lightbox images={[SHOT_AFTER]} onClose={() => {}} />)
    const figure = screen.getByRole('dialog').querySelector('figure')
    expect(figure?.style.getPropertyValue('--caption')).toBe('96px')
    unmount()
    expect(disconnect).toHaveBeenCalled()
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  })

  it('opens a GIF paused, plays its original bytes on request and stops when another image opens', async () => {
    const user = userEvent.setup()
    const gif = {
      ...SHOT_AFTER,
      name: 'Opening panel',
      alt: 'Panel opens',
      animated: true,
      src: '/opening.gif',
      thumb: '/opening-poster.png',
      poster: '/opening-poster.png',
    }
    render(<Lightbox images={[gif, SHOT_BEFORE]} onClose={() => {}} />)
    expect(screen.getByRole('img', { name: 'Panel opens' })).toHaveAttribute('src', '/opening-poster.png')
    await user.click(screen.getByRole('button', { name: 'Play recording' }))
    expect(screen.getByRole('img', { name: 'Panel opens' })).toHaveAttribute('src', '/opening.gif')
    await user.click(screen.getByRole('button', { name: 'Pause recording' }))
    expect(screen.getByRole('img', { name: 'Panel opens' })).toHaveAttribute('src', '/opening-poster.png')
    await user.click(screen.getByRole('button', { name: 'Play recording' }))
    await user.keyboard('{ArrowRight}{ArrowLeft}')
    expect(screen.getByRole('button', { name: 'Play recording' })).toHaveAttribute('aria-pressed', 'false')
    expect(screen.getByRole('img', { name: 'Panel opens' })).toHaveAttribute('src', '/opening-poster.png')
  })

  it('takes focus, keeps it inside while open, and gives it back to the shot that opened it', async () => {
    const user = userEvent.setup()
    render(<Host items={[SHOT_BEFORE, SHOT_AFTER]} />)
    const shot = screen.getByRole('button', { name: 'View After full size' })
    await user.click(shot)
    const dialog = await screen.findByRole('dialog', { name: 'After' })
    await waitFor(() => expect(within(dialog).getByRole('button', { name: /Close/ })).toHaveFocus())
    // Tab goes round the dialog's own controls and never out of it.
    for (let i = 0; i < 5; i += 1) {
      await user.tab()
      expect(dialog).toContainElement(document.activeElement as HTMLElement)
    }
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument())
    await waitFor(() => expect(shot).toHaveFocus())
  })

  it('moves between shots with the arrows, round the ends, and says where it is', async () => {
    const user = userEvent.setup()
    render(<Host items={[SHOT_BEFORE, SHOT_AFTER, SHOT_RUN[0] as ImageRef & { id: string }]} />)
    await user.click(screen.getByRole('button', { name: 'View Before full size' }))
    expect(await screen.findByRole('dialog', { name: 'Before' })).toBeInTheDocument()
    expect(screen.getByText('1 of 3')).toBeInTheDocument()
    await user.keyboard('{ArrowLeft}')
    expect(screen.getByRole('dialog', { name: 'Empty' })).toBeInTheDocument()
    expect(screen.getByRole('status')).toHaveTextContent('Empty, 3 of 3')
    await user.keyboard('{ArrowRight}')
    expect(screen.getByRole('dialog', { name: 'Before' })).toBeInTheDocument()
    await user.keyboard('{End}')
    expect(screen.getByText('3 of 3')).toBeInTheDocument()
    // The picture's words are its alternative text.
    await user.keyboard('{Home}')
    expect(screen.getByRole('img', { name: SHOT_BEFORE.alt })).toBeInTheDocument()
  })

  it('shows one image without a position or arrows, and ignores the arrow keys', async () => {
    const user = userEvent.setup()
    render(<Lightbox images={[SHOT_AFTER]} onClose={() => {}} />)
    expect(screen.getByRole('dialog', { name: 'After' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Next image' })).not.toBeInTheDocument()
    expect(screen.queryByRole('status')).not.toBeInTheDocument()
    await user.keyboard('{ArrowRight}')
    expect(screen.getByRole('dialog', { name: 'After' })).toBeInTheDocument()
  })

  it('can be driven by its parent', async () => {
    const user = userEvent.setup()
    const seen: number[] = []
    function Driven() {
      const [index, setIndex] = useState(0)
      return (
        <Lightbox
          images={[SHOT_BEFORE, SHOT_AFTER]}
          index={index}
          onIndexChange={(next) => {
            seen.push(next)
            setIndex(next)
          }}
          onClose={() => {}}
        />
      )
    }
    render(<Driven />)
    await user.click(screen.getByRole('button', { name: 'Next image' }))
    expect(screen.getByRole('dialog', { name: 'After' })).toBeInTheDocument()
    expect(seen).toEqual([1])
  })

  it('keeps an index past the end inside the set', () => {
    render(<Lightbox images={[SHOT_BEFORE, SHOT_AFTER]} index={9} onIndexChange={() => {}} onClose={() => {}} />)
    expect(screen.getByRole('dialog', { name: 'After' })).toBeInTheDocument()
  })
})

describe('ImageView', () => {
  it('loads lazily and off the main thread, at its size, from the smaller copy where asked', () => {
    render(<ImageView image={{ ...SHOT_AFTER, thumb: 'thumb.png' }} size="thumb" />)
    const img = screen.getByRole('img', { name: SHOT_AFTER.alt })
    expect(img).toHaveAttribute('src', 'thumb.png')
    expect(img).toHaveAttribute('loading', 'lazy')
    expect(img).toHaveAttribute('decoding', 'async')
    expect(img).toHaveAttribute('width', '1440')
    expect(img).toHaveAttribute('height', '900')
    expect(img).toHaveAttribute('data-state', 'loading')
  })

  it('says it is loaded once the picture loads, and that it couldn’t be shown when it fails', async () => {
    const { rerender } = render(<ImageView image={SHOT_AFTER} />)
    const img = screen.getByRole('img')
    img.dispatchEvent(new Event('load'))
    await waitFor(() => expect(img).toHaveAttribute('data-state', 'loaded'))
    rerender(<ImageView image={{ ...SHOT_AFTER, src: 'gone.png' }} />)
    screen.getByRole('img').dispatchEvent(new Event('error'))
    expect(await screen.findByText('Couldn’t show this image')).toBeInTheDocument()
    expect(screen.queryByRole('img')).not.toBeInTheDocument()
  })

  it('fits a drawing to the screen from its size and its scale, scrolls it from the keyboard, and never zooms it', async () => {
    const user = userEvent.setup()
    const drawing = { name: 'Diagram', width: 400, height: 200, scale: { least: 1.25, most: 2.5, scrolling: 1.6 }, view: <b>drawn</b> }
    render(<Lightbox images={[drawing, SHOT_AFTER]} onClose={() => {}} />)
    const frame = screen.getByText('drawn').closest<HTMLElement>('[data-drawing]')
    // Its size where it was opened from, and how far the frame may scale it: the frame's CSS does the fitting.
    expect(frame?.style.getPropertyValue('--w')).toBe('400')
    expect(frame?.style.getPropertyValue('--h')).toBe('200')
    expect(frame?.style.getPropertyValue('--least')).toBe('1.25')
    expect(frame?.style.getPropertyValue('--most')).toBe('2.5')
    expect(frame?.style.getPropertyValue('--scrolling')).toBe('1.6')
    // One larger than the screen scrolls in its frame, which the keyboard reaches.
    expect(frame).toHaveAttribute('tabindex', '0')
    // It has no actual size to zoom to: no zoom cursor, and neither a click nor Z changes it.
    expect(frame).not.toHaveAttribute('data-sized')
    await user.click(frame!)
    await user.keyboard('z')
    expect(frame).not.toHaveAttribute('data-actual')
    // A picture beside it still zooms, and its frame is no scroller of its own.
    await user.keyboard('{ArrowRight}')
    const picture = screen.getByRole('dialog').querySelector<HTMLElement>('figure > div')
    expect(picture).not.toHaveAttribute('data-drawing')
    expect(picture).not.toHaveAttribute('tabindex')
    expect(picture).toHaveAttribute('data-sized')
    await user.keyboard('z')
    expect(picture).toHaveAttribute('data-actual')
  })

  it('scrolls a focused drawing larger than its frame with the keys that move between pictures elsewhere', async () => {
    const user = userEvent.setup()
    const drawing = { name: 'Diagram', width: 400, height: 200, scale: { least: 1.05, most: 2.5, scrolling: 1.6 }, view: <b>drawn</b> }
    render(<Lightbox images={[SHOT_BEFORE, drawing, SHOT_AFTER]} defaultIndex={1} onClose={() => {}} />)
    const frame = screen.getByText('drawn').closest<HTMLElement>('[data-drawing]')!
    const size = (sides: Partial<Record<'scrollWidth' | 'clientWidth' | 'scrollHeight' | 'clientHeight', number>>) => {
      for (const [side, value] of Object.entries(sides)) Object.defineProperty(frame, side, { configurable: true, value })
    }
    // Longer than its frame both ways: the frame has the keys, unprevented, so the browser scrolls it.
    size({ scrollWidth: 900, clientWidth: 600, scrollHeight: 900, clientHeight: 600 })
    frame.focus()
    for (const key of ['ArrowRight', 'ArrowLeft', 'Home', 'End']) {
      expect(fireEvent.keyDown(frame, { key })).toBe(true)
      expect(screen.getByText('drawn')).toBeInTheDocument()
    }
    // Only downwards: there is nothing sideways to scroll to, so the arrows move on.
    size({ scrollWidth: 600 })
    await user.keyboard('{ArrowRight}')
    expect(screen.queryByText('drawn')).toBeNull()
    await user.keyboard('{ArrowLeft}')
    // Outside the frame they move between the pictures, however long the drawing is.
    const again = screen.getByText('drawn').closest<HTMLElement>('[data-drawing]')!
    Object.defineProperty(again, 'scrollWidth', { configurable: true, value: 900 })
    Object.defineProperty(again, 'clientWidth', { configurable: true, value: 600 })
    screen.getByRole('button', { name: /close/i }).focus()
    await user.keyboard('{ArrowRight}')
    expect(screen.queryByText('drawn')).toBeNull()
  })

  it('leaves a view without a scale in the frame a picture of its size has', () => {
    render(<Lightbox images={[{ name: 'Dash', width: 400, height: 200, view: <b>drawn</b> }]} onClose={() => {}} />)
    const frame = screen.getByRole('dialog').querySelector<HTMLElement>('figure > div')
    expect(frame).not.toHaveAttribute('data-drawing')
    expect(frame?.style.getPropertyValue('--least')).toBe('')
    expect(frame).toHaveAttribute('data-sized')
  })

  it('stands in with its words, waits without a picture while loading, and draws a view', () => {
    const { rerender, container } = render(<ImageView image={{ name: 'plain.png' }} />)
    expect(screen.getByText('plain.png')).toBeInTheDocument()
    expect(screen.queryByText('Couldn’t show this image')).not.toBeInTheDocument()
    rerender(<ImageView image={{ name: 'slow.png', status: 'loading' }} />)
    expect(container.querySelector('[data-state="loading"]')).toBeInTheDocument()
    rerender(<ImageView image={{ name: 'drawn.png', view: <b>drawn</b> }} />)
    expect(screen.getByText('drawn')).toBeInTheDocument()
    rerender(<ImageView image={{ name: 'kept.png', status: 'failed', view: <b>drawn</b> }} />)
    expect(screen.getByText('Couldn’t show this image')).toBeInTheDocument()
  })
})
