import { fireEvent, render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { Composer, type ComposerImage } from '../../../src/composer/Composer/Composer'
import type { Mark } from '../../../src/composer/MarkUp/marks'

/*
 * An image waiting in the composer can be marked up: its thumbnail has Mark up and opens on a double press, the marks
 * are drawn over the thumbnail, and Done gives them to the consumer, who keeps them beside the original.
 */

const MARKS: ReadonlyArray<Mark> = [{ id: 'p', kind: 'pin', x: 0.5, y: 0.5, note: 'here' }]
const SHOT: ComposerImage = { id: 'i1', name: 'shot.png', src: 'data:image/png;base64,AA==', width: 800, height: 400 }

const composer = (images: ReadonlyArray<ComposerImage>, onMarkUp?: (id: string, marks: ReadonlyArray<Mark>) => void) =>
  render(
    <Composer
      value=""
      placeholder="Tell the lead"
      onChange={() => undefined}
      onSubmit={() => undefined}
      images={images}
      onRemoveImage={() => undefined}
      {...(onMarkUp === undefined ? {} : { onMarkUp })}
    />,
  )

describe('Composer, marking up an image', () => {
  it('opens the image large from Mark up, and gives the marks it ends with to the consumer on Done', () => {
    const onMarkUp = vi.fn()
    composer([SHOT], onMarkUp)
    fireEvent.click(screen.getByRole('button', { name: 'Mark up shot.png' }))
    const editor = within(screen.getByRole('dialog'))
    expect(editor.getByText('Mark up')).toBeTruthy()
    fireEvent.click(editor.getByRole('button', { name: 'Done' }))
    expect(onMarkUp).toHaveBeenCalledWith('i1', [])
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('opens on a double press of the thumbnail, with the marks it has, and closes on Cancel with none given', () => {
    const onMarkUp = vi.fn()
    composer([{ ...SHOT, marks: MARKS }], onMarkUp)
    fireEvent.doubleClick(screen.getByRole('img', { name: 'shot.png' }))
    const editor = within(screen.getByRole('dialog'))
    expect(screen.getByRole('dialog').querySelectorAll('[data-mark="pin"]')).toHaveLength(1)
    fireEvent.click(editor.getByRole('button', { name: 'Cancel' }))
    expect(onMarkUp).not.toHaveBeenCalled()
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('draws the marks over the thumbnail, the original under them', () => {
    composer([{ ...SHOT, marks: MARKS }], vi.fn())
    expect(screen.getByRole('img', { name: 'shot.png' }).getAttribute('src')).toBe(SHOT.src)
    expect(document.querySelectorAll('[data-mark="pin"]')).toHaveLength(1)
  })

  it('offers none for an image the consumer holds no bytes of, one being read, or where it takes no marks', () => {
    composer(
      [
        { ...SHOT, markable: false },
        { id: 'i2', name: 'reading.png', reading: true },
      ],
      vi.fn(),
    )
    expect(screen.queryByRole('button', { name: /Mark up/ })).toBeNull()
    fireEvent.doubleClick(screen.getByRole('img', { name: 'shot.png' }))
    expect(screen.queryByRole('dialog')).toBeNull()
    document.body.innerHTML = ''
    composer([SHOT])
    expect(screen.queryByRole('button', { name: /Mark up/ })).toBeNull()
  })
})
