import contextlib
import importlib.util
import io
import json
import runpy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch


spec = importlib.util.spec_from_file_location('coverage_gate', '.github/scripts/runtime-coverage.py')
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


def measurement(lines=90, branches=90):
    counts = {name: dict(total=10000, covered=round(pct * 100), pct=pct)
              for name, pct in [('lines', lines), ('branches', branches)]}
    return {'total': counts, '/runtime/src/example.ts': counts.copy()}


def blob(failed=False):
    # The fields the gate checks in Vitest's flatted report; outcomes belong to the shard, not the coverage verdict.
    return [['1', '2', '3', '4', 100, '5'], '5.1.0', [{'result': 'failed' if failed else 'passed'}], [],
            {'/runtime/src/example.ts': {}}, {}]


class Reports:
    """Four parts' reports, the merged measurement and a gate, in a folder of their own."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        for kind in ('blob', 'summary'):
            (self.root / kind).mkdir()
        for name in module.PARTS:
            self.write(self.root / 'blob' / name, blob())
            self.write(self.root / 'summary' / name, measurement())
        self.policy = self.root / 'policy.json'
        self.write(self.policy, {'lines': 90, 'branches': 89.75})
        self.merged = self.root / 'merged.json'
        self.write(self.merged, measurement())

    def write(self, path, data):
        path.write_text(json.dumps(data))


class Tests(Reports, unittest.TestCase):
    def gate(self, main=None):
        with contextlib.redirect_stdout(io.StringIO()), patch.dict('os.environ', GITHUB_STEP_SUMMARY=''):
            return module.gate(self.root, self.merged, self.policy, main)

    def test_below_the_gate_a_pull_request_fails_only_where_it_lowers_mains_coverage(self):
        main = self.root / 'main.json'
        self.write(main, measurement(branches=89.73))
        # Main's dip: the same, a little under or over it holds.
        for pct in (89.73, 89.70, 89.74):
            self.write(self.merged, measurement(branches=pct))
            self.assertAlmostEqual(self.gate(main)['branches'], pct)
        # Lower than main by more than its run-to-run variation is the pull request's own.
        self.write(self.merged, measurement(branches=89.60))
        with self.assertRaisesRegex(ValueError, 'below main’s'):
            self.gate(main)
        # Lines keep their own gate against main's lines.
        self.write(self.merged, measurement(lines=89.5))
        with self.assertRaisesRegex(ValueError, 'lines'):
            self.gate(main)

    def test_without_mains_measurement_the_gate_alone_decides(self):
        self.write(self.merged, measurement(branches=89.73))
        broken = self.root / 'broken.json'
        broken.write_text('{')
        for main in (None, broken):
            with self.assertRaisesRegex(ValueError, 'below its gate'):
                self.gate(main)

    def test_branch_variation_has_bounded_slack_and_lines_keep_their_gate(self):
        for pct in (90.13, 89.98, 89.75):
            self.write(self.merged, measurement(branches=pct))
            self.assertAlmostEqual(self.gate()['branches'], pct)
        for measured in (measurement(branches=89.74), measurement(lines=89.99)):
            self.write(self.merged, measured)
            with self.assertRaisesRegex(ValueError, 'below its gate'):
                self.gate()

    def test_partial_or_missing_parts_are_not_a_coverage_verdict(self):
        for kind in ('blob', 'summary'):
            path = self.root / kind / 'part-3.json'
            text = path.read_text()
            path.unlink()
            with self.assertRaisesRegex(ValueError, 'Expected four'):
                self.gate()
            path.write_text(text)
        self.write(self.root / 'blob' / 'unexpected.json', ['other run'])
        with self.assertRaisesRegex(ValueError, 'Expected four'):
            self.gate()

    def test_a_blob_without_coverage_measurements_is_not_complete(self):
        self.write(self.root / 'summary' / 'part-0.json', {})
        with self.assertRaisesRegex(ValueError, 'no source measurements'):
            self.gate()

    def test_malformed_or_empty_blob_coverage_fails_even_with_a_summary(self):
        for broken in ([], ['not a blob'], blob(), blob()):
            if len(broken) == 6:
                broken[4] = {}
            self.write(self.root / 'blob' / 'part-0.json', broken)
            with self.assertRaises(ValueError):
                self.gate()

    def test_missing_malformed_and_incomplete_merged_measurements_fail(self):
        self.merged.unlink()
        with self.assertRaisesRegex(ValueError, 'could not be read'):
            self.gate()
        self.merged.write_text('{broken')
        with self.assertRaisesRegex(ValueError, 'could not be read'):
            self.gate()
        for broken in ({'total': {}}, measurement()):
            if len(broken) > 1:
                broken['total'] = {'lines': {'total': 10000, 'covered': 9000, 'pct': 90},
                                   'branches': {'total': 10000, 'covered': 10001, 'pct': 100.01}}
            self.write(self.merged, broken)
            with self.assertRaises(ValueError):
                self.gate()
        incomplete = measurement()
        incomplete['/runtime/src/example.ts'] = measurement(lines=95)['total']
        self.write(self.merged, incomplete)
        with self.assertRaisesRegex(ValueError, 'incomplete'):
            self.gate()

    def test_replayed_test_failures_are_not_part_of_the_coverage_verdict(self):
        self.write(self.root / 'blob' / 'part-0.json', blob(failed=True))
        self.assertEqual(self.gate(), {'lines': 90, 'branches': 90})

    def test_an_internally_valid_merge_cannot_omit_a_source_from_one_part(self):
        part = measurement()
        part['/runtime/src/omitted.ts'] = measurement()['total']
        part['total'] = {kind: dict(total=20000, covered=18000, pct=90) for kind in ('lines', 'branches')}
        self.write(self.root / 'summary' / 'part-2.json', part)
        # The merged summary still has internally consistent totals, but lost an entire source file.
        with self.assertRaisesRegex(ValueError, 'missing.*omitted.ts'):
            self.gate()

    def test_normalizes_source_paths_when_comparing_parts_to_the_merge(self):
        part = measurement()
        part['/runtime/src/../src/example.ts'] = part.pop('/runtime/src/example.ts')
        self.write(self.root / 'summary' / 'part-0.json', part)
        self.assertEqual(self.gate(), {'lines': 90, 'branches': 90})

    def test_a_measurement_missing_empty_or_out_of_step_with_its_counts_fails(self):
        missing = measurement()
        del missing['total']['branches']
        empty = measurement()
        empty['total']['lines'] = empty['/runtime/src/example.ts']['lines'] = dict(total=0, covered=0, pct=100)
        disagreeing = measurement()
        disagreeing['total']['lines'] = dict(total=10000, covered=9000, pct=95)
        for broken, why in ((missing, 'is missing: .* total branches'), (empty, 'has no lines'), (disagreeing, 'disagrees with its counts')):
            with self.subTest(why=why):
                self.write(self.merged, broken)
                with self.assertRaisesRegex(ValueError, why):
                    self.gate()

    def test_a_blob_that_points_outside_itself_fails(self):
        broken = blob()
        broken[0][1] = '99'
        self.write(self.root / 'blob' / 'part-1.json', broken)
        with self.assertRaisesRegex(ValueError, 'Invalid runtime blob reference: part-1.json'):
            self.gate()

    def test_a_gate_that_is_no_percentage_fails(self):
        self.write(self.policy, {'lines': 'ninety', 'branches': 89.75})
        with self.assertRaisesRegex(ValueError, 'Invalid runtime coverage gate: lines'):
            self.gate()

    def test_says_the_measurement_on_the_jobs_summary(self):
        written = self.root / 'step-summary.md'
        with contextlib.redirect_stdout(io.StringIO()), patch.dict('os.environ', GITHUB_STEP_SUMMARY=str(written)):
            module.gate(self.root, self.merged, self.policy)
        self.assertIn('| Lines | 90.00% | 90.00% |\n| Branches | 90.00% | 89.75% |\n', written.read_text())


class Run(Reports, unittest.TestCase):
    """The script as harness.yml and post-merge.yml run it, with the runtime's own gate."""

    def run_script(self, *args):
        """What it prints, and the code it exits with."""
        with patch('sys.argv', ['runtime-coverage.py', *args]), patch.dict('os.environ', GITHUB_STEP_SUMMARY=''), \
                contextlib.redirect_stdout(io.StringIO()) as printed:
            try:
                runpy.run_path('.github/scripts/runtime-coverage.py', run_name='__main__')
                code = 0
            except SystemExit as exited:
                code = exited.code
        return printed.getvalue(), code

    def test_checks_the_parts_each_job_measured(self):
        self.assertEqual(self.run_script('parts', str(self.root)), ('', 0))
        (self.root / 'blob' / 'part-3.json').unlink()
        printed, code = self.run_script('parts', str(self.root))
        self.assertEqual(code, 1)
        self.assertTrue(printed.startswith('::error::Expected four runtime blob reports'), printed)

    def test_gates_the_merged_measurement_against_mains_where_it_was_kept(self):
        for main in ([], ['--main', str(self.root / 'none.json')], ['--main', str(self.merged)]):
            with self.subTest(main=main):
                printed, code = self.run_script('gate', str(self.root), str(self.merged), *main)
                self.assertEqual(code, 0)
                self.assertIn('| Lines | 90.00% | 90.00% |' + (' 90.00% |' if main[1:] == [str(self.merged)] else '\n'), printed)

    def test_says_how_to_run_it_when_run_otherwise(self):
        printed, code = self.run_script('gate', str(self.root))
        self.assertEqual((printed, code), ('::error::Use runtime-coverage.py parts <directory> or gate <directory> <summary> '
                                           '[--main <summary>]\n', 1))


if __name__ == '__main__':
    unittest.main()
