import importlib.util
import subprocess
import sys
import unittest

SCRIPT = '.github/scripts/ran.py'
spec = importlib.util.spec_from_file_location('ran', SCRIPT)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)

RUN = ['running 2 tests', 'test portal::tests::the_scheme_is_read ... ok', 'test portal::tests::slow ... ignored, by hand',
       'test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 40 filtered out; finished in 0.00s']
NONE = ['running 0 tests', 'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 41 filtered out; finished in 0.00s']


class Wrong(unittest.TestCase):
    def test_a_name_a_test_that_ran_has_is_met(self):
        self.assertEqual(module.wrong(RUN, ['portal'], []), [])
        self.assertEqual(module.wrong(RUN, [], []), [])

    def test_a_filter_that_matched_nothing_fails(self):
        self.assertEqual(module.wrong(NONE, ['portal'], []), ['No test ran whose name has `portal`.'])
        self.assertEqual(module.wrong(NONE, [], []), ['No test ran.'])

    def test_each_name_has_a_test_of_its_own(self):
        self.assertEqual(module.wrong(RUN, ['portal', 'toasts'], []), ['No test ran whose name has `toasts`.'])

    def test_an_ignored_test_has_not_run(self):
        self.assertEqual(module.wrong(RUN, ['slow'], []), ['No test ran whose name has `slow`.'])

    def test_a_test_is_known_by_the_line_before_what_it_says(self):
        self.assertEqual(module.wrong(['test toasts::one ... shown on this computer', 'ok'], ['toasts'], []), [])

    def test_another_threads_words_may_stand_before_it(self):
        self.assertEqual(module.wrong(['heard Said(1) test toasts::one ... ok'], ['toasts'], []), [])

    def test_a_test_that_skipped_itself_fails_unless_it_may(self):
        lines = [*RUN, "skipped: PulseAudio isn't installed", 'test other ... skipped: no overlay at /x']
        self.assertEqual(module.wrong(lines, [], ['no overlay']), ["A test skipped: PulseAudio isn't installed"])
        self.assertEqual(module.wrong(lines, [], ['PulseAudio', 'no overlay']), [])


class Run(unittest.TestCase):
    def ran(self, *arguments):
        done = subprocess.run([sys.executable, SCRIPT, *arguments], capture_output=True, text=True, check=False)
        return done.returncode, done.stdout, done.stderr

    def says(self, *lines, code=0):
        return ['--', sys.executable, '-c', f'import sys; print({chr(10).join(lines)!r}); sys.exit({code})']

    def test_says_what_the_command_says_and_passes_as_it_does(self):
        code, out, _ = self.ran('portal', *self.says(*RUN))
        self.assertEqual((code, out.splitlines()), (0, RUN))

    def test_fails_a_command_that_passed_without_its_test(self):
        code, out, _ = self.ran('portal', *self.says(*NONE))
        self.assertEqual((code, out.splitlines()[-1]), (1, '::error::No test ran whose name has `portal`.'))

    def test_fails_with_what_the_command_failed_with(self):
        self.assertEqual(self.ran(*self.says(*RUN, code=101))[0], 101)

    def test_a_skip_that_may_be(self):
        self.assertEqual(self.ran('--may-skip', 'no sound', *self.says(*RUN, 'skipped: no sound here'))[0], 0)
        self.assertEqual(self.ran(*self.says(*RUN, 'skipped: no sound here'))[0], 1)

    def test_refuses_what_it_does_not_take(self):
        self.assertIn('nothing this takes', self.ran('--exact', '--', 'true')[2])
        self.assertNotEqual(self.ran('portal')[0], 0)


if __name__ == '__main__':
    unittest.main()
