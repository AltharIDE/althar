import { fireEvent, render, screen } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import type { ComposerCommand } from '../../../src/composer/Commands/commands'
import { Composer, type Dictation, historyKey } from '../../../src/composer/Composer/Composer'
import {
  createComposerHistory,
  putBack,
  type ComposerHistory,
  type ComposerTyping,
  type ComposerWords,
} from '../../../src/composer/Composer/history'

/*
 * Undo and Redo in a composer: one history of its words and of what is taken
 * off it, in the order they happened, kept by the composer rather than the
 * field, whose own steps can't be counted.
 */

const at = (text: string): ComposerWords => ({ text, start: text.length, end: text.length })

/** A composer's words and its attachments, as a consumer keeps them, with the steps they make. */
const composer = (history: ComposerHistory) => {
  let list = ['a', 'b', 'c']
  let words = ''
  history.wrote(at(''), at(''))
  const put = (now: ComposerWords) => {
    words = now.text
  }
  return {
    type: (next: string, typing: ComposerTyping = 'insert') => {
      history.wrote(at(words), at(next), typing)
      words = next
    },
    /** A composition, as an input method writes it: each update in turn, the last what was chosen. */
    compose: (...updates: ReadonlyArray<string>) => {
      history.composing()
      for (const next of updates) {
        history.wrote(at(words), at(next), 'compose')
        words = next
      }
    },
    off: (one: string) => {
      const before = list.slice(0, list.indexOf(one))
      list = list.filter((x) => x !== one)
      history.push({
        undo: () => {
          list = putBack(
            list.map((id) => ({ id })),
            { id: one },
            before,
          ).map((x) => x.id)
        },
        redo: () => {
          list = list.filter((x) => x !== one)
        },
      })
    },
    undo: () => history.undo(put),
    redo: () => history.redo(put),
    now: () => ({ list, words }),
  }
}

describe('the history, in the order things happened', () => {
  it('takes back words and attachments in turn, last first, and Redo does them again the other way', () => {
    const c = composer(createComposerHistory())
    c.type('Look')
    c.off('b')
    c.type('Look at this')
    expect(c.undo()).toBe(true)
    expect(c.now()).toEqual({ list: ['a', 'c'], words: 'Look' })
    expect(c.undo()).toBe(true)
    expect(c.now()).toEqual({ list: ['a', 'b', 'c'], words: 'Look' })
    expect(c.undo()).toBe(true)
    expect(c.now()).toEqual({ list: ['a', 'b', 'c'], words: '' })
    expect(c.undo()).toBe(false)
    expect(c.redo()).toBe(true)
    expect(c.redo()).toBe(true)
    expect(c.now()).toEqual({ list: ['a', 'c'], words: 'Look' })
    expect(c.redo()).toBe(true)
    expect(c.now()).toEqual({ list: ['a', 'c'], words: 'Look at this' })
    expect(c.redo()).toBe(false)
  })

  it('takes back a letter typed and deleted after an attachment went before the attachment, though the words read the same', () => {
    let clock = 0
    const c = composer(createComposerHistory(() => (clock += 2000)))
    c.type('Look')
    c.off('b')
    c.type('Look!')
    c.type('Look', 'delete')
    expect(c.undo()).toBe(true)
    expect(c.now()).toEqual({ list: ['a', 'c'], words: 'Look!' })
    expect(c.undo()).toBe(true)
    expect(c.now()).toEqual({ list: ['a', 'c'], words: 'Look' })
    expect(c.undo()).toBe(true)
    expect(c.now()).toEqual({ list: ['a', 'b', 'c'], words: 'Look' })
  })

  it('leaves what could be redone where a composition is given up, and forgets it once one writes something', () => {
    const history = createComposerHistory()
    history.wrote(at('Look'), at('Look'))
    const redo = vi.fn()
    history.push({ undo: () => {}, redo })
    expect(history.undo(() => {})).toBe(true)
    // A composition started and given up: the field is as it was.
    history.composing()
    history.wrote(at('Look'), at('Lookk'), 'compose')
    history.wrote(at('Lookk'), at('Lookか'), 'compose')
    history.wrote(at('Lookか'), at('Look'), 'compose')
    expect(history.redo(() => {})).toBe(true)
    expect(redo).toHaveBeenCalledTimes(1)
    // One that writes something is an edit, after which nothing is left to redo.
    expect(history.undo(() => {})).toBe(true)
    history.composing()
    history.wrote(at('Look'), at('Lookか'), 'compose')
    history.wrote(at('Lookか'), at('Look漢'), 'compose')
    expect(history.redo(() => {})).toBe(false)
  })

  it('keeps the oldest step where a composition given up came with the hundred full', () => {
    const history = createComposerHistory()
    history.wrote(at(''), at(''))
    const undo = vi.fn()
    history.push({ undo, redo: () => {} })
    let words = ''
    for (let i = 0; i < 99; i += 1) {
      history.wrote(at(words), at(`${words}${i}`))
      words = `${words}${i}`
    }
    // A composition started and given up, with a hundred steps kept already.
    history.composing()
    history.wrote(at(words), at(`${words}k`), 'compose')
    history.wrote(at(`${words}k`), at(words), 'compose')
    for (let i = 0; i < 99; i += 1) expect(history.undo(() => {})).toBe(true)
    expect(history.undo(() => {})).toBe(true)
    expect(undo).toHaveBeenCalledTimes(1)
  })

  it('starts a new step where the caret moved before the next letter, though within the second', () => {
    const history = createComposerHistory(() => 0)
    history.wrote(at(''), at('hello'))
    history.wrote(at('hello'), at('hello!'), 'insert')
    // The caret to the start, and a letter there.
    history.wrote({ text: 'hello!', start: 0, end: 0 }, { text: '#hello!', start: 1, end: 1 }, 'insert')
    const put = vi.fn()
    expect(history.undo(put)).toBe(true)
    expect(put).toHaveBeenLastCalledWith({ text: 'hello!', start: 0, end: 0 })
    expect(history.undo(put)).toBe(true)
    expect(put).toHaveBeenLastCalledWith(at('hello'))
  })

  it('makes one step of a run of typing, and a new one after a pause, a new line or something else done', () => {
    let clock = 0
    const c = composer(createComposerHistory(() => clock))
    c.type('L')
    c.type('Lo')
    c.type('Look')
    clock = 5000
    c.type('Look at')
    c.type('Look at\n')
    c.type('Look at\nit', null)
    expect(c.undo()).toBe(true)
    expect(c.now().words).toBe('Look at\n')
    expect(c.undo()).toBe(true)
    expect(c.now().words).toBe('Look at')
    expect(c.undo()).toBe(true)
    expect(c.now().words).toBe('Look')
    expect(c.undo()).toBe(true)
    expect(c.now().words).toBe('')
  })

  it('makes one step of what a composition writes, whatever its pauses, apart from what came before it', () => {
    let clock = 0
    const c = composer(createComposerHistory(() => (clock += 2000)))
    c.type('Look ')
    // かんじ, written letter by letter, then 漢字 chosen: one step, as the field had it.
    c.compose('Look k', 'Look か', 'Look かn', 'Look かん', 'Look かんj', 'Look かんじ', 'Look 漢字')
    c.compose('Look 漢字d', 'Look 漢字で')
    // An accent's dead key, then its letter.
    c.compose('Look 漢字で´', 'Look 漢字でé')
    expect(c.undo()).toBe(true)
    expect(c.now().words).toBe('Look 漢字で')
    expect(c.undo()).toBe(true)
    expect(c.now().words).toBe('Look 漢字')
    expect(c.undo()).toBe(true)
    expect(c.now().words).toBe('Look ')
    expect(c.redo()).toBe(true)
    expect(c.now().words).toBe('Look 漢字')
  })

  it('makes no step of a composition given up, where it ends as it began', () => {
    const c = composer(createComposerHistory())
    c.type('Look', null)
    c.compose('Lookk', 'Lookか', 'Look')
    c.off('b')
    expect(c.undo()).toBe(true)
    expect(c.now()).toEqual({ list: ['a', 'b', 'c'], words: 'Look' })
    expect(c.undo()).toBe(true)
    expect(c.now().words).toBe('')
  })

  it('takes back no words without anywhere to put them, as while they are dictated, and stops there', () => {
    const history = createComposerHistory()
    const c = composer(history)
    c.off('a')
    c.type('Look', null)
    c.off('b')
    expect(history.undo()).toBe(true)
    expect(c.now()).toEqual({ list: ['b', 'c'], words: 'Look' })
    expect(history.undo()).toBe(false)
    expect(c.now()).toEqual({ list: ['b', 'c'], words: 'Look' })
    expect(c.undo()).toBe(true)
    expect(c.now()).toEqual({ list: ['b', 'c'], words: '' })
    expect(c.undo()).toBe(true)
    expect(c.now()).toEqual({ list: ['a', 'b', 'c'], words: '' })
  })

  it('forgets what could be redone once the words change, or something else is taken off', () => {
    const c = composer(createComposerHistory())
    c.off('a')
    expect(c.undo()).toBe(true)
    c.type('New words')
    expect(c.redo()).toBe(false)
    expect(c.undo()).toBe(true)
    c.off('c')
    expect(c.redo()).toBe(false)
    expect(c.now()).toEqual({ list: ['a', 'b'], words: '' })
  })

  it('goes on to the step before one with nothing left to put back', () => {
    const history = createComposerHistory()
    const first = vi.fn()
    history.push({ undo: first, redo: () => {} })
    history.push({ undo: () => false, redo: () => {} })
    expect(history.undo(() => {})).toBe(true)
    expect(first).toHaveBeenCalledTimes(1)
  })

  it('keeps no step past a send, and no words, until its composer shows again', () => {
    const history = createComposerHistory()
    history.wrote(at(''), at('x'))
    history.clear()
    expect(history.known()).toBeUndefined()
    expect(history.undo(() => {})).toBe(false)
  })

  it('keeps the last hundred steps', () => {
    const history = createComposerHistory()
    const undo = vi.fn()
    for (let i = 0; i < 120; i += 1) history.push({ undo, redo: () => {} })
    while (history.undo(() => {}));
    expect(undo).toHaveBeenCalledTimes(100)
  })
})

describe('putting one back', () => {
  const ids = (...all: string[]) => all.map((id) => ({ id }))

  it('goes after the nearest of those before it still there, wherever the list has moved since', () => {
    // A, still being read, then B and C; B is taken off, then A's reading fails: B comes back before C.
    expect(putBack(ids('c'), { id: 'b' }, ['a'])).toEqual(ids('b', 'c'))
    expect(putBack(ids('a', 'new', 'c'), { id: 'b' }, ['a'])).toEqual(ids('a', 'b', 'new', 'c'))
    expect(putBack(ids('a', 'c'), { id: 'b' }, ['a'])).toEqual(ids('a', 'b', 'c'))
    expect(putBack(ids('a', 'b'), { id: 'b' }, ['a'])).toEqual(ids('a', 'b'))
  })
})

describe('the keys', () => {
  const key = (key: string, more: Partial<Parameters<typeof historyKey>[0]> = {}) =>
    historyKey({ key, code: `Key${key.toUpperCase()}`, metaKey: true, ctrlKey: false, altKey: false, shiftKey: false, ...more })

  it('are ⌘Z and ⇧⌘Z on a Mac, by the letter or by where it sits', () => {
    expect(key('z')).toBe('undo')
    expect(key('Z', { shiftKey: true })).toBe('redo')
    expect(historyKey({ key: 'я', code: 'KeyZ', metaKey: true, ctrlKey: false, altKey: false, shiftKey: false })).toBe('undo')
    expect(key('z', { altKey: true })).toBeNull()
    expect(key('x')).toBeNull()
    expect(key('z', { metaKey: false })).toBeNull()
  })
})

/** A composer with two images, as a host keeps them, and its history; `words` put in from outside its field, as dictation writes them. */
function Host({
  history,
  onFocusField,
  words = 'Look',
  dictation,
  commands,
}: {
  readonly history: ComposerHistory
  readonly onFocusField?: () => void
  readonly words?: string
  readonly dictation?: Dictation
  readonly commands?: ReadonlyArray<ComposerCommand>
}) {
  const [value, setValue] = useState(words)
  const [given, setGiven] = useState(words)
  if (given !== words) {
    setGiven(words)
    setValue(words)
  }
  const [images, setImages] = useState([
    { id: 'one', name: 'one.png', src: 'data:,' },
    { id: 'two', name: 'two.png', src: 'data:,' },
  ])
  return (
    <div
      onFocusCapture={(e) => {
        if (e.target instanceof HTMLTextAreaElement) onFocusField?.()
      }}
    >
      <Composer
        value={value}
        onChange={setValue}
        onSubmit={() => {}}
        placeholder="Tell the lead"
        images={images}
        onAddFiles={() => {}}
        history={history}
        {...(dictation === undefined ? {} : { dictation })}
        {...(commands === undefined ? {} : { commands })}
        onRemoveImage={(id) => {
          const at = images.findIndex((one) => one.id === id)
          const one = images[at]
          if (one === undefined) return
          const before = images.slice(0, at).map((x) => x.id)
          const off = () => setImages((now) => now.filter((x) => x.id !== id))
          off()
          history.push({ undo: () => setImages((now) => putBack(now, one, before)), redo: off })
        }}
      />
    </div>
  )
}

const field = () => screen.getByRole<HTMLTextAreaElement>('textbox')
const shown = () => screen.queryAllByRole('img').map((one) => one.getAttribute('alt'))
const undoKey = { key: 'z', code: 'KeyZ', metaKey: true }

describe('a command done from the composer', () => {
  it('leaves Undo all that came before where it is refused, and forgets it once one is done', () => {
    let refused = true
    const commands: ComposerCommand[] = [{ name: 'stop', does: 'Stop', icon: 'square', run: () => (refused ? false : undefined) }]
    render(<Host history={createComposerHistory()} commands={commands} />)
    fireEvent.click(screen.getByRole('button', { name: 'Remove one.png' }))
    const command = () => {
      fireEvent.input(field(), { target: { value: '/stop' }, inputType: 'insertFromPaste' })
      fireEvent.keyDown(field(), { key: 'Enter' })
      expect(field()).toHaveValue('')
    }
    // Refused, as a goal the screen won't set beside an attachment: the image taken off before it is still a key away.
    command()
    fireEvent.keyDown(field(), undoKey)
    expect(field()).toHaveValue('/stop')
    fireEvent.keyDown(field(), undoKey)
    expect(field()).toHaveValue('Look')
    fireEvent.keyDown(field(), undoKey)
    expect(shown()).toEqual(['one.png', 'two.png'])
    // Done: as a message sent, nothing comes back to be done twice.
    refused = false
    fireEvent.click(screen.getByRole('button', { name: 'Remove one.png' }))
    command()
    fireEvent.keyDown(field(), undoKey)
    expect(field()).toHaveValue('')
    expect(shown()).toEqual(['two.png'])
  })
})

describe('the composer', () => {
  it('takes the focus as an image is taken off, without going to the field, and ⌘Z puts it back where it was', () => {
    const onFocusField = vi.fn()
    const { container } = render(<Host history={createComposerHistory()} onFocusField={onFocusField} />)
    fireEvent.click(screen.getByRole('button', { name: 'Remove one.png' }))
    expect(shown()).toEqual(['two.png'])
    expect(container.querySelector('form')).toHaveFocus()
    expect(onFocusField).not.toHaveBeenCalled()
    expect(fireEvent.keyDown(container.querySelector('form') as HTMLFormElement, undoKey)).toBe(false)
    expect(shown()).toEqual(['one.png', 'two.png'])
    fireEvent.keyDown(field(), { ...undoKey, shiftKey: true })
    expect(shown()).toEqual(['two.png'])
  })

  it('takes back the words typed after an image went, the letter deleted since included, before the image', async () => {
    const user = userEvent.setup()
    render(<Host history={createComposerHistory()} />)
    fireEvent.click(screen.getByRole('button', { name: 'Remove two.png' }))
    await user.type(field(), '!{Backspace}')
    expect(field()).toHaveValue('Look')
    fireEvent.keyDown(field(), undoKey)
    expect(field()).toHaveValue('Look!')
    expect(shown()).toEqual(['one.png'])
    fireEvent.keyDown(field(), undoKey)
    expect(field()).toHaveValue('Look')
    expect(shown()).toEqual(['one.png'])
    fireEvent.keyDown(field(), undoKey)
    expect(shown()).toEqual(['one.png', 'two.png'])
  })

  it('makes the field’s own Undo and Redo, from the menu, the history’s', () => {
    render(<Host history={createComposerHistory()} />)
    fireEvent.click(screen.getByRole('button', { name: 'Remove one.png' }))
    const menu = (kind: string) => fireEvent(field(), new InputEvent('beforeinput', { inputType: kind, cancelable: true, bubbles: true }))
    expect(menu('historyUndo')).toBe(false)
    expect(shown()).toEqual(['one.png', 'two.png'])
    expect(menu('historyRedo')).toBe(false)
    expect(shown()).toEqual(['two.png'])
  })

  it('takes back words put in other than by typing as a step of their own', () => {
    render(<Host history={createComposerHistory()} />)
    fireEvent.input(field(), { target: { value: 'Look, pasted' }, inputType: 'insertFromPaste' })
    fireEvent.keyDown(field(), undoKey)
    expect(field()).toHaveValue('Look')
    fireEvent.keyDown(field(), { ...undoKey, shiftKey: true })
    expect(field()).toHaveValue('Look, pasted')
  })

  it('takes back one composition at once, as the field did, not each of its updates', () => {
    render(<Host history={createComposerHistory()} />)
    fireEvent.compositionStart(field())
    for (const value of ['Look k', 'Look か', 'Look かn', 'Look かん', 'Look かんj', 'Look かんじ', 'Look 漢字'])
      fireEvent.input(field(), { target: { value }, inputType: 'insertCompositionText' })
    fireEvent.compositionEnd(field())
    fireEvent.keyDown(field(), undoKey)
    expect(field()).toHaveValue('Look')
    fireEvent.keyDown(field(), { ...undoKey, shiftKey: true })
    expect(field()).toHaveValue('Look 漢字')
  })

  it('takes back words put in from outside the field, as dictation writes them or a message given back, a step of their own among attachments', () => {
    const history = createComposerHistory()
    const { rerender } = render(<Host history={history} />)
    fireEvent.click(screen.getByRole('button', { name: 'Remove one.png' }))
    rerender(<Host history={history} words="Look, as dictated" />)
    fireEvent.click(screen.getByRole('button', { name: 'Remove two.png' }))
    expect(shown()).toEqual([])
    fireEvent.keyDown(field(), undoKey)
    expect(shown()).toEqual(['two.png'])
    expect(field()).toHaveValue('Look, as dictated')
    fireEvent.keyDown(field(), undoKey)
    expect(field()).toHaveValue('Look')
    expect(shown()).toEqual(['two.png'])
    fireEvent.keyDown(field(), undoKey)
    expect(shown()).toEqual(['one.png', 'two.png'])
  })

  it('keeps where the caret was as the field is left, for words put in from outside it, and makes no step of it', () => {
    const history = createComposerHistory()
    render(<Host history={history} words="Look here" />)
    field().focus()
    field().setSelectionRange(4, 4)
    fireEvent.blur(field())
    expect(history.known()).toEqual({ text: 'Look here', start: 4, end: 4 })
    expect(history.undo(() => {})).toBe(false)
  })

  it('leaves the words as they are while dictation writes into them, and still puts back an attachment', () => {
    const history = createComposerHistory()
    const listening: Dictation = { elapsed: '0:02', onStart: () => {}, onStop: () => {} }
    const { rerender } = render(<Host history={history} />)
    fireEvent.input(field(), { target: { value: 'Look, pasted' }, inputType: 'insertFromPaste' })
    fireEvent.click(screen.getByRole('button', { name: 'Remove one.png' }))
    rerender(<Host history={history} dictation={listening} />)
    fireEvent.keyDown(field(), undoKey)
    expect(shown()).toEqual(['one.png', 'two.png'])
    fireEvent.keyDown(field(), undoKey)
    expect(field()).toHaveValue('Look, pasted')
    rerender(<Host history={history} dictation={{ ...listening, elapsed: null }} />)
    fireEvent.keyDown(field(), undoKey)
    expect(field()).toHaveValue('Look')
  })
})
