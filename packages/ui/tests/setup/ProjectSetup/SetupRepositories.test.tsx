import { cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { Brand } from '../../../src/foundations/brands/brands'
import {
  type HostedRepository,
  NewRepositoryFields,
  type SetupHost,
  SetupRepositories,
  SetupWays,
} from '../../../src/setup/ProjectSetup/ProjectSetup'

/* The repositories a clone is chosen from: several chosen at once, and a host that lists fewer than its account has. */

const GITHUB: SetupHost = { id: 'github', name: 'GitHub', brand: Brand.GitHub, thing: 'repository', connected: true, how: 'With a token' }
const GITLAB: SetupHost = { id: 'gitlab', name: 'GitLab', brand: Brand.GitLab, thing: 'project', connected: false, how: 'With a token' }

const repository = (owner: string, name: string): HostedRepository => ({
  id: `gh:${owner}/${name}`,
  host: 'github',
  owner,
  name,
  description: null,
  private: false,
  pushed: null,
  like: false,
  here: null,
})

const REPOSITORIES = [repository('meridian', 'api'), repository('meridian', 'web'), repository('you', 'dotfiles')]

const list = (props: Partial<Parameters<typeof SetupRepositories>[0]> = {}) =>
  render(
    <SetupRepositories
      hosts={[GITHUB, GITLAB]}
      repositories={REPOSITORIES}
      query=""
      onQuery={vi.fn()}
      chosen={null}
      onChoose={vi.fn()}
      onConnect={vi.fn()}
      height={240}
      {...props}
    />,
  )

afterEach(cleanup)

describe('the repositories a clone is chosen from', () => {
  it('sorts matching projects first, keeps archived repositories last, and moves focus with the keys', () => {
    const onChoose = vi.fn()
    const onQuery = vi.fn()
    list({
      repositories: [
        { ...repository('meridian', 'archive'), description: 'Customer API', archived: true, like: true },
        { ...repository('meridian', 'web'), description: 'Customer API tools', from: 'Office Linux' },
        { ...repository('meridian', 'api'), description: 'Customer API', like: true, private: true, here: '~/code/api' },
        { ...repository('other', 'api'), description: 'Customer API' },
      ],
      query: 'MERIDIAN api',
      onChoose,
      onQuery,
    })
    const field = screen.getByRole('searchbox')
    const choices = within(screen.getByRole('list')).getAllByRole('button')
    expect(choices.map((row) => row.getAttribute('aria-label'))).toEqual([
      'Add meridian/api',
      'Clone meridian/web',
      'Clone meridian/archive',
    ])
    const [api, web, archive] = choices
    expect(api).toHaveTextContent('At ~/code/api')
    expect(web).toHaveTextContent('Office Linux')
    expect(archive).toHaveTextContent('Archived')
    fireEvent.keyDown(field, { key: 'ArrowDown' })
    expect(api).toHaveFocus()
    fireEvent.keyDown(api!, { key: 'ArrowDown' })
    expect(web).toHaveFocus()
    fireEvent.keyDown(web!, { key: 'ArrowUp' })
    fireEvent.keyDown(api!, { key: 'ArrowUp' })
    expect(field).toHaveFocus()
    fireEvent.keyDown(field, { key: 'Enter' })
    expect(onChoose).toHaveBeenCalledExactlyOnceWith('gh:meridian/api')
    fireEvent.change(field, { target: { value: 'another' } })
    expect(onQuery).toHaveBeenCalledExactlyOnceWith('another')
  })

  it('offers host connection for an empty account and makes its walk the only active setup', () => {
    const onConnect = vi.fn()
    list({ hosts: [{ ...GITHUB, connected: false }, GITLAB], repositories: [], onConnect })
    expect(screen.getByRole('searchbox')).toHaveAttribute('placeholder', 'Paste a repository’s URL')
    fireEvent.click(screen.getByRole('button', { name: 'Connect GitLab' }))
    expect(onConnect).toHaveBeenCalledExactlyOnceWith('gitlab')
    cleanup()

    list({ connecting: <p>Waiting for GitLab</p>, failed: ['github'], actions: <button>Clone it</button> })
    expect(screen.getByText('Waiting for GitLab')).toBeVisible()
    expect(screen.queryByRole('searchbox')).toBeNull()
    expect(screen.queryByRole('button', { name: 'Clone it' })).toBeNull()
    expect(screen.queryByText(/couldn’t be read/)).toBeNull()
  })

  it('distinguishes reading, a failed host read, and a search with no matches, and offers retry', () => {
    list({ repositories: null })
    expect(screen.getByRole('status')).toHaveTextContent('Reading your repositories…')
    cleanup()

    const onRetry = vi.fn()
    list({ failed: ['github', 'gone'], onRetry, query: ' no-match ', actions: <button>Clone it</button> })
    expect(screen.getByText('None match “no-match”.')).toBeVisible()
    expect(screen.getByText(/GitHub’s repositories couldn’t be read/)).toBeVisible()
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(onRetry).toHaveBeenCalledOnce()
    expect(screen.getByRole('button', { name: 'Clone it' })).toBeVisible()
    cleanup()

    list({ repositories: [], query: '   ' })
    expect(screen.getByText('Nothing on these hosts yet.')).toBeVisible()
  })

  it('shows a pasted repository despite the search, and replaces its remote location with the chosen destination', () => {
    const pasted = { ...repository('meridian', 'office'), from: 'Office Linux', brand: Brand.GitLab, host: 'other' }
    list({ pasted, query: 'unrelated query', chosen: pasted.id, landing: '~/code/office' })
    expect(screen.getByRole('button', { name: 'Chosen meridian/office' })).toHaveTextContent('~/code/office')
    expect(screen.queryByText('Office Linux')).toBeNull()
    expect(screen.getAllByRole('listitem')).toHaveLength(1)
  })

  it('shows each of several chosen as chosen, and the one alone as one does', () => {
    const onChoose = vi.fn()
    list({ chosen: ['gh:meridian/api', 'gh:you/dotfiles'], onChoose })
    expect(screen.getByRole('button', { name: 'Chosen meridian/api' }).getAttribute('aria-pressed')).toBe('true')
    expect(screen.getByRole('button', { name: 'Chosen you/dotfiles' }).getAttribute('aria-pressed')).toBe('true')
    expect(screen.getByRole('button', { name: 'Clone meridian/web' }).getAttribute('aria-pressed')).toBe('false')
    fireEvent.click(screen.getByRole('button', { name: 'Chosen meridian/api' }))
    expect(onChoose).toHaveBeenCalledWith('gh:meridian/api')
    cleanup()
    list({ chosen: 'gh:meridian/web' })
    expect(screen.getAllByRole('button', { name: /^Chosen / }).map((row) => row.getAttribute('aria-label'))).toEqual([
      'Chosen meridian/web',
    ])
  })

  it('says a host lists only what its token was given, or where its app is installed, with where it reaches more', () => {
    const onWiden = vi.fn()
    const limited = { host: 'github', by: 'token' as const, url: 'https://github.com/settings/personal-access-tokens', owner: null }
    list({ limited: [limited], onWiden })
    expect(screen.getByText(/Only the repositories your GitHub token was given are listed\./)).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Give it more' }))
    expect(onWiden).toHaveBeenCalledWith(limited)
    cleanup()
    list({ limited: [{ host: 'github', by: 'app', url: 'https://github.com/settings/installations', owner: null }], onWiden })
    expect(screen.getByText(/Only the repositories Althar’s GitHub app is installed on are listed\./)).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Install it on more' })).toBeTruthy()
    // A token for one owner says whose: another's, an organization's, are out of its reach.
    cleanup()
    list({ limited: [{ ...limited, owner: 'balazs' }], onWiden })
    expect(screen.getByText(/Your GitHub token reaches only what it was given of balazs’s repositories\./)).toBeTruthy()
    // Where it isn't known where it reaches more, it is said alone; a host not connected says nothing.
    cleanup()
    list({
      limited: [
        { host: 'github', by: 'token', url: null, owner: null },
        { host: 'gitlab', by: 'token', url: null, owner: null },
      ],
      onWiden,
    })
    expect(screen.queryByRole('button', { name: 'Give it more' })).toBeNull()
    expect(screen.queryByText(/GitLab/)).toBeNull()
  })
})

describe('where the project’s code comes from', () => {
  it('offers cloning by address without hosts and wraps its keyboard choice to a new repository', () => {
    const onWay = vi.fn()
    render(
      <SetupWays way="clone" onWay={onWay} hosts={[]} minHeight={180}>
        <span>Clone a repository</span>
      </SetupWays>,
    )
    const clone = screen.getByRole('radio', { name: /^Clone.*From its address$/ })
    expect(clone).toHaveAttribute('aria-checked', 'true')
    fireEvent.keyDown(clone, { key: 'Tab' })
    expect(onWay).not.toHaveBeenCalled()
    fireEvent.keyDown(clone, { key: 'ArrowLeft' })
    expect(onWay).toHaveBeenCalledExactlyOnceWith('new')
    expect(screen.getByRole('radio', { name: /Start empty/ })).toHaveFocus()
  })

  it('waits for owners, ties the server’s error to the name, and lets the person change visibility', () => {
    const onOwner = vi.fn()
    const onName = vi.fn()
    const onVisibility = vi.fn()
    const props = { owner: null, onOwner, name: 'meridian', onName, visibility: 'private' as const, onVisibility }
    const { rerender } = render(<NewRepositoryFields {...props} owners={null} error="That repository already exists." />)
    expect(screen.getByRole('combobox', { name: 'Owner' })).toBeDisabled()
    const field = screen.getByRole('textbox', { name: 'Name' })
    expect(field).toHaveAccessibleDescription('That repository already exists.')
    expect(field).toHaveAttribute('aria-invalid', 'true')
    fireEvent.change(field, { target: { value: 'meridian-api' } })
    expect(onName).toHaveBeenCalledExactlyOnceWith('meridian-api')
    rerender(<NewRepositoryFields {...props} owners={[{ id: 'org', name: 'Meridian' }]} owner="org" error={null} />)
    expect(screen.getByRole('combobox', { name: 'Owner' })).toHaveTextContent('Meridian')
    expect(field).not.toHaveAttribute('aria-invalid')
    fireEvent.click(screen.getByRole('radio', { name: 'Public' }))
    expect(onVisibility).toHaveBeenCalledExactlyOnceWith('public')
  })
})
