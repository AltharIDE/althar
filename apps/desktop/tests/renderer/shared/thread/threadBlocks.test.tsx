import { cleanup, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { API_VERSION } from '@althar/contracts'
import type { ThreadItem } from '@althar/contracts'
import { logLines } from '@althar/ui/thread'
import { turnsById } from '../../../../src/renderer/shared/thread/turnTime'

import { heardVerb, ThreadBlocks } from '../../../../src/renderer/shared/thread/ThreadBlocks'
import { blocksOf } from '../../../../src/renderer/shared/thread/thread'
import { fakeClient, items } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * A thread's blocks as the window draws them, on their own, as the
 * coordinator's thread has them: Althar's lines, a step's report, what was
 * heard from outside, an agent's question, Althar setting up, and a turn's
 * work, with what the project's rules let through.
 */

const show = (
  thread: ReadonlyArray<ThreadItem>,
  props: {
    project?: string
    openFile?: (path: string) => void
    retryable?: boolean
    onTryAgain?: () => void
    onSignIn?: (agentId: string) => void
    onCompact?: () => void
  } = {},
) => {
  const { client } = fakeClient()
  const blocks = blocksOf({ items: thread, turnRunning: false, worktree: '/w/kestrel' }, new Map(), () => 'just now')
  withServices(<ThreadBlocks blocks={blocks} threadId="th1" worktree="/w/kestrel" retryable={true} {...props} />, client)
  return client
}

const ended = (code: number | null, last: string | null = null) => ({
  at: '2026-09-29T12:05:00.000Z',
  code,
  timedOut: false,
  stopped: false,
  last,
})

describe('Althar setting up a worktree', () => {
  it('says the setup a repository keeps for it, as it runs and once it went through', () => {
    show([items.setup({ kept: true }), items.setup({ kept: true, ended: ended(0) }), items.setup({ ended: ended(0) })])
    expect(screen.getByText('Setting up kestrel…')).toBeTruthy()
    expect(screen.getByText('Set up kestrel')).toBeTruthy()
    expect(screen.getByText('Installed dependencies in kestrel')).toBeTruthy()
  })

  it('says what it cloned and copied from the person’s checkout first, as it runs and once it went through', () => {
    show([
      items.setup({ cloned: ['node_modules', '.env'] }),
      items.setup({ kept: true, copied: ['.env'], ended: ended(0) }),
      items.setup({ cloned: ['node_modules'], copied: ['.env', 'config'], ended: ended(0) }),
    ])
    expect(screen.getByText('Installing dependencies in kestrel… · cloned node_modules and .env from your checkout')).toBeTruthy()
    expect(screen.getByText('Set up kestrel · copied .env from your checkout')).toBeTruthy()
    expect(
      screen.getByText('Installed dependencies in kestrel · cloned node_modules and copied .env, config from your checkout'),
    ).toBeTruthy()
  })

  it('shows a setup that failed with nothing printed as its command alone', () => {
    show([items.setup({ kept: true, ended: ended(1) })])
    expect(screen.getByText('Couldn’t set up kestrel.')).toBeTruthy()
    expect(screen.getByText('bun install --frozen-lockfile')).toBeTruthy()
  })

  it('shows a recorded setup that couldn’t copy a file as failed, with what it did', () => {
    show([items.setup({ ended: { ...ended(0, 'Not in the checkout: .env\nDone in 2s'), missing: ['.env'] } })])
    expect(screen.getByText('Couldn’t copy .env into kestrel’s folder.')).toBeTruthy()
    expect(screen.getByText('Not in the checkout: .env')).toBeTruthy()
  })
})

describe('Althar’s lines and a step’s report', () => {
  it('draws what Althar says as a line across the thread, and leaves a step’s report to the task’s rounds', () => {
    show([
      items.notice({ source: 'runtime', title: 'Codex took over from Claude Code.' }, null),
      items.step({ summary: 'Added the retry.' }),
    ])
    expect(screen.getByText('Codex took over from Claude Code.')).toBeTruthy()
    expect(screen.queryByText('Added the retry.')).toBeNull()
  })
})

describe('a lead that started without its repository’s agent settings', () => {
  const offer = {
    kind: 'agent_settings' as const,
    projectId: 'p1',
    repositoryId: 'rb_1',
    repository: 'meridian',
    said: 'h2',
    files: [
      {
        agent: 'claude-code' as const,
        agentName: 'Claude Code',
        file: '.claude/settings.json',
        hash: 'h2',
        runs: [{ file: '.claude/settings.json', key: 'hooks.PreToolUse[0].hooks[0]', when: 'Before a tool (Bash)', command: './guard.sh' }],
        trusted: null,
        changed: true,
        loadsAnyway: false,
      },
    ],
  }
  const title = 'Claude Code started without meridian’s agent settings, which aren’t trusted.'

  it('says so in one quiet line, and Review shows what they run, to trust them from there', async () => {
    const client = show([items.notice({ source: 'runtime', role: 'aside', title, settings: offer }, 'claude-code')])
    expect(screen.getByText(title)).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Review' }))
    const dialog = screen.getByRole('dialog', { name: 'meridian’s agent settings' })
    expect(dialog.textContent).toContain('./guard.sh')
    await userEvent.click(screen.getByRole('button', { name: 'Trust these settings' }))
    expect(screen.getByText('Trusted: its next session starts with them.')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Review' })).toBeNull()
    expect(client.decideAgentSettings).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: 'rb_1', trusted: true, files: offer.files })
  })

  it('says at once that its leads start without them, and where that didn’t save, offers Review again with why', async () => {
    const client = show([items.notice({ source: 'runtime', role: 'aside', title, settings: offer }, 'claude-code')])
    let fail: (error: Error) => void = () => {}
    vi.mocked(client.decideAgentSettings).mockImplementationOnce(() => new Promise((_, reject) => (fail = reject)))
    await userEvent.click(screen.getByRole('button', { name: 'Review' }))
    await userEvent.click(screen.getByRole('button', { name: 'Run without them' }))
    expect(screen.getByText('Its leads start without them.')).toBeTruthy()
    expect(client.decideAgentSettings).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: 'rb_1', trusted: false, files: offer.files })
    fail(new Error('The project is gone.'))
    expect(await screen.findByRole('alert')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Review' })).toBeTruthy()
  })
})

describe('the merge line', () => {
  it('leaves a merge still moving to the composer’s edge: nothing of it at the thread’s foot', () => {
    show([items.says('Queuing them.'), items.mergeLine()])
    expect(screen.queryByRole('region', { name: 'Merging' })).toBeNull()
    expect(screen.queryByText(/#783/)).toBeNull()
  })

  it('folds to one line once every pull request has merged', () => {
    const merged = (number: number) => ({
      number,
      title: `Change ${number}`,
      url: `https://github.com/kestrel/api/pull/${number}`,
      state: 'merged' as const,
    })
    show([items.mergeLine({ rows: [merged(778), merged(783)] })])
    expect(screen.getByText(/Merged/).textContent).toMatch(/^Merged #778.*, #783/)
    expect(screen.getAllByRole('link').map((link) => link.getAttribute('href'))).toEqual([
      'https://github.com/kestrel/api/pull/778',
      'https://github.com/kestrel/api/pull/783',
    ])
    expect(screen.queryByText('Waiting')).toBeNull()
  })
})

describe('a task’s merge on its way, through the coordinator’s thread', () => {
  const PULL = 'https://github.com/kestrel/api/pull/1231'
  const errand = (title: string, quiet: boolean, merges: ReadonlyArray<{ label: string; url: string | null }>) =>
    items.notice(
      {
        title,
        source: 'runtime',
        errand: { id: 'e1', quiet, merges: merges.map((merge) => ({ ...merge, task: 'task_workers', once: '' })) },
      },
      null,
    )
  const asked = [items.you('see everything thru to main'), items.says('The workers one merges on its own once it’s ready.')]
  const kept = errand('Kept your errand: merge the workers readiness pull request', true, [{ label: 'Workers readiness', url: null }])
  const bound = errand('Its task’s pull request is #1231', true, [{ label: '#1231', url: PULL }])

  it('says nothing of the errand’s quiet lines, and ends folded where it was asked', () => {
    show([...asked, kept, bound])
    expect(screen.queryByText(/Kept your errand|Its task’s pull request/)).toBeNull()
    cleanup()

    const merged = {
      ...items.mergeLine({ rows: [{ number: 1231, title: 'A worker says when it’s ready', url: PULL, state: 'merged' }] }),
      id: 'card',
    }
    show([...asked, kept, bound, merged, errand('Merged #1231. Errand done', true, [])])
    expect(screen.queryByRole('region', { name: 'Merging' })).toBeNull()
    expect(screen.getByRole('region', { name: 'Merge line' }).textContent).toMatch(/Merged #1231/)
  })
})

describe('what was heard from outside', () => {
  it('says where a comment was left, by file, with no line where it named none', () => {
    show([items.arrival({ path: 'src/retry.ts', line: null })])
    expect(screen.getByText(/PR #12 · src\/retry\.ts$/)).toBeTruthy()
    // Nothing to pass on from here.
    expect(screen.queryByRole('button', { name: 'Pass it on' })).toBeNull()
  })

  it('counts failed checks among those it heard of, and says them failed where it heard of no others', () => {
    const checks = (failed: number | null, passed: number | null) => {
      const heard = items.arrival({ kind: 'checks', failed, passed })
      return heard.kind === 'arrival' ? heardVerb(heard.content) : null
    }
    expect(checks(2, null)).toBe('Checks failed on')
    expect(checks(null, null)).toBe('Checks passed on')
    expect(checks(1, 3)).toBe('1 of 4 checks failed on')
  })

  it('reads a check’s log without its times, to its end where nothing marked it failed', () => {
    expect(logLines('2026-10-07T09:00:00.1234567Z Run npm test\n2026-10-07T09:00:01Z 3 failed\n\n')).toEqual(['Run npm test', '3 failed'])
  })
})

describe('an agent’s question', () => {
  it('heads one of several questions with what the agent asked, and can’t be answered where the screen takes no answer', () => {
    const fields = [
      { id: 'db', question: 'Which database?', type: 'text' as const, options: [], multiple: false, required: false },
      { id: 'cache', question: 'Which cache?', type: 'text' as const, options: [], multiple: false, required: false },
    ]
    show([items.question({ message: 'Two things first', fields })])
    expect(screen.getByText('Two things first')).toBeTruthy()
    expect(screen.getByText('Which cache?')).toBeTruthy()
  })

  it('says one withdrawn without saying why was withdrawn as its turn ended', () => {
    show([items.question({ state: 'withdrawn', withdrawn: null })])
    expect(screen.getByText(/The agent went on without an answer\./)).toBeTruthy()
  })
})

describe('an answer given elsewhere than this window', () => {
  const phone = { kind: 'paired_device' as const, deviceId: 'dev_phone', device: 'iPhone' }
  const here = { kind: 'window' as const, deviceId: 'dev_mac', device: 'Studio' }
  const answered = { state: 'answered' as const, answers: { database: { values: ['postgres'] } } }
  const deploy = { title: 'make deploy', toolKind: 'execute', command: 'make deploy', status: 'completed' }
  const refused = { ...deploy, declined: true, declinedBy: 'person' as const }

  it('says where a question was answered, quietly, only where it wasn’t here', () => {
    show([items.question({ ...answered, answeredFrom: phone })])
    expect(screen.getByText('Postgres')).toBeTruthy()
    expect(screen.getByText('Answered from iPhone')).toBeTruthy()
    cleanup()
    show([items.question({ ...answered, answeredFrom: here })])
    expect(screen.queryByText(/Answered from/)).toBeNull()
  })

  it('says where a call was allowed or denied, only where it wasn’t here', async () => {
    show([items.you('Ship it'), items.tool({ ...deploy, answeredFrom: phone }), items.tool({ ...refused, answeredFrom: phone })])
    await userEvent.click(screen.getByRole('button', { name: /orked/ }))
    expect(screen.getByText('Allowed from iPhone')).toBeTruthy()
    expect(screen.getByText('from iPhone')).toBeTruthy()
    cleanup()
    show([items.you('Ship it'), items.tool({ ...deploy, answeredFrom: here }), items.tool({ ...refused, answeredFrom: here })])
    await userEvent.click(screen.getByRole('button', { name: /orked/ }))
    expect(screen.queryByText(/from Studio/)).toBeNull()
  })

  it('says the command line, not the computer’s name, for an answer given there', async () => {
    const terminal = { kind: 'command_line' as const, deviceId: 'dev_mac', device: 'Studio' }
    show([
      items.you('Ship it'),
      items.question({ ...answered, answeredFrom: terminal }),
      items.tool({ ...deploy, answeredFrom: terminal }),
      items.tool({ ...refused, answeredFrom: terminal }),
    ])
    expect(screen.getByText('Answered from the command line')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: /orked/ }))
    expect(screen.getByText('Allowed from the command line')).toBeTruthy()
    expect(screen.getByText('from the command line')).toBeTruthy()
    expect(screen.queryByText(/Studio/)).toBeNull()
  })

  it('in a window on another computer’s workspace, takes its own answers as here, and the workspace’s window’s as elsewhere', () => {
    const identity = { workspaceId: 'home_studio', actorId: 'act_you', deviceId: 'dev_laptop', role: 'socket' as const }
    const { client } = fakeClient({
      connection: {
        identity,
        hostDeviceId: 'dev_mac',
        apiVersion: API_VERSION,
        appVersion: 'test',
        positions: { workspaceId: identity.workspaceId, logs: [{ log: identity.workspaceId, sequence: 0, checkpoint: null }] },
      },
    })
    const thread = [
      items.question({ ...answered, attentionId: 'q1', answeredFrom: { kind: 'socket', deviceId: 'dev_laptop', device: 'laptop' } }),
      items.question({ ...answered, attentionId: 'q2', answeredFrom: here }),
    ]
    withServices(
      <ThreadBlocks blocks={blocksOf({ items: thread, turnRunning: false, worktree: null }, new Map(), () => 'now')} threadId="th1" />,
      client,
    )
    expect(screen.queryByText('Answered from laptop')).toBeNull()
    expect(screen.getByText('Answered from Studio')).toBeTruthy()
  })
})

describe('a turn’s work', () => {
  it('counts work in the headline and leaves a fifty-hour wait in the expanded timing details', async () => {
    const thread = [
      { ...items.thinks('Checking the implementation'), id: 'thought', turn: 't1' },
      { ...items.says('The change is ready'), id: 'answer', turn: 't1' },
    ]
    const turns = turnsById([{ id: 't1', place: 50 * 60 * 60 * 1000, session: 60_000, starting: 'start', work: 20_000, tools: 0 }])
    const blocks = blocksOf({ items: thread, turnRunning: false, worktree: null, turns }, new Map(), () => 'just now')
    withServices(<ThreadBlocks blocks={blocks} threadId="th1" />, fakeClient().client)
    const worked = screen.getByRole('button', { name: 'Worked for 20s' })
    expect(worked.textContent).not.toMatch(/50h/)
    await userEvent.click(worked)
    expect(await screen.findByText(/50h 0m waiting for a place/)).toBeTruthy()
  })
  it('says what the project’s rules let through, by the project’s name, each by its command or what it touched', async () => {
    show(
      [
        items.you('Tidy it'),
        items.tool({
          title: 'git status',
          toolKind: 'execute',
          command: 'git status',
          allowedBy: { pattern: 'git status', match: 'prefix' },
        }),
        items.tool({
          title: 'Read README.md',
          locations: [{ path: '/w/kestrel/README.md' }],
          allowedBy: { pattern: 'README.md', match: 'exact' },
        }),
        items.says('Tidied.'),
      ],
      { project: 'kestrel' },
    )
    expect(screen.getByText(/Allowed 2 requests/)).toBeTruthy()
    expect(screen.getByText(/by kestrel’s rules/)).toBeTruthy()
  })

  it('shows an agent’s warning among its work, and a turn that only thought has nothing to copy', async () => {
    show([items.you('Go'), items.notice({ severity: 'warning', title: 'Context is filling up' }), items.thinks('Where is the call?')])
    await userEvent.click(screen.getByRole('button', { name: /orked/ }))
    expect(screen.getByText('Context is filling up')).toBeTruthy()
    expect(screen.queryByRole('button', { name: /Copy/ })).toBeNull()
  })

  it('opens a long command’s output to the whole command, as well as what it printed', async () => {
    const long = 'cd /w/kestrel && FORCE_COLOR=0 bun run test -- --reporter=dot --bail'
    const client = show([
      items.you('Test it'),
      items.tool({
        title: long,
        toolKind: 'execute',
        command: long,
        label: 'bun run test',
        output: { kept: true, lines: 2, bytes: 40, dropped: 0, error: null },
        exit: 0,
      }),
      items.says('Passed.'),
    ])
    await userEvent.click(screen.getByRole('button', { name: /orked/ }))
    await userEvent.click(screen.getByRole('button', { name: /bun run test/ }))
    expect(await screen.findByText(/refunds\/router/)).toBeTruthy()
    expect(client.readOutput).toHaveBeenCalledWith({ threadId: 'th1', itemId: expect.any(String) })
    expect(screen.getByText(long)).toBeTruthy()
  })

  it('says the command over its output where the row names the file it works on instead', async () => {
    const command = 'wc -l docs/plan.md'
    show([
      items.you('Count it'),
      items.tool({
        title: command,
        toolKind: 'execute',
        command,
        locations: [{ path: '/w/kestrel/docs/plan.md' }],
        output: { kept: true, lines: 2, bytes: 40, dropped: 0, error: null },
        exit: 0,
      }),
      items.says('Counted.'),
    ])
    await userEvent.click(screen.getByRole('button', { name: /orked/ }))
    await userEvent.click(screen.getByRole('button', { name: /docs\/plan\.md/ }))
    expect(await screen.findByText(/refunds\/router/)).toBeTruthy()
    expect(screen.getByText(command)).toBeTruthy()
  })

  it('opens a file it handed back in the person’s editor', async () => {
    const openFile = vi.fn()
    show(
      [
        items.you('Export it'),
        items.hands('Here.', {
          files: [{ path: '/w/kestrel/report.csv', how: 'linked', mediaType: 'text/csv', bytes: null, title: null }],
        }),
      ],
      { openFile },
    )
    await userEvent.click(screen.getByRole('button', { name: /Open/ }))
    expect(openFile).toHaveBeenCalledWith('/w/kestrel/report.csv')
  })
})

describe('a coordinator that is signed out', () => {
  const signedOut = items.notice({
    severity: 'error',
    title: 'Claude Code is signed out.',
    description: 'Authentication required',
    failure: 'auth_required',
  })

  it('says so plainly, and offers Sign in again for its agent first, then Try again', async () => {
    const onSignIn = vi.fn()
    const onTryAgain = vi.fn()
    show([items.you('What is left on the checkout?'), signedOut], { onSignIn, onTryAgain })
    expect(screen.getByText('Claude Code is signed out.')).toBeTruthy()
    // The agent's words only restate it, so they aren't said again under it.
    expect(screen.queryByText('Authentication required')).toBeNull()
    expect(screen.getByRole('alert').textContent).toContain('Claude Code is signed out.')
    const ways = screen.getAllByRole('button').filter((button) => ['Sign in again', 'Try again'].includes(button.textContent ?? ''))
    expect(ways.map((button) => button.textContent)).toEqual(['Sign in again', 'Try again'])
    await userEvent.click(screen.getByRole('button', { name: 'Sign in again' }))
    expect(onSignIn).toHaveBeenCalledWith('claude-code')
    await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(onTryAgain).toHaveBeenCalledOnce()
  })

  it('keeps a sign-in retry as a separate turn, with recovery actions only on the latest failure', () => {
    show(
      [
        items.you('What is left on the checkout?'),
        { ...signedOut, id: 'first-failure', turn: 'first-attempt' },
        { ...signedOut, id: 'retry-failure', turn: 'retry-attempt', createdAt: '2026-09-29T12:01:00.000Z' },
      ],
      { onSignIn: vi.fn(), onTryAgain: vi.fn() },
    )
    expect(screen.getAllByText('Claude Code is signed out.')).toHaveLength(2)
    expect(screen.getAllByRole('button', { name: 'Sign in again' })).toHaveLength(1)
    expect(screen.getAllByRole('button', { name: 'Try again' })).toHaveLength(1)
    expect(screen.queryByText(/^Worked for/)).toBeNull()
  })

  it('keeps the agent’s own words under it where they say more', () => {
    const revoked = items.notice({
      severity: 'error',
      title: 'Claude Code is signed out.',
      description: 'The key for the work account was revoked.',
      failure: 'auth_required',
    })
    show([items.you('Hi'), revoked], { onSignIn: vi.fn() })
    expect(screen.getByText('The key for the work account was revoked.')).toBeTruthy()
  })

  it('offers no Sign in again for a turn that failed for another reason', () => {
    show([items.you('Hi'), items.notice({ severity: 'error', title: "Claude Code couldn't answer.", failure: 'unknown' })], {
      onSignIn: vi.fn(),
      onTryAgain: vi.fn(),
    })
    expect(screen.queryByRole('button', { name: 'Sign in again' })).toBeNull()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeTruthy()
  })

  it('offers Compact for a context that is full', async () => {
    const onCompact = vi.fn()
    show([items.you('Hi'), items.notice({ severity: 'error', title: "Claude Code couldn't answer.", failure: 'context_full' })], {
      onCompact,
      onTryAgain: vi.fn(),
    })
    await userEvent.click(screen.getByRole('button', { name: 'Compact' }))
    expect(onCompact).toHaveBeenCalledOnce()
  })
})

describe('a turn that failed on its connection', () => {
  // As Claude Code's ends offline: it warns it reconnects, then the turn ends in its error (ADR-060).
  const reconnecting = items.notice({ severity: 'warning', title: 'Reconnecting to Claude, attempt 1 of 10.' })
  const failed = items.notice({
    severity: 'error',
    title: "Claude Code couldn't answer.",
    description: 'API Error: Connection error.',
  })

  it('offers Try again under it, which sends what the person said again', async () => {
    const onTryAgain = vi.fn()
    show([items.you('What is left on the checkout?'), reconnecting, failed], { onTryAgain })
    expect(screen.getByText(/API Error: Connection error\./)).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(onTryAgain).toHaveBeenCalledOnce()
  })

  it('offers nothing for an error the runtime cannot retry', () => {
    show(
      [
        items.you('Hi'),
        items.says('Committed and pushed.'),
        items.notice({
          severity: 'error',
          title: 'The connection to Claude was lost.',
        }),
      ],
      { onTryAgain: vi.fn(), retryable: false },
    )
    expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull()
  })

  it('offers it only under the last turn, where it ended in an error, and where the screen can try again', () => {
    const onTryAgain = vi.fn()
    show([items.you('Hi'), reconnecting, items.says('Back now.')], { onTryAgain })
    expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull()
    document.body.innerHTML = ''
    show([items.you('Hi'), failed, items.you('Again'), items.says('Answered.')], { onTryAgain })
    expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull()
    document.body.innerHTML = ''
    show([items.you('Hi'), failed])
    expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull()
  })
})
