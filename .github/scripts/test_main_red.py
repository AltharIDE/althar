import contextlib
import importlib.util
import io
import json
import runpy
import subprocess
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('main_red', '.github/scripts/main-red.py')
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)

MERGES = [
    {'title': 'Site: a new hero (#1)', 'files': ['apps/site/src/Hero.tsx']},
    {'title': 'Sign-in keeps its reach (#2)', 'files': ['packages/runtime/src/Connections.ts', 'packages/runtime/tests/c.test.ts']},
    {'title': 'A home row menu (#3)', 'files': ['apps/desktop/src/renderer/Row.tsx']},
]


class Tests(unittest.TestCase):
    def body(self, failed, merges=MERGES, green='g' * 40):
        return module.body(failed, merges, 'https://github.com/o/r/actions/runs/9', 'h' * 40, green, repo='o/r')

    def test_names_what_failed_and_puts_the_merges_that_changed_it_first(self):
        text = self.body(['harness (packages/runtime)'])
        self.assertIn('Failed: harness (packages/runtime)', text)
        self.assertIn('compare/gggggggg...hhhhhhhh', text)
        listed = [line for line in text.splitlines() if line.startswith('- ')]
        self.assertEqual(listed[0], '- Sign-in keeps its reach (#2): packages/runtime (changed what failed)')
        self.assertNotIn('changed what failed', ''.join(listed[1:]))

    def test_a_desktop_or_windows_part_reads_as_its_package(self):
        self.assertEqual(module.areas('windows (runtime 3/6)'), ('packages/runtime/',))
        self.assertEqual(module.areas('windows (desktop)'), ('apps/desktop/', 'packages/'))
        self.assertEqual(module.areas('desktop-e2e / e2e (2/4)'), ('apps/desktop/', 'packages/'))
        self.assertEqual(module.areas('ui'), ('packages/ui/',))
        self.assertEqual(module.areas('report'), ())

    def test_a_failure_it_can_place_nowhere_lists_the_merges_as_they_came(self):
        listed = [line for line in self.body(['report']).splitlines() if line.startswith('- ')]
        self.assertEqual(listed[0], '- Site: a new hero (#1): apps/site')
        self.assertNotIn('(changed what failed)', ''.join(listed))

    def test_without_a_green_run_it_names_only_what_failed(self):
        self.assertNotIn('Merged since', self.body(['ui'], green=None))
        self.assertIn('no job said which', self.body([], green=None))

    def test_names_a_few_places_a_merge_changed_and_counts_the_rest(self):
        merge = {'title': 'Everywhere (#4)', 'files': [f'packages/{name}/src/a.ts' for name in 'abcdef'] + ['packages/runtime/x.ts']}
        listed = [line for line in self.body(['runtime'], [merge, {'title': 'Empty (#5)', 'files': []}]).splitlines()
                  if line.startswith('- ')]
        self.assertEqual(listed, [
            '- Everywhere (#4): packages/runtime, packages/a, packages/b, packages/c and 3 more (changed what failed)',
            '- Empty (#5): no files',
        ])


class Run(unittest.TestCase):
    """The script as post-merge runs it, on gh's answers."""

    ANSWERS = {
        'repos/o/r/actions/runs/9/jobs?per_page=100': {'jobs': [
            {'name': 'harness (packages/runtime)', 'conclusion': 'failure'},
            {'name': 'ui', 'conclusion': 'success'},
        ]},
        'repos/o/r/compare/gggggggg...hhhhhhhh': {'commits': [
            {'sha': 'a', 'commit': {'message': 'Site: a new hero (#1)\n\nWhy'}},
            {'sha': 'b', 'commit': {'message': 'Sign-in keeps its reach (#2)'}},
        ]},
        'repos/o/r/commits/a': {'files': [{'filename': 'apps/site/src/Hero.tsx'}]},
        'repos/o/r/commits/b': {'files': [{'filename': 'packages/runtime/src/Connections.ts'}]},
    }

    def gh(self, args, **_):
        path = args[2]
        if path in self.ANSWERS: return subprocess.CompletedProcess(args, 0, json.dumps(self.ANSWERS[path]), '')
        return subprocess.CompletedProcess(args, 1, '', 'HTTP 502: Bad Gateway')

    def run_script(self, *args):
        """What it prints and warns, and the code it exits with."""
        with patch.dict('os.environ', GH_REPO='o/r', GITHUB_SERVER_URL='https://example.com'), \
                patch('sys.argv', ['main-red.py', *args]), patch.object(subprocess, 'run', self.gh), \
                contextlib.redirect_stdout(io.StringIO()) as printed, contextlib.redirect_stderr(io.StringIO()) as warned:
            try:
                runpy.run_path('.github/scripts/main-red.py', run_name='__main__')
                code = 0
            except SystemExit as exited:
                code = exited.code
        return printed.getvalue(), warned.getvalue(), code

    def test_reads_the_failed_jobs_and_the_merges_since_main_was_green(self):
        printed, _, code = self.run_script('9', 'hhhhhhhh', 'gggggggg')
        self.assertEqual(code, 0)
        self.assertEqual(printed.splitlines(), [
            'post-merge failed on hhhhhhhh: https://example.com/o/r/actions/runs/9',
            '',
            'Failed: harness (packages/runtime)',
            '',
            'Merged since post-merge last passed (https://example.com/o/r/compare/gggggggg...hhhhhhhh), those that changed what failed first:',
            '- Sign-in keeps its reach (#2): packages/runtime (changed what failed)',
            '- Site: a new hero (#1): apps/site',
        ])

    def test_with_no_green_run_given_it_reads_no_merges(self):
        printed, _, code = self.run_script('9', 'hhhhhhhh', '')
        self.assertEqual((printed.splitlines()[-1], code), ('Failed: harness (packages/runtime)', 0))

    def test_a_read_that_fails_is_a_warning_and_a_failed_step(self):
        printed, warned, code = self.run_script('8', 'hhhhhhhh')
        self.assertEqual((printed, code), ('', 1))
        self.assertEqual(warned, '::warning::Could not say which merges changed what failed: '
                                 'gh api repos/o/r/actions/runs/8/jobs?per_page=100: HTTP 502: Bad Gateway\n')


if __name__ == '__main__': unittest.main()
