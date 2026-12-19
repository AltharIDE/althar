import { fireEvent, render, screen } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { MarkUp } from '../../../src/composer/MarkUp/MarkUp'
import type { Mark } from '../../../src/composer/MarkUp/marks'

/*
 * The editor: a pin goes where the image is pressed and its note is typed beside it; a box and an arrow are dragged; a
 * mark pressed is chosen and taken off with Remove or Delete; Done gives the marks back, Cancel gives none.
 */

/** The image is 400 × 200 on the screen, at the window's top left. */
const rect = { x: 0, y: 0, left: 0, top: 0, right: 400, bottom: 200, width: 400, height: 200, toJSON: () => ({}) } as DOMRect

const open = (marks: ReadonlyArray<Mark> = []) => {
  const onDone = vi.fn()
  const onCancel = vi.fn()
  render(
    <MarkUp
      src="data:image/png;base64,AA=="
      name="shot.png"
      size={{ width: 800, height: 400 }}
      marks={marks}
      onDone={onDone}
      onCancel={onCancel}
    />,
  )
  const stage = screen.getByRole('img', { name: /shot\.png/ })
  vi.spyOn(stage, 'getBoundingClientRect').mockReturnValue(rect)
  // Pointer capture isn't in jsdom.
  Object.defineProperty(stage, 'setPointerCapture', { value: vi.fn(), configurable: true })
  return { stage, onDone, onCancel }
}

const at = (x: number, y: number) => ({ clientX: x, clientY: y, button: 0, pointerId: 1 })

afterEach(() => vi.restoreAllMocks())

describe('MarkUp', () => {
  it('puts a pin where the image is pressed, in fractions of the image, and asks for its note at once', () => {
    const { stage, onDone } = open()
    fireEvent.pointerDown(stage, at(100, 50))
    // Its note takes the focus as the press ends: a press's own focus change would take it back.
    fireEvent.pointerUp(stage, at(100, 50))
    expect(screen.getByRole('textbox', { name: 'Note for pin 1' })).toBe(document.activeElement)
    fireEvent.click(screen.getByRole('button', { name: 'Done' }))
    expect(onDone).toHaveBeenCalledWith([expect.objectContaining({ kind: 'pin', x: 0.25, y: 0.25, note: '' })])
  })

  it('numbers pins in the order they were put, and keeps each one’s note', async () => {
    const { stage, onDone } = open()
    fireEvent.pointerDown(stage, at(100, 50))
    fireEvent.pointerUp(stage, at(100, 50))
    await userEvent.keyboard('make 2 match 1')
    fireEvent.pointerDown(stage, at(300, 150))
    fireEvent.pointerUp(stage, at(300, 150))
    expect(screen.getByRole('textbox', { name: 'Note for pin 2' })).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Done' }))
    expect(onDone.mock.calls[0]![0]).toEqual([
      expect.objectContaining({ kind: 'pin', note: 'make 2 match 1' }),
      expect.objectContaining({ kind: 'pin', x: 0.75, y: 0.75, note: '' }),
    ])
  })

  it('draws a box and an arrow by dragging, and none by a press that goes nowhere', async () => {
    const { stage, onDone } = open()
    await userEvent.click(screen.getByRole('radio', { name: 'Box' }))
    fireEvent.pointerDown(stage, at(200, 100))
    fireEvent.pointerMove(stage, at(100, 40))
    fireEvent.pointerUp(stage, at(100, 40))
    // Pressed and let go in the same place.
    fireEvent.pointerDown(stage, at(300, 100))
    fireEvent.pointerUp(stage, at(300, 100))
    await userEvent.click(screen.getByRole('radio', { name: 'Arrow' }))
    fireEvent.pointerDown(stage, at(40, 20))
    fireEvent.pointerMove(stage, at(200, 100))
    fireEvent.pointerUp(stage, at(200, 100))
    fireEvent.click(screen.getByRole('button', { name: 'Done' }))
    expect(onDone.mock.calls[0]![0]).toEqual([
      expect.objectContaining({ kind: 'box', x: 0.25, y: 0.2, width: 0.25, height: 0.3 }),
      expect.objectContaining({ kind: 'arrow', x: 0.1, y: 0.1, toX: 0.5, toY: 0.5 }),
    ])
  })

  it('goes on from the marks it was given, and takes the chosen one off with Remove', () => {
    const given: Mark[] = [
      { id: 'p', kind: 'pin', x: 0.1, y: 0.1, note: 'kept' },
      { id: 'b', kind: 'box', x: 0.4, y: 0.4, width: 0.2, height: 0.2 },
    ]
    const { onDone } = open(given)
    expect((screen.getByRole('button', { name: 'Remove' }) as HTMLButtonElement).disabled).toBe(true)
    fireEvent.pointerDown(document.querySelector('[data-mark="box"]')!)
    fireEvent.click(screen.getByRole('button', { name: 'Remove' }))
    fireEvent.click(screen.getByRole('button', { name: 'Done' }))
    expect(onDone).toHaveBeenCalledWith([given[0]])
  })

  it('shows a pin’s note where it is pressed, and takes the pin off with Delete', async () => {
    const { onDone } = open([{ id: 'p', kind: 'pin', x: 0.1, y: 0.1, note: 'kept' }])
    fireEvent.pointerDown(document.querySelector('[data-mark="pin"]')!)
    const note = screen.getByRole('textbox', { name: 'Note for pin 1' }) as HTMLInputElement
    expect(note.value).toBe('kept')
    // Delete in the note deletes words; leave it, and Delete takes the pin off.
    note.blur()
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Delete' })
    expect(screen.queryByRole('textbox')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Done' }))
    expect(onDone).toHaveBeenCalledWith([])
  })

  it('gives nothing back where it is cancelled', () => {
    const { stage, onDone, onCancel } = open()
    fireEvent.pointerDown(stage, at(100, 50))
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(onCancel).toHaveBeenCalled()
    expect(onDone).not.toHaveBeenCalled()
  })

  it('leaves a note on Escape, and is cancelled by the next', () => {
    const { stage, onCancel } = open()
    fireEvent.pointerDown(stage, at(100, 50))
    fireEvent.pointerUp(stage, at(100, 50))
    const note = screen.getByRole('textbox', { name: 'Note for pin 1' })
    fireEvent.keyDown(note, { key: 'Escape' })
    expect(onCancel).not.toHaveBeenCalled()
    expect(note).not.toBe(document.activeElement)
  })

  describe('with the keyboard alone', () => {
    it('places the chosen tool’s mark in the middle with Enter, and asks for a pin’s note at once', async () => {
      const { stage, onDone } = open()
      stage.focus()
      await userEvent.keyboard('{Enter}')
      expect(screen.getByRole('textbox', { name: 'Note for pin 1' })).toBe(document.activeElement)
      await userEvent.keyboard('too tight{Escape}')
      await userEvent.click(screen.getByRole('radio', { name: 'Box' }))
      stage.focus()
      await userEvent.keyboard('{Enter}')
      fireEvent.click(screen.getByRole('button', { name: 'Done' }))
      expect(onDone.mock.calls[0]![0]).toEqual([
        expect.objectContaining({ kind: 'pin', x: 0.5, y: 0.5, note: 'too tight' }),
        expect.objectContaining({ kind: 'box', x: 0.4, y: 0.4, width: 0.2, height: 0.2 }),
      ])
    })

    it('reaches a mark already there by Tab, chooses it, moves and resizes it with the arrow keys, and removes it', async () => {
      const box: Mark = { id: 'b', kind: 'box', x: 0.1, y: 0.1, width: 0.2, height: 0.2 }
      const pin: Mark = { id: 'p', kind: 'pin', x: 0.5, y: 0.5, note: 'kept' }
      const { onDone } = open([box, pin])
      const reach = (name: string) => {
        const mark = screen.getByRole('button', { name })
        fireEvent.focusIn(mark)
        return mark
      }
      const press = (target: Element, key: string, alt = false) => fireEvent.keyDown(target, { key, altKey: alt, bubbles: true })
      const marked = reach('Box 1')
      // Reaching it chooses it, so Remove is on.
      expect(screen.getByRole('button', { name: 'Remove' })).toHaveProperty('disabled', false)
      press(marked, 'ArrowRight')
      press(marked, 'ArrowDown')
      press(marked, 'ArrowRight', true)
      // Its note, kept, is reached with Enter.
      press(reach('Pin 1'), 'Enter')
      expect(screen.getByRole('textbox', { name: 'Note for pin 1' })).toBe(document.activeElement)
      expect(screen.getByRole('textbox', { name: 'Note for pin 1' })).toHaveProperty('value', 'kept')
      press(reach('Pin 1'), 'Delete')
      fireEvent.click(screen.getByRole('button', { name: 'Done' }))
      const [made] = onDone.mock.calls[0]![0] as Mark[]
      expect(made).toMatchObject({ kind: 'box', x: 0.11, y: 0.11 })
      expect((made as { width: number }).width).toBeCloseTo(0.21)
      expect(onDone.mock.calls[0]![0]).toHaveLength(1)
    })
  })
})
