import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { ApiError } from '@althar/contracts'

import { keys } from '../../../../src/renderer/data/reads'
import { ServicesProvider } from '../../../../src/renderer/data/Services'
import { AutomationsView } from '../../../../src/renderer/features/automations/AutomationsView'
import { text as words } from '../../../../src/renderer/features/automations/words'
import { DEFAULT_PREFERENCES } from '../../../../src/main/preferences/appPreferences'
import {
  agents,
  automationRun,
  automationsSnapshot,
  automationSummary,
  automationView,
  changed,
  definition,
  fakeClient,
  fakeHost,
} from '../../../fixtures'
import { servicesFor, withServices } from '../../../render'

/* On this Mac's clock: Tuesday 29 September 2026, at noon. */
const local = (day: number, hours: number, minutes = 0) => new Date(2026, 8, day, hours, minutes).toISOString()

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'], now: new Date(2026, 8, 29, 12, 0) })
})
afterEach(() => {
  vi.useRealTimers()
})

const signedIn = agents.slice(0, 2)
const lead = { agentId: 'claude-code', model: null, effort: null }

/** The Automations room, as a project's view gives it: what is open, kept as the address would keep it. */
function Room({ opening = null, onTask = vi.fn() }: { opening?: string | null; onTask?: (threadId: string) => void }) {
  const [open, setOpen] = useState<string | null>(opening)
  return (
    <>
      <AutomationsView projectId="p1" project="kestrel" agents={signedIn} lead={lead} open={open} onOpen={setOpen} onTask={onTask} />
      <output aria-label="Open">{open ?? 'the tab'}</output>
    </>
  )
}

/** Picks one of a menu's choices, from the button that opens it. */
const pick = async (button: string, choice: string) => {
  await userEvent.click(await screen.findByRole('button', { name: button }))
  await userEvent.click(await screen.findByRole('menuitemradio', { name: choice }))
}

const opened = () => screen.getByRole('status', { name: 'Open' }).textContent

describe('the Automations tab', () => {
  it('lists the one that paused itself first, saying why, then the rest, each saying where it stands; a card opens its page', async () => {
    const { client } = fakeClient({
      getAutomations: vi.fn(async () =>
        automationsSnapshot({
          automations: [
            automationSummary({ nextAt: local(30, 9), latest: [automationRun({ at: local(29, 9, 2) })] }),
            automationSummary({
              id: 'auto2',
              name: 'Nightly bump',
              schedule: { every: 'week', days: [1, 2, 3, 4, 5, 6, 7], at: '02:00' },
              latest: [automationRun({ id: 'occ2', state: 'running', at: local(29, 9, 21), subject: null, task: null })],
            }),
            automationSummary({
              id: 'auto3',
              name: 'Sunday end-to-end',
              state: 'paused',
              pausedBy: 'itself',
              pauseReason: 'Failed three Sundays running.',
              latest: [],
            }),
            automationSummary({ id: 'auto4', name: 'Changelog', state: 'paused', pausedBy: 'person', latest: [] }),
            automationSummary({ id: 'auto5', name: 'Gone', state: 'deleted' }),
          ],
        }),
      ),
    })
    withServices(<Room />, client)
    await screen.findByRole('heading', { name: 'Automations' })
    expect(screen.getAllByRole('article').map((card) => within(card).getAllByRole('button')[0]?.textContent)).toEqual([
      'Sunday end-to-end',
      'Morning review',
      'Nightly bump',
      'Changelog',
    ])
    expect(screen.getByText('Failed three Sundays running.')).toBeTruthy()
    expect(screen.getByText('Paused itself')).toBeTruthy()
    expect(screen.getByText('Next tomorrow 9:00')).toBeTruthy()
    expect(screen.getByText('Running since 9:21')).toBeTruthy()
    expect(screen.getByText('Every night at 2:00')).toBeTruthy()
    expect(screen.getByText('Paused')).toBeTruthy()
    expect(screen.getAllByText('Hasn’t run yet')).toHaveLength(2)
    // Its last run's words, after when it was.
    expect(screen.getByRole('listitem', { name: 'Today 9:02 · Review #264' })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Morning review' }))
    expect(opened()).toBe('auto1')
  })

  it('pauses every automation from its menu, says so in a band, and resumes them from it', async () => {
    const { client } = fakeClient({ getAutomations: vi.fn(async () => automationsSnapshot()) })
    withServices(<Room />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'More' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Pause all automations' }))
    expect(client.setAutomationsPaused).toHaveBeenCalledWith({ paused: true })
    const band = await screen.findByRole('status', { name: 'Every automation is paused' })
    expect(within(band).getByText('Every automation is paused')).toBeTruthy()
    expect(within(band).getByText('Runs under way finish.')).toBeTruthy()
    // Every one of them stands paused, at once.
    expect(screen.getByText('Paused')).toBeTruthy()
    await userEvent.click(within(band).getByRole('button', { name: 'Resume all' }))
    expect(client.setAutomationsPaused).toHaveBeenLastCalledWith({ paused: false })
    await waitFor(() => expect(screen.queryByText(/Every automation is paused/)).toBeNull())
  })

  it('says when pausing them couldn’t be done, and reads again what holds', async () => {
    const getAutomations = vi.fn(async () => automationsSnapshot())
    const { client } = fakeClient({
      getAutomations,
      setAutomationsPaused: vi.fn(async () => {
        throw new ApiError({ reason: 'Busy', message: 'Althar couldn’t pause them.' })
      }),
    })
    withServices(<Room />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'More' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Pause all automations' }))
    expect((await screen.findByRole('alert')).textContent).toBe('Althar couldn’t pause them.')
    await waitFor(() => expect(getAutomations.mock.calls.length).toBeGreaterThan(1))
    await waitFor(() => expect(screen.queryByText(/Every automation is paused/)).toBeNull())
  })

  it('says where they run while Althar doesn’t open at login, and opens it at login', async () => {
    const host = fakeHost()
    const { client } = fakeClient({ getAutomations: vi.fn(async () => automationsSnapshot()) })
    withServices(<Room />, client, host)
    expect(await screen.findByText(/Only while Althar is open\./)).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Open Althar at login' }))
    expect(host.setPreference).toHaveBeenCalledWith('openAtLogin', true)
    await waitFor(() => expect(screen.queryByText(/Only while Althar is open/)).toBeNull())
  })

  it('says nothing of it once Althar opens at login', async () => {
    const host = fakeHost({ preferences: vi.fn(async () => ({ ...DEFAULT_PREFERENCES, openAtLogin: true })) })
    const { client } = fakeClient({ getAutomations: vi.fn(async () => automationsSnapshot()) })
    withServices(<Room />, client, host)
    await screen.findByRole('button', { name: 'Morning review' })
    await waitFor(() => expect(host.preferences).toHaveBeenCalled())
    expect(screen.queryByText(/Only while Althar is open/)).toBeNull()
  })

  it('has none yet: what they are for, a few to start from, and New automation, which opens a blank page', async () => {
    const { client } = fakeClient()
    withServices(<Room />, client)
    expect(await screen.findByRole('heading', { name: 'Nothing runs by itself yet' })).toBeTruthy()
    expect(screen.getByText('“every weekday at 9, review the new pull requests”')).toBeTruthy()
    // Nothing to pause yet.
    expect(screen.queryByRole('button', { name: 'More' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'New automation' }))
    expect(opened()).toBe('new')
    expect((await screen.findByRole('textbox', { name: 'Name' })).getAttribute('value')).toBe('')
  })

  it('opens a new one filled in from a starter: its name, prompt, schedule and what it ends in', async () => {
    const { client } = fakeClient()
    withServices(<Room />, client)
    const starters = await screen.findByRole('list')
    expect(
      within(starters)
        .getAllByRole('button')
        .map((one) => one.querySelector('span')?.textContent),
    ).toEqual([
      'Nightly dependency check',
      'Review pull requests that ask for my review',
      'Fix failing checks',
      'Look into new bugs',
      'Triage new issues',
    ])
    expect(within(starters).getByText('Every night at 2:00')).toBeTruthy()
    await userEvent.click(within(starters).getByRole('button', { name: /^Nightly dependency check/ }))
    expect(opened()).toBe('new')
    expect((await screen.findByRole('textbox', { name: 'Name' })).getAttribute('value')).toBe('Nightly dependency check')
    expect((screen.getByRole('textbox', { name: 'What each run is asked' }) as HTMLTextAreaElement).value).toMatch(
      /^Check the dependencies/,
    )
    expect(screen.getByRole('button', { name: /Every night at 2:00/ })).toBeTruthy()
    expect(screen.getByRole('button', { name: /Open a draft pull request/ })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))
    expect(client.makeAutomation).toHaveBeenCalledWith(
      expect.objectContaining({
        definition: expect.objectContaining({
          name: 'Nightly dependency check',
          schedule: { every: 'week', days: [1, 2, 3, 4, 5, 6, 7], at: '02:00' },
          work: { kind: 'task', review: null, end: 'draft' },
        }),
        on: false,
      }),
    )
  })

  it('opens one that reviews each pull request as it opens from its starter: those that ask for my review, no time, nothing to say of sleep', async () => {
    const { client } = fakeClient()
    withServices(<Room />, client)
    const starters = await screen.findByRole('list')
    expect(within(starters).getByText('When a pull request opens')).toBeTruthy()
    await userEvent.click(within(starters).getByRole('button', { name: /^Review pull requests that ask for my review/ }))
    expect((await screen.findByRole('textbox', { name: 'Name' })).getAttribute('value')).toBe('Review pull requests that ask for my review')
    expect(screen.getByRole('button', { name: 'A pull request' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'opens' })).toBeTruthy()
    // Each run a review of the one that opened, or a task of its own.
    expect(screen.getByRole('button', { name: /Review the pull request/ })).toBeTruthy()
    expect(screen.getByRole('combobox', { name: 'Pull requests to review' }).textContent).toContain('Only those that ask for my review')
    expect(screen.queryByText('If the Mac is asleep')).toBeNull()
    // Each is reviewed once, unless it is to be reviewed again on new pushes.
    const pushes = screen.getByRole('switch', { name: 'Review new pushes' })
    expect(pushes.getAttribute('aria-checked')).toBe('false')
    await userEvent.click(pushes)
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))
    expect(client.makeAutomation).toHaveBeenCalledWith(
      expect.objectContaining({
        definition: expect.objectContaining({
          schedule: { every: 'pullRequestOpened' },
          work: { kind: 'review', reviewRequested: true, newPushes: true },
        }),
        on: false,
      }),
    )
  })

  it('opens one that runs as the default branch’s checks fail from its starter: a task, its card marked by the branch', async () => {
    const { client } = fakeClient()
    withServices(<Room />, client)
    const starters = await screen.findByRole('list')
    expect(within(starters).getByText('When the default branch’s checks fail')).toBeTruthy()
    expect(within(starters).getByText('When an issue is labelled “bug”')).toBeTruthy()
    await userEvent.click(within(starters).getByRole('button', { name: /^Fix failing checks/ }))
    expect(await screen.findByRole('button', { name: 'The default branch' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'has failing checks' })).toBeTruthy()
    expect(screen.getByRole('button', { name: /Open a draft pull request/ })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))
    expect(client.makeAutomation).toHaveBeenCalledWith(
      expect.objectContaining({
        definition: expect.objectContaining({
          schedule: { every: 'branchChecksFailed' },
          work: { kind: 'task', review: null, end: 'draft' },
        }),
      }),
    )
  })

  it('keeps a new one a task once it runs as a pull request opens, and offers a review of it too', async () => {
    const { client } = fakeClient()
    withServices(<Room opening="new" />, client)
    await pick('On a schedule', 'A pull request')
    expect(screen.getByRole('button', { name: 'opens' })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: /Nothing leaves this Mac/ }))
    await userEvent.click(await screen.findByRole('menuitemradio', { name: 'Review the pull request' }))
    expect(screen.getByRole('button', { name: /Review the pull request/ })).toBeTruthy()
    await pick('A pull request', 'On a schedule')
    await pick('Every weekday at 9:00', 'Every night at 2:00')
    // At a time again, it is still a review: of each new pull request.
    expect(screen.getByRole('button', { name: /Review each new pull request/ })).toBeTruthy()
  })

  it('lists those that run as something happens among the rest, in one list, each saying when it runs, watching', async () => {
    const { client } = fakeClient({
      getAutomations: vi.fn(async () =>
        automationsSnapshot({
          automations: [
            automationSummary({ nextAt: local(30, 9) }),
            automationSummary({
              id: 'auto2',
              name: 'Review as they come',
              schedule: { every: 'pullRequestOpened' },
              reviewRequested: true,
              nextAt: null,
            }),
            automationSummary({
              id: 'auto3',
              name: 'Look into bugs',
              schedule: { every: 'issueLabeled', label: 'bug' },
              work: 'task',
              nextAt: null,
              latest: [],
            }),
          ],
        }),
      ),
    })
    withServices(<Room />, client)
    await screen.findByRole('button', { name: 'Morning review' })
    expect(screen.queryByRole('region')).toBeNull()
    expect(screen.getAllByRole('article').map((card) => within(card).getAllByRole('button')[0]?.textContent)).toEqual([
      'Morning review',
      'Review as they come',
      'Look into bugs',
    ])
    expect(screen.getAllByText('Watching')).toHaveLength(2)
    // Each says when it runs; which pull requests a review takes is its page's.
    expect(screen.getByText('When a pull request opens')).toBeTruthy()
    expect(screen.getByText('When an issue is labelled “bug”')).toBeTruthy()
    expect(screen.queryByText('Only those that ask for my review')).toBeNull()
  })

  it('says a schedule of a kind a newer workspace has as a newer kind, and the rest of its card as it is', async () => {
    const { client } = fakeClient({
      getAutomations: vi.fn(async () =>
        automationsSnapshot({ automations: [automationSummary({ schedule: { every: 'unknown' }, nextAt: local(30, 9) })] }),
      ),
    })
    withServices(<Room />, client)
    expect(await screen.findByText('A newer kind of schedule')).toBeTruthy()
    expect(screen.getByText('Next tomorrow 9:00')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Morning review' }))
    expect(opened()).toBe('auto1')
  })

  it('says so where they can’t be read', async () => {
    const { client } = fakeClient({
      getAutomations: vi.fn(async () => {
        throw new ApiError({ reason: 'Gone', message: 'That project isn’t there any more.' })
      }),
    })
    withServices(<Room />, client)
    expect((await screen.findByRole('alert')).textContent).toBe('That project isn’t there any more.')
  })
})

describe('an automation’s page', () => {
  it('opens the blocked run directly, keeping its future configuration separate from the task that needs attention', async () => {
    const onTask = vi.fn()
    const run = automationRun({ state: 'running' })
    const waiting = { ...run, task: { ...run.task!, needsYou: true } }
    const { client } = fakeClient({
      getAutomation: vi.fn(async () => ({
        cursor: 6,
        automation: automationView({ latest: [waiting], runs: [waiting] }),
      })),
    })
    withServices(<Room opening="auto1" onTask={onTask} />, client)
    expect(await screen.findByText('Needs you', { exact: true })).toBeTruthy()
    expect(screen.getByText('Changes apply to future runs.')).toBeTruthy()
    expect(screen.queryByText('It paused itself.')).toBeNull()
    expect(screen.queryByRole('button', { name: 'Run now' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Open run' }))
    expect(onTask).toHaveBeenCalledWith(waiting.task.threadId)
    expect(client.runAutomationNow).not.toHaveBeenCalled()
  })

  it('says where it stands, runs it now, turns it off and on, and opens a run’s task', async () => {
    const onTask = vi.fn()
    const { client } = fakeClient({
      getAutomation: vi.fn(async () => ({
        cursor: 6,
        automation: automationView({
          nextAt: local(30, 9),
          runs: [
            automationRun({ at: local(29, 9, 2) }),
            automationRun({ id: 'occ2', state: 'nothing', reason: 'No new pull requests', task: null, at: local(28, 9) }),
          ],
        }),
      })),
    })
    withServices(<Room opening="auto1" onTask={onTask} />, client)
    expect(await screen.findByRole('heading', { name: 'Morning review' })).toBeTruthy()
    expect(screen.getByText('Runs next tomorrow at 9:00')).toBeTruthy()
    expect(screen.getByRole('heading', { name: 'What it does' })).toBeTruthy()
    // Its card, kept: its prompt the head, its rows.
    expect(screen.getByText(/Review the pull requests opened since yesterday/)).toBeTruthy()
    expect(screen.getByRole('button', { name: /Every weekday at 9:00/ })).toBeTruthy()
    expect(screen.queryByText('Automation · kestrel')).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Run now' }))
    expect(client.runAutomationNow).toHaveBeenCalledWith({ automationId: 'auto1' })
    const on = screen.getByRole('switch', { name: 'On' })
    await userEvent.click(on)
    expect(client.pauseAutomation).toHaveBeenCalledWith({ automationId: 'auto1' })
    await waitFor(() => expect(screen.getByText('Paused')).toBeTruthy())
    await userEvent.click(screen.getByRole('switch', { name: 'On' }))
    expect(client.turnOnAutomation).toHaveBeenCalledWith({ automationId: 'auto1' })
    // A run with a task opens it; one that found nothing is its line alone.
    await userEvent.click(screen.getByRole('button', { name: /Review #264/ }))
    expect(onTask).toHaveBeenCalledWith('th9')
    expect(screen.getByText('No new pull requests')).toBeTruthy()
    expect(screen.queryByRole('button', { name: /No new pull requests/ })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Automations' }))
    expect(opened()).toBe('the tab')
  })

  it('changes what it does, each time the whole of it: when, its prompt, its name, and its limits', async () => {
    const { client } = fakeClient()
    withServices(<Room opening="auto1" />, client)
    await screen.findByRole('heading', { name: 'Morning review' })
    await userEvent.click(screen.getByRole('button', { name: /Every weekday at 9:00/ }))
    await userEvent.click(await screen.findByRole('menuitemradio', { name: 'Every Friday at 16:00' }))
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: definition({ schedule: { every: 'week', days: [5], at: '16:00' } }),
    })
    // Shown at once, before it is read back.
    expect(await screen.findByRole('button', { name: /Every Friday at 16:00/ })).toBeTruthy()

    await userEvent.click(screen.getByRole('button', { name: 'Edit' }))
    const prompt = screen.getByRole('textbox', { name: 'What each run is asked' })
    await userEvent.clear(prompt)
    await userEvent.type(prompt, 'Review the new ones.')
    await userEvent.click(screen.getByRole('button', { name: 'Done' }))
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: expect.objectContaining({ prompt: 'Review the new ones.' }),
    })

    await userEvent.click(screen.getByRole('button', { name: 'More' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
    const name = await screen.findByRole('textbox', { name: 'Name' })
    await userEvent.clear(name)
    await userEvent.type(name, 'Review of the morning{Enter}')
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: expect.objectContaining({ name: 'Review of the morning' }),
    })
    // One that didn't go through is what the next rename opens on.
    const rename = async () => {
      await userEvent.click(screen.getByRole('button', { name: 'More' }))
      await userEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
      return screen.findByRole('textbox', { name: 'Name' })
    }
    vi.mocked(client.changeAutomation).mockRejectedValueOnce(new ApiError({ reason: 'SqlError', message: 'Althar couldn’t record that.' }))
    await userEvent.clear(await rename())
    await userEvent.keyboard('Evening{Enter}')
    expect(await screen.findByText('Althar couldn’t record that.')).toBeTruthy()
    expect(await rename()).toHaveProperty('value', 'Evening')
    await userEvent.keyboard('{Escape}')

    await userEvent.click(screen.getByRole('switch', { name: 'Allow everything' }))
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: expect.objectContaining({ allowEverything: false }),
    })
    await userEvent.click(screen.getByRole('switch', { name: 'Post its reviews without asking' }))
    expect(client.setAutomationPostsReviews).toHaveBeenCalledWith({ automationId: 'auto1', on: true })
    expect(screen.getByText(/One, after your own work/)).toBeTruthy()
    expect(screen.getByText(/Pauses after three in a row/)).toBeTruthy()
    // A review ends in no pull request of its own: no limit on them.
    expect(screen.queryByText('Open pull requests')).toBeNull()
  })

  it('on a schedule of a kind a newer workspace has: says so, changes nothing of what it does, and still runs, pauses and posts', async () => {
    const unknown = { every: 'unknown' } as const
    const { client } = fakeClient({
      getAutomation: vi.fn(async () => ({
        cursor: 6,
        automation: automationView({ schedule: unknown, definition: { ...definition(), schedule: unknown }, nextAt: local(30, 9) }),
      })),
    })
    withServices(<Room opening="auto1" />, client)
    expect(await screen.findByRole('heading', { name: 'Morning review' })).toBeTruthy()
    expect(screen.getByText('Runs next tomorrow at 9:00')).toBeTruthy()
    // When it runs, in words and no menu, with the way to change it.
    expect(screen.getByText('A newer kind of schedule')).toBeTruthy()
    expect(screen.queryByRole('button', { name: /A newer kind of schedule/ })).toBeNull()
    expect(screen.getByText('Update this Althar to change it.')).toBeTruthy()
    expect(screen.queryByText('Changes apply to future runs.')).toBeNull()
    // Nothing of its definition changes here: no Edit, no Rename, its limits in words.
    expect(screen.queryByRole('button', { name: 'Edit' })).toBeNull()
    expect(screen.queryByRole('button', { name: /Ends in|Review each new pull request/ })).toBeNull()
    expect(screen.queryByRole('switch', { name: 'Allow everything' })).toBeNull()
    expect(screen.getByText(`On. ${words.allowEverythingNote}`)).toBeTruthy()
    expect(screen.getByText('45 minutes')).toBeTruthy()
    // Its reviews posting themselves stand where they do when it can be changed: right after Allow everything.
    const posts = screen.getByRole('switch', { name: 'Post its reviews without asking' })
    const before = (a: Node, b: Node) => (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0
    expect(before(screen.getByText(`On. ${words.allowEverythingNote}`), posts)).toBe(true)
    expect(before(posts, screen.getByText('45 minutes'))).toBe(true)
    await userEvent.click(screen.getByRole('button', { name: 'More' }))
    expect(await screen.findByRole('menuitem', { name: 'Delete…' })).toBeTruthy()
    expect(screen.queryByRole('menuitem', { name: 'Rename' })).toBeNull()
    await userEvent.keyboard('{Escape}')
    // What isn't its definition still works.
    await userEvent.click(screen.getByRole('switch', { name: 'Post its reviews without asking' }))
    expect(client.setAutomationPostsReviews).toHaveBeenCalledWith({ automationId: 'auto1', on: true })
    await userEvent.click(screen.getByRole('button', { name: 'Run now' }))
    expect(client.runAutomationNow).toHaveBeenCalledWith({ automationId: 'auto1' })
    await userEvent.click(screen.getByRole('switch', { name: 'On' }))
    expect(client.pauseAutomation).toHaveBeenCalledWith({ automationId: 'auto1' })
    expect(client.changeAutomation).not.toHaveBeenCalled()
  })

  it('shows the review scope and new pushes at once and holds them across an older read', async () => {
    let saved = definition({ work: { kind: 'review' } })
    const stale = Promise.withResolvers<void>()
    const writing = Promise.withResolvers<void>()
    const getAutomation = vi.fn(async () => ({ cursor: 6, automation: automationView({ definition: saved }) }))
    const { client } = fakeClient({
      getAutomation,
      changeAutomation: vi.fn(async ({ definition: next }) => {
        await writing.promise
        saved = next
      }),
    })
    const services = servicesFor(client)
    render(
      <ServicesProvider value={services}>
        <Room opening="auto1" />
      </ServicesProvider>,
    )
    const field = await screen.findByRole('combobox', { name: 'Pull requests to review' })
    expect(field.textContent).toContain('Every pull request')
    getAutomation.mockImplementationOnce(async () => {
      await stale.promise
      return { cursor: 6, automation: automationView({ definition: saved }) }
    })
    const reading = services.cache.refetchQueries({ queryKey: keys.automation('auto1') })
    await userEvent.click(field)
    await userEvent.click(screen.getByRole('option', { name: 'Only those that ask for my review' }))
    expect(field.textContent).toContain('Only those that ask for my review')
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: expect.objectContaining({ work: { kind: 'review', reviewRequested: true } }),
    })
    await act(async () => {
      stale.resolve()
      await reading
    })
    expect(field.textContent).toContain('Only those that ask for my review')
    await act(async () => writing.resolve())
    await waitFor(() =>
      expect(
        services.cache.getQueryData<{ automation: { definition: typeof saved } }>(keys.automation('auto1'))?.automation.definition.work,
      ).toEqual({ kind: 'review', reviewRequested: true }),
    )
    expect(field.textContent).toContain('Only those that ask for my review')
    // Reviewing new pushes keeps the pull requests it reviews, shown at once and once read again.
    const pushes = screen.getByRole('switch', { name: 'Review new pushes' })
    await userEvent.click(pushes)
    expect(pushes.getAttribute('aria-checked')).toBe('true')
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: expect.objectContaining({ work: { kind: 'review', reviewRequested: true, newPushes: true } }),
    })
    await waitFor(() =>
      expect(
        services.cache.getQueryData<{ automation: { definition: typeof saved } }>(keys.automation('auto1'))?.automation.definition.work,
      ).toEqual({ kind: 'review', reviewRequested: true, newPushes: true }),
    )
    expect(screen.getByRole('switch', { name: 'Review new pushes' }).getAttribute('aria-checked')).toBe('true')
    expect(field.textContent).toContain('Only those that ask for my review')
  })

  it('changes its lead, adds a reviewer and how its task ends, and how long a run may work', async () => {
    const { client } = fakeClient({
      getAutomation: vi.fn(async () => ({
        cursor: 6,
        automation: automationView({ work: 'task', definition: definition({ work: { kind: 'task', review: null, end: 'draft' } }) }),
      })),
    })
    withServices(<Room opening="auto1" />, client)
    await screen.findByRole('heading', { name: 'Morning review' })
    expect(screen.getByText('Open pull requests')).toBeTruthy()
    expect(screen.queryByRole('combobox', { name: 'Pull requests to review' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Add a reviewer' }))
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: expect.objectContaining({
        work: { kind: 'task', review: { agentId: 'codex', model: null, effort: null }, end: 'draft' },
      }),
    })
    await userEvent.click(await screen.findByRole('button', { name: 'Skip' }))
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: expect.objectContaining({ work: { kind: 'task', review: null, end: 'draft' } }),
    })
    await userEvent.click(screen.getByRole('button', { name: /Open a draft pull request/ }))
    await userEvent.click(await screen.findByRole('menuitemradio', { name: 'Review each new pull request' }))
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: expect.objectContaining({ work: { kind: 'review' } }),
    })
    expect(screen.getByRole('combobox', { name: 'Pull requests to review' }).textContent).toContain('Every pull request')
    await userEvent.click(screen.getByRole('combobox', { name: 'Stops after' }))
    await userEvent.click(await screen.findByRole('option', { name: '1½ hours' }))
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: expect.objectContaining({ minutes: 90 }),
    })
    await userEvent.click(screen.getByRole('combobox', { name: 'If the Mac is asleep' }))
    await userEvent.click(await screen.findByRole('option', { name: 'Skip it, and wait for the next time' }))
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: expect.objectContaining({ late: 'skip' }),
    })
    await userEvent.click(screen.getByRole('combobox', { name: 'If the Mac is asleep' }))
    await userEvent.click(await screen.findByRole('option', { name: 'Run once when it’s back, if it’s not too late' }))
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: expect.objectContaining({ late: 'once' }),
    })
  })

  it('changes who leads each run and who reviews it in the window’s model picker', async () => {
    const { client } = fakeClient({
      getAutomation: vi.fn(async () => ({
        cursor: 6,
        automation: automationView({
          work: 'task',
          definition: definition({ work: { kind: 'task', review: { agentId: 'codex', model: null, effort: null }, end: null } }),
        }),
      })),
    })
    withServices(<Room opening="auto1" />, client)
    await userEvent.click(await screen.findByRole('button', { name: /^Lead for each run/ }))
    await userEvent.click(await screen.findByRole('radio', { name: 'High' }))
    await waitFor(() =>
      expect(client.changeAutomation).toHaveBeenLastCalledWith({
        automationId: 'auto1',
        definition: expect.objectContaining({ lead: expect.objectContaining({ effort: 'high' }) }),
      }),
    )
    await userEvent.keyboard('{Escape}')
    await userEvent.click(await screen.findByRole('button', { name: /^Reviewer for each run/ }))
    await userEvent.click(await screen.findByRole('radio', { name: 'Low' }))
    await waitFor(() =>
      expect(client.changeAutomation).toHaveBeenLastCalledWith({
        automationId: 'auto1',
        definition: expect.objectContaining({
          work: { kind: 'task', review: expect.objectContaining({ agentId: 'codex', effort: 'low' }), end: null },
        }),
      }),
    )
  })

  it('says it paused itself, where the runtime didn’t say why, and no runs where it has none', async () => {
    const { client } = fakeClient({
      getAutomations: vi.fn(async () =>
        automationsSnapshot({ automations: [automationSummary({ state: 'paused', pausedBy: 'itself', pauseReason: null, latest: [] })] }),
      ),
      getAutomation: vi.fn(async () => ({
        cursor: 6,
        automation: automationView({ state: 'paused', pausedBy: 'itself', pauseReason: null, runs: [] }),
      })),
    })
    withServices(<Room />, client)
    expect(await screen.findByText('Its last runs failed.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Morning review' }))
    expect(await screen.findByText('It paused itself.')).toBeTruthy()
    expect(screen.getAllByText('Its last runs failed.')).toHaveLength(1)
    expect(screen.getByText('No runs yet.')).toBeTruthy()
  })

  it('sets days and a time of the person’s own', async () => {
    const { client } = fakeClient()
    withServices(<Room opening="auto1" />, client)
    await userEvent.click(await screen.findByRole('button', { name: /Every weekday at 9:00/ }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Another time…' }))
    const days = await screen.findByRole('group', { name: 'Days' })
    for (const day of ['Monday', 'Tuesday', 'Wednesday', 'Thursday']) await userEvent.click(within(days).getByRole('button', { name: day }))
    await userEvent.clear(screen.getByLabelText('Time'))
    await userEvent.type(screen.getByLabelText('Time'), '07:30')
    await userEvent.click(screen.getByRole('button', { name: 'Done' }))
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: expect.objectContaining({ schedule: { every: 'week', days: [5], at: '07:30' } }),
    })
    expect(await screen.findByRole('button', { name: /Every Friday at 7:30/ })).toBeTruthy()
  })

  it('sets a day of every month, or the nth weekday of it, and says what a short month does', async () => {
    const { client } = fakeClient()
    withServices(<Room opening="auto1" />, client)
    await userEvent.click(await screen.findByRole('button', { name: /Every weekday at 9:00/ }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Monthly…' }))
    // The 31st: some months lack it.
    await userEvent.click(await screen.findByRole('radio', { name: 'Day of the month' }))
    await userEvent.click(screen.getByRole('combobox', { name: 'Day of the month' }))
    await userEvent.click(await screen.findByRole('option', { name: '31st' }))
    expect(screen.getByText('A month without a 31st runs on its last day.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Done' }))
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: expect.objectContaining({ schedule: { every: 'month', on: { day: 31 }, at: '09:00' } }),
    })
    expect(await screen.findByRole('button', { name: /Monthly, on the 31st at 9:00/ })).toBeTruthy()
    // The page says it once, where it is set, and not again under When.
    expect(screen.queryByText('A month without a 31st runs on its last day.')).toBeNull()

    // The last Friday at 16:00.
    await userEvent.click(screen.getByRole('button', { name: /Monthly, on the 31st at 9:00/ }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Monthly…' }))
    await userEvent.click(await screen.findByRole('radio', { name: 'Weekday' }))
    await userEvent.click(screen.getByRole('combobox', { name: 'Which weekday of the month' }))
    await userEvent.click(await screen.findByRole('option', { name: 'Last' }))
    await userEvent.click(screen.getByRole('combobox', { name: 'Weekday' }))
    await userEvent.click(await screen.findByRole('option', { name: 'Friday' }))
    await userEvent.clear(screen.getByLabelText('Time'))
    await userEvent.type(screen.getByLabelText('Time'), '16:00')
    await userEvent.click(screen.getByRole('button', { name: 'Done' }))
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: expect.objectContaining({ schedule: { every: 'month', on: { weekday: 5, nth: -1 }, at: '16:00' } }),
    })
    expect(await screen.findByRole('button', { name: /Monthly, on the last Friday at 16:00/ })).toBeTruthy()
  })

  it('keeps its next run with its schedule while the save is on its way, over a read that began before Done and answers with what it was', async () => {
    // Read once as it was; then a read already on its way when Done is pressed, answered only after.
    let answer: ((snapshot: { cursor: number; automation: ReturnType<typeof automationView> }) => void) | null = null
    let reads = 0
    const getAutomation = vi.fn(async () => {
      reads += 1
      const was = { cursor: 6, automation: automationView({ nextAt: local(30, 9) }) }
      return reads === 2 ? new Promise<typeof was>((resolve) => (answer = resolve)) : was
    })
    const { client, emit } = fakeClient({
      getAutomation,
      // Never answered: the runtime hasn't said yet.
      changeAutomation: vi.fn(() => new Promise<never>(() => {})),
    })
    withServices(<Room opening="auto1" />, client)
    expect(await screen.findByText('Runs next tomorrow at 9:00')).toBeTruthy()
    await userEvent.click(await screen.findByRole('button', { name: /Every weekday at 9:00/ }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Monthly…' }))
    await userEvent.click(await screen.findByRole('radio', { name: 'Weekday' }))
    await userEvent.click(screen.getByRole('combobox', { name: 'Which weekday of the month' }))
    await userEvent.click(await screen.findByRole('option', { name: 'Last' }))
    await userEvent.click(screen.getByRole('combobox', { name: 'Weekday' }))
    await userEvent.click(await screen.findByRole('option', { name: 'Friday' }))
    // The feed says it changed: a read goes out, as it was.
    act(() => emit(changed('automation', 'auto1', null)))
    await waitFor(() => expect(reads).toBe(2))
    await userEvent.click(screen.getByRole('button', { name: 'Done' }))
    // The last Friday of September has gone: October's, the 30th at 9:00, and not tomorrow's.
    const date = new Date(2026, 9, 30, 9).toLocaleDateString(undefined, { day: 'numeric', month: 'short' })
    expect(await screen.findByRole('button', { name: /Monthly, on the last Friday at 9:00/ })).toBeTruthy()
    expect(screen.getByText(`Runs next on ${date} at 9:00`)).toBeTruthy()
    expect(screen.queryByText('Runs next tomorrow at 9:00')).toBeNull()
    // The read lands, with the schedule and the date it was: the page keeps what was set, the label and the date together.
    await act(async () => {
      expect(answer).not.toBeNull()
      answer?.({ cursor: 6, automation: automationView({ nextAt: local(30, 9) }) })
      // The cache takes the read, and the page its render, a tick later.
      await new Promise((resolve) => setTimeout(resolve, 50))
    })
    expect(screen.getByRole('button', { name: /Monthly, on the last Friday at 9:00/ })).toBeTruthy()
    expect(screen.getByText(`Runs next on ${date} at 9:00`)).toBeTruthy()
    expect(screen.queryByText('Runs next tomorrow at 9:00')).toBeNull()
    expect(screen.queryByRole('button', { name: /Every weekday at 9:00/ })).toBeNull()
  })

  it('shows what a read says once the save is done and the read is past it, though another change, the coordinator’s, made it differ from what was sent', async () => {
    let reads = 0
    const getAutomation = vi.fn(async () => {
      reads += 1
      // The first read, then the one after the feed says it changed: the person's save (revision 2) and the coordinator's after it (3).
      return reads === 1
        ? { cursor: 6, automation: automationView({ revision: 1 }) }
        : {
            cursor: 7,
            automation: automationView({
              revision: 3,
              definition: definition({ schedule: { every: 'week', days: [2], at: '10:00' } }),
              schedule: { every: 'week', days: [2], at: '10:00' },
            }),
          }
    })
    const changeAutomation = vi.fn(async () => undefined)
    const { client, emit } = fakeClient({ getAutomation, changeAutomation })
    withServices(<Room opening="auto1" />, client)
    await userEvent.click(await screen.findByRole('button', { name: /Every weekday at 9:00/ }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Monthly…' }))
    await userEvent.click(screen.getByRole('button', { name: 'Done' }))
    await waitFor(() => expect(changeAutomation).toHaveBeenCalledTimes(1))
    act(() => emit(changed('automation', 'auto1', null)))
    // Neither is what was sent, and it is past the revision the page had: the page is what the read says.
    expect(await screen.findByRole('button', { name: /Every Tuesday at 10:00/ })).toBeTruthy()
    expect(screen.queryByRole('button', { name: /Monthly/ })).toBeNull()
  })

  it('runs as something happens: what it happens to picked first, then what; and saves that schedule, a review of each kept where it can be', async () => {
    const { client } = fakeClient()
    withServices(<Room opening="auto1" />, client)
    await pick('On a schedule', 'A pull request')
    await pick('opens', 'has failing checks')
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: definition({ schedule: { every: 'checksFailed' }, work: { kind: 'review' } }),
    })
    expect(await screen.findByRole('button', { name: 'has failing checks' })).toBeTruthy()
    // A review of the one whose checks failed: no choice of which, or of new pushes, and nothing to say of sleep.
    expect(screen.getByRole('button', { name: /Review the pull request/ })).toBeTruthy()
    expect(screen.queryByRole('combobox', { name: 'Pull requests to review' })).toBeNull()
    expect(screen.queryByRole('switch', { name: 'Review new pushes' })).toBeNull()
    expect(screen.queryByRole('combobox', { name: 'If the Mac is asleep' })).toBeNull()
  })

  it('makes a review a task on the default branch or an issue, where only a task can be, and a review again back where it can', async () => {
    const { client } = fakeClient()
    withServices(<Room opening="auto1" />, client)
    await pick('Every weekday at 9:00', 'Every Friday at 16:00')
    await pick('On a schedule', 'The default branch')
    await pick('gets new commits', 'has failing checks')
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: definition({ schedule: { every: 'branchChecksFailed' }, work: { kind: 'task', review: null, end: null } }),
    })
    const ends = await screen.findByRole('button', { name: /Nothing leaves this Mac/ })
    await userEvent.click(ends)
    expect(await screen.findByRole('menuitemradio', { name: 'Open a draft pull request' })).toBeTruthy()
    expect(screen.queryByRole('menuitemradio', { name: /Review/ })).toBeNull()
    await userEvent.keyboard('{Escape}')
    // Back to a schedule: the time it was on, and the review it was.
    await pick('The default branch', 'On a schedule')
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: definition({ schedule: { every: 'week', days: [5], at: '16:00' } }),
    })
  })

  it('asks for a label beside its event: the pick says it at once, and picking the one it was on drops the label', async () => {
    const { client } = fakeClient()
    withServices(<Room opening="auto1" />, client)
    await pick('On a schedule', 'An issue')
    const calls = vi.mocked(client.changeAutomation).mock.calls.length
    await pick('opens', 'gets a label')
    expect(await screen.findByRole('textbox', { name: 'Label' })).toBeTruthy()
    // It says what was picked, not what it was on; nothing is saved until the label is named.
    expect(screen.getByRole('button', { name: 'gets a label' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'opens' })).toBeNull()
    expect(client.changeAutomation).toHaveBeenCalledTimes(calls)
    await pick('gets a label', 'opens')
    expect(screen.queryByRole('textbox', { name: 'Label' })).toBeNull()
    expect(screen.getByRole('button', { name: 'opens' })).toBeTruthy()
    expect(client.changeAutomation).toHaveBeenCalledTimes(calls)
    await pick('opens', 'gets a label')
    await userEvent.type(await screen.findByRole('textbox', { name: 'Label' }), 'needs triage{Enter}')
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: definition({
        schedule: { every: 'issueLabeled', label: 'needs triage' },
        work: { kind: 'task', review: null, end: null },
      }),
    })
    // Compared another way, in place.
    await userEvent.click(screen.getByRole('combobox', { name: 'How Label is compared' }))
    await userEvent.click(await screen.findByRole('option', { name: 'contains' }))
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: expect.objectContaining({ schedule: { every: 'issueLabeled', label: 'needs triage', match: 'contains' } }),
    })
    // Another event: the label goes with the one that asked for it.
    await pick('gets a label', 'is assigned to me')
    await waitFor(() => expect(screen.queryByRole('textbox', { name: 'Label' })).toBeNull())
  })

  it('narrows an event by text or a regex, and won’t run it on one that doesn’t read', async () => {
    const { client } = fakeClient()
    withServices(<Room opening="auto1" />, client)
    await screen.findByRole('button', { name: 'On a schedule' })
    expect(screen.queryByRole('button', { name: 'Add a filter' })).toBeNull()
    await pick('On a schedule', 'A pull request')
    await userEvent.click(await screen.findByRole('button', { name: 'Add a filter' }))
    await userEvent.type(await screen.findByRole('textbox', { name: 'Title' }), 'fix({Enter}')
    const only = (match: string, value: string) => ({
      automationId: 'auto1',
      definition: expect.objectContaining({ schedule: { every: 'pullRequestOpened', only: [{ field: 'title', match, value }] } }),
    })
    expect(client.changeAutomation).toHaveBeenLastCalledWith(only('contains', 'fix('))
    await userEvent.click(screen.getByRole('combobox', { name: 'How Title is compared' }))
    await userEvent.click(await screen.findByRole('option', { name: 'matches regex' }))
    expect(await screen.findByText('This isn’t a valid regex')).toBeTruthy()
    // Not saved, and not run as it was kept while it shows another.
    expect(client.changeAutomation).toHaveBeenLastCalledWith(only('contains', 'fix('))
    await userEvent.click(screen.getByRole('button', { name: 'Run now' }))
    expect(client.runAutomationNow).not.toHaveBeenCalled()
    await userEvent.type(screen.getByRole('textbox', { name: 'Title' }), '|perf){Enter}')
    expect(client.changeAutomation).toHaveBeenLastCalledWith(only('matches', 'fix(|perf)'))
    await userEvent.click(screen.getByRole('button', { name: 'Remove the Title filter' }))
    expect(client.changeAutomation).toHaveBeenLastCalledWith({
      automationId: 'auto1',
      definition: expect.objectContaining({ schedule: { every: 'pullRequestOpened' } }),
    })
    await userEvent.click(screen.getByRole('button', { name: 'Run now' }))
    expect(client.runAutomationNow).toHaveBeenCalled()
  })

  it('makes a new one only once its label is named', async () => {
    const { client } = fakeClient()
    withServices(<Room opening="new" />, client)
    await userEvent.type(await screen.findByRole('textbox', { name: 'Name' }), 'Bugs')
    await userEvent.type(screen.getByRole('textbox', { name: 'What each run is asked' }), 'Look into it.')
    await pick('On a schedule', 'An issue')
    await pick('opens', 'gets a label')
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))
    expect(client.makeAutomation).not.toHaveBeenCalled()
    expect(screen.getByText('Name a label first')).toBeTruthy()
    // Typed and saved in one press: the field left keeps it first.
    await userEvent.type(screen.getByRole('textbox', { name: 'Label' }), 'bug')
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))
    expect(client.makeAutomation).toHaveBeenCalledWith(
      expect.objectContaining({ definition: expect.objectContaining({ schedule: { every: 'issueLabeled', label: 'bug' } }) }),
    )
  })

  it('says what it can’t do, keeping what the runtime kept', async () => {
    const getAutomation = vi.fn(async () => ({ cursor: 6, automation: automationView() }))
    const { client } = fakeClient({
      getAutomation,
      pauseAutomation: vi.fn(async () => {
        throw new ApiError({ reason: 'Busy', message: 'Althar couldn’t pause it.' })
      }),
    })
    withServices(<Room opening="auto1" />, client)
    await userEvent.click(await screen.findByRole('switch', { name: 'On' }))
    expect((await screen.findByRole('alert')).textContent).toBe('Althar couldn’t pause it.')
    await waitFor(() => expect(getAutomation.mock.calls.length).toBeGreaterThan(1))
    await waitFor(() => expect(screen.getByRole('switch', { name: 'On' }).getAttribute('aria-checked')).toBe('true'))
  })

  it('says a press refused whatever was changed since, its buttons waiting until it is answered', async () => {
    let refuse: (why: unknown) => void = () => undefined
    const { client } = fakeClient({
      getAutomation: vi.fn(async () => ({ cursor: 6, automation: automationView({ runs: [] }) })),
      runAutomationNow: vi.fn(() => new Promise<void>((_, reject) => (refuse = reject))),
    })
    withServices(<Room opening="auto1" />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Run now' }))
    await userEvent.click(screen.getByRole('button', { name: 'Edit' }))
    await userEvent.type(screen.getByRole('textbox', { name: 'What each run is asked' }), ' Say what is missing.')
    await userEvent.click(screen.getByRole('button', { name: 'Done' }))
    await waitFor(() => expect(client.changeAutomation).toHaveBeenCalledTimes(1))
    await act(async () => refuse(new ApiError({ reason: 'Busy', message: 'Althar couldn’t run it.' })))
    expect((await screen.findByRole('alert')).textContent).toBe('Althar couldn’t run it.')
  })

  it('has a prompt that didn’t go through there again to edit', async () => {
    const { client } = fakeClient({
      getAutomation: vi.fn(async () => ({ cursor: 6, automation: automationView() })),
      changeAutomation: vi.fn(async () => {
        throw new ApiError({ reason: 'Busy', message: 'Althar couldn’t change it.' })
      }),
    })
    withServices(<Room opening="auto1" />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Edit' }))
    const field = screen.getByRole('textbox', { name: 'What each run is asked' })
    await userEvent.clear(field)
    await userEvent.type(field, 'Look at every one.')
    await userEvent.click(screen.getByRole('button', { name: 'Done' }))
    await screen.findByRole('alert')
    await userEvent.click(screen.getByRole('button', { name: 'Edit' }))
    expect(screen.getByRole('textbox', { name: 'What each run is asked' })).toHaveProperty('value', 'Look at every one.')
  })

  it('paused itself: says why, and runs it now or turns it back on from there', async () => {
    const { client } = fakeClient({
      getAutomation: vi.fn(async () => ({
        cursor: 6,
        automation: automationView({ state: 'paused', pausedBy: 'itself', pauseReason: 'Failed three times in a row.', nextAt: null }),
      })),
    })
    withServices(<Room opening="auto1" />, client)
    expect(await screen.findByText('It paused itself.')).toBeTruthy()
    expect(screen.getByText('Failed three times in a row.')).toBeTruthy()
    expect(screen.getAllByText('Paused itself').length).toBeGreaterThan(0)
    await userEvent.click(screen.getByRole('button', { name: 'Run it now' }))
    expect(client.runAutomationNow).toHaveBeenCalledWith({ automationId: 'auto1' })
    await userEvent.click(screen.getByRole('button', { name: 'Turn it back on' }))
    expect(client.turnOnAutomation).toHaveBeenCalledWith({ automationId: 'auto1' })
  })

  it('not turned on yet: tries it once now, or turns it on', async () => {
    const { client } = fakeClient({
      getAutomation: vi.fn(async () => ({ cursor: 6, automation: automationView({ state: 'proposed', nextAt: null, runs: [] }) })),
    })
    withServices(<Room opening="auto1" />, client)
    expect(await screen.findByText('Off until you turn it on')).toBeTruthy()
    expect(screen.getByText('No runs yet.')).toBeTruthy()
    // It runs next as its schedule says, though the runtime hasn't said.
    expect(screen.getByText('next tomorrow')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Try it once now' }))
    expect(client.runAutomationNow).toHaveBeenCalledWith({ automationId: 'auto1' })
    await userEvent.click(screen.getByRole('button', { name: 'Turn on' }))
    expect(client.turnOnAutomation).toHaveBeenCalledWith({ automationId: 'auto1' })
  })

  it('turned on from a filter still being typed, keeps the filter first, then turns on what it made', async () => {
    let kept: () => void = () => undefined
    const { client } = fakeClient({
      getAutomation: vi.fn(async () => ({
        cursor: 6,
        automation: automationView({
          state: 'proposed',
          nextAt: null,
          runs: [],
          revision: 1,
          definition: definition({ schedule: { every: 'pullRequestOpened' } }),
        }),
      })),
      changeAutomation: vi.fn(() => new Promise<void>((resolve) => (kept = resolve))),
    })
    withServices(<Room opening="auto1" />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Add a filter' }))
    await userEvent.type(await screen.findByRole('textbox', { name: 'Title' }), 'fix')
    await userEvent.click(screen.getByRole('button', { name: 'Turn on' }))
    expect(client.changeAutomation).toHaveBeenCalledTimes(1)
    expect(client.turnOnAutomation).not.toHaveBeenCalled()
    await act(async () => kept())
    // By the definition its own change made, not the one it was.
    await waitFor(() => expect(client.turnOnAutomation).toHaveBeenCalledWith({ automationId: 'auto1', revision: 2 }))
  })

  it('isn’t turned on where the change made in the same press couldn’t be kept, and says why', async () => {
    const { client } = fakeClient({
      getAutomation: vi.fn(async () => ({
        cursor: 6,
        automation: automationView({
          state: 'proposed',
          nextAt: null,
          revision: 1,
          definition: definition({ schedule: { every: 'pullRequestOpened' } }),
        }),
      })),
      changeAutomation: vi.fn(async () => {
        throw new ApiError({ reason: 'Busy', message: 'Althar couldn’t change it.' })
      }),
    })
    withServices(<Room opening="auto1" />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Add a filter' }))
    await userEvent.type(await screen.findByRole('textbox', { name: 'Title' }), 'fix')
    await userEvent.click(screen.getByRole('button', { name: 'Turn on' }))
    expect((await screen.findByRole('alert')).textContent).toBe('Althar couldn’t change it.')
    expect(client.turnOnAutomation).not.toHaveBeenCalled()
  })

  it('is deleted, asked first, and goes back to the tab at once, gone from it though a read from before lands', async () => {
    let answer: () => void = () => undefined
    const getAutomations = vi.fn(async () => automationsSnapshot())
    const { client } = fakeClient({ getAutomations, deleteAutomation: vi.fn(() => new Promise<void>((resolve) => (answer = resolve))) })
    withServices(<Room opening="auto1" />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'More' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Delete…' }))
    const dialog = await screen.findByRole('dialog', { name: 'Delete Morning review?' })
    await userEvent.click(within(dialog).getByRole('button', { name: 'Delete' }))
    expect(client.deleteAutomation).toHaveBeenCalledWith({ automationId: 'auto1' })
    // Back on the tab, with the runtime still to answer: it isn't there, though the tab reads it as it was.
    expect(opened()).toBe('the tab')
    await waitFor(() => expect(getAutomations).toHaveBeenCalled())
    expect(screen.queryByText('Morning review')).toBeNull()
    // Gone, and read so.
    getAutomations.mockResolvedValue(automationsSnapshot({ automations: [] }))
    await act(async () => answer())
    await waitFor(() => expect(getAutomations).toHaveBeenCalledTimes(2))
    expect(screen.queryByText('Morning review')).toBeNull()
  })

  it('comes back on the tab where it couldn’t be deleted, saying why', async () => {
    const { client } = fakeClient({
      getAutomations: vi.fn(async () => automationsSnapshot()),
      deleteAutomation: vi.fn(async () => {
        throw new ApiError({ reason: 'Busy', message: 'It is running now.' })
      }),
    })
    withServices(<Room opening="auto1" />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'More' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Delete…' }))
    const dialog = await screen.findByRole('dialog', { name: 'Delete Morning review?' })
    await userEvent.click(within(dialog).getByRole('button', { name: 'Delete' }))
    expect(opened()).toBe('the tab')
    expect(await screen.findByText('It is running now.')).toBeTruthy()
    expect(await screen.findByText('Morning review')).toBeTruthy()
  })

  it('goes back to the tab once the coordinator deletes it', async () => {
    const getAutomation = vi.fn(async () => ({ cursor: 6, automation: automationView() }))
    const { client, emit } = fakeClient({ getAutomation })
    withServices(<Room opening="auto1" />, client)
    await screen.findByRole('heading', { name: 'Morning review' })
    getAutomation.mockResolvedValue({ cursor: 7, automation: automationView({ state: 'deleted' }) })
    act(() => emit(changed('automation', 'auto1', null)))
    await waitFor(() => expect(opened()).toBe('the tab'))
  })

  it('says so where it can’t be read', async () => {
    const { client } = fakeClient({
      getAutomation: vi.fn(async () => {
        throw new ApiError({ reason: 'Gone', message: 'That automation isn’t there any more.' })
      }),
    })
    withServices(<Room opening="auto1" />, client)
    expect((await screen.findByRole('alert')).textContent).toBe('That automation isn’t there any more.')
  })
})

describe('a new automation', () => {
  it('opens blank, its prompt ready to type, and says under each field what it needs before it is made', async () => {
    const { client } = fakeClient()
    withServices(<Room opening="new" />, client)
    const prompt = await screen.findByRole('textbox', { name: 'What each run is asked' })
    await waitFor(() => expect(document.activeElement).toBe(prompt))
    expect(screen.queryByText('Holds from its next run.')).toBeNull()
    expect(screen.getByRole('button', { name: /Every weekday at 9:00/ })).toBeTruthy()
    expect(screen.getByRole('button', { name: /Nothing leaves this Mac/ })).toBeTruthy()
    expect(screen.getByText('None')).toBeTruthy()
    // No runs, nothing to rename or delete, and nothing to try until it is saved.
    expect(screen.queryByRole('heading', { name: 'Runs' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'More' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Try it once now' })).toBeNull()
    // Each field says what it lacks under itself, and the first of them takes focus.
    const name = screen.getByRole('textbox', { name: 'Name' })
    await userEvent.click(screen.getByRole('button', { name: 'Turn on' }))
    // The problem under each field, as a whole: its words sit beside its mark.
    const nameError = (await screen.findByText('Give it a name first')).closest('[role="alert"]') as HTMLElement
    const promptError = screen.getByText('Say what each run should do first.').closest('[role="alert"]') as HTMLElement
    expect(name.getAttribute('aria-invalid')).toBe('true')
    expect(name.getAttribute('aria-describedby')).toBe(nameError.id)
    expect(prompt.getAttribute('aria-invalid')).toBe('true')
    expect(prompt.getAttribute('aria-describedby')).toBe(promptError.id)
    await waitFor(() => expect(document.activeElement).toBe(name))
    await userEvent.type(name, ' Weekly polish ')
    await waitFor(() => expect(screen.queryByText('Give it a name first')).toBeNull())
    // Named, its prompt is the first that lacks something: Save says so too, under it, and focus goes there.
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))
    await waitFor(() => expect(document.activeElement).toBe(prompt))
    expect(screen.getByText('Say what each run should do first.')).toBeTruthy()
    // Nothing is said at the top of the page: the alerts are the field's own.
    expect(screen.getAllByRole('alert').map((alert) => alert.textContent)).toEqual(['Say what each run should do first.'])
    await userEvent.type(prompt, 'Tidy the changelog.')
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull())
    expect(prompt.getAttribute('aria-invalid')).toBeNull()
    expect(client.makeAutomation).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('switch', { name: 'Allow everything' }))
    await userEvent.click(screen.getByRole('button', { name: 'Turn on' }))
    expect(client.makeAutomation).toHaveBeenCalledWith({
      projectId: 'p1',
      definition: {
        name: 'Weekly polish',
        prompt: 'Tidy the changelog.',
        schedule: { every: 'week', days: [1, 2, 3, 4, 5], at: '09:00' },
        zone: Intl.DateTimeFormat().resolvedOptions().timeZone,
        lead,
        work: { kind: 'task', review: null, end: null },
        allowEverything: false,
        minutes: 45,
        late: 'once',
      },
      on: true,
    })
    // Made, its own page is open.
    await waitFor(() => expect(opened()).toBe('auto2'))
  })

  it('saves it, off, then tries it once from its page', async () => {
    const { client } = fakeClient({
      getAutomation: vi.fn(async () => ({
        cursor: 6,
        automation: automationView({ id: 'auto2', name: 'Flaky sweep', state: 'proposed', nextAt: null, runs: [] }),
      })),
    })
    withServices(<Room opening="new" />, client)
    await userEvent.type(await screen.findByRole('textbox', { name: 'What each run is asked' }), 'Sweep the flaky tests.')
    await userEvent.type(screen.getByRole('textbox', { name: 'Name' }), 'Flaky sweep')
    expect(screen.queryByRole('button', { name: 'Try it once now' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))
    expect(client.makeAutomation).toHaveBeenCalledWith(expect.objectContaining({ on: false }))
    // Saved, it doesn't run: its page opens, off, and can be tried once now.
    await waitFor(() => expect(opened()).toBe('auto2'))
    expect(client.runAutomationNow).not.toHaveBeenCalled()
    expect(await screen.findByText('Off until you turn it on')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Try it once now' }))
    expect(client.runAutomationNow).toHaveBeenCalledWith({ automationId: 'auto2' })
    expect(screen.queryByRole('button', { name: 'Save' })).toBeNull()
    expect(screen.getByRole('button', { name: 'Turn on' })).toBeTruthy()
  })

  it('says why it couldn’t be made, and stays to try again', async () => {
    const { client } = fakeClient({
      makeAutomation: vi.fn(async () => {
        throw new ApiError({ reason: 'Invalid', message: 'An automation runs an hour apart at most.' })
      }),
    })
    withServices(<Room opening="new" />, client)
    await userEvent.type(await screen.findByRole('textbox', { name: 'What each run is asked' }), 'Bump.')
    await userEvent.type(screen.getByRole('textbox', { name: 'Name' }), 'Bump')
    await userEvent.click(screen.getByRole('button', { name: 'Turn on' }))
    expect((await screen.findByRole('alert')).textContent).toBe('An automation runs an hour apart at most.')
    expect(opened()).toBe('new')
    await userEvent.click(screen.getByRole('button', { name: 'Automations' }))
    expect(opened()).toBe('the tab')
  })
})
