import { act, render, screen } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { SHOT_AFTER, SHOT_BEFORE } from '../../../src/fixtures/thread/shots'
import { Gallery } from '../../../src/thread/Gallery/Gallery'
import { Lightbox } from '../../../src/thread/Lightbox/Lightbox'
import { type ImageRef, type PictureSaved, ThreadShellProvider } from '../../../src/thread/Shell/Shell'
import { Shots } from '../../../src/thread/Shots/Shots'
import { AttachmentKind, ComputerPhase } from '../../../src/foundations/vocabulary'
import { ComputerUse } from '../../../src/thread/ComputerUse/ComputerUse'
import { You } from '../../../src/thread/You/You'

/** A save the test answers when it chooses, as the person picking where it goes. */
const answering = () => {
  let answer: (saved: PictureSaved) => void = () => {}
  const save = vi.fn((_image: ImageRef) => new Promise<PictureSaved>((done) => (answer = done)))
  return { save, answer: (saved: PictureSaved) => act(async () => answer(saved)) }
}

describe('SavePicture', () => {
  it('shows saving at once from the press, Downloaded once kept, and back to Download after', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime.bind(vi) })
    const { save, answer } = answering()
    render(
      <ThreadShellProvider value={{ openImage: () => {}, savePicture: save }}>
        <Shots items={[SHOT_BEFORE]} />
      </ThreadShellProvider>,
    )
    await user.click(screen.getByRole('button', { name: 'Download' }))
    expect(save).toHaveBeenCalledWith(SHOT_BEFORE)
    expect(screen.getByRole('button', { name: 'Downloading…' })).toHaveAttribute('aria-busy', 'true')
    // A press while one is under way does nothing.
    await user.click(screen.getByRole('button', { name: 'Downloading…' }))
    expect(save).toHaveBeenCalledTimes(1)
    await answer({ kind: 'saved' })
    expect(screen.getByRole('button', { name: 'Downloaded' })).toBeInTheDocument()
    await act(async () => vi.advanceTimersByTime(2000))
    expect(screen.getByRole('button', { name: 'Download' })).toBeInTheDocument()
    vi.useRealTimers()
  })

  it('is at rest again where the person cancels, and says why where it wasn’t kept, a press trying again', async () => {
    const user = userEvent.setup()
    const { save, answer } = answering()
    render(
      <ThreadShellProvider value={{ savePicture: save }}>
        <Gallery shots={[{ ...SHOT_AFTER, caption: 'After' }]} />
      </ThreadShellProvider>,
    )
    await user.click(screen.getByRole('button', { name: 'Download' }))
    await answer({ kind: 'cancelled' })
    await user.click(screen.getByRole('button', { name: 'Download' }))
    await answer({ kind: 'failed', why: 'Couldn’t save it there.' })
    await user.click(screen.getByRole('button', { name: 'Couldn’t save it there. Press to try again.' }))
    expect(save).toHaveBeenCalledTimes(3)
  })

  it('is offered on a picture the person sent, and not on one that is lost or still coming, nor without a save', () => {
    const sent = { id: 'a', kind: AttachmentKind.Image as const, name: 'Screenshot.png', src: '/a.png' }
    const { rerender } = render(
      <ThreadShellProvider value={{ openImage: () => {}, savePicture: async () => ({ kind: 'saved' }) }}>
        <You attach={[sent]}>{null}</You>
        <Shots
          items={[
            { ...SHOT_AFTER, status: 'failed' },
            { ...SHOT_BEFORE, id: 'coming', status: 'loading' },
          ]}
        />
      </ThreadShellProvider>,
    )
    expect(screen.getAllByRole('button', { name: 'Download' })).toHaveLength(1)
    rerender(
      <ThreadShellProvider value={{ openImage: () => {} }}>
        <You attach={[sent]}>{null}</You>
      </ThreadShellProvider>,
    )
    expect(screen.queryByRole('button', { name: 'Download' })).toBeNull()
  })
})

describe('ComputerUse', () => {
  it('offers its latest frame to download, as it is', async () => {
    const user = userEvent.setup()
    const { save } = answering()
    const image = { name: 'Primary display', src: 'data:image/png;base64,AAAA' }
    render(
      <ThreadShellProvider value={{ openImage: () => {}, savePicture: save }}>
        <ComputerUse phase={ComputerPhase.Active} activity="Reading Reader" latest={{ of: 'Primary display', image }} />
      </ThreadShellProvider>,
    )
    await user.click(screen.getByRole('button', { name: 'Download' }))
    expect(save).toHaveBeenCalledWith(expect.objectContaining({ src: image.src }))
  })
})

describe('Lightbox', () => {
  it('downloads the picture showing, each its own as the arrows move between them', async () => {
    const user = userEvent.setup()
    const { save, answer } = answering()
    render(<Lightbox images={[SHOT_BEFORE, SHOT_AFTER]} onClose={() => {}} onSave={save} />)
    await user.click(screen.getByRole('button', { name: 'Download' }))
    expect(save).toHaveBeenLastCalledWith(SHOT_BEFORE)
    await answer({ kind: 'failed', why: 'Couldn’t find this picture.' })
    expect(screen.getByRole('button', { name: 'Couldn’t find this picture.' })).toBeInTheDocument()
    await user.keyboard('{ArrowRight}')
    await user.click(screen.getByRole('button', { name: 'Download' }))
    expect(save).toHaveBeenLastCalledWith(SHOT_AFTER)
  })

  it('offers no download without a save', () => {
    render(<Lightbox images={[SHOT_BEFORE]} onClose={() => {}} />)
    expect(screen.queryByRole('button', { name: 'Download' })).toBeNull()
  })
})
