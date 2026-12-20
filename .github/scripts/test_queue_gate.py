import contextlib
import importlib.util
import io
import json
import runpy
import subprocess
import unittest
from unittest.mock import Mock, patch

spec = importlib.util.spec_from_file_location('gate', '.github/scripts/queue-gate.py')
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


def run(i, status='completed', conclusion='success'):
    return dict(id=i, status=status, conclusion=conclusion, html_url=f'https://example.com/{i}', created_at='2026-11-22T02:21:39Z')


def job(name='linux', status='completed', conclusion='success'):
    return dict(name=name, status=status, conclusion=conclusion)


class Tests(unittest.TestCase):
    def gate(self, runs=None, jobs=None, applies=('stress',), timeline=None):
        with patch.dict('os.environ', GH_REPO='owner/repo'):
            gate = module.Gate()
        runs = runs or []
        jobs = jobs or {}
        def pages(path, key):
            if key == 'workflow_runs': return iter(runs)
            if key == 'jobs': return iter(jobs[int(path.split('/')[2])])
            if path.endswith('/files'):
                return iter([{'filename': 'packages/runtime/tests/sessions.test.ts'}])
            if path.endswith('/timeline'): return iter(timeline or [])
            raise AssertionError(path)
        gate.pages = pages
        gate.api = Mock(return_value={'head': {'sha': 'abc'}})
        gate.applies = lambda name, files: name in applies
        gate.smoke_applies = Mock(return_value=True)
        return gate

    def test_empty_queued_shadow_does_not_hide_actual_run(self):
        gate = self.gate([run(2, 'queued', None), run(1)], {2: [], 1: [job()]})
        gate.check('778')

    def test_skipped_does_not_hide_failed_work(self):
        gate = self.gate([run(2, conclusion='skipped'), run(1, conclusion='failure')],
                         {2: [job(conclusion='skipped')], 1: [job(conclusion='failure')]})
        with self.assertRaisesRegex(RuntimeError, 'failed'): gate.check('773')

    def test_unsuccessful_stress_blocks(self):
        for conclusion in ('failure', 'cancelled', 'timed_out', 'action_required', 'neutral', 'skipped', 'startup_failure', None):
            with self.subTest(conclusion=conclusion):
                gate = self.gate([run(1, conclusion=conclusion)], {1: [job(conclusion=conclusion)]})
                with self.assertRaisesRegex(RuntimeError, 'failed'): gate.check('773')

    def test_running_and_missing_required_runs_are_waited_for(self):
        for runs, jobs in (([], {}), ([run(1, 'queued', None)], {1: []}),
                           ([run(1, 'in_progress', None)], {1: [job(status='in_progress', conclusion=None)]})):
            gate = self.gate(runs, jobs)
            gate.deadline = module.time.monotonic() + 1
            with self.assertRaisesRegex(RuntimeError, 'deadline'): gate.check('773')

    def test_ready_run_waits_instead_of_using_a_draft_skip(self):
        gate = self.gate([run(2, 'queued', None), run(1, conclusion='skipped')],
                         {2: [], 1: [job(conclusion='skipped')]})
        gate.deadline = module.time.monotonic() + 1
        with self.assertRaisesRegex(RuntimeError, 'deadline'): gate.check('773')

    def test_a_pull_requests_own_failed_checks_keep_it_out(self):
        for name in ('desktop', 'harness', 'ui', 'windows', 'host', 'worker', 'relay', 'access', 'site', 'brand', 'report', 'native', 'runtime-rust'):
            with self.subTest(name=name):
                gate = self.gate([run(1, conclusion='failure')], {1: [job(conclusion='failure')]}, (name,))
                gate.smoke_applies.return_value = False
                with self.assertRaisesRegex(RuntimeError, f'{name} failed'): gate.check('775')

    def test_a_pull_requests_own_running_checks_are_waited_for(self):
        gate = self.gate([run(1, 'in_progress', None)], {1: [job(status='in_progress', conclusion=None)]}, ('harness',))
        gate.wait = Mock(side_effect=RuntimeError('still waiting'))
        with self.assertRaisesRegex(RuntimeError, 'still waiting'): gate.check('775')
        gate.wait.assert_called_once_with('775', 'harness')

    def test_desktop_must_pass_even_without_a_smoke_test(self):
        gate = self.gate([run(1, conclusion='failure')], {1: [job('verify', conclusion='failure'), job('windows-e2e', conclusion='skipped')]},
                         ('desktop',))
        gate.smoke_applies.return_value = False
        with self.assertRaisesRegex(RuntimeError, 'desktop failed'): gate.check('775')

    def test_a_draft_run_on_the_same_head_is_not_a_ready_ones(self):
        draft = dict(run(1), created_at='2026-11-22T02:00:00Z')
        timeline = [{'event': 'ready_for_review', 'created_at': '2026-11-22T02:21:39Z'}]
        gate = self.gate([draft], {1: [job()]}, ('harness',), timeline)
        gate.reruns_when_ready = Mock(return_value=True)
        gate.wait = Mock(side_effect=RuntimeError('still waiting'))
        with self.assertRaisesRegex(RuntimeError, 'still waiting'): gate.check('776')
        # The ready run, created with the event, is.
        gate = self.gate([run(2), draft], {2: [job()], 1: [job()]}, ('harness',), timeline)
        gate.reruns_when_ready = Mock(return_value=True)
        gate.check('776')
        # A workflow that doesn't run again when ready keeps its draft run.
        gate = self.gate([draft], {1: [job()]}, ('windows',), timeline)
        gate.reruns_when_ready = Mock(return_value=False)
        gate.check('776')

    def test_reads_which_workflows_run_again_when_ready(self):
        gate = self.gate()
        self.assertTrue(module.Gate.reruns_when_ready(gate, 'harness'))
        self.assertFalse(module.Gate.reruns_when_ready(gate, 'windows'))

    def test_every_applicable_workflow_passed(self):
        gate = self.gate([run(1)], {1: [job()]}, module.WORKFLOWS)
        gate.smoke_applies.return_value = False
        gate.check('775')

    def test_only_paths_explicitly_excluded_can_have_no_run(self):
        self.gate(applies=()).check('773')

    def test_windows_plan_may_explicitly_skip_smoke(self):
        gate = self.gate([run(1)], {1: [job('windows-e2e', conclusion='skipped')]}, ('desktop',))
        gate.smoke_applies.return_value = False
        gate.check('774')

    def test_a_draft_smoke_skip_cannot_admit_a_ready_pr_on_the_same_sha(self):
        gate = self.gate([run(2, 'queued', None), run(1)],
                         {2: [], 1: [job('plan'), job('windows-e2e', conclusion='skipped')]}, ('desktop',))
        gate.deadline = module.time.monotonic() + 1
        with self.assertRaisesRegex(RuntimeError, 'deadline'): gate.check('774')

    def test_unsuccessful_windows_smoke_blocks(self):
        for conclusion in ('failure', 'cancelled', 'timed_out', 'neutral', 'action_required', 'skipped'):
            with self.subTest(conclusion=conclusion):
                gate = self.gate([run(1)], {1: [job('windows-e2e', conclusion=conclusion)]}, ('desktop',))
                with self.assertRaisesRegex(RuntimeError, 'Windows smoke failed'): gate.check('774')

    def test_pending_windows_smoke_is_waited_for(self):
        gate = self.gate([run(1, 'in_progress', None)], {1: [job('windows-e2e', 'in_progress', None)]}, ('desktop',))
        gate.wait = Mock(side_effect=RuntimeError('still waiting'))
        with self.assertRaisesRegex(RuntimeError, 'still waiting'): gate.check('774')
        gate.wait.assert_called_once_with('774', 'desktop')

    def test_pending_windows_smoke_can_finish(self):
        gate = self.gate(applies=('desktop',))
        gate.workflow = Mock(side_effect=[(run(1, 'in_progress', None), [job('windows-e2e', 'in_progress', None)]),
                                          (run(1), [job('windows-e2e')])])
        gate.wait = Mock()
        gate.check('774')
        gate.wait.assert_called_once()

    def test_completed_desktop_without_smoke_decision_blocks(self):
        gate = self.gate([run(1)], {1: [job('plan')]}, ('desktop',))
        with self.assertRaisesRegex(RuntimeError, 'without a completed Windows smoke decision'): gate.check('774')

    def test_ready_desktop_run_can_follow_a_cancelled_run_created_the_same_second(self):
        gate = self.gate([run(1, conclusion='cancelled'), run(2)],
                         {1: [job('windows-e2e', conclusion='cancelled')], 2: [job('windows-e2e')]}, ('desktop',))
        gate.check('774')

    def test_changed_head_blocks_even_if_old_checks_passed(self):
        gate = self.gate([run(1)], {1: [job()]})
        gate.api.side_effect = [{'head': {'sha': 'abc'}}, {'head': {'sha': 'def'}}]
        with self.assertRaisesRegex(RuntimeError, 'head changed'): gate.check('774')

    def test_draft_runs_no_heavy_checks_but_cannot_pass_a_group(self):
        gate = self.gate()
        gate.api.return_value = {'head': {'sha': 'abc'}, 'draft': True}
        with patch.dict('os.environ', GITHUB_EVENT_NAME='pull_request'): gate.check('774')
        with patch.dict('os.environ', GITHUB_EVENT_NAME='merge_group'):
            with self.assertRaisesRegex(RuntimeError, 'draft'): gate.check('774')

    def test_api_failure_preserves_error(self):
        gate = self.gate()
        with patch.object(module.subprocess, 'run', return_value=module.subprocess.CompletedProcess([], 1, '', 'HTTP 403 forbidden')):
            with self.assertRaisesRegex(RuntimeError, 'HTTP 403 forbidden'): module.Gate.api(gate, 'actions/runs')

    def test_actual_workflow_filters(self):
        gate = self.gate()
        self.assertFalse(module.Gate.applies(gate, 'windows', ['apps/site/src/index.astro']))
        self.assertTrue(module.Gate.applies(gate, 'site', ['apps/site/src/index.astro']))
        self.assertFalse(module.Gate.applies(gate, 'stress', ['README.md']))
        self.assertFalse(module.Gate.applies(gate, 'stress', ['packages/runtime/src/sessions/sessions.ts']))
        self.assertTrue(module.Gate.applies(gate, 'stress', ['packages/runtime/tests/sessions.test.ts']))
        self.assertTrue(module.Gate.applies(gate, 'desktop', ['packages/runtime/src/sessions/sessions.ts']))

    def test_smoke_decision_uses_the_pr_heads_files(self):
        gate = self.gate()
        head = module.subprocess.check_output(['git', 'rev-parse', 'HEAD'], text=True).strip()
        self.assertFalse(module.Gate.smoke_applies(gate, head, ['README.md']))
        self.assertTrue(module.Gate.smoke_applies(gate, head, ['packages/runtime/src/sessions/sessions.ts']))

    def test_reads_gh_until_the_groups_deadline(self):
        gate = self.gate()
        answered = module.subprocess.CompletedProcess([], 0, '{"head": {"sha": "abc"}}', '')
        with patch.object(module.subprocess, 'run', return_value=answered) as run:
            self.assertEqual(module.Gate.api(gate, 'pulls/774'), {'head': {'sha': 'abc'}})
            self.assertEqual(run.call_args.args[0], ['gh', 'api', 'repos/owner/repo/pulls/774'])
            gate.deadline = module.time.monotonic()
            with self.assertRaisesRegex(RuntimeError, '70-minute group stress deadline exceeded'):
                module.Gate.api(gate, 'pulls/774')
            run.assert_called_once()

    def test_reads_every_page_of_a_list(self):
        gate = self.gate()
        gate.api = Mock(side_effect=[{'jobs': [job()] * 100}, {'jobs': [job('last')]}])
        self.assertEqual(len(list(module.Gate.pages(gate, 'actions/runs/1/jobs', 'jobs'))), 101)
        self.assertEqual([call.args[0] for call in gate.api.call_args_list],
                         ['actions/runs/1/jobs?per_page=100&page=1', 'actions/runs/1/jobs?per_page=100&page=2'])
        gate.api = Mock(return_value=[{'event': 'ready_for_review'}])
        self.assertEqual(list(module.Gate.pages(gate, 'issues/1/timeline?a=b', None)), [{'event': 'ready_for_review'}])
        gate.api.assert_called_once_with('issues/1/timeline?a=b&per_page=100&page=1')

    def test_a_workflows_filters_it_cannot_read_fail_the_gate(self):
        gate = self.gate()
        for answer in (module.subprocess.CompletedProcess([], 1, '', 'no such file'), module.subprocess.CompletedProcess([], 0, 'maybe', '')):
            with self.subTest(answer=answer), patch.object(module.subprocess, 'run', return_value=answer):
                with self.assertRaisesRegex(RuntimeError, 'Could not determine whether ui applies'):
                    module.Gate.applies(gate, 'ui', ['README.md'])
                with self.assertRaisesRegex(RuntimeError, 'Could not read whether ui runs again when ready'):
                    module.Gate.reruns_when_ready(gate, 'ui')

    def test_waits_half_a_minute_between_reads(self):
        gate = self.gate()
        with patch.object(module.time, 'sleep') as sleep:
            module.Gate.wait(gate, '774', 'harness')
        sleep.assert_called_once_with(30)

    def test_a_smoke_plan_it_cannot_make_fails_the_gate(self):
        gate = self.gate()
        absent = module.subprocess.CompletedProcess([], 1, '', '')
        refused = module.subprocess.CompletedProcess([], 1, '', 'fatal: no such commit')
        with patch.object(module.subprocess, 'run', side_effect=[absent, refused]) as run:
            with self.assertRaisesRegex(RuntimeError, '^Could not plan Windows smoke: fatal: no such commit$'):
                module.Gate.smoke_applies(gate, 'f' * 40, ['README.md'])
        # A head it doesn't have is fetched first.
        self.assertEqual(run.call_args.args[0], ['git', 'fetch', '--no-tags', '--depth=1', 'origin', 'f' * 40])
        answered = module.subprocess.CompletedProcess([], 0, '', '')
        with patch.object(module.subprocess, 'run', return_value=answered):
            with self.assertRaisesRegex(RuntimeError, 'Windows smoke planner returned no decision'):
                module.Gate.smoke_applies(gate, 'f' * 40, ['README.md'])


class Run(unittest.TestCase):
    """The script as the queue runs it, on gh's answers: for a pull request, or for each entry of a group."""

    def run_script(self, *prs, commits=(), event='merge_group'):
        """What it prints, the code it exits with, and the paths it read; each pull request a draft, which the gate
        reads no further."""
        read = []

        def gh(args, **_):
            path = args[2].removeprefix('repos/owner/repo/')
            read.append(path)
            answer = {'commits': list(commits)} if path.startswith('compare/') else {'head': {'sha': 'abc'}, 'draft': True}
            return subprocess.CompletedProcess(args, 0, json.dumps(answer), '')

        environment = dict(GH_REPO='owner/repo', GITHUB_EVENT_NAME=event, BASE_SHA='main', GITHUB_SHA='group')
        with patch.dict('os.environ', environment), patch('sys.argv', ['queue-gate.py', *prs]), \
                patch.object(subprocess, 'run', gh), contextlib.redirect_stdout(io.StringIO()) as printed:
            try:
                runpy.run_path('.github/scripts/queue-gate.py', run_name='__main__')
                code = 0
            except SystemExit as exited:
                code = exited.code
        return printed.getvalue(), code, read

    def test_gates_the_pull_request_named(self):
        self.assertEqual(self.run_script('774', event='pull_request'), ('', 0, ['pulls/774']))

    def test_gates_each_entry_of_the_group_once(self):
        commits = [{'commit': {'message': f'{subject}\n\nWhy'}} for subject in ('One (#7)', 'Merge main', 'One again (#7)')]
        printed, code, read = self.run_script(commits=commits)
        self.assertEqual((printed, code), ('::error::#7: a draft cannot pass the merge queue\n', 1))
        self.assertEqual(read, ['compare/main...group', 'pulls/7'])

    def test_a_group_with_no_pull_request_named_fails(self):
        printed, code, _ = self.run_script(commits=[{'commit': {'message': 'Merge main'}}])
        self.assertEqual((printed, code), ('::error::No grouped PR numbers found in merge-group commits\n', 1))


if __name__ == '__main__': unittest.main()
