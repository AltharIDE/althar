import { fireEvent, render, screen } from '@testing-library/react'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { type ComposerPick, type PickSource, pickedIn, pickState, takePick } from '../../../src/composer/Commands/picks'
import type { ComposerCommand } from '../../../src/composer/Commands/commands'
import { Composer } from '../../../src/composer/Composer/Composer'
import { createComposerHistory } from '../../../src/composer/Composer/history'

const pick = (name: string, group = 'Skills', does?: string): ComposerPick => ({ name, group, ...(does === undefined ? {} : { does }) })
const source: PickSource = {
  sign: '/',
  picks: [pick('review'), pick('release-notes'), pick('docs:search', 'Skills', 'Search the docs'), pick('init', 'Agent’s commands')],
}

describe('what a sign at the start of a word picks', () => {
  it('is found from the word the caret is in, anywhere in the words, names that start with what is typed first', () => {
    const value = 'Before you push, run /re and go'
    const state = pickState(value, value.indexOf(' and'), [source])
    expect(state.kind === 'picking' && state.matches.map((one) => one.name)).toEqual(['review', 'release-notes'])
    expect(state.kind === 'picking' && [state.start, state.end]).toEqual([value.indexOf('/re'), value.indexOf(' and')])
  })

  it('keeps each list together, under its one heading, as it was given', () => {
    const state = pickState('/', 1, [
      { sign: '/', picks: [pick('init', 'Agent’s commands'), pick('review'), pick('rename', 'Agent’s commands')] },
    ])
    expect(state.kind === 'picking' && state.matches.map((one) => one.name)).toEqual(['init', 'rename', 'review'])
  })

  it('finds a pick by a word of its name, never by what it does, so a path or a route seldom opens the list', () => {
    const docs = pickState('/docs', 5, [source])
    expect(docs.kind === 'picking' && docs.matches.map((one) => one.name)).toEqual(['docs:search'])
    const word = pickState('/search', 7, [source])
    expect(word.kind === 'picking' && word.matches.map((one) => one.name)).toEqual(['docs:search'])
    expect(pickState('/notes', 6, [source]).kind).toBe('picking')
    // Search the docs is what it does: not what it is called.
    expect(pickState('/the', 4, [source]).kind).toBe('none')
  })

  it('is nothing inside a word, after the word, with a selection made, or where nothing could be it', () => {
    expect(pickState('and/or', 6, [source]).kind).toBe('none')
    expect(pickState('/review ', 8, [source]).kind).toBe('none')
    expect(pickState('/review', null, [source]).kind).toBe('none')
    expect(pickState('/usr/local', 10, [source]).kind).toBe('none')
    expect(pickState('/', 1, [{ sign: '/', picks: [] }]).kind).toBe('none')
  })

  it('is taken in place of the word, the rest of it included, with one space after it', () => {
    const value = 'run /revi and go'
    const state = pickState(value, 7, [source])
    if (state.kind !== 'picking') throw new Error('not picking')
    expect(takePick(value, state, pick('review'))).toEqual({ text: 'run /review and go', caret: 12 })
    const atEnd = pickState('run /re', 7, [source])
    if (atEnd.kind !== 'picking') throw new Error('not picking')
    expect(takePick('run /re', atEnd, pick('review'))).toEqual({ text: 'run /review ', caret: 12 })
  })

  it('is drawn as a chip only where the word is a sign and the whole name of one', () => {
    const value = '/review it, then /reviewer and /init\nand/or /docs:search'
    expect(pickedIn(value, [source]).map(({ start, end }) => value.slice(start, end))).toEqual(['/review', '/init', '/docs:search'])
  })
})

function Host({
  initial = '',
  onSubmit = () => {},
  commands,
  sources = [source],
}: {
  readonly initial?: string
  readonly onSubmit?: (text: string) => void
  readonly commands?: readonly ComposerCommand[]
  readonly sources?: readonly PickSource[]
}) {
  const [value, setValue] = useState(initial)
  const [history] = useState(createComposerHistory)
  return (
    <Composer
      value={value}
      onChange={setValue}
      onSubmit={onSubmit}
      placeholder="Say"
      picks={sources}
      history={history}
      {...(commands === undefined ? {} : { commands })}
    />
  )
}

const field = () => screen.getByRole<HTMLTextAreaElement>('textbox')
const type = (value: string) => {
  fireEvent.input(field(), { target: { value, selectionStart: value.length, selectionEnd: value.length } })
}

describe('the composer, picking', () => {
  it('lists the picks under their headings, and Enter puts one in the words rather than sending', () => {
    const onSubmit = vi.fn()
    render(<Host onSubmit={onSubmit} />)
    type('run /')
    expect(screen.getAllByRole('group').map((group) => group.getAttribute('aria-labelledby') && group.firstChild?.textContent)).toEqual([
      'Skills',
      'Agent’s commands',
    ])
    fireEvent.keyDown(field(), { key: 'ArrowDown' })
    fireEvent.keyDown(field(), { key: 'Enter' })
    expect(field()).toHaveValue('run /release-notes ')
    expect(onSubmit).not.toHaveBeenCalled()
    expect(screen.queryByRole('listbox')).toBeNull()
    // Taken back whole by Undo.
    fireEvent.keyDown(field(), { key: 'z', code: 'KeyZ', metaKey: true })
    expect(field()).toHaveValue('run /')
  })

  it('takes one by Tab too, and Escape shuts the list until something is written', () => {
    render(<Host />)
    type('/rev')
    fireEvent.keyDown(field(), { key: 'Escape' })
    expect(screen.queryByRole('listbox')).toBeNull()
    type('/revi')
    fireEvent.keyDown(field(), { key: 'Tab' })
    expect(field()).toHaveValue('/review ')
  })

  it('sends what is written, picks and all, once the list is shut', () => {
    const onSubmit = vi.fn()
    render(<Host initial="/review the change" onSubmit={onSubmit} />)
    fireEvent.keyDown(field(), { key: 'Enter' })
    expect(onSubmit).toHaveBeenCalledWith('/review the change')
  })

  it('keeps a pick taken at the start a pick, where a command of Althar’s has its name, and sends it with the words after it', () => {
    const run = vi.fn()
    const compact: ComposerCommand = { name: 'compact', does: 'Compact the context', icon: 'tool', run }
    const onSubmit = vi.fn()
    const theirs: PickSource = { sign: '/', picks: [pick('compact', 'Claude Code’s commands', 'Its own compact')] }
    render(<Host onSubmit={onSubmit} commands={[compact]} sources={[theirs]} />)
    type('/comp')
    const options = screen.getAllByRole('option')
    expect(options).toHaveLength(2)
    // Althar's first, then the agent's: the keys move onto the agent's.
    fireEvent.keyDown(field(), { key: 'ArrowDown' })
    fireEvent.keyDown(field(), { key: 'Enter' })
    expect(field()).toHaveValue('/compact ')
    type('/compact now')
    fireEvent.keyDown(field(), { key: 'Enter' })
    expect(run).not.toHaveBeenCalled()
    expect(onSubmit).toHaveBeenCalledWith('/compact now')
  })

  it('sends words given back that start with such a pick to the agent, rather than run Althar’s command and lose them', () => {
    const run = vi.fn()
    const ship: ComposerCommand = { name: 'ship', does: 'Ship the change', icon: 'tool', run }
    const onSubmit = vi.fn()
    const theirs: PickSource = { sign: '/', picks: [pick('ship')] }
    render(<Host initial="/ship it to staging" onSubmit={onSubmit} commands={[ship]} sources={[theirs]} />)
    fireEvent.keyDown(field(), { key: 'Enter' })
    expect(run).not.toHaveBeenCalled()
    expect(onSubmit).toHaveBeenCalledWith('/ship it to staging')
    // Alone, the name is Althar's command, as the list offers it first.
    type('/ship')
    expect(screen.getAllByRole('option')[0]).toHaveTextContent('Ship the change')
  })

  it('sends a word only a word of a pick’s name starts with, as a route, on Enter, unless the keys moved onto one', () => {
    const onSubmit = vi.fn()
    const routes: PickSource = { sign: '/', picks: [pick('rapid-api')] }
    render(<Host onSubmit={onSubmit} sources={[routes]} />)
    type('fix the handler for /api')
    expect(screen.getByRole('listbox')).toBeInTheDocument()
    fireEvent.keyDown(field(), { key: 'Enter' })
    expect(onSubmit).toHaveBeenCalledWith('fix the handler for /api')
  })

  it('keeps the row the keys are on in sight as they move it', () => {
    const into = vi.fn()
    const before = Object.getOwnPropertyDescriptor(Element.prototype, 'scrollIntoView')
    Object.defineProperty(Element.prototype, 'scrollIntoView', { configurable: true, writable: true, value: into })
    try {
      render(<Host />)
      type('/')
      fireEvent.keyDown(field(), { key: 'ArrowUp' })
      const last = screen.getAllByRole('option').at(-1)
      expect(into.mock.contexts.at(-1)).toBe(last)
      expect(into).toHaveBeenLastCalledWith({ block: 'nearest' })
    } finally {
      if (before === undefined) delete (Element.prototype as Partial<Element>).scrollIntoView
      else Object.defineProperty(Element.prototype, 'scrollIntoView', before)
    }
  })

  it('draws the chips where the field is scrolled to from the moment they show', () => {
    const set = vi.fn()
    const before = Object.getOwnPropertyDescriptor(Element.prototype, 'scrollTop')
    Object.defineProperty(Element.prototype, 'scrollTop', {
      configurable: true,
      get(this: Element) {
        return this.tagName === 'TEXTAREA' ? 120 : 0
      },
      set(this: Element, to: number) {
        set(this, to)
      },
    })
    try {
      const long = `${'A long line of the draft.\n'.repeat(20)}then /revie`
      render(<Host initial={long} />)
      type(`${long}w`)
      const chips = screen
        .getAllByText('/review')
        .map((one) => one.closest('[aria-hidden="true"]'))
        .find((one) => one !== null)
      expect(chips).toBeDefined()
      expect(set).toHaveBeenCalledWith(chips, 120)
    } finally {
      if (before !== undefined) Object.defineProperty(Element.prototype, 'scrollTop', before)
    }
  })
})
