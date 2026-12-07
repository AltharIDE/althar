import contextlib
import importlib.util
import io
import json
import os
import runpy
import subprocess
import tempfile
import unittest
from unittest.mock import Mock, patch

spec = importlib.util.spec_from_file_location('entries', '.github/scripts/queue-entries.py')
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


def commit(sha, parents, subject):
    return {'sha': sha, 'parents': [{'sha': one} for one in parents], 'commit': {'message': f'{subject}\n\nWhy it changed'}}


class Tests(unittest.TestCase):
    def read(self, commits, heads=None, bases=None):
        heads = heads or {}
        bases = bases or {}
        def read(repo, path):
            if path == 'compare/main...group': return {'commits': commits}
            if path.startswith('pulls/'): return {'head': {'sha': heads[path.split('/')[1]]}}
            if path.startswith('compare/main...'): return {'merge_base_commit': {'sha': bases[path.split('...')[1]]}}
            raise AssertionError(path)
        return read

    def test_each_entry_against_where_its_pull_request_branched(self):
        commits = [commit('a', ['main'], 'Ahead (#1)'), commit('group', ['a'], 'Last (#2)')]
        fetch = Mock()
        diff = lambda start, end: [f'{start}..{end}']
        found = module.entries('owner/repo', 'main', 'group', self.read(commits, {'1': 'h1', '2': 'h2'}, {'h1': 'main', 'h2': 'old'}),
                               fetch, diff)
        self.assertEqual(found, [
            {'pr': 1, 'changes': ['main..a'], 'since': ['main..main']},
            # What landed beneath the last: main since it branched, and the entry ahead of it.
            {'pr': 2, 'changes': ['a..group'], 'since': ['old..a']},
        ])
        fetch.assert_any_call('group', 'a', 'old')

    def test_a_merge_commits_second_parent_is_its_pull_requests_head(self):
        commits = [commit('group', ['main', 'h3'], 'Merge (#3)')]
        found = module.entries('owner/repo', 'main', 'group', self.read(commits, bases={'h3': 'old'}), Mock(), lambda start, end: [start])
        self.assertEqual(found, [{'pr': 3, 'changes': ['main'], 'since': ['old']}])

    def test_an_entry_without_a_number_is_not_guessed_at(self):
        commits = [commit('group', ['main'], 'No number')]
        with self.assertRaisesRegex(RuntimeError, 'No pull request number'):
            module.entries('owner/repo', 'main', 'group', self.read(commits), Mock(), Mock())

    def test_an_empty_group_is_not_nothing_to_test(self):
        with self.assertRaisesRegex(RuntimeError, 'No commits'):
            module.entries('owner/repo', 'main', 'group', self.read([]), Mock(), Mock())

    def test_reads_what_changed_from_git(self):
        head = module.git('rev-parse', 'HEAD').strip()
        self.assertEqual(module.changed(head, head), [])

    def test_says_what_git_and_gh_refused(self):
        with self.assertRaisesRegex(RuntimeError, '^git rev-parse --verify no-such-ref: fatal: '):
            module.git('rev-parse', '--verify', 'no-such-ref')
        refused = subprocess.CompletedProcess([], 1, '', 'HTTP 404: Not Found\n')
        with patch.object(module.subprocess, 'run', return_value=refused):
            with self.assertRaisesRegex(RuntimeError, '^gh api pulls/1: HTTP 404: Not Found$'):
                module.api('owner/repo', 'pulls/1')


class Run(unittest.TestCase):
    """The script as the queue runs it, on gh's and git's answers."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.out = os.path.join(folder.name, 'entries.json')
        self.calls = []

    def answer(self, args, **_):
        self.calls.append(args)
        answers = {
            'gh api repos/owner/repo/compare/main...group': {'commits': [commit('group', ['main'], 'Last (#2)')]},
            'gh api repos/owner/repo/pulls/2': {'head': {'sha': 'h2'}},
            'gh api repos/owner/repo/compare/main...h2': {'merge_base_commit': {'sha': 'old'}},
        }
        joined = ' '.join(args)
        if joined in answers: return subprocess.CompletedProcess(args, 0, json.dumps(answers[joined]), '')
        if args[:2] == ['git', 'fetch']: return subprocess.CompletedProcess(args, 0, '', '')
        if joined == 'git diff --name-only --no-renames main group': return subprocess.CompletedProcess(args, 0, 'a.ts\nb.ts\n', '')
        if joined == 'git diff --name-only --no-renames old main': return subprocess.CompletedProcess(args, 0, 'c.ts\n', '')
        return subprocess.CompletedProcess(args, 1, '', f'unexpected: {joined}')

    def run_script(self):
        """What it prints, and the code it exits with."""
        environment = dict(GH_REPO='owner/repo', BASE_SHA='main', GITHUB_SHA='group')
        with patch.dict('os.environ', environment), patch('sys.argv', ['queue-entries.py', self.out]), \
                patch.object(subprocess, 'run', self.answer), contextlib.redirect_stdout(io.StringIO()) as printed:
            try:
                runpy.run_path('.github/scripts/queue-entries.py', run_name='__main__')
            except SystemExit as exited:
                return printed.getvalue(), exited.code
        return printed.getvalue(), 0

    def test_writes_each_entry_and_says_what_it_found(self):
        printed, code = self.run_script()
        self.assertEqual(code, 0)
        with open(self.out) as file:
            self.assertEqual(json.load(file), [{'pr': 2, 'changes': ['a.ts', 'b.ts'], 'since': ['c.ts']}])
        self.assertEqual(printed, '#2: changes 2 files; 1 landed beneath it since it branched\n')
        self.assertIn(['git', 'fetch', '--no-tags', '--depth=1', '--filter=blob:none', 'origin', 'group', 'main', 'old'], self.calls)

    def test_what_it_cannot_read_writes_nothing_and_fails_with_a_warning(self):
        self.answer = lambda args, **_: subprocess.CompletedProcess(args, 1, '', 'HTTP 502')
        self.assertEqual(self.run_script(), ('::warning::The queue runs everything the group changes, as it could not tell each '
                                             'entry apart: gh api compare/main...group: HTTP 502\n', 1))
        self.assertFalse(os.path.exists(self.out))


if __name__ == '__main__': unittest.main()
