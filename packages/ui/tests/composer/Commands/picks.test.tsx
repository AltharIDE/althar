import { fireEvent, render, screen } from '@testing-library/react'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { type ComposerPick, type PickSource, pickedIn, pickState, takePick } from '../../../src/composer/Commands/picks'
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
    const state = pickState('/i', 2, [source])
    expect(state.kind === 'picking' && state.matches.map((one) => one.name)).toEqual(['review', 'init'])
  })

  it('finds a pick by what it does too', () => {
    const state = pickState('/docs', 5, [source])
    expect(state.kind === 'picking' && state.matches.map((one) => one.name)).toEqual(['docs:search'])
    expect(pickState('/search the', 3, [source]).kind).toBe('picking')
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

function Host({ initial = '', onSubmit = () => {} }: { readonly initial?: string; readonly onSubmit?: (text: string) => void }) {
  const [value, setValue] = useState(initial)
  const [history] = useState(createComposerHistory)
  return <Composer value={value} onChange={setValue} onSubmit={onSubmit} placeholder="Say" picks={[source]} history={history} />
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
})
