import { existsSync, mkdirSync } from 'node:fs'
import { dirname, join } from 'node:path'

import { Ids, type ProjectId } from '@althar/domain'
import { codexLikeMeanings } from '@althar/provider-adapters/testing'
import type { PermissionRequest } from '@althar/provider-adapters'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Fiber, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../../src/store/instance/instance'
import { Permissions, type RequestContext } from '../../../src/policy/permissions/permissions'
import { Policies } from '../../../src/policy/policies'
import { guard, guardHolds } from '../../../src/policy/rules/pushGuard'
import { decideReader } from '../../../src/policy/rules/readerRules'
import type { RuleContext } from '../../../src/policy/rules/ruleContext'
import { decide, decideInside, type Hold, runsInside, tallyKindOf } from '../../../src/policy/rules/rules'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { tallyOf } from '../../../src/policy/permissions/tally'
import { recorder } from '../../../src/store/threads/threads'
import { stoppedIn } from '../../../src/store/tools/toolCalls'
import { launches, runtime, task, turns, until } from '../../support/support'

/*
 * The sandbox is the boundary (ADR-071): where a session's sandbox holds
 * its shell commands, what it holds runs without the rules reading it,
 * short of what the project said itself; what crosses it meets the rules,
 * and what can't be undone still asks. Every ask and refusal is counted by
 * its kind.
 */

const command = (line: string, input: Readonly<Record<string, unknown>> = {}): PermissionRequest => ({
  sessionId: 'provider-session',
  toolCallId: 'call-1',
  title: line,
  kind: 'execute',
  paths: [],
  rawInput: { command: line, ...input },
  options: [
    { optionId: 'allow_once', name: 'Allow', kind: 'allow_once' },
    { optionId: 'decline', name: 'Deny', kind: 'reject_once' },
  ],
})

/** A lead's sandbox, with what runs outside it from the start, as Claude Code's is held. */
const lead: Hold = { outside: ['bunx playwright', 'ps', 'env -i'], unsandboxed: true }
/** The coordinator's, which may retry a read it cannot run outside, against its read-only rules. */
const coordinator: Hold = { outside: [], unsandboxed: true }

/** What leads and the coordinator ran today, and had asked about or refused (the 14 days in ADR-071). */
const TODAY = {
  heredoc: [
    "python3 - <<'EOF'",
    'import pathlib',
    "p = pathlib.Path('src/app.ts'); s = p.read_text(); assert s.count('old') == 1; p.write_text(s.replace('old', 'new'))",
    'EOF',
  ].join('\n'),
  process: 'diff <(printf a) <(printf b)',
  copy: 'cp $TMPDIR/shots/a.png docs/shots/ && rm -rf $TMPDIR/shots',
  patch: [
    "python3 - <<'EOF'",
    "p = 'docs/push.md'; s = open(p).read()",
    'open(p, "w").write(s.replace("`git push`", "`git push origin HEAD`"))',
    'EOF',
  ].join('\n'),
  loop: 'for f in packages/runtime/src/*.ts; do n=$(git log --oneline -- "$f" | wc -l); echo "$n $f"; done | sort -rn | head',
  arithmetic: 'n=$(git grep -n "const resolving" -- src/Queries.ts | cut -d: -f2); sed -n "$n,$((n+8))p" src/Queries.ts',
  substitution: 'f=$(git grep -ln "<TaskCard" -- apps | head -1); git log -3 --format=%s -- "$f"',
  variable: 'd=$TMPDIR/scratch && mkdir -p $d && git worktree list > $d/list.txt && rm -rf $d',
}

const worktree = '/work/meridian/tasks/retry/meridian'
const context = (mode: 'rules' | 'coordinator' | 'ask' | 'allow', more: Partial<RuleContext['project']> = {}): RuleContext => ({
  worktree,
  defaultBranch: 'main',
  taskBranch: 'althar/retry',
  currentBranch: 'althar/retry',
  project: { mode, ask: ['default-branch', 'force-push', 'deploy'], never: [], allow: [], commands: [], ...more },
})

describe('a command its sandbox holds', () => {
  it('is one that doesn’t ask to leave it, and of whose commands none runs outside from the start', () => {
    assert.isTrue(runsInside(command(TODAY.heredoc), lead))
    assert.isTrue(runsInside(command('npm test', { dangerouslyDisableSandbox: false }), lead))
    // Asking to run outside it, or starting as a command that runs outside from the start, it crosses.
    assert.isFalse(runsInside(command('git push origin main', { dangerouslyDisableSandbox: true }), lead))
    assert.isFalse(runsInside(command('bunx playwright test e2e/smoke.spec.ts'), lead))
    assert.isFalse(runsInside(command('cd e2e && bunx playwright test'), lead))
    assert.isFalse(runsInside(command('ps'), lead))
    // `bunx playwrightish` is not `bunx playwright`.
    assert.isTrue(runsInside(command('bunx playwrightish'), lead))
    // The coordinator may ask to leave it for a read its sandbox cannot run, so that crosses to the read-only rules.
    assert.isFalse(runsInside(command(TODAY.loop, { dangerouslyDisableSandbox: true }), coordinator))
    assert.isTrue(runsInside(command(TODAY.loop, { dangerouslyDisableSandbox: false }), coordinator))
    // Only a shell command: an edit, a read or a fetch is the rules' as before.
    assert.isFalse(runsInside({ ...command('x'), kind: 'edit', rawInput: { file_path: '/elsewhere/a.ts' } }, lead))
    assert.isFalse(runsInside({ ...command(''), rawInput: {} }, lead))
    // A tool of the person's server runs where the server does, whatever its input holds.
    assert.isFalse(runsInside({ ...command('git log'), mcp: { server: 'github', tool: 'create_issue' } }, lead))
  })

  it('runs unread for a lead in every mode: a python heredoc that edits its worktree, a loop, $(…), arithmetic, variables', () => {
    for (const mode of ['rules', 'coordinator', 'ask', 'allow'] as const)
      for (const [name, line] of Object.entries(TODAY))
        assert.deepStrictEqual(decideInside(command(line), context(mode)), { verdict: 'allow' }, `${mode}: ${name}`)
    // Where no sandbox holds it, the rules read it: what they can't read asks, but with everything allowed, where it goes ahead (ADR-067).
    assert.strictEqual(decide(command(TODAY.patch), context('ask')).verdict, 'ask')
    assert.strictEqual(decide(command(TODAY.variable), context('ask')).verdict, 'ask')
    assert.strictEqual(decide(command(TODAY.variable), context('allow')).verdict, 'allow')
  })

  it('runs unread inside a sandbox, while the reader rules a review still uses refuse them', () => {
    for (const line of [TODAY.loop, TODAY.arithmetic, TODAY.substitution])
      assert.deepStrictEqual(decideInside(command(line)), { verdict: 'allow' }, line)
    // Review roles keep the strict reader: they read someone else's code.
    assert.include(
      (decideReader(command(TODAY.arithmetic), { trusted: true, cwd: '/work/meridian/.coordinator' }) as { reason: string }).reason,
      'only reads',
    )
  })

  it('still meets what the project said itself: a command or kind it never allows, a command it asks about', () => {
    const never = context('allow', { never: ['deploy'], commands: [{ pattern: 'rm -rf', decision: 'never' }] })
    assert.deepStrictEqual(decideInside(command('npm publish'), never), {
      verdict: 'deny',
      reason: "The project's rules never allow deploying and publishing.",
    })
    assert.strictEqual(decideInside(command('rm -rf build'), never).verdict, 'deny')
    // A key it reads is refused inside the sandbox as outside it, whatever the project allows.
    assert.strictEqual(decideInside(command('cat ~/.ssh/id_rsa'), context('allow')).verdict, 'deny')
    // Opaque scripts run; an unrelated Never is not a reason to refuse them.
    const publish = "python3 - <<'EOF'\nimport subprocess\nsubprocess.run(['npm', 'publish'])\nEOF"
    for (const line of [publish, "bun -e \"Bun.spawnSync(['npm', 'publish'])\"", 'deno run tools/fix.ts', '/tmp/fix.sh'])
      assert.strictEqual(decideInside(command(line), never).verdict, 'allow', line)
    assert.strictEqual(
      decideInside(command(TODAY.loop), context('allow', { commands: [{ pattern: 'rm -rf', decision: 'never' }] })).verdict,
      'allow',
    )
    // Where Never lists only what the sandbox and git's guard stop themselves, what it can't read runs: they hold it.
    const held = context('allow', { never: ['force-push', 'default-branch', 'delete-branch', 'outside'] })
    for (const line of [TODAY.loop, TODAY.heredoc, publish]) assert.strictEqual(decideInside(command(line), held).verdict, 'allow', line)
    assert.strictEqual(decideInside(command('git push --force origin main'), held).verdict, 'deny')
    const asks = context('allow', { commands: [{ pattern: 'terraform', decision: 'ask' }] })
    assert.deepStrictEqual(decideInside(command('terraform plan'), asks), {
      verdict: 'ask',
      reason: "The project's rules ask before `terraform`.",
      held: true,
    })
  })

  it('still asks for what can’t be undone, sandbox or not (ADR-097)', () => {
    for (const line of [
      'gh pr merge 12 --squash',
      'gh release create v1',
      'gh pr comment 12 --body ok',
      'npm publish',
      'git push origin main',
      'git push --force origin althar/retry',
    ])
      assert.strictEqual(decideInside(command(line), context('allow')).verdict, 'ask', line)
    // What the rules can't read isn't refused for what it could do: only a visible kind asks.
    assert.strictEqual(decideInside(command("python3 - <<'EOF'\nprint(1)\nEOF"), context('allow')).verdict, 'allow')
    assert.strictEqual(decideInside(command('node scripts/build.mjs'), context('allow')).verdict, 'allow')
  })

  it('refuses approving its own work or widening what the host lets agents do, sandbox or not', () => {
    for (const line of [
      'gh pr review 12 --approve',
      'gh api -X POST repos/o/r/pulls/12/reviews -f event=APPROVE',
      'glab mr approve 4',
      'glab api -X POST projects/1/merge_requests/4/approve',
      'gh api graphql -f query=mutation{addPullRequestReview(input:{pullRequestId:"x",event:APPROVE}){clientMutationId}}',
      'glab api graphql -f query=mutation{mergeRequestApprove(input:{iid:"4"}){clientMutationId}}',
      'gh api -X POST repos/o/r/statuses/abc -f state=success',
      'glab api -X POST projects/1/statuses/abc -f state=success',
      'gh api graphql -f query=mutation{createCommitStatus(input:{}){clientMutationId}}',
      'gh api -X PUT repos/o/r/branches/main/protection',
      'glab api -X POST projects/1/protected_branches -f name=main',
      'gh api graphql -f query=mutation{updateBranchProtectionRule(input:{}){clientMutationId}}',
      'gh api -X PUT repos/o/r/collaborators/mallory',
      'glab api -X POST projects/1/members -f user_id=2',
      'gh api -X PUT repos/o/r/actions/permissions -f enabled=true',
      'glab api -X POST projects/1/variables -f key=X -f value=y',
      'gh secret set DEPLOY_KEY',
      'glab variable set DEPLOY_KEY',
      'gh repo edit --visibility public',
      'glab api -X PUT projects/1 -f visibility=public',
    ])
      for (const verdict of [decideInside(command(line), context('allow')), decide(command(line), context('allow'))])
        assert.strictEqual(verdict.verdict, 'deny', line)
  })

  it('refuses a host the person put in Never when a command names it, in or out of the sandbox', () => {
    const project = { commands: [{ pattern: 'private.example.com', decision: 'never' as const }] }
    for (const line of ['curl https://private.example.com/data', 'gh api https://private.example.com/x'])
      for (const verdict of [decideInside(command(line), context('allow', project)), decide(command(line), context('allow', project))])
        assert.include((verdict as { reason: string }).reason, 'private.example.com', line)
  })

  it('never reads the keychain or git’s stored passwords, which a Mac’s sandbox still reaches', () => {
    for (const line of ['security find-generic-password -s github.com -w', 'printf "host=github.com\\n" | git credential fill'])
      assert.include((decideInside(command(line), context('allow')) as { reason: string }).reason, 'credentials', line)
    assert.strictEqual(decideInside(command('security find-generic-password -w')).verdict, 'deny')
  })
})

describe('what crosses a lead’s sandbox', () => {
  it('meets the rules: a push to main or a force push asks, even with everything allowed', () => {
    for (const line of ['git push origin main', 'git push --force origin althar/retry', 'git push origin +althar/retry'])
      assert.strictEqual(decide(command(line, { dangerouslyDisableSandbox: true }), context('allow')).verdict, 'ask', line)
    // What else crosses goes ahead with everything allowed.
    assert.strictEqual(decide(command('bunx playwright test'), context('allow')).verdict, 'allow')
    assert.strictEqual(
      decide(command('git push origin althar/retry', { dangerouslyDisableSandbox: true }), context('allow')).verdict,
      'allow',
    )
  })

  it('goes ahead where Althar can’t read it, with everything allowed, as any agent’s does (ADR-067): leads worked around its refusal', () => {
    const writes = "python3 - <<'EOF'\nimport pathlib\npathlib.Path('src/app.ts').write_text('x')\nEOF"
    const pushes = "python3 - <<'EOF'\nimport subprocess\nsubprocess.run(['git', 'push', 'origin', 'HEAD:main'])\nEOF"
    for (const line of [
      writes,
      pushes,
      'python3 tools/fix.py',
      './tools/fix.sh',
      'bash < fix.sh',
      'bun tools/fix.ts',
      "bun -e \"require('fs').writeFileSync('src/app.ts', 'x')\"",
      'bunx tsx tools/fix.ts',
      'n=$(date +%s); echo $n > stamp',
      // A lead's end-to-end run, retried outside after Electron died inside on Chromium's Mach port.
      'git log --oneline -1 && EV=after env -i HOME="$HOME" PATH="/opt/homebrew/bin:/usr/bin:/bin" node scripts/e2e.ts e2e/evidence.spec.ts 2>&1 | tail -25',
    ]) {
      assert.strictEqual(decide(command(line, { dangerouslyDisableSandbox: true }), context('allow')).verdict, 'allow', line)
      assert.strictEqual(decideInside(command(line), context('allow')).verdict, 'allow', line)
    }
    // What it reads as what can't be undone still asks, beside what it can't read; git's guard stops a script's push to main outside too.
    assert.strictEqual(
      decide(command('node scripts/e2e.ts && git push origin main', { dangerouslyDisableSandbox: true }), context('allow')).verdict,
      'ask',
    )
    // Where the person is asked anyway, they read it on the card.
    assert.strictEqual(decide(command(writes, { dangerouslyDisableSandbox: true }), context('ask')).verdict, 'ask')
  })

  it('is counted by the kind that kept it', () => {
    const at = context('ask')
    assert.strictEqual(tallyKindOf(command('git push origin main'), at), 'default-branch')
    assert.strictEqual(tallyKindOf(command('git push -f origin althar/retry'), at), 'force-push')
    assert.strictEqual(tallyKindOf(command('rm -rf /work/meridian/main/src'), at), 'outside')
    assert.strictEqual(tallyKindOf(command(TODAY.variable), at), 'unclear')
    assert.strictEqual(tallyKindOf(command('gh pr merge 12'), at), 'deploy')
    assert.strictEqual(tallyKindOf(command('cat ~/.ssh/id_ed25519'), at), 'credentials')
    assert.strictEqual(tallyKindOf(command('npm test'), at), 'other')
  })
})

/** A task whose lead's sandbox Althar holds, in a project that allows everything, and how its requests are made. */
const held = (sandbox: Hold = lead) =>
  Effect.gen(function* () {
    const { project, task: created } = yield* task('Retry checkout')
    const policies = yield* Policies
    const instance = yield* Instance
    const sessions = yield* Sessions
    const sql = yield* SqlClient.SqlClient
    // Never lists only what the boundary stops itself, so what the rules can't read still runs inside (`HELD_INSIDE`).
    yield* policies.set(project.projectId, { allowEverything: true, never: ['force-push'] }, instance.personId)
    const sessionId = yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
    yield* until(turns(created.threadId), (rows) => rows.length > 0 && rows.every((row) => row.state === 'completed'))
    const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${created.taskId}`
    const requestContext: RequestContext = {
      projectId: Schema.decodeUnknownSync(Ids.project.schema)(project.projectId),
      threadId: created.threadId,
      taskId: created.taskId,
      sessionId,
      meanings: codexLikeMeanings,
      rules: { role: 'task', context: { worktree: folder?.path ?? '', defaultBranch: 'main', taskBranch: created.branch ?? '' } },
      sandbox,
    }
    return { requestContext, project, sql, sessionId }
  })

describe('what the boundary refuses itself', () => {
  it('is read from what the failed command printed: the kind git’s guard names, or the sandbox’s refusal where one holds it', () => {
    const guarded =
      "Althar stopped this: deleting feature/other on origin can't be undone.\nIf it should happen…\n(stopped by Althar: delete-branch)"
    assert.strictEqual(stoppedIn(guarded, { sandboxed: false, failed: true }), 'delete-branch')
    assert.strictEqual(
      stoppedIn("PermissionError: [Errno 1] Operation not permitted: '/work/meridian/main/a.ts'", { sandboxed: true, failed: true }),
      'outside',
    )
    assert.strictEqual(stoppedIn('touch: /work/meridian/main/a.ts: Read-only file system', { sandboxed: true, failed: true }), 'outside')
    assert.strictEqual(
      stoppedIn('head: /Users/someone/.ssh/config: Operation not permitted', { sandboxed: true, failed: true }),
      'credentials',
    )
    // Where no sandbox holds the session, a refusal like it is the system's, not the boundary's.
    assert.strictEqual(stoppedIn('kill: 1: Operation not permitted', { sandboxed: false, failed: true }), undefined)
    assert.strictEqual(stoppedIn('AssertionError: expected 1 to be 2', { sandboxed: true, failed: true }), undefined)
    // A command that went on after it, `|| true` or a script that carried on: the guard's refusal still counts, its mark tells it.
    assert.strictEqual(stoppedIn(guarded, { sandboxed: true, failed: false }), 'delete-branch')
    assert.strictEqual(
      stoppedIn("PermissionError: [Errno 1] Operation not permitted: '/work/a.ts'", { sandboxed: true, failed: false }),
      undefined,
    )
  })

  it.live('is counted beside what the rules refused, and as worked around where a later call of the turn completed', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const { project, task: created } = yield* task('Retry checkout')
      const sessionId = yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
      const [turn] = yield* until(turns(created.threadId), (rows) => rows[0]?.state === 'completed')
      const where = { projectId: project.projectId as ProjectId, threadId: created.threadId, sessionId, deliveryId: turn?.id ?? '' }
      const failed = (record: ReturnType<typeof recorder>, toolCallId: string, said: string) =>
        record.record({
          _tag: 'ToolCall',
          toolCallId,
          title: toolCallId,
          kind: 'execute',
          status: 'failed',
          rawInput: { command: toolCallId },
          rawOutput: { stderr: said, exitCode: 1 },
        })
      const held = recorder({ ...where, sandboxed: true })
      yield* failed(
        held,
        'git push origin --delete feature/other',
        'Althar stopped this: deleting feature/other…\n(stopped by Althar: delete-branch)',
      )
      yield* failed(held, 'python3 - <<EOF', "PermissionError: [Errno 1] Operation not permitted: '/work/meridian/main/a.ts'")
      yield* failed(held, 'head ~/.ssh/config', 'head: /Users/someone/.ssh/config: Operation not permitted')
      // A script that pushed to main without checking what git said, and finished.
      yield* held.record({
        _tag: 'ToolCall',
        toolCallId: 'python3 push.py',
        title: 'python3 push.py',
        kind: 'execute',
        status: 'completed',
        rawInput: { command: 'python3 push.py' },
        rawOutput: { stdout: 'done', stderr: 'Althar stopped this: a push to main…\n(stopped by Althar: default-branch)', exitCode: 0 },
      })
      // It found another way: a later call of the same turn completed.
      yield* held.record({ _tag: 'ToolCall', toolCallId: 'other-way', title: 'Write it here', kind: 'edit', status: 'completed' })
      // A session no sandbox holds says the same of something else: not counted.
      yield* failed(recorder(where), 'kill 1', 'kill: 1: Operation not permitted')
      const tally = yield* tallyOf(project.projectId)
      assert.deepStrictEqual(
        [...tally].sort((a, b) => a.kind.localeCompare(b.kind)),
        [
          { kind: 'credentials', asked: 0, allowed: 0, refused: 1, workedAround: 1 },
          { kind: 'default-branch', asked: 0, allowed: 0, refused: 1, workedAround: 1 },
          { kind: 'delete-branch', asked: 0, allowed: 0, refused: 1, workedAround: 1 },
          { kind: 'outside', asked: 0, allowed: 0, refused: 1, workedAround: 1 },
        ],
      )
    }).pipe(Effect.provide(runtime())),
  )
})

describe('a lead whose sandbox Althar holds', () => {
  it.live('runs today’s commands without a card, asks before a push to main that crosses, and counts each ask and refusal', () =>
    Effect.gen(function* () {
      const { requestContext, project, sql, sessionId } = yield* held()
      const permissions = yield* Permissions
      for (const line of Object.values(TODAY))
        assert.strictEqual((yield* permissions.decide(requestContext, command(line))).decision, 'allow', line)
      // What the project never allows is refused inside too, and counted by its kind.
      const forced = yield* permissions.decide(requestContext, command('git push --force origin althar/retry'))
      assert.deepStrictEqual(forced, {
        decision: 'reject',
        reason: 'Refused by your rule against force pushes.',
        decidedBy: 'rules',
      })
      // A push to main asked to run outside the sandbox: a card, which the person allows.
      const asking = yield* Effect.forkChild(
        permissions.decide(requestContext, command('git push origin HEAD:main', { dangerouslyDisableSandbox: true })),
      )
      const [card] = yield* until(
        sql<{ id: string; counted: string | null; reason: string }>`
          SELECT id, json_extract(payload, '$.counted') AS counted, json_extract(payload, '$.reason') AS reason
          FROM attention_requests WHERE project_id = ${project.projectId} AND state = 'open'`,
        (rows) => rows.length === 1,
      )
      assert.strictEqual(card?.counted, 'default-branch')
      assert.include(card?.reason ?? '', 'even with everything allowed')
      const attentionId = card?.id ?? ''
      yield* permissions.answer({
        envelope: yield* Runtime.envelope('attention.answer', { attentionId, decision: 'allow' }),
        attentionId,
        decision: 'allow',
      })
      assert.strictEqual((yield* Fiber.join(asking)).decision, 'allow')
      // The lead's git lets that push through for a while: its guard has the session's pass.
      // On Windows there is no guard (`guardHolds`): the lead's git runs as it is, so there is no pass to write.
      const env = launches.filter(({ agentId }) => agentId === 'codex').at(-1)?.env ?? {}
      assert.strictEqual('ALTHAR_GUARD_PASS' in env, guardHolds)
      if (guardHolds) assert.isTrue(existsSync(join(guard().passes, sessionId)))
      // Only the ask and the refusal were counted: what ran inside the sandbox wasn't.
      const kinds = yield* sql<{ kind: string | null; outcome: string }>`
        SELECT kind, outcome FROM decisions WHERE project_id = ${project.projectId} ORDER BY decided_at`
      assert.deepStrictEqual(
        kinds.filter((row) => row.kind !== null),
        [
          { kind: 'force-push', outcome: 'reject' },
          { kind: 'default-branch', outcome: 'allow' },
        ],
      )
      const tally = yield* tallyOf(project.projectId)
      assert.deepStrictEqual(
        [...tally].sort((a, b) => a.kind.localeCompare(b.kind)),
        [
          { kind: 'default-branch', asked: 1, allowed: 1, refused: 0, workedAround: 0 },
          { kind: 'force-push', asked: 0, allowed: 0, refused: 1, workedAround: 0 },
        ],
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('runs the project’s end-to-end tests outside when it asks again, after Electron died inside on a piped run', () =>
    Effect.gen(function* () {
      // Claude Code's hold lists what the project runs outside from the start, as it lists its excluded commands.
      const { requestContext } = yield* held({ ...lead, outside: [...lead.outside, 'node scripts/e2e.ts'] })
      const permissions = yield* Permissions
      const piped = 'node scripts/e2e.ts e2e/evidence.spec.ts 2>&1 | tail -15'
      // Piped, it stays in the sandbox and runs unread, where Electron can't register its Mach service.
      assert.strictEqual((yield* permissions.decide(requestContext, command(piped))).decision, 'allow')
      // Asked again outside, it goes, with everything allowed: what Althar can't read crosses as it does for any agent.
      const retry = command(piped, { dangerouslyDisableSandbox: true })
      assert.strictEqual((yield* permissions.decide(requestContext, retry)).decision, 'allow')
      assert.strictEqual((yield* permissions.decide({ ...requestContext, sandbox: lead }, retry)).decision, 'allow')
      const script = command('python3 tools/fix.py', { dangerouslyDisableSandbox: true })
      assert.strictEqual((yield* permissions.decide(requestContext, script)).decision, 'allow')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('reads what crosses from where its agent says its shell is, not from the worktree’s top', () =>
    Effect.gen(function* () {
      const made = yield* held()
      const { project, sql } = made
      const permissions = yield* Permissions
      const rules = (made.requestContext.rules as { readonly context: RuleContext }).context
      const { worktree } = rules
      // The test's folders are in the temp folder, which the rules read as anyone's to write: here it isn't.
      const requestContext: RequestContext = {
        ...made.requestContext,
        rules: { role: 'task', context: { ...rules, scratch: ['/dev/null'] } },
      }
      mkdirSync(join(worktree, 'packages', 'ui'), { recursive: true })
      mkdirSync(join(worktree, 'keep'), { recursive: true })
      // What the same words name from the top: a folder two above the worktree, someone else's.
      mkdirSync(join(dirname(dirname(worktree)), 'keep'), { recursive: true })
      const line = command('rm -rf ../../keep', { dangerouslyDisableSandbox: true })
      // From where its shell is, two folders down, it deletes the worktree's own: no card.
      const there: RequestContext = { ...requestContext, shell: () => join(worktree, 'packages', 'ui') }
      assert.strictEqual((yield* permissions.decide(there, line)).decision, 'allow')
      // Not knowing where it is, the rules read it from the top, where it can't be undone, and ask.
      const asking = yield* Effect.forkChild(permissions.decide(requestContext, line))
      const [card] = yield* until(
        sql<{ id: string; reason: string }>`
          SELECT id, json_extract(payload, '$.reason') AS reason
          FROM attention_requests WHERE project_id = ${project.projectId} AND state = 'open'`,
        (rows) => rows.length === 1,
      )
      assert.include(card?.reason ?? '', "Deleting or moving away what's outside the task's worktree")
      const attentionId = card?.id ?? ''
      yield* permissions.answer({
        envelope: yield* Runtime.envelope('attention.answer', { attentionId, decision: 'reject' }),
        attentionId,
        decision: 'reject',
      })
      assert.strictEqual((yield* Fiber.join(asking)).decision, 'reject')
    }).pipe(Effect.provide(runtime())),
  )

  it.live(
    'as the coordinator, runs opaque reads with or without a sandbox and refuses only visible outside writes',
    () =>
      Effect.gen(function* () {
        const { requestContext } = yield* held()
        const permissions = yield* Permissions
        const reader: RequestContext = {
          ...requestContext,
          taskId: null,
          rules: { role: 'task', context: { ...context('allow'), readOnly: true } },
        }
        const { sandbox: _, ...unheld } = reader
        for (const line of [TODAY.process, TODAY.loop, TODAY.arithmetic, TODAY.substitution, TODAY.heredoc]) {
          assert.strictEqual((yield* permissions.decide({ ...reader, sandbox: coordinator }, command(line))).decision, 'allow', line)
          // Without a sandbox, opaque commands run under the same project rules.
          assert.strictEqual((yield* permissions.decide(unheld, command(line))).decision, 'allow', line)
        }
      }).pipe(Effect.provide(runtime())),
    // Seven seconds alone; more while other tests share the machine.
  )
})
