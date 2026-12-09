import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

spec = importlib.util.spec_from_file_location('measures', '.github/scripts/measures.py')
measures = importlib.util.module_from_spec(spec)
spec.loader.exec_module(measures)

SCRIPT = os.path.abspath('.github/scripts/measures.py')
FOLDERS = []


def tearDownModule():
    for folder in FOLDERS:
        shutil.rmtree(folder, ignore_errors=True)


class Tree:
    """A repository with a small runtime: its sources and tests, as a test writes them."""

    def __init__(self, files):
        self.root = tempfile.mkdtemp()
        FOLDERS.append(self.root)
        for path, text in files.items():
            os.makedirs(os.path.dirname(os.path.join(self.root, path)), exist_ok=True)
            with open(os.path.join(self.root, path), 'w', encoding='utf-8') as handle:
                handle.write(text)

    def count(self):
        return {name: value for name, (value, _) in measures.count(measures.Tree(self.root)).items()}


RUNTIME = {
    # Tasks and Runs import each other; with Queries, which imports Tasks back, they are one cycle of three.
    'packages/runtime/src/Tasks.ts': "import { run } from './Runs'\nexport const task = 1",
    'packages/runtime/src/Runs.ts': "import { query } from './Queries.ts'\nexport { task } from './Tasks'",
    'packages/runtime/src/Queries.ts': "import { task } from './Tasks'\nexport const query = 1",
    # Words and Cards only import each other's types: no cycle.
    'packages/runtime/src/words.ts': "import type { Card } from './cards'\nexport const said = 1",
    'packages/runtime/src/cards.ts': "import type { said } from './words'\nimport { tool } from './tools'",
    'packages/runtime/src/tools/index.ts': "import { said } from '../words'\nexport const tool = 1",
    'packages/runtime/src/hosts.ts': "\n".join([
        "if (host.product === 'github') x()",
        "if ('gitlab' !== product) y()",
        "switch (product) { case 'bitbucket': z() }",
        "const named = 'github'",
        "if (agent === 'claude-code' || definition.native === 'copilot') a()",
        "if (agentId === 'codex-mini') b()",
    ]),
    'packages/runtime/src/store.ts': "\n".join([
        "sql`SELECT json_extract(output, '$.summary') FROM node_attempts WHERE JSON_EXTRACT(input, '$.a') = 1`",
        "yield* change('node_attempts', id, { state: 'running', startedAt })",
        "yield* change('node_attempts', id, { output: JSON.stringify({ state }) })",
        "yield* move(nodeAttemptLifecycle, 'node_attempts', id, { to: 'held', set: { holdReason }, by })",
        "yield* move(issueChangeLifecycle, 'issue_changes', id, { from: 'pending', to: 'applying', by })",
        "yield* change('tasks', id, { state })",
        "yield* change('runs', id, { state: 'cancelled', endedAt: at })",
        "yield* change('runs', id, { parameters })",
        "yield* sql`UPDATE runs SET parameters = json_set(parameters, '$.ships.at', ${stop}) WHERE id = ${id}`",
        "yield* sql`UPDATE attention_requests SET state = 'withdrawn' WHERE task_id = ${id}`",
        "yield* sql`UPDATE tasks SET seen_at = ${at} WHERE id = ${id} AND state = 'open'`",
        "yield* change('external_links', id, { ...set, snapshot: JSON.stringify(seen) })",
        "yield* change('external_links', id, { listening: 0, updatedAt: at })",
        "yield* sql`UPDATE external_links SET snapshot = json_set(snapshot, '$.title', ${title}) WHERE id = ${id}`",
        "yield* change('task_plans', plan.id, { state: 'declined', startsAt: null, decidedAt: at })",
        "yield* change('task_plans', planId, { ...set(plan), ...placement })",
        "yield* move(planLifecycle, 'task_plans', planId, plan)",
        "yield* move(reviewDraftLifecycle, 'review_drafts', draftId, draft)",
        "yield* sql`UPDATE issue_drafts SET state = 'failed' WHERE id = ${id}`",
        "yield* change('issue_drafts', draftId, { title, updatedAt: at })",
    ]),
    # Two that write a ledger row's state, by a table given and by name; a lease renewed, and another table, don't count.
    'packages/runtime/src/api/workerWorkspace/store.ts': "\n".join([
        "const offer = db.prepare(`UPDATE ${table} SET state = 'offered', lease_until = ? WHERE worker_id = ?`)",
        "const renew = db.prepare(`UPDATE ${table} SET lease_until = ? WHERE id = ? AND state = 'claimed'`)",
        "const finish = db.prepare(`UPDATE agent_worker_run SET state = ?, exit_code = ? WHERE id = ?`)",
        "const leave = db.prepare('UPDATE worker_seen SET left_at = ? WHERE worker_id = ?')",
    ]),
    # Outside the ledger, a table given isn't one of its own.
    'packages/runtime/src/sweep.ts': "yield* sql`UPDATE ${table} SET state = 'done' WHERE id = ${id}`",
    'packages/runtime/src/store.test.ts': "import { task } from './Tasks'\nimport { query } from './Queries'",
    # Two forks of their own, one passed to pipe; the registry's own, and a loop started through it, don't count.
    'packages/runtime/src/loops.ts': "\n".join([
        "yield* Effect.forkScoped(Stream.runForEach(events, heard))",
        "yield* look.pipe(Effect.repeat(Schedule.spaced('1 second')), Effect.forkScoped)",
        "yield* background.every('Sweep', every, sweep)",
    ]),
    'packages/runtime/src/kit/background/background.ts': "return Effect.forkIn(work(loop), scope)",
    # Three listen on Live, one through the service itself and one a loop's queue; Live's own file, and a module that only
    # says, don't count.
    'packages/runtime/src/heard.ts': "\n".join([
        "const events = yield* live.subscribe",
        "yield* Stream.runForEach((yield* Live).events, heard)",
        "const listened = yield* live.listen",
        "yield* background.run('Heard', (loop) => loop.stream(listened, heard))",
        "yield* live.publish({ _tag: 'Connection', online })",
    ]),
    'packages/runtime/src/store/instance/live.ts': "subscribe: Effect.map(heard.listen, Stream.fromQueue),\nevents: live.events\nlisten: live.listen",
    # Two reads on the writer; one given to the readers, a loop started by name, and a read outside the queries don't count.
    'packages/runtime/src/read/queries/feed.ts': "\n".join([
        "changesSince: (after, limit) => run(changesSince(after, limit)),",
        "cursor: run(cursor),",
        "thread: (threadId) =>\n  run(\n    onReaders(thread(threadId)),\n  ),",
        "yield* (yield* Background).run('Queries.cards', (loop) => loop)",
    ]),
    'packages/runtime/src/Coordinator.ts': "yield* reading((taskId) => run(pullRequestsOf(taskId)))",
    'packages/runtime/tests/clock.test.ts': "\n".join([
        "it.live('waits a moment', () => Effect.gen(function* () { yield* Effect.sleep('10 millis') }))",
        "it.live.skipIf(windows)('runs git', () => run('git status'))",
        "it.effect('moves the clock', () => TestClock.adjust('1 hour'))",
        "it.live('sleeps by Node', async () => { await new Promise((done) => setTimeout(done, 5)) })",
    ]),
}

CLIENT = {
    # Four written by hand; the calls made from the contract, the spread, the comment and the string's words aren't.
    'apps/desktop/src/renderer/data/client.ts': "\n".join([
        "const contractCalls = (api: object): Calls => ({ getHome: () => settle(api.GetHome({})) })",
        "export const connect = async (): Promise<Client> => {",
        "  const written: Written = {",
        "    ...(connection === undefined ? {} : { connection }),",
        "    // Each key: as it is pressed (a bracket this comment doesn't close.",
        "    status: (options = {}) => settle(api.Status(options)),",
        "    answer: (input) =>",
        "      answerPermission === undefined",
        "        ? command((commandId) => api.Answer({ commandId, ...input }))",
        "        : answerPermission({ commandId: newCommandId(), ...input }),",
        "    behind: (start) => {",
        "      behindNow += 1",
        "      return { said: start() }",
        "    },",
        "    readCode: (threadId) => settle(api.ReadCode({ threadId, path: 'notes: a { left open' })),",
        "  }",
        "  return { ...contractCalls(api), ...written }",
        "}",
    ]),
}


WINDOW = {
    # The task's view takes the board's lanes, the project's card as a type, and Settings' page when it opens.
    'apps/desktop/src/renderer/features/task/TaskView.tsx': "\n".join([
        "import { lanes } from '../board/lanes'",
        "import type { Card } from '../project/Card'",
        "import { blocks } from '../../shared/blocks'",
        "import { graph } from './graph/graph'",
    ]),
    'apps/desktop/src/renderer/features/task/graph/graph.ts': "import { reveal } from '../reveal'\nconst open = () => import('../../settings/open')",
    # The board passes on a task's view model, and its test reaches into the task's: tests are apart.
    'apps/desktop/src/renderer/features/board/index.ts': "export { BoardView } from './BoardView'\nexport { useTask } from '../task/useTask'",
    'apps/desktop/src/renderer/features/board/board.test.ts': "import { useTask } from '../task/useTask'",
}


FAKE = {
    # What the runtime and the adapters say to an agent, a comment's words among them.
    'packages/runtime/src/briefs.ts': "const settling = `The review found:\\n\\n${found}\\n\\nSettle each: fix what holds.`",
    'packages/provider-adapters/src/refusals.ts': "// What the person declined, said back.\nconst said = `The person declined ${title}. Carry on without it.`",
    # Three reads of those words, by a regex and two searches; a marker, the test's own words and a string it says don't count.
    'packages/provider-adapters/src/testing/fakeAgent.ts': "\n".join([
        "if (text.includes('Settle each') || text.includes('[lead:finish]')) settle()",
        "const resumed = /The person declined|not allowed/.test(text)",
        "if (text.startsWith(\"Carry on without it\") && /\\bpush pls\\b/i.test(text)) push()",
        "const half = total / 2 / count",
        "await say('Settle each, as told.')",
    ]),
}


class Counts(unittest.TestCase):
    def test_counts_each_measure_over_the_tree(self):
        self.assertEqual(Tree({**RUNTIME, **WINDOW}).count(), {
            'runtime-cycle-files': 3,
            'runtime-largest-cycle': 3,
            'runtime-json-extract': 2,
            'runtime-code-host-names': 3,
            'runtime-agent-ids': 2,
            'runtime-live-sleeps': 2,
            'runtime-node-attempt-writers': 2,
            'runtime-attention-writers': 1,
            'runtime-task-writers': 1,
            'runtime-run-writers': 1,
            'runtime-link-snapshot-writers': 2,
            'runtime-plan-writers': 2,
            'runtime-review-draft-writers': 1,
            'runtime-issue-draft-writers': 1,
            'runtime-worker-ledger-writers': 2,
            'runtime-rows-made-by-hand': 0,
            'desktop-client-methods': 0,
            'desktop-cross-feature-imports': 4,
            'desktop-presses-that-wait': 0,
            'desktop-kinds-decided-by-hand': 0,
            'client-decisions-by-words': 0,
            'runtime-unnamed-forks': 2,
            'runtime-live-listeners': 3,
            'runtime-writer-reads': 2,
            'runtime-uncoded-errors': 0,
            'fake-agent-reads': 0,
            'structure-exempt-packages': 0,
        })

    def test_counts_a_row_with_a_lifecycle_made_by_hand(self):
        tree = {'packages/runtime/src/workflow/tasks/tasks.ts': "\n".join([
                    "yield* sql`INSERT INTO tasks ${sql.insert({ id, state: 'open' })}`",
                    "yield* sql`INSERT OR IGNORE INTO task_plans (id, state) VALUES (${id}, 'proposed')`",
                    "yield* sql`INSERT INTO external_links ${sql.insert(link)}`",
                    "yield* sql`INSERT INTO task_tags ${sql.insert(tag)}`"])}
        self.assertEqual(Tree({**RUNTIME, **tree}).count()['runtime-rows-made-by-hand'], 2)

    def test_counts_an_import_of_another_feature_that_goes_out_of_the_features_and_back(self):
        tree = {'apps/desktop/src/renderer/features/board/BoardView.tsx': "import { useTask } from '../../features/task/useTask'",
                'apps/desktop/src/renderer/features/board/own.ts': "import { lane } from '../../features/board/lanes'\nimport { keys } from '../../data/reads'"}
        self.assertEqual(Tree({**RUNTIME, **tree}).count()['desktop-cross-feature-imports'], 1)

    def test_counts_the_presses_the_window_lets_wait(self):
        tree = {'apps/desktop/src/renderer/features/board/Lane.tsx': "\n".join([
                    "{/* oxlint-disable-next-line althar/press-at-once -- the system's dialog, which opens at once */}",
                    "// oxlint-disable-next-line althar/press-at-once -- a form the host checks",
                    "// oxlint-disable-next-line althar/layers -- not a press"]),
                'apps/desktop/src/renderer/features/board/Lane.test.tsx': "// oxlint-disable-next-line althar/press-at-once -- a test's"}
        self.assertEqual(Tree({**RUNTIME, **tree}).count()['desktop-presses-that-wait'], 2)

    def test_counts_the_window_deciding_by_a_changes_kind(self):
        tree = {'apps/desktop/src/renderer/features/board/useBoard.ts': "\n".join([
                    "if (change.aggregateType === 'thread') return",
                    "const other = 'task' !== event?.aggregateType",
                    "if (KINDS.has(change.aggregateType)) refresh()",
                    "switch (change.aggregateType) {",
                    # Not decisions: a kind read, named or passed on.
                    "const { aggregateType } = change",
                    "send({ aggregateType: 'task', id })",
                    "return touches(change)"]),
                'apps/desktop/src/renderer/features/board/useBoard.test.ts': "expect(change.aggregateType === 'task').toBe(true)",
                'apps/desktop/src/renderer/features/board/Lane.stories.tsx': "if (change.aggregateType === 'task') return"}
        self.assertEqual(Tree({**RUNTIME, **tree}).count()['desktop-kinds-decided-by-hand'], 4)

    def test_counts_where_the_fake_agent_reads_althars_words(self):
        self.assertEqual(Tree({**RUNTIME, **FAKE}).count()['fake-agent-reads'], 3)

    def test_counts_the_errors_the_runtime_sends_with_no_code(self):
        tree = {
            # Of three reasons the person can put right, and two more it has words for, two have codes; a tag in a comment
            # of errorCodes.ts, or in its words, isn't one.
            'packages/runtime/src/store/words/words.ts': "\n".join([
                "export const expected = new Set([\n  'NotFound',\n  'TaskRefused',\n  'NotARepository',\n])",
                "switch (tag) { case 'SessionFailed': return summary\n case 'TurnInProgress': return 'Wait.'\n case 'ApiError': return said }",
            ]),
            'packages/runtime/src/kit/errors/errorCodes.ts': "\n".join([
                "switch (tag) { case 'NotFound': return {} }",
                "const BARE = ['TaskRefused'] as const",
                "// 'NotARepository' and 'SessionFailed' have none yet.",
                "const said = 'TurnInProgress'",
            ]),
            # Two made with none, a code only in words among them; one given its code, one made of one, and a comment's, don't count.
            'packages/runtime/src/api/workspace.ts': "\n".join([
                "return yield* new ApiError({ reason: 'Invalid', message: 'Say which (one).' })",
                "Effect.fail(new ApiError(code === undefined ? said : { ...said, code }))",
                "// A comment of a new ApiError( made otherwise.",
                "return yield* codedError({ _tag: 'Forbidden', why: 'admin' })",
                "const told = new ApiError({ reason: 'Other', message: 'Its code is wrong.' })",
            ]),
            # The desktop's own part of the workspace sends its errors too.
            'apps/desktop/src/runtime/phones.ts': "const failed = (message: string) => new ApiError({ reason: 'PhonesCantReach', message })",
            'apps/desktop/src/renderer/client.ts': "throw new ApiError({ reason: 'Unchanged', message: 'The window’s own.' })",
        }
        found = measures.count(measures.Tree(Tree(tree).root))
        self.assertEqual(found['runtime-uncoded-errors'], (6, {'made': 3, 'worded': 3}))

    def test_counts_where_a_client_decides_by_an_errors_words(self):
        tree = {
            # Four decided by what an error says: its reason, its why and its message, compared, searched and among a set.
            'apps/desktop/src/renderer/features/task/useTask.ts': "\n".join([
                "if (failure instanceof ApiError && failure.reason === 'PushRefused' && failure.why === 'behind') bringIn()",
                "if (read.isError && /too large/.test(read.error.message)) offer()",
                "const final = (error: ApiError) => FINAL.has(error.reason)",
                # By its code, a check of its type or of it being empty, and words as they are shown, don't count.
                "if (refusedAs(failure, 'PushRefused', 'behind')) bringIn()",
                "const said = typeof failed.message === 'string' && failed.message !== '' ? failed.message : ''",
            ]),
            # The command line's too; a test's are apart.
            'apps/cli/src/attachment/attachment.ts': "error instanceof ApiError && error.reason !== 'ConnectionClosed'",
            'apps/cli/src/attachment/attachment.test.ts': "if (failure.reason === 'SnapshotRequired') again()",
            # Five more: among a list, a reason taken out of the error, by another name, against a template or a constant,
            # and what a client says of it, searched.
            'apps/desktop/src/main/workspaces/pictures.ts': "\n".join([
                "if (['NotFound', 'Gone'].includes(failure.reason)) return null",
                "const { reason } = error",
                "if (reason === 'NotFound') return null",
                "if (e.why === `${kind}_gone` || cause.reason === NOT_FOUND) return null",
                "if (messageOf(failure).includes('too large')) offer()",
                # Its type and its emptiness, and a field of something else, aren't.
                "if (typeof e.message === 'string' && e.message !== '' && stuck.why === 'usage_limit') say()",
            ]),
        }
        self.assertEqual(Tree({**RUNTIME, **tree}).count()['client-decisions-by-words'], 10)

    def test_counts_the_packages_not_moved_into_folders(self):
        tree = {
            # Exempt, by its structure table or its layers table; or with no table at all.
            'packages/domain/package.json': '{}', 'packages/domain/src/index.ts': '',
            'packages/domain/structure.js': "export const structure = {\n  root: 'packages/domain/src',\n  exempt: true,\n}",
            'packages/runtime/package.json': '{}', 'packages/runtime/src/index.ts': '',
            'packages/runtime/layers.js': "export const layers = {\n  root: 'packages/runtime/src',\n  exempt: true,\n  layers: [],\n}",
            'apps/cli/package.json': '{}', 'apps/cli/src/main.ts': '',
            # Moved; a comment that says how a table is exempted; no package; no src/.
            'brand/package.json': '{}', 'brand/src/index.ts': '',
            'brand/structure.js': "/* Exempt with `exempt: true` until moved. */\nexport const structure = { root: 'brand/src', entries: [] }",
            'apps/worker/src/main.rs': '',
            'packages/notes/package.json': '{}',
        }
        found = measures.count(measures.Tree(Tree(tree).root))
        self.assertEqual(found['structure-exempt-packages'], (3, {'packages': ['packages/domain', 'packages/runtime', 'apps/cli']}))

    def test_counts_the_methods_the_desktop_client_writes_by_hand(self):
        self.assertEqual(Tree({**RUNTIME, **CLIENT}).count()['desktop-client-methods'], 4)

    def test_gives_each_cycles_size_and_each_kind_of_test(self):
        found = measures.count(measures.Tree(Tree({
            **RUNTIME,
            'packages/runtime/src/a.ts': "import { b } from './b'",
            'packages/runtime/src/b.ts': "import { a } from './a'",
        }).root))
        self.assertEqual(found['runtime-cycle-files'], (5, {'sizes': [3, 2]}))
        self.assertEqual(found['runtime-live-sleeps'], (2, {'it.live': 3, 'it.effect': 1}))

    def test_counts_nothing_in_an_empty_runtime(self):
        self.assertEqual(set(Tree({'README.md': '# Althar'}).count().values()), {0})


FILE = {'counted': {name: {'what': f'What {name} counts.', 'baseline': 3} for name in ('one', 'two')}}


def counts(**values):
    return {name: (value, {}) for name, value in values.items()}


class Check(unittest.TestCase):
    def test_passes_at_or_below_main(self):
        self.assertEqual(measures.check(counts(one=3, two=3), FILE, FILE), ([], []))

    def test_refuses_a_count_above_mains_baseline(self):
        problems, _ = measures.check(counts(one=4, two=3), FILE, FILE)
        self.assertEqual(problems, [measures.Problem('one', "one is 4 here, above main's 3: it may only fall. What one counts.")])

    def test_refuses_a_baseline_raised_from_mains(self):
        raised = {'counted': {**FILE['counted'], 'one': {'what': 'What one counts.', 'baseline': 5}}}
        problems, _ = measures.check(counts(one=4, two=3), raised, FILE)
        self.assertEqual([problem.measure for problem in problems], ['one'])
        self.assertIn("one is 4 here, above main's 3", problems[0].message)
        problems, _ = measures.check(counts(one=3, two=3), raised, FILE)
        self.assertEqual(problems, [measures.Problem('one', "one's baseline is raised here from main's 3 to 5: a baseline may only fall. Put back 3.")])

    def test_warns_of_a_count_below_its_baseline_and_lets_a_pull_request_lower_it(self):
        problems, warnings = measures.check(counts(one=2, two=3), FILE, FILE)
        self.assertEqual(problems, [])
        self.assertEqual([warning.measure for warning in warnings], ['one'])
        lowered = {'counted': {**FILE['counted'], 'one': {'what': 'What one counts.', 'baseline': 2}}}
        self.assertEqual(measures.check(counts(one=2, two=3), lowered, FILE), ([], []))

    def test_holds_a_tree_to_its_own_baselines_where_main_has_none(self):
        self.assertEqual(measures.check(counts(one=3, two=3), FILE, None), ([], []))
        problems, _ = measures.check(counts(one=4, two=3), FILE, None)
        self.assertEqual(problems, [measures.Problem('one', 'one is 4 here, above its baseline of 3: it may only fall. What one counts.')])

    def test_refuses_a_measure_with_no_baseline(self):
        problems, _ = measures.check(counts(one=3, two=3, three=0), FILE, FILE)
        self.assertEqual([problem.measure for problem in problems], ['three'])

    def test_updates_the_baselines_keeping_what_each_counts(self):
        updated = measures.update(json.loads(json.dumps(FILE)), {'one': (1, {'sizes': [1]}), 'two': (3, {}), 'three': (0, {})})
        self.assertEqual(updated['counted']['one'], {'what': 'What one counts.', 'baseline': 1, 'detail': {'sizes': [1]}})
        self.assertEqual(updated['counted']['three'], {'what': 'three', 'baseline': 0})


class Run(unittest.TestCase):
    """The script as CI runs it, in a repository whose main has a measures file."""

    def git(self, root, *args):
        subprocess.run(['git', '-c', 'user.name=CI', '-c', 'user.email=ci@example.com', *args], cwd=root, check=True, capture_output=True)

    def run_script(self, root, *args):
        return subprocess.run([sys.executable, SCRIPT, *args], cwd=root, capture_output=True, text=True)

    def test_refuses_on_a_rise_against_main_and_passes_once_it_falls(self):
        tree = Tree(RUNTIME)
        os.makedirs(os.path.join(tree.root, '.github'))
        with open(os.path.join(tree.root, '.github/measures.json'), 'w', encoding='utf-8') as handle:
            json.dump({'counted': {}}, handle)
        self.assertEqual(self.run_script(tree.root, '--update').returncode, 0)
        self.git(tree.root, 'init', '--quiet')
        self.git(tree.root, 'add', '.')
        self.git(tree.root, 'commit', '--quiet', '-m', 'main')
        self.assertEqual(self.run_script(tree.root, '--base', 'HEAD').returncode, 0)
        with open(os.path.join(tree.root, 'packages/runtime/src/more.ts'), 'w', encoding='utf-8') as handle:
            handle.write("const at = sql`SELECT json_extract(a, '$.b')`")
        refused = self.run_script(tree.root, '--base', 'HEAD')
        self.assertEqual(refused.returncode, 1)
        self.assertIn("::error file=.github/measures.json,title=runtime-json-extract::runtime-json-extract is 3 here, above main's 2", refused.stdout)
        os.remove(os.path.join(tree.root, 'packages/runtime/src/more.ts'))
        os.remove(os.path.join(tree.root, 'packages/runtime/src/store.ts'))
        fell = self.run_script(tree.root, '--base', 'HEAD')
        self.assertEqual(fell.returncode, 0)
        self.assertIn('::warning file=.github/measures.json,title=runtime-json-extract::', fell.stdout)


if __name__ == '__main__':
    unittest.main()
