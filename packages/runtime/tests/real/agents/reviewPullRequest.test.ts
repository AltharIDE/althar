import { execFileSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../../src/connections/connections'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Reviews } from '../../../src/workflow/reviews/reviews'
import * as Runtime from '../../../src/runtime'
import { Secrets } from '../../../src/connections/secrets'
import { fakeConnectors, HOST, hosted } from '../../support/support'

/*
 * A review of someone else's pull request, as Review a PR starts one, led by
 * the real Claude Code installed and signed in on this machine (DEV-315),
 * against a GitHub that is Althar's fake: its lead reads the pull request with
 * read_pull_request and drafts its review with draft_review, which Claude
 * Code's bridge titles `althar: …` and the rules of a role that only reads
 * refused before. Printed as it goes: its calls, what Althar decided of each,
 * and its card. It costs a few turns of usage, and never runs in CI:
 * `bun run test:agents tests/real/agents/reviewPullRequest.test.ts`, with
 * ALTHAR_REVIEW_MODEL for another Claude model than Sonnet.
 */

const model = process.env.ALTHAR_REVIEW_MODEL ?? 'sonnet'

const say = (line: string) => process.stdout.write(`${line}\n`)
const clip = (text: string, length = 300) => (text.length > length ? `${text.slice(0, length)}…` : text).replaceAll('\n', ' ⏎ ')

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Nine', '-c', 'user.email=nine@althar.test', ...args], { cwd })
    .toString()
    .trim()

describe('a review of a pull request on Claude Code, on the real agent', () => {
  it.live(
    'reads the pull request and drafts its review onto its card',
    () => {
      const at = hosted()
      const github = makeFakeService({ pushUrl: () => at.bare })
      github.addRepository(['meridian', 'api'])
      // Someone's pull request #1: a retry that never stops, and a test that doesn't test it.
      git(at.working, 'checkout', '-q', '--detach', 'main')
      writeFileSync(
        join(at.working, 'send.ts'),
        'export const send = async (post: () => Promise<boolean>) => {\n  // Retries up to three times.\n  while (!(await post())) {}\n  return true\n}\n',
      )
      git(at.working, 'add', '.')
      git(at.working, 'commit', '-q', '-m', 'Retry sending up to three times')
      const head = git(at.working, 'rev-parse', 'HEAD')
      git(at.working, 'checkout', '-q', 'main')
      git(at.working, 'push', '-q', at.bare, `${head}:refs/pull/1/head`)
      github.addPullRequest({
        path: ['meridian', 'api'],
        title: 'Retry sending up to three times',
        author: 'ninemate',
        headSha: head,
        member: true,
      })
      const home = mkdtempSync(join(tmpdir(), 'althar-review-pr-'))
      const layer = Queries.layer.pipe(
        Layer.provideMerge(
          Runtime.layer({
            database: join(home, 'althar.sqlite'),
            worktreeRoot: join(home, 'worktrees'),
            appVersion: '0.0.0-agents',
            deviceName: 'Agents',
            connectors: fakeConnectors({ github }),
            secrets: Secrets.memory(),
          }),
        ),
      )
      return Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const instance = yield* Instance
        yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
        const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: at.working })
        const projectId = project.projectId as ProjectId
        const started = yield* (yield* Reviews).start({
          envelope: yield* Runtime.envelope('review.start', {}),
          projectId,
          pullRequest: '#1',
          lead: { agentId: 'claude-code', model, effort: 'low' },
        })
        const queries = yield* Queries
        const seen = new Set<string>()
        const begun = Date.now()
        for (;;) {
          const items = yield* sql<{ id: string; kind: string; content: string }>`
            SELECT id, kind, content FROM thread_items WHERE thread_id = ${started.threadId} ORDER BY sequence`
          for (const item of items) {
            if (seen.has(item.id) || item.kind === 'agent_thought' || item.kind === 'agent_message') continue
            seen.add(item.id)
            const content = JSON.parse(item.content) as { readonly title?: string; readonly status?: string }
            if (item.kind === 'tool_call') say(`[lead] tool: ${clip(content.title ?? '', 160)} (${content.status ?? ''})`)
            else say(`[lead] ${item.kind}: ${clip(item.content, 400)}`)
          }
          const [turn] = yield* sql<{ state: string }>`
            SELECT state FROM turn_deliveries WHERE thread_id = ${started.threadId} ORDER BY requested_at DESC LIMIT 1`
          if ((turn !== undefined && turn.state !== 'pending' && turn.state !== 'delivered') || Date.now() - begun > 15 * 60_000) break
          yield* Effect.sleep('2 seconds')
        }
        const decisions = yield* sql<{ kind: string; title: string; outcome: string; reason: string | null }>`
          SELECT r.tool_kind AS kind, r.title, d.outcome, d.reason FROM decisions d JOIN permission_requests r ON r.id = d.permission_request_id
          ORDER BY d.decided_at`
        say(`\nThe lead's permission requests (${decisions.length}):`)
        for (const decision of decisions)
          say(`  ${decision.outcome} ${decision.kind} "${clip(decision.title, 120)}"${decision.reason ? ` — ${decision.reason}` : ''}`)
        const drafts = yield* sql<{ suggested: string; summary: string; comments: string; state: string }>`
          SELECT suggested, summary, comments, state FROM review_drafts WHERE task_id = ${started.taskId}`
        say(
          `Drafts: ${drafts.map((one) => `${one.state} ${one.suggested}: ${clip(one.summary, 300)} — ${clip(one.comments, 300)}`).join('\n')}`,
        )
        const [card] = (yield* queries.board(projectId)).tasks
        say(`Card: ${card?.slug} is ${card?.phase}; reviewing ${JSON.stringify(card?.reviewing)}`)
        say(`Took ${Math.round((Date.now() - begun) / 1000)}s.`)

        assert.isEmpty(decisions.filter((one) => one.outcome === 'reject' && /^althar[:_.]|^mcp__althar__/.test(one.title)))
        assert.isTrue(decisions.some((one) => one.title === 'althar: read_pull_request' && one.outcome === 'allow'))
        assert.isTrue(decisions.some((one) => one.title === 'althar: draft_review' && one.outcome === 'allow'))
        assert.lengthOf(drafts, 1)
        assert.strictEqual(card?.phase, 'ready')
        assert.include(card?.reviewing, { waiting: true })
      }).pipe(Effect.scoped, Effect.provide(layer))
    },
    20 * 60_000,
  )
})
