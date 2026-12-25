import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { BranchSelect } from '../../../src/primitives/BranchSelect/BranchSelect'
import { Select } from '../../../src/primitives/Select/Select'

const option = (value: string) => ({ value, label: value })

describe('a list found in, that changes while it is open', () => {
  it('picks the branch moved to, not the one that took its place', () => {
    const onChange = vi.fn()
    const list = (branches: string[]) => <BranchSelect label="Work toward" value="main" branches={branches} onChange={onChange} />
    const { rerender } = render(list(['main', 'release/0.8']))
    fireEvent.click(screen.getByRole('button'))
    const field = screen.getByRole('combobox')
    fireEvent.keyDown(field, { key: 'ArrowDown' })
    rerender(list(['main', 'fix/login', 'release/0.8']))
    fireEvent.keyDown(field, { key: 'Enter' })
    expect(onChange).toHaveBeenCalledWith('release/0.8')
  })

  it('stays on the value it opened on', () => {
    const onChange = vi.fn()
    const list = (values: string[]) => (
      <Select aria-label="Project" searchable value="tide" options={values.map(option)} onChange={onChange} />
    )
    const { rerender } = render(list(['kestrel', 'tide']))
    fireEvent.click(screen.getByRole('button'))
    rerender(list(['atlas', 'kestrel', 'tide']))
    fireEvent.keyDown(screen.getByRole('combobox'), { key: 'Enter' })
    expect(onChange).toHaveBeenCalledWith('tide')
  })
})
