import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { API_VERSION, ApiError, type ProjectRulesView } from '@althar/contracts'

import { RulesSection, TaskRules } from '../../../../src/renderer/features/rules/RulesSection'
import { useRules, withChange } from '../../../../src/renderer/features/rules/useRules'
import { agents, changed, fakeClient, projectRules, usual } from '../../../fixtures'
import { withServices } from '../../../render'

/** The rules, as their section of the project's settings has them: named by the page around them, so with no title of their own. */
function Rules() {
  return <RulesSection model={useRules('p1')} />
}

/** The rules and the Tasks' sentences over one model, as the project's settings keep them while the person goes from one to the other. */
function Both() {
  const model = useRules('p1')
  return (
    <>
      <RulesSection model={model} />
      <TaskRules model={model} headingLevel={3} />
    </>
  )
}

/** What a task does when it is finished and when an account runs out: the Finished and Limits sentences, which a project's Tasks say. */
function Tasks() {
  return <TaskRules model={useRules('p1')} headingLevel={3} />
}

const rulesOf = (rules: Partial<ProjectRulesView>) => vi.fn(async () => ({ ...projectRules, ...rules }))

/** A rule's control, by what it is about: what it says is where the rule puts it. */
const rule = (name: string) => screen.getByRole('combobox', { name })

/** Picks where a rule puts what it is about. */
const pick = async (name: string, option: string) => {
  await userEvent.click(await screen.findByRole('combobox', { name }))
  await userEvent.click(await screen.findByRole('option', { name: option }))
}

/** One of a Tasks sentence, by its word in the margin. */
const sentence = (label: string) => screen.getByRole('listitem', { name: label })

/** What a Tasks sentence says, without its word in the margin. */
const says = (label: string) => sentence(label).querySelector('p')?.textContent

/** Opens a Tasks sentence's built-in word's menu and picks what it should be. */
const choose = async (word: HTMLElement, option: string) => {
  await userEvent.click(word)
  await userEvent.click(await screen.findByRole('menuitemradio', { name: option }))
}

/** The commands with a rule of their own, as the list shows them, in order. */
const commandsShown = () =>
  within(screen.getByRole('list', { name: 'Commands' }))
    .queryAllByRole('listitem')
    .map((item) => item.querySelector('code')?.textContent)

/** Opens the composer, types a command and picks what happens when an agent runs it. */
const compose = async (command: string, outcome?: 'Ask me' | 'Go ahead' | 'Never') => {
  await userEvent.click(await screen.findByRole('button', { name: 'Add a command' }))
  await screen.findByRole('heading', { name: 'New command' })
  await userEvent.paste(command)
  if (outcome !== undefined) await userEvent.click(screen.getByRole('radio', { name: new RegExp(`^${outcome}`) }))
}

describe('a project’s rules', () => {
  it('reads as rows, each kind of request where it sits, and the commands with a rule of their own in the order they are checked', async () => {
    const { client } = fakeClient({
      getProjectRules: rulesOf({
        // On two lists, as an older screen could leave it: Never comes first, so it reads there alone.
        never: ['force-push'],
        alwaysAsk: ['force-push', 'deploy'],
        alwaysAllow: ['outside'],
        commands: [
          { pattern: 'bun test', decision: 'allow' },
          { pattern: 'psql', decision: 'ask' },
          { pattern: 'pnpm replay --env staging refunds', decision: 'allow', match: 'exact' },
          { pattern: 'npm publish', decision: 'never' },
        ],
      }),
    })
    withServices(<Rules />, client)
    await screen.findByRole('heading', { name: 'An agent wants to', level: 3 })
    expect(screen.queryByRole('heading', { name: 'Rules' })).toBeNull()
    expect(screen.getAllByRole('heading', { level: 3 }).map((heading) => heading.textContent)).toEqual([
      'Agents may',
      'An agent wants to',
      'Commands',
      'Outside the sandbox',
      'Last 14 days',
    ])
    expect(rule('Force push').textContent).toBe('Never')
    expect(rule('Deploy or publish').textContent).toBe('Ask me')
    expect(rule('Write outside the task’s folder').textContent).toBe('Go ahead')
    // On no list, it goes ahead as anything else does.
    expect(rule('Post for you').textContent).toBe('Go ahead')
    expect(rule('Anything else').textContent).toBe('Go ahead')
    expect(commandsShown()).toEqual(['npm publish', 'psql', 'bun test', 'pnpm replay --env staging refunds'])
    expect(rule('pnpm replay --env staging refunds').textContent).toBe('Go ahead')
    expect(within(screen.getByRole('list', { name: 'Commands' })).getByText('The whole line')).toBeTruthy()
    // How a task ends and what a usage limit does are the project's Tasks, not its rules.
    expect(screen.queryByRole('listitem', { name: 'Finished' })).toBeNull()
  })

  it('says in the Tasks how a finished task ends, and what a usage limit does, as sentences', async () => {
    withServices(<Tasks />, fakeClient().client)
    await screen.findByRole('heading', { name: 'Finished', level: 3 })
    expect(screen.getAllByRole('heading', { level: 3 }).map((heading) => heading.textContent)).toEqual(['Finished', 'Limits'])
    expect(says('Finished')).toBe(
      'A finished task opens a draft pull request, on a branch named althar/KES-128-fix-login and titled Fix login, described in Althar’s own words.',
    )
  })

  it('moves a kind where it is picked, writing it on one list and off the others, against the revision it read', async () => {
    const { client } = fakeClient({ getProjectRules: rulesOf({ never: ['deploy'], alwaysAllow: ['deploy'] }) })
    withServices(<Rules />, client)
    await pick('Force push', 'Never')
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenLastCalledWith({
        projectId: 'p1',
        never: ['force-push', 'deploy'],
        alwaysAsk: ['default-branch', 'many-branches', 'delete-branch', 'outside'],
        alwaysAllow: [],
        expectedRevision: 1,
      }),
    )
    expect(rule('Force push').textContent).toBe('Never')
    await pick('Write outside the task’s folder', 'Go ahead')
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenLastCalledWith(
        expect.objectContaining({ alwaysAsk: ['default-branch', 'many-branches', 'delete-branch'], alwaysAllow: ['outside'] }),
      ),
    )
  })

  it('puts a kind back with anything else, where anything else doesn’t go ahead', async () => {
    const { client } = fakeClient({ getProjectRules: rulesOf({ permissions: 'ask' }) })
    withServices(<Rules />, client)
    // Left with anything else, it asks as anything else does.
    expect((await screen.findByRole('combobox', { name: 'Post for you' })).textContent).toBe('As anything else')
    await pick('Deploy or publish', 'As anything else')
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenLastCalledWith({
        projectId: 'p1',
        never: [],
        alwaysAsk: ['default-branch', 'force-push', 'many-branches', 'delete-branch', 'outside'],
        alwaysAllow: [],
        expectedRevision: 1,
      }),
    )
  })

  it('changes what happens to anything else, and lets leads reach the web or not', async () => {
    const { client } = fakeClient()
    withServices(<Rules />, client)
    await pick('Anything else', 'Coordinator decides')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', permissions: 'coordinator' }))
    expect(rule('Anything else').textContent).toBe('Coordinator decides')
    // Sites go in without asking only while anything else does.
    expect(screen.getByText('2 sites, asking while anything else does')).toBeTruthy()
    await userEvent.click(screen.getByRole('switch', { name: 'Reach the web' }))
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', leadsReachWeb: false }))
  })

  it('gives the rows way to what still asks once everything is allowed, and back', async () => {
    const { client } = fakeClient()
    withServices(<Rules />, client)
    await userEvent.click(await screen.findByRole('switch', { name: 'Do anything without asking' }))
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', allowEverything: true }))
    expect(await screen.findByRole('heading', { name: 'What still asks' })).toBeTruthy()
    expect(screen.getByText('Only what can’t be undone asks')).toBeTruthy()
    expect(screen.queryByRole('combobox', { name: 'Anything else' })).toBeNull()
    await userEvent.click(screen.getByRole('switch', { name: 'Do anything without asking' }))
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', allowEverything: false }))
    expect(await screen.findByRole('heading', { name: 'An agent wants to' })).toBeTruthy()
  })

  it('says what still asks with everything allowed: each kind that can’t be undone asks or is never allowed, and the person’s own commands', async () => {
    const { client } = fakeClient({
      getProjectRules: rulesOf({
        allowEverything: true,
        alwaysAsk: ['default-branch', 'force-push', 'many-branches', 'delete-branch', 'deploy', 'outside', 'speak'],
        commands: [{ pattern: 'fly deploy', decision: 'ask' }],
      }),
    })
    withServices(<Rules />, client)
    expect(await screen.findByRole('heading', { name: 'What still asks' })).toBeTruthy()
    expect(rule('Rewrite or remove git history').textContent).toBe('Ask me')
    expect(rule('Post for you').textContent).toBe('Ask me')
    expect(commandsShown()).toEqual(['fly deploy'])
    await pick('Deploy or publish', 'Never')
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenLastCalledWith(
        expect.objectContaining({
          never: ['deploy'],
          alwaysAsk: ['default-branch', 'force-push', 'many-branches', 'delete-branch', 'outside', 'speak'],
        }),
      ),
    )
  })

  it('says how asks and refusals went in the last 14 days, as figures', async () => {
    const { client } = fakeClient({ getProjectRules: rulesOf({}) })
    withServices(<Rules />, client)
    await screen.findByRole('heading', { name: 'Last 14 days', level: 3 })
    expect(screen.getByText('asked you, 13 allowed').textContent).toBe('13 asked you, 13 allowed')
    expect(screen.getByText('refused, 4 done another way').textContent).toBe('5 refused, 4 done another way')
    expect(screen.getByText('Most refused: commands althar couldn’t read, 5 times.')).toBeTruthy()
    // Each kind, under the heading.
    expect(screen.getByText(/Commands Althar couldn’t read: refused 5 times, and agents found another way 4 times\./)).toBeTruthy()
  })

  it('says nothing asked or was refused where nothing did, and that no command has a rule of its own', async () => {
    const { client } = fakeClient({ getProjectRules: rulesOf({ tally: [] }) })
    withServices(<Rules />, client)
    expect(await screen.findAllByText('Nothing asked you or was refused.')).not.toHaveLength(0)
    expect(screen.getByText('No command has a rule of its own.')).toBeTruthy()
  })

  it('opens a sandbox list by its count, says where a site goes, adds it to its group, and refuses what isn’t one', async () => {
    let kept: ProjectRulesView = { ...projectRules, revision: 4 }
    const { client } = fakeClient({ getProjectRules: vi.fn(async () => kept) })
    vi.mocked(client.setProjectRules).mockImplementation(async ({ projectId, expectedRevision, ...change }) => {
      expect(expectedRevision).toBe(kept.revision)
      kept = { ...withChange(kept, change), projectId, revision: kept.revision + 1 }
      return kept
    })
    withServices(<Rules />, client)
    expect(await screen.findByText('2 sites')).toBeTruthy()
    expect(screen.getByText('4 commands')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Show sites without asking' }))
    expect(await screen.findByRole('heading', { name: 'Sites without asking' })).toBeTruthy()
    expect(screen.queryByRole('heading', { name: 'Commands' })).toBeNull()
    const field = screen.getByRole('textbox', { name: 'Add a site, such as registry.npmjs.org' })
    // What isn't a site is said once Enter is pressed.
    await userEvent.type(field, 'not a host')
    expect(field.getAttribute('aria-invalid')).toBeNull()
    await userEvent.keyboard('{Enter}')
    expect(field.getAttribute('aria-invalid')).toBe('true')
    expect(screen.getByText('Not a site: a name such as registry.npmjs.org')).toBeTruthy()
    await userEvent.clear(field)
    await userEvent.type(field, '*.example.com{Enter}')
    expect(screen.getByText('One site at a time, such as pkgs.example.com')).toBeTruthy()
    expect(client.setProjectRules).not.toHaveBeenCalled()
    // Where a site goes is said before it goes.
    await userEvent.clear(field)
    await userEvent.type(field, 'HTTPS://PyPI.org/simple')
    expect(field.getAttribute('aria-invalid')).toBeNull()
    expect(screen.getByText('Python')).toBeTruthy()
    expect(screen.getByText(/^Goes in/)).toBeTruthy()
    await userEvent.keyboard('{Enter}')
    expect(within(screen.getByRole('region', { name: 'Python' })).getByText('pypi.org')).toBeTruthy()
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenLastCalledWith({
        projectId: 'p1',
        sandbox: { hosts: { added: ['pypi.org'], removed: [] } },
        expectedRevision: 4,
      }),
    )
    expect((field as HTMLInputElement).value).toBe('')
    // One there already is said as there, and isn't added again.
    await userEvent.type(field, 'github.com')
    expect(screen.getByText(/^Already in/).textContent).toBe('Already in GitHub')
    await userEvent.keyboard('{Enter}')
    expect(client.setProjectRules).toHaveBeenCalledTimes(1)
    // Back on the page, the count has it, and the focus is where the list was opened.
    await userEvent.click(screen.getByRole('button', { name: 'Rules' }))
    expect(await screen.findByText('3 sites')).toBeTruthy()
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Show sites without asking' })))
  })

  it('has a site that wasn’t kept to add again, after what has been typed since, though the list was closed', async () => {
    const refuse: Array<() => void> = []
    const setProjectRules = vi.fn(
      () =>
        new Promise<never>((_, reject) => {
          refuse.push(() => reject(new ApiError({ reason: 'SqlError', message: 'The disk is full.' })))
        }),
    )
    const { client } = fakeClient({ setProjectRules })
    withServices(<Rules />, client)
    const field = () => screen.getByRole('textbox', { name: 'Add a site, such as registry.npmjs.org' })
    const refused = async (nth: number) => {
      await waitFor(() => expect(refuse).toHaveLength(nth))
      await act(async () => refuse[nth - 1]?.())
      expect(await screen.findByText('The disk is full.')).toBeTruthy()
    }
    await userEvent.click(await screen.findByRole('button', { name: 'Show sites without asking' }))
    await userEvent.type(field(), 'pypi.org{Enter}')
    expect(field()).toHaveProperty('value', '')
    // Refused with the list closed: opened again, it is there.
    await userEvent.click(screen.getByRole('button', { name: 'Rules' }))
    await refused(1)
    await userEvent.click(screen.getByRole('button', { name: 'Show sites without asking' }))
    expect(field()).toHaveProperty('value', 'pypi.org')
    expect(screen.queryByRole('button', { name: 'Take out pypi.org' })).toBeNull()
    // Refused with something else typed since: it waits for that to go.
    await userEvent.type(field(), '{Enter}')
    await userEvent.type(field(), 'crates.io')
    await refused(2)
    expect(field()).toHaveProperty('value', 'crates.io')
    await userEvent.keyboard('{Enter}')
    expect(field()).toHaveProperty('value', 'pypi.org')
    await userEvent.type(field(), '{Escape}')
    expect(field()).toHaveProperty('value', '')
  })

  it('takes a command out of full access, and refuses a line that starts with bun, which stays in the sandbox', async () => {
    let kept: ProjectRulesView = { ...projectRules, revision: 4 }
    const { client } = fakeClient({ getProjectRules: vi.fn(async () => kept) })
    vi.mocked(client.setProjectRules).mockImplementation(async ({ projectId, expectedRevision, ...change }) => {
      expect(expectedRevision).toBe(kept.revision)
      kept = { ...withChange(kept, change), projectId, revision: kept.revision + 1 }
      return kept
    })
    withServices(<Rules />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Show full access' }))
    expect(await screen.findByRole('heading', { name: 'Full access' })).toBeTruthy()
    // Each by what it runs: a test, a server, this Mac.
    expect(within(screen.getByRole('region', { name: 'Tests' })).getByText('playwright')).toBeTruthy()
    expect(within(screen.getByRole('region', { name: 'This Mac' })).getAllByRole('listitem')).toHaveLength(2)
    await userEvent.click(screen.getByRole('button', { name: 'Take out env -i' }))
    expect(screen.queryByRole('button', { name: 'Take out env -i' })).toBeNull()
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenLastCalledWith({
        projectId: 'p1',
        sandbox: { commands: { added: [], removed: ['env -i'] } },
        expectedRevision: 4,
      }),
    )
    const field = screen.getByRole('textbox', { name: 'Add a command, as it starts' })
    await userEvent.type(field, 'bun run test:e2e{Enter}')
    expect(field.getAttribute('aria-invalid')).toBe('true')
    expect(screen.getByText('A line that starts with bun always runs in the sandbox; bunx ones can go')).toBeTruthy()
    expect(client.setProjectRules).toHaveBeenCalledTimes(1)
    // What it runs goes in its group: a bunx line can go.
    await userEvent.clear(field)
    await userEvent.type(field, 'bunx   vitest run{Enter}')
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenLastCalledWith({
        projectId: 'p1',
        sandbox: { commands: { added: ['bunx vitest run'], removed: ['env -i'] } },
        expectedRevision: 5,
      }),
    )
    expect(within(screen.getByRole('region', { name: 'Tests' })).getByText('vitest')).toBeTruthy()
  })

  it('adds a command through the composer, by how it starts, where it lands in the list', async () => {
    const { client } = fakeClient()
    withServices(<Rules />, client)
    await compose('gh  pr merge')
    expect(document.activeElement).toBe(screen.getByRole('textbox', { name: 'The command' }))
    // Asks, until another is picked.
    expect(screen.getByText(/^Asks you before/).textContent).toBe('Asks you before gh pr merge and anything after it')
    await userEvent.click(screen.getByRole('radio', { name: /^Never/ }))
    expect(screen.getByText(/^Refuses/).textContent).toBe('Refuses gh pr merge and anything after it, every time')
    await userEvent.keyboard('{Enter}')
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenLastCalledWith({
        projectId: 'p1',
        commands: [{ pattern: 'gh pr merge', decision: 'never' }],
        expectedRevision: 1,
      }),
    )
    expect(screen.queryByRole('heading', { name: 'New command' })).toBeNull()
    expect(commandsShown()).toEqual(['gh pr merge'])
    expect(rule('gh pr merge').textContent).toBe('Never')
  })

  it('adds a whole line exactly, as it is typed', async () => {
    const { client } = fakeClient()
    withServices(<Rules />, client)
    await compose('git  status --short', 'Go ahead')
    await userEvent.click(screen.getByRole('radio', { name: 'The whole line' }))
    expect(screen.getByText(/^Runs exactly/).textContent).toBe('Runs exactly git  status --short without asking')
    await userEvent.click(screen.getByRole('button', { name: /Add the command/ }))
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenLastCalledWith({
        projectId: 'p1',
        commands: [{ pattern: 'git  status --short', decision: 'allow', match: 'exact' }],
        expectedRevision: 1,
      }),
    )
    expect(within(screen.getByRole('list', { name: 'Commands' })).getByText('The whole line')).toBeTruthy()
  })

  it('never lets a command go ahead that comes first elsewhere, says why, and moves the same words from where they were', async () => {
    const { client } = fakeClient({
      getProjectRules: rulesOf({
        commands: [
          { pattern: 'bun test', decision: 'never' },
          { pattern: 'npm test', decision: 'ask' },
          { pattern: 'cargo build', decision: 'allow' },
        ],
      }),
    })
    withServices(<Rules />, client)
    await compose('bun test', 'Go ahead')
    const field = screen.getByRole('textbox', { name: 'The command' })
    const add = screen.getByRole('button', { name: /Add the command/ })
    expect(screen.getByRole('alert').textContent).toBe('“bun test” is already under Never. Take it out there first.')
    expect(field.getAttribute('aria-invalid')).toBe('true')
    expect(add).toHaveProperty('disabled', true)
    await userEvent.clear(field)
    await userEvent.paste('npm  test')
    expect(screen.getByRole('alert').textContent).toContain('is already under Ask me')
    // Already there: nothing to change.
    await userEvent.clear(field)
    await userEvent.paste('cargo build')
    expect(screen.getByText(/already says Go ahead$/).textContent).toBe('cargo build already says Go ahead')
    expect(add).toHaveProperty('disabled', true)
    await userEvent.keyboard('{Enter}')
    expect(client.setProjectRules).not.toHaveBeenCalled()
    // Never takes the place of what went ahead.
    await userEvent.click(screen.getByRole('radio', { name: /^Never/ }))
    expect(screen.getByText('Its rule now says Go ahead; this changes it')).toBeTruthy()
    await userEvent.click(add)
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenLastCalledWith({
        projectId: 'p1',
        commands: [
          { pattern: 'bun test', decision: 'never' },
          { pattern: 'npm test', decision: 'ask' },
          { pattern: 'cargo build', decision: 'never' },
        ],
        expectedRevision: 1,
      }),
    )
  })

  it('says where a broader rule already decides one, without refusing it, and which wins', async () => {
    const { client } = fakeClient({
      getProjectRules: rulesOf({
        commands: [
          { pattern: 'git', decision: 'never' },
          { pattern: 'npm', decision: 'allow' },
        ],
      }),
    })
    withServices(<Rules />, client)
    await compose('git push')
    const add = screen.getByRole('button', { name: /Add the command/ })
    expect(screen.getByText(/which wins/).textContent).toBe('git says Never, which wins: this would change nothing')
    await userEvent.click(screen.getByRole('radio', { name: /^Never/ }))
    expect(screen.getByText(/already says Never/).textContent).toBe('git already says Never: this would change nothing')
    // A hint, not a refusal: the person may keep it all the same.
    expect(add).toHaveProperty('disabled', false)
    // Narrower and stronger, it does change something.
    const field = screen.getByRole('textbox', { name: 'The command' })
    await userEvent.clear(field)
    await userEvent.paste('npm publish')
    await userEvent.click(screen.getByRole('radio', { name: /^Ask me/ }))
    expect(screen.getByText(/^Wins over/).textContent).toBe('Wins over npm, which says Go ahead')
    expect(add).toHaveProperty('disabled', false)
  })

  it('adds a whole line of several commands that a broader rule decides only the first of, saying nothing of it', async () => {
    const { client } = fakeClient({ getProjectRules: rulesOf({ commands: [{ pattern: 'npm run', decision: 'allow' }] }) })
    withServices(<Rules />, client)
    await compose('npm run lint && npm install', 'Go ahead')
    await userEvent.click(screen.getByRole('radio', { name: 'The whole line' }))
    expect(screen.queryByText(/npm run already says/)).toBeNull()
    const add = screen.getByRole('button', { name: /Add the command/ })
    expect(add).toHaveProperty('disabled', false)
    await userEvent.click(add)
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenCalledWith(
        expect.objectContaining({
          commands: expect.arrayContaining([{ pattern: 'npm run lint && npm install', decision: 'allow', match: 'exact' }]),
        }),
      ),
    )
  })

  it('starts again from a command that wasn’t kept', async () => {
    const setProjectRules = vi.fn(async () => Promise.reject(new ApiError({ reason: 'SqlError', message: 'The disk is full.' })))
    const { client } = fakeClient({ setProjectRules })
    withServices(<Rules />, client)
    await compose('terraform apply', 'Never')
    await userEvent.keyboard('{Enter}')
    expect(await screen.findByText('The disk is full.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Add a command' }))
    expect(screen.getByRole('textbox', { name: 'The command' })).toHaveProperty('value', 'terraform apply')
    expect(screen.getByRole('radio', { name: /^Never/ })).toHaveProperty('checked', true)
  })

  it('leaves a command being added on Escape or Cancel, keeping nothing, with the focus back on Add a command', async () => {
    const { client } = fakeClient()
    withServices(<Rules />, client)
    await compose('rm')
    await userEvent.keyboard('{Escape}')
    expect(screen.queryByRole('heading', { name: 'New command' })).toBeNull()
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Add a command' })))
    await compose('rm')
    await userEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(screen.queryByRole('heading', { name: 'New command' })).toBeNull()
    expect(client.setProjectRules).not.toHaveBeenCalled()
  })

  it('changes a command’s rule where it stands, and takes one out at once', async () => {
    const { client } = fakeClient({ getProjectRules: rulesOf({ commands: [{ pattern: 'npm publish', decision: 'never' }] }) })
    withServices(<Rules />, client)
    await pick('npm publish', 'Ask me')
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenLastCalledWith({
        projectId: 'p1',
        commands: [{ pattern: 'npm publish', decision: 'ask' }],
        expectedRevision: 1,
      }),
    )
    expect(rule('npm publish').textContent).toBe('Ask me')
    await userEvent.click(screen.getByRole('button', { name: 'Take out npm publish' }))
    expect(screen.getByText('No command has a rule of its own.')).toBeTruthy()
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith(expect.objectContaining({ commands: [] })))
  })

  it('keeps every command added quickly, each saved against the rules the last one left, and shows them all meanwhile', async () => {
    let kept: ProjectRulesView = { ...projectRules }
    const { client } = fakeClient({ getProjectRules: vi.fn(async () => kept) })
    vi.mocked(client.setProjectRules).mockImplementation(async ({ projectId, expectedRevision, ...change }) => {
      expect(expectedRevision).toBe(kept.revision)
      await new Promise((resolve) => setTimeout(resolve, 150))
      kept = { ...withChange(kept, change), projectId, revision: kept.revision + 1 }
      return kept
    })
    withServices(<Rules />, client)
    for (const command of ['bun test', 'bun install', 'git fetch']) {
      await compose(command, 'Go ahead')
      await userEvent.keyboard('{Enter}')
    }
    expect(commandsShown()).toEqual(['bun install', 'bun test', 'git fetch'])
    await waitFor(() => expect(client.setProjectRules).toHaveBeenCalledTimes(3))
    await waitFor(() => expect(kept.commands.map((each) => each.pattern)).toEqual(['bun test', 'bun install', 'git fetch']))
    expect(commandsShown()).toEqual(['bun install', 'bun test', 'git fetch'])
  })

  it('keeps each project’s changes to its own rules when the screen goes from one project to another', async () => {
    const rulesFor = (projectId: string): ProjectRulesView => ({
      ...projectRules,
      projectId,
      revision: projectId === 'p1' ? 11 : 1,
      never: projectId === 'p1' ? ['deploy'] : [],
    })
    const { client } = fakeClient({ getProjectRules: vi.fn(async ({ projectId }: { projectId: string }) => rulesFor(projectId)) })
    vi.mocked(client.setProjectRules).mockImplementation(async ({ projectId, expectedRevision, ...change }) => {
      // Each against its own project's rules.
      expect(expectedRevision).toBe(rulesFor(projectId).revision)
      return { ...withChange(rulesFor(projectId), change), revision: rulesFor(projectId).revision + 1 }
    })
    function Switching() {
      const [projectId, setProjectId] = useState('p1')
      return (
        <>
          <button type="button" onClick={() => setProjectId('p2')}>
            Another project
          </button>
          <RulesSection model={useRules(projectId)} />
        </>
      )
    }
    withServices(<Switching />, client)
    await pick('Force push', 'Never')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenCalledTimes(1))
    await userEvent.click(screen.getByRole('button', { name: 'Another project' }))
    await waitFor(() => expect(rule('Deploy or publish').textContent).toBe('Ask me'))
    await pick('Delete other branches', 'Never')
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenLastCalledWith({
        projectId: 'p2',
        never: ['delete-branch'],
        alwaysAsk: ['default-branch', 'force-push', 'many-branches', 'deploy', 'outside'],
        alwaysAllow: [],
        expectedRevision: 1,
      }),
    )
  })

  it('reads the rules again when a save is answered while a newer read is on its way, so a rule kept meanwhile shows', async () => {
    let server: ProjectRulesView = { ...projectRules }
    const getProjectRules = vi.fn(async () => {
      const now = server
      // The read after the card kept its rule is the slow one.
      if (now.revision === 3) await new Promise((resolve) => setTimeout(resolve, 120))
      return now
    })
    const { client, emit } = fakeClient({ getProjectRules })
    vi.mocked(client.setProjectRules).mockImplementation(async ({ projectId, expectedRevision, ...change }) => {
      expect(expectedRevision).toBe(1)
      const kept = { ...withChange(server, change), projectId, revision: 2 }
      // Saved; then a permission answered with always allow keeps a rule, and the watch says so before this answer arrives.
      server = { ...kept, commands: [{ pattern: 'git status', decision: 'allow' }], revision: 3 }
      emit(changed('policy', 'pol3', null, 'p1'))
      await new Promise((resolve) => setTimeout(resolve, 30))
      return kept
    })
    withServices(<Rules />, client)
    await pick('Force push', 'Never')
    await waitFor(() => expect(screen.queryByRole('list', { name: 'Commands' }) && commandsShown()).toEqual(['git status']))
    expect(rule('Force push').textContent).toBe('Never')
  })

  it('names the revision it read when it changes a list, and reads the rules again when they had moved on', async () => {
    const getProjectRules = rulesOf({ revision: 3 })
    const { client } = fakeClient({ getProjectRules })
    vi.mocked(client.setProjectRules).mockRejectedValueOnce(
      new ApiError({ reason: 'RulesChanged', message: "The project's rules changed meanwhile, so that change wasn't made." }),
    )
    withServices(<Both />, client)
    await pick('Force push', 'Never')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith(expect.objectContaining({ expectedRevision: 3 })))
    expect(await screen.findByText("The project's rules changed meanwhile, so that change wasn't made.")).toBeTruthy()
    await waitFor(() => expect(getProjectRules.mock.calls.length).toBeGreaterThan(1))
    // A change of one setting alone replaces no list, so it names none.
    await choose(screen.getByRole('button', { name: 'a draft pull request' }), 'Push the branch only')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', end: 'none' }))
  })

  it('sends quick changes one after another, each against the rules the last one left', async () => {
    let revision = 3
    const { client } = fakeClient({ getProjectRules: vi.fn(async () => ({ ...projectRules, revision })) })
    vi.mocked(client.setProjectRules).mockImplementation(async ({ projectId, expectedRevision, ...change }) => {
      // Each names the rules as they stand when it arrives, the last one's included.
      expect(expectedRevision).toBe(revision)
      await new Promise((resolve) => setTimeout(resolve, 30))
      revision += 1
      return { ...withChange(projectRules, change), projectId, revision }
    })
    withServices(<Rules />, client)
    await pick('Force push', 'Go ahead')
    await pick('Deploy or publish', 'Go ahead')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenCalledTimes(2))
    expect(vi.mocked(client.setProjectRules).mock.calls.map(([change]) => change.expectedRevision)).toEqual([3, 4])
    expect(vi.mocked(client.setProjectRules).mock.calls[1]?.[0].alwaysAsk).toEqual([
      'default-branch',
      'many-branches',
      'delete-branch',
      'outside',
    ])
  })

  it('changes how a task ends and what a usage limit does, and offers only what Althar does', async () => {
    const { client } = fakeClient()
    withServices(<Tasks />, client)
    await choose(await screen.findByRole('button', { name: 'a draft pull request' }), 'Push the branch only')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', end: 'none' }))
    expect(says('Finished')).toContain(
      'A finished task pushes its branch alone, named althar/KES-128-fix-login. A pull request opened from it is titled Fix login',
    )
    await userEvent.click(screen.getByRole('button', { name: 'moves to the strongest model with usage left' }))
    expect(screen.getAllByRole('menuitemradio').map((item) => item.textContent)).toEqual([
      expect.stringContaining('Move to the strongest model with usage left'),
      expect.stringContaining('Wait for the reset'),
      expect.stringContaining('Ask me'),
    ])
    await userEvent.click(screen.getByRole('menuitemradio', { name: 'Wait for the reset' }))
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', usageLimit: 'wait' }))
    // No agent has more than one account here: the accounts aren't said.
    expect(says('Limits')).toBe('When an account runs out, the work waits for the reset.')
    // Or the step waits for the person, who moves it or waits.
    await choose(screen.getByRole('button', { name: 'waits for the reset' }), 'Ask me')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', usageLimit: 'ask' }))
    expect(says('Limits')).toBe(
      'When an account runs out, the work waits for you to move it to a model with usage left, or to wait for the reset.',
    )
  })

  it('offers the accounts of an agent with more than one: which run work here, and whether work goes on with the next', async () => {
    const codex = agents[1] ?? agents[0]!
    const { client } = fakeClient({
      status: vi.fn(async () => ({
        apiVersion: API_VERSION,
        appVersion: '0.0.0',
        agents: [{ ...codex, accounts: [usual('acc_main', 'signed_in'), { ...usual('acc_work', 'signed_in'), name: 'work', home: '/w' }] }],
      })),
    })
    withServices(<Tasks />, client)
    await waitFor(() =>
      expect(says('Limits')).toBe(
        'When an account runs out, the work goes on with the agent’s next account, then moves to the strongest model with usage left. Codex works on main or work.',
      ),
    )
    await userEvent.click(within(sentence('Limits')).getByRole('button', { name: 'main or work' }))
    await userEvent.click(await screen.findByRole('menuitemradio', { name: 'Most depleted first' }))
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', accountStrategy: 'least_room', rotateAccounts: true }),
    )
    expect(says('Limits')).toBe(
      'When an account runs out, the work goes on with the agent’s next account, then moves to the strongest model with usage left. Codex works on main or work.',
    )
    await userEvent.click(within(sentence('Limits')).getByRole('button', { name: 'main or work' }))
    await userEvent.click(await screen.findByRole('menuitemcheckbox', { name: 'main' }))
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', onlyAccounts: { codex: ['acc_work'] } }))
    // The last one on stays on.
    expect(screen.getByRole('menuitemcheckbox', { name: 'work' }).getAttribute('aria-disabled')).toBe('true')
    // Every account again is no limit at all.
    await userEvent.click(screen.getByRole('menuitemcheckbox', { name: 'main' }))
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', onlyAccounts: null }))
  })

  it('says where names come from, saves a pattern Althar can follow, and says why it can’t follow one', async () => {
    const { client } = fakeClient({
      getProjectRules: rulesOf({
        conventions: [
          {
            repository: 'api',
            branch: { pattern: 'feature/{key}-{slug}', from: 'CONTRIBUTING.md' },
            title: null,
            template: '.github/pull_request_template.md',
          },
        ],
      }),
    })
    withServices(<Tasks />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'each repository’s template' }))
    expect(await screen.findByText('.github/pull_request_template.md, filled in by the lead')).toBeTruthy()
    await userEvent.keyboard('{Escape}')
    await userEvent.click(screen.getByRole('button', { name: 'feature/KES-128-fix-login' }))
    expect(await screen.findByText('CONTRIBUTING.md says feature/{key}-{slug}')).toBeTruthy()
    const branches = screen.getByRole('textbox', { name: 'Branch names' })
    await userEvent.type(branches, 'team/{{key}{Enter}')
    expect((await screen.findByRole('alert')).textContent).toContain('needs {slug}')
    expect(client.setProjectRules).not.toHaveBeenCalled()
    await userEvent.type(branches, '-{{slug}{Enter}')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', branchPattern: 'team/{key}-{slug}' }))
    expect(screen.queryByRole('alert')).toBeNull()
    expect(screen.getByRole('button', { name: 'team/KES-128-fix-login' })).toBeTruthy()
  })

  it('says the repositories each name their own, where they differ', async () => {
    const { client } = fakeClient({
      getProjectRules: rulesOf({
        conventions: [
          { repository: 'api', branch: { pattern: 'feature/{key}-{slug}', from: 'CONTRIBUTING.md' }, title: null, template: null },
          { repository: 'web', branch: null, title: null, template: '.github/pull_request_template.md' },
        ],
      }),
    })
    withServices(<Tasks />, client)
    expect(await screen.findByRole('button', { name: 'as each repository says' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'each repository’s template, where it has one' })).toBeTruthy()
  })

  it('says what went wrong saving', async () => {
    const { client } = fakeClient({
      setProjectRules: vi.fn(async () => Promise.reject(new ApiError({ reason: 'SqlError', message: 'The disk is full.' }))),
    })
    withServices(<Rules />, client)
    await pick('Anything else', 'Ask me')
    expect((await screen.findByRole('alert')).textContent).toContain('disk is full')
  })
})
