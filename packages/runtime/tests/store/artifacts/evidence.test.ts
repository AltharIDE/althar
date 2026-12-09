import { mkdirSync, mkdtempSync, readdirSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { SCREENSHOT_PNG } from '@althar/provider-adapters/testing'
import { Ids, newId, type ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import {
  builtAsk,
  descriptionsIn,
  EVIDENCE_TEXT_KEPT,
  evidenceForReview,
  evidenceOf,
  findComputerCapture,
  saysNothing,
  taskShown,
  textKept,
  unverifiedIn,
} from '../../../src/store/artifacts/evidence'
import { keepPicture, PICTURE_KEPT } from '../../../src/store/artifacts/handed'
import { Queries } from '../../../src/read/queries/queries'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { addItem } from '../../../src/store/threads/threads'
import { callTool, runtime, task } from '../../support/support'

/*
 * What a lead shows of its work as it finishes (finish_step's evidence): a
 * screenshot from its worktree, kept as a picture an agent hands back is; a
 * command with its exit and the end of what it printed; text; and what it
 * couldn't show. What can't be kept is refused with what to do about it.
 */

const started = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const { project, task: made } = yield* task('Show a retry')
  const lead: ToolAccess = { role: 'lead', projectId: project.projectId, threadId: made.threadId, sessionId: 'none', taskId: made.taskId }
  const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${made.taskId}`
  return { lead, threadId: made.threadId, worktree: folder?.path ?? '' }
})

const kept = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [item] = yield* sql<{ content: string }>`
      SELECT content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'step_result' ORDER BY sequence DESC LIMIT 1`
    return JSON.parse(item?.content ?? '{}') as {
      evidence?: ReadonlyArray<Record<string, unknown>>
      unverified?: ReadonlyArray<string>
      keptViews?: ReadonlyArray<string>
    }
  })

describe('the evidence a lead hands', () => {
  it.live('uses a computer capture from this conversation as Outputs evidence', () =>
    Effect.gen(function* () {
      const { lead, threadId } = yield* started
      const id = yield* newId(Ids.threadItem)
      const projectId = lead.projectId as ProjectId
      const picture = yield* keepPicture(
        { projectId, itemId: id, folders: [] },
        Buffer.from(SCREENSHOT_PNG, 'base64'),
        'image/png',
        'Desktop',
      )
      yield* addItem({ projectId, threadId }, 'pictures', { pictures: [{ caption: 'Desktop', picture }], source: 'computer' }, { id })
      const evidence = [{ kind: 'screenshot' as const, caption: 'The desktop result', computer_capture: id, view: 'Desktop' }]
      const other = yield* Effect.flip(findComputerCapture('other-thread', id))
      assert.include(other.message, 'computer screenshot is unavailable')
      // A capture is a screenshot of its own: not a recording, and not a worktree picture as well.
      for (const wrong of [
        { kind: 'recording', caption: 'The desktop result', computer_capture: id },
        { kind: 'screenshot', caption: 'The desktop result', computer_capture: id, path: 'shots/after.png' },
      ])
        assert.include(
          yield* callTool(lead, 'finish_step', { built: 'A retry.', summary: 'Checked the desktop.', evidence: [wrong] }),
          'must name either a worktree picture or one computer screenshot captured in this task',
        )
      yield* callTool(lead, 'finish_step', { built: 'A retry.', summary: 'Checked the desktop.', evidence })
      const [shot] = (yield* kept(threadId)).evidence ?? []
      assert.match((shot?.picture as { sha256?: string } | undefined)?.sha256 ?? '', /^[0-9a-f]{64}$/)
      assert.isNull(shot?.path)
      assert.strictEqual(shot?.view, 'Desktop')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('keeps a screenshot from the worktree, a command, a note and what it couldn’t show', () =>
    Effect.gen(function* () {
      const { lead, threadId, worktree } = yield* started
      mkdirSync(join(worktree, 'shots'), { recursive: true })
      writeFileSync(join(worktree, 'shots', 'after.png'), Buffer.from(SCREENSHOT_PNG, 'base64'))
      const answer = yield* callTool(lead, 'finish_step', {
        built: 'A retry.',
        summary: 'Did it.',
        evidence: [
          { kind: 'screenshot', caption: ' The retry, after ', path: 'shots/after.png' },
          { kind: 'command', caption: 'Lint', command: 'bun run check', exit_code: 0, output: 'No issues.\n' },
          { kind: 'note', caption: 'Nothing else changed on screen' },
        ],
        unverified: ['Not tried on Windows', ' ', 'Not tried on Windows'],
      })
      assert.strictEqual(answer, 'Althar has your summary.')
      const { evidence, unverified } = yield* kept(threadId)
      const [shot, lint, note] = evidence ?? []
      assert.strictEqual(shot?.caption, 'The retry, after')
      assert.strictEqual(shot?.path, 'shots/after.png')
      assert.strictEqual(shot?.worktree, worktree)
      assert.match((shot?.picture as { sha256?: string } | undefined)?.sha256 ?? '', /^[0-9a-f]{64}$/)
      assert.deepStrictEqual(lint, {
        kind: 'command',
        caption: 'Lint',
        picture: null,
        path: null,
        worktree: null,
        command: 'bun run check',
        exit: 0,
        text: 'No issues.\n',
        dropped: 0,
      })
      assert.deepStrictEqual(note, {
        kind: 'note',
        caption: 'Nothing else changed on screen',
        picture: null,
        path: null,
        worktree: null,
        command: null,
        exit: null,
        text: null,
        dropped: 0,
      })
      assert.deepStrictEqual(unverified, ['Not tried on Windows'])
    }).pipe(Effect.provide(runtime())),
  )

  it.live(
    'keeps what each picture is: a view of the work as built by its name, or an option; and the views from before that still hold',
    () =>
      Effect.gen(function* () {
        const { lead, threadId, worktree } = yield* started
        writeFileSync(join(worktree, 'page.png'), Buffer.from(SCREENSHOT_PNG, 'base64'))
        yield* callTool(lead, 'finish_step', {
          built: 'A retry.',
          summary: 'Did it.',
          evidence: [
            { kind: 'screenshot', caption: 'The retry button', path: 'page.png', view: ' Retry button ' },
            { kind: 'screenshot', caption: 'B · A quieter retry', path: 'page.png', option: true },
            { kind: 'note', caption: 'No view for a note', view: 'Note', option: true },
          ],
          kept_views: ['Settings page', ' ', 'Settings page'],
        })
        const { evidence, keptViews } = yield* kept(threadId)
        assert.deepStrictEqual(
          evidence?.map((piece) => [piece.view, piece.option]),
          [
            ['Retry button', undefined],
            [undefined, true],
            [undefined, undefined],
          ],
        )
        assert.deepStrictEqual(keptViews, ['Settings page'])
        // As the window reads them.
        const [shown, option] = evidenceOf(evidence)
        assert.strictEqual(shown?.view, 'Retry button')
        assert.isTrue(option?.option)
      }).pipe(Effect.provide(runtime())),
  )

  it.live('refuses what it can’t keep, saying what to do', () =>
    Effect.gen(function* () {
      const { lead, worktree } = yield* started
      const finish = (evidence: ReadonlyArray<Record<string, unknown>>) =>
        callTool(lead, 'finish_step', { summary: 'Did it.', built: 'A hello.', evidence })
      assert.match(yield* finish([{ kind: 'note', caption: '  ' }]), /^Evidence 1 needs a caption/)
      assert.match(yield* finish([{ kind: 'screenshot', caption: 'After' }]), /give the picture’s path in the worktree/)
      assert.match(
        yield* finish([{ kind: 'screenshot', caption: 'After', path: 'nowhere.png' }]),
        /couldn’t find nowhere\.png in the task’s worktree/,
      )
      // A run is what ran and how it went: a claim of one with none of it is refused, saying where it belongs.
      assert.match(yield* finish([{ kind: 'command', caption: 'Tests' }]), /give what you ran in `command`, its `exit_code`/)
      assert.match(yield* finish([{ kind: 'test_run', caption: 'Tests passed' }]), /is a test run: .* belongs in `unverified`/)
      assert.match(
        yield* finish([{ kind: 'test_run', caption: 'Tests', command: 'bun test', exit_code: 0 }]),
        /what it printed in `output`/,
      )
      assert.match(yield* finish([{ kind: 'response', caption: '200' }]), /is a response: give what it said/)
      // A folder named as a picture is no picture.
      mkdirSync(join(worktree, 'shots.png'))
      assert.match(yield* finish([{ kind: 'screenshot', caption: 'After', path: 'shots.png' }]), /^shots\.png isn’t a file\.$/)
      // Not a picture the window draws.
      writeFileSync(join(worktree, 'clip.mp4'), 'not a picture')
      assert.match(yield* finish([{ kind: 'recording', caption: 'Clip', path: 'clip.mp4' }]), /isn’t a picture Althar shows/)
      // Nothing from outside the worktree, even through a link inside it.
      symlinkSync('/etc/hosts', join(worktree, 'hosts.png'))
      assert.match(yield* finish([{ kind: 'screenshot', caption: 'Hosts', path: 'hosts.png' }]), /couldn’t find hosts\.png/)
      assert.match(yield* finish([{ kind: 'screenshot', caption: 'Hosts', path: '/etc/hosts' }]), /couldn’t find \/etc\/hosts/)
      assert.match(yield* finish(Array.from({ length: 25 }, () => ({ kind: 'note', caption: 'x' }))), /keeps up to 24/)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('asks what the task built before it ends, and keeps it as the task’s summary', () =>
    Effect.gen(function* () {
      const { lead, threadId } = yield* started
      assert.strictEqual(yield* callTool(lead, 'finish_step', { summary: 'Did it.' }), builtAsk(false))
      assert.strictEqual(yield* callTool(lead, 'finish_step', { summary: 'Did it.', built: '  ' }), builtAsk(false))
      const built = 'A prototype of the retry screen. Open http://localhost:5173 to try it.'
      assert.strictEqual(yield* callTool(lead, 'finish_step', { summary: 'Did it.', built: ` ${built}\n` }), 'Althar has your summary.')
      assert.strictEqual((yield* taskShown(threadId)).built, built)
      // Read with a page that doesn't reach it, its thread still carries it, for the task's finished view.
      const snapshot = yield* (yield* Queries).thread(threadId, { limit: 0 })
      assert.isEmpty(snapshot.items)
      assert.deepStrictEqual(
        snapshot.reports.flatMap((item) => (item.kind === 'step_result' ? [item.content.built] : [])),
        [built],
      )
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime())))),
  )

  it('keeps the end of a long output, from a line', () => {
    const lines = Array.from({ length: 4000 }, (_, index) => `line ${index}`)
    const { text, dropped } = textKept(lines.join('\n'))
    assert.isAtMost(text.length, EVIDENCE_TEXT_KEPT)
    assert.isTrue(text.startsWith('line '))
    assert.isTrue(text.endsWith('line 3999'))
    assert.strictEqual(dropped + text.split('\n').length, 4000)
    assert.deepStrictEqual(textKept('short'), { text: 'short', dropped: 0 })
  })

  it('leaves out only a note that says nothing: blank, or "Nothing to show" over a line of why; any note of what it found is kept', () => {
    const note = (caption: string, text?: string) => ({ kind: 'note' as const, caption, ...(text === undefined ? {} : { text }) })
    // Nothing to show: kept, it would draw "What it checked · ✓ Nothing to show".
    assert.isTrue(saysNothing(note(' ', '')))
    assert.isTrue(saysNothing(note('')))
    assert.isTrue(saysNothing(note('Nothing to show', 'This was only a greeting, so nothing was changed or checked.')))
    assert.isTrue(saysNothing(note('No evidence to check')))
    assert.isTrue(saysNothing(note('There is nothing to verify here')))
    // What a read-only look found, on a task that changed nothing: kept, whatever its caption begins with.
    assert.isFalse(saysNothing(note('Where the retry backs off', 'Twice: in the client (client.ts:40) and in the queue.')))
    assert.isFalse(saysNothing(note('Nothing calls the old webhook', 'git grep finds no caller of sendWebhookV1 outside its tests.')))
    assert.isFalse(saysNothing(note('No tests cover the retry', 'retry.ts has no test file, and coverage shows 0% for it.')))
    assert.isFalse(saysNothing(note('Nothing to show', 'x'.repeat(400))))
    assert.isFalse(saysNothing({ kind: 'command', caption: 'Nothing to show', command: 'true', exit_code: 0, output: '' }))
  })
})

describe('the evidence a reviewer reads', () => {
  it.live('is written out where it can be read, each output with what ran and how it ended, and a picture too large said not kept', () =>
    Effect.gen(function* () {
      const { lead, threadId, worktree } = yield* started
      writeFileSync(join(worktree, 'after shot!.png'), Buffer.from(SCREENSHOT_PNG, 'base64'))
      // A picture larger than Althar keeps is named, but not kept.
      const huge = Buffer.alloc(PICTURE_KEPT + 1)
      Buffer.from(SCREENSHOT_PNG, 'base64').copy(huge)
      writeFileSync(join(worktree, 'huge.png'), huge)
      const output = Array.from({ length: 2000 }, (_, index) => `test ${index} ok`).join('\n')
      assert.strictEqual(
        yield* callTool(lead, 'finish_step', {
          built: 'A retry.',
          summary: 'Did it.',
          evidence: [
            { kind: 'screenshot', caption: 'After', path: 'after shot!.png' },
            { kind: 'test_run', caption: 'Tests', command: ' bun test ', exit_code: 1, output },
            { kind: 'log', caption: 'Server log', command: 'tail -n 1 server.log', text: 'listening on 5173' },
            { kind: 'screenshot', caption: 'Huge', path: join(worktree, 'huge.png') },
            { kind: 'note', caption: 'Looked the same on dark' },
          ],
          unverified: ['Not tried on Windows'],
        }),
        'Althar has your summary.',
      )
      const folder = join(mkdtempSync(join(tmpdir(), 'althar-review-evidence-')), 'evidence')
      const said = yield* evidenceForReview(threadId, folder)
      assert.strictEqual(
        said,
        [
          "The lead's evidence, each picture and output where you can read it:",
          `- screenshot: After: ${join(folder, '1-after-shot-.png')}`,
          `- test run: Tests (\`bun test\`, exit 1): ${join(folder, '2-test_run.txt')}`,
          `- log: Server log (\`tail -n 1 server.log\`): ${join(folder, '3-log.txt')}`,
          '- screenshot: Huge (not kept)',
          '- note: Looked the same on dark',
          '',
          "What it says it couldn't show:\n- Not tried on Windows",
        ].join('\n'),
      )
      assert.sameMembers(readdirSync(folder), ['1-after-shot-.png', '2-test_run.txt', '3-log.txt'])
      const run = readFileSync(join(folder, '2-test_run.txt'), 'utf8').split('\n')
      assert.strictEqual(run[0], '$ bun test')
      assert.match(run[1] ?? '', /^\(\d+ earlier lines weren't kept\)$/)
      assert.strictEqual(run.at(-2), 'test 1999 ok')
      assert.strictEqual(run.at(-1), '(exit 1)')
      assert.strictEqual(readFileSync(join(folder, '3-log.txt'), 'utf8'), '$ tail -n 1 server.log\nlistening on 5173')
      // A reviewer that may run on the task's worker, which can't open what is written here: each output in the brief itself,
      // and a picture said to be on the workspace.
      const away = yield* evidenceForReview(threadId, folder, true)
      assert.include(
        away,
        `- screenshot: After: ${join(folder, '1-after-shot-.png')}, on the workspace (where you run on the task's worker, you can't open it)`,
      )
      assert.include(away, '- log: Server log (`tail -n 1 server.log`):\n\n```\n$ tail -n 1 server.log\nlistening on 5173\n```\n')
      assert.include(away, 'test 1999 ok\n(exit 1)\n```')
      assert.notInclude(away, join(folder, '2-test_run.txt'))
    }).pipe(Effect.provide(runtime())),
  )

  it.live('says the lead handed none, and lists nothing it couldn’t show, and leaves no folder behind from before', () =>
    Effect.gen(function* () {
      const { threadId } = yield* started
      const folder = join(mkdtempSync(join(tmpdir(), 'althar-review-evidence-')), 'evidence')
      mkdirSync(folder)
      writeFileSync(join(folder, 'stale.txt'), 'from an earlier review')
      assert.strictEqual(yield* evidenceForReview(threadId, folder), "The lead handed no evidence.\n\nIt lists nothing it couldn't show.")
      assert.throws(() => readdirSync(folder))
    }).pipe(Effect.provide(runtime())),
  )
})

describe('evidence as a step’s record keeps it', () => {
  it('reads only the pieces it knows, with a caption, and the rest as nothing', () => {
    assert.deepStrictEqual(
      evidenceOf([
        { kind: 'command', caption: 'Lint', command: 'bun run check', exit: 0, text: 'ok', dropped: 3, picture: null },
        { kind: 'video', caption: 'Unknown kind' },
        { kind: 'note', caption: '' },
        'not a piece',
        ['nor this'],
        { kind: 'note', caption: 'Plain', command: '', exit: '0', text: 7 },
      ]),
      [
        { kind: 'command', caption: 'Lint', picture: null, command: 'bun run check', exit: 0, text: 'ok', dropped: 3 },
        { kind: 'note', caption: 'Plain', picture: null, command: null, exit: null, text: null, dropped: 0 },
      ],
    )
    assert.deepStrictEqual(evidenceOf('nothing'), [])
    assert.deepStrictEqual(unverifiedIn(['Not on Windows', '', 3]), ['Not on Windows'])
    assert.isNull(unverifiedIn('Not on Windows'))
    assert.deepStrictEqual(descriptionsIn({ api: 'Adds a retry.', web: '  ', docs: 3 }), { descriptions: { api: 'Adds a retry.' } })
    assert.deepStrictEqual(descriptionsIn({ api: ' ' }), {})
    assert.deepStrictEqual(descriptionsIn(['Adds a retry.']), {})
    assert.deepStrictEqual(descriptionsIn(null), {})
  })

  it('keeps the end of one long line whole where no line starts in what it keeps', () => {
    const long = 'x'.repeat(EVIDENCE_TEXT_KEPT + 50)
    assert.deepStrictEqual(textKept(long), { text: 'x'.repeat(EVIDENCE_TEXT_KEPT), dropped: 0 })
    // Where the only line break is the last character, it keeps from where it cut.
    const ending = `${'y'.repeat(EVIDENCE_TEXT_KEPT + 50)}\n`
    assert.strictEqual(textKept(ending).text.length, EVIDENCE_TEXT_KEPT)
  })
})
