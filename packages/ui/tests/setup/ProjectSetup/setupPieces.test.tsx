import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { Brand } from '../../../src/foundations/brands/brands'
import {
  listOr,
  SetupConnectRow,
  SetupDrop,
  SetupPick,
  SetupSection,
  SetupWays,
  type SetupHost,
} from '../../../src/setup/ProjectSetup/ProjectSetup'

const host = (id: string, connected: boolean): SetupHost => ({
  id,
  name: id,
  brand: id === 'GitLab' ? Brand.GitLab : Brand.GitHub,
  thing: 'repository',
  connected,
  how: 'in the browser',
})

describe('the pieces a project is set up from', () => {
  it('joins names with or, and leaves one or none as it is', () => {
    expect(listOr([])).toBe('')
    expect(listOr(['GitHub'])).toBe('GitHub')
    expect(listOr(['GitHub', 'GitLab', 'Bitbucket'])).toBe('GitHub, GitLab or Bitbucket')
  })

  it('offers clone from the hosts that are connected, or from an address where none are', () => {
    const onWay = vi.fn()
    const { rerender } = render(
      <SetupWays way="clone" onWay={onWay} hosts={[]} minHeight={40}>
        <p>body</p>
      </SetupWays>,
    )
    expect(screen.getByText('From its address')).toBeTruthy()
    rerender(
      <SetupWays way="clone" onWay={onWay} hosts={[host('GitHub', false), host('GitLab', false)]} minHeight={40}>
        <p>body</p>
      </SetupWays>,
    )
    expect(screen.getByText('From GitHub or GitLab')).toBeTruthy()
    rerender(
      <SetupWays way="folder" onWay={onWay} hosts={[host('GitHub', true), host('GitLab', false)]} minHeight={40}>
        <p>body</p>
      </SetupWays>,
    )
    expect(screen.getByText('From GitHub')).toBeTruthy()
    fireEvent.click(screen.getByRole('radio', { name: /Start empty/ }))
    expect(onWay).toHaveBeenCalledWith('new')
    fireEvent.keyDown(screen.getByRole('radiogroup'), { key: 'ArrowLeft' })
    expect(onWay).toHaveBeenCalledWith('clone')
    fireEvent.keyDown(screen.getByRole('radiogroup'), { key: 'ArrowDown' })
    fireEvent.keyDown(screen.getByRole('radiogroup'), { key: 'Enter' })
    expect(onWay).toHaveBeenCalledTimes(3)
  })

  it('shows a pick’s extra only while it is chosen, and connects or offers another action', () => {
    const onChoose = vi.fn()
    const onConnect = vi.fn()
    const { rerender } = render(
      <SetupSection title="Code" status="doing">
        <SetupPick checked={false} onChoose={onChoose} mark="M" title="Clone" note="From a host" />
      </SetupSection>,
    )
    expect(screen.queryByText('more')).toBeNull()
    fireEvent.click(screen.getByRole('radio', { name: /Clone/ }))
    expect(onChoose).toHaveBeenCalledOnce()
    rerender(
      <SetupPick checked onChoose={onChoose} mark="M" title="Clone">
        <span>more</span>
      </SetupPick>,
    )
    expect(screen.getByText('more')).toBeTruthy()
    rerender(<SetupConnectRow brand={Brand.GitHub} title="GitHub" note="Not connected" onConnect={onConnect} />)
    fireEvent.click(screen.getByRole('button', { name: 'Connect GitHub' }))
    expect(onConnect).toHaveBeenCalledOnce()
    rerender(<SetupConnectRow brand={Brand.GitLab} title="GitLab" note="Not connected" action={<button type="button">Menu</button>} />)
    expect(screen.getByRole('button', { name: 'Menu' })).toBeTruthy()
    rerender(<SetupDrop onChoose={onChoose} over />)
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    expect(onChoose).toHaveBeenCalledTimes(2)
  })
})
