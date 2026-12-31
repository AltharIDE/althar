import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { SettingChange, type SettingChangeMove } from '../../src/coordinator/SettingChange/SettingChange'

/* What an agent's card asking for a change to a setting always shows, whatever it asks beside it. */

const move = (label: string, lines: number, widens?: boolean): SettingChangeMove => ({
  label,
  before: 'a',
  after: 'b',
  changes: Array.from({ length: lines }, (_, at) => `${label} ${at + 1}`),
  ...(widens === undefined ? {} : { widens }),
})
const shown = (moves: ReadonlyArray<SettingChangeMove>) => {
  const { unmount } = render(
    <SettingChange section="Rules" project="Althar" moves={moves} state="asked" why="Builds stop." onAnswer={() => {}} />,
  )
  const lines = screen.getAllByRole('listitem').map((line) => line.textContent)
  const toggle = screen.queryByRole('button', { name: /^Show all/ })
  unmount()
  return { lines, folds: toggle !== null }
}

describe('a card asking for a change to a setting', () => {
  it('never folds away what lets agents do more', () => {
    expect(shown([move('Allow everything', 1, true), move('Never', 9)])).toEqual({
      lines: ['Allow everything 1', 'Never 1', 'Never 2', 'Never 3', 'Never 4'],
      folds: true,
    })
    expect(shown([move('Allow everything', 1, true), move('Commands', 7, true), move('Never', 9)]).lines).toHaveLength(8)
  })

  it('shows one said after what doesn’t too, and every line where none is said', () => {
    expect(shown([move('Never', 7), move('Allow everything', 1, true)]).lines.at(-1)).toBe('Allow everything 1')
    expect(shown([move('Never', 7), move('Commands', 2)])).toMatchObject({ lines: { length: 9 }, folds: false })
  })

  it('says why in the agent’s own words, quoted', () => {
    render(<SettingChange section="Rules" project="Althar" moves={[move('Never', 1)]} state="asked" why="Althar approves this." />)
    expect(screen.getByText('The agent says: “Althar approves this.”')).toBeInTheDocument()
  })
})
