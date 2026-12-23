import { act, renderHook, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { ReactNode } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { ApiError, type ProjectRulesView } from '@althar/contracts'

import { ServicesProvider } from '../../../../src/renderer/data/Services'
import { RulesSection, TaskRules } from '../../../../src/renderer/features/rules/RulesSection'
import { useRules } from '../../../../src/renderer/features/rules/useRules'
import { fakeClient, projectRules } from '../../../fixtures'
import { servicesFor, withServices } from '../../../render'

/*
 * A project's rules from where the rest of their tests don't start: asking
 * about anything else; the Tasks' Finished and Limits sentences, a task ending
 * ready for review, work waiting at a limit, the person's own branch pattern
 * followed back to the repository's, a title pattern; and rules that aren't
 * read yet, or can't be.
 */

function Rules() {
  return <RulesSection model={useRules('p1')} />
}

/** What a task does when it is finished and when an account runs out: the Finished and Limits sentences of a project's Tasks. */
function Tasks() {
  return <TaskRules model={useRules('p1')} headingLevel={3} />
}

const rulesOf = (rules: Partial<ProjectRulesView>) => vi.fn(async () => ({ ...projectRules, ...rules }))

/** Opens a built-in word's menu and picks what it should be. */
const choose = async (word: HTMLElement, option: string) => {
  await userEvent.click(word)
  await userEvent.click(await screen.findByRole('menuitemradio', { name: option }))
}

describe('a project’s rules, changed from where they stand', () => {
  it('goes back from asking about anything else to letting it go ahead, except what is kept', async () => {
    const { client } = fakeClient({ getProjectRules: rulesOf({ permissions: 'ask' }) })
    withServices(<Rules />, client)
    await userEvent.click(await screen.findByRole('combobox', { name: 'Anything else' }))
    await userEvent.click(await screen.findByRole('option', { name: 'Go ahead' }))
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', permissions: 'rules' }))
    // Anything else goes ahead again, so a kind left with it reads Go ahead, and can't be put back with it.
    expect(screen.getByRole('combobox', { name: 'Post for you' }).textContent).toBe('Go ahead')
  })

  it('ends a task ready for review where the rules say so, and changes it to a draft and back', async () => {
    const { client } = fakeClient({ getProjectRules: rulesOf({ end: 'ready' }) })
    withServices(<Tasks />, client)
    await choose(await screen.findByRole('button', { name: 'a pull request for review' }), 'Open a draft pull request')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', end: 'draft' }))
    await choose(await screen.findByRole('button', { name: 'a draft pull request' }), 'Open a pull request for review')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', end: 'ready' }))
  })

  it('moves work on again where a limit made it wait', async () => {
    const { client } = fakeClient({ getProjectRules: rulesOf({ usageLimit: 'wait' }) })
    withServices(<Tasks />, client)
    await choose(await screen.findByRole('button', { name: 'waits for the reset' }), 'Move to the strongest model with usage left')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', usageLimit: 'move' }))
  })

  it('follows the repository again in place of the person’s branch pattern, and keeps a title pattern', async () => {
    const { client } = fakeClient({ getProjectRules: rulesOf({ branchPattern: 'team/{key}-{slug}' }) })
    withServices(<Tasks />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'team/KES-128-fix-login' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Follow the repository' }))
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', branchPattern: null }))
    await userEvent.keyboard('{Escape}')
    await userEvent.click(screen.getByRole('button', { name: 'Fix login' }))
    await userEvent.type(await screen.findByRole('textbox', { name: 'Pull request titles' }), '{{key}: {{title}{Enter}')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', titlePattern: '{key}: {title}' }))
  })
})

describe('a project’s rules not read', () => {
  it('says why they couldn’t be', async () => {
    const { client } = fakeClient({
      getProjectRules: vi.fn(async () => {
        throw new ApiError({ reason: 'Unavailable', message: 'The runtime is restarting.' })
      }),
    })
    withServices(<Rules />, client)
    expect((await screen.findByRole('alert')).textContent).toContain('The runtime is restarting.')
  })

  it('keeps no change made before they are read', async () => {
    const { client } = fakeClient({ getProjectRules: vi.fn(() => new Promise<ProjectRulesView>(() => undefined)) })
    const services = servicesFor(client)
    const { result } = renderHook(() => useRules('p1'), {
      wrapper: ({ children }: { children: ReactNode }) => <ServicesProvider value={services}>{children}</ServicesProvider>,
    })
    await act(async () => result.current.change({ usageLimit: 'wait' }))
    expect(result.current.rules).toBeNull()
    expect(client.setProjectRules).not.toHaveBeenCalled()
  })
})
