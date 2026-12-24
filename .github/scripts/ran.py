"""Runs a command that runs Rust tests, and fails where the ones it was meant to run didn't, which Cargo itself passes.

  python3 .github/scripts/ran.py [--may-skip WORDS]... [NAME...] -- COMMAND...

A filter that matches nothing is a pass to Cargo ("0 passed; 40 filtered out"), so a test renamed or left out by a `cfg`
goes on passing here for ever; and a test that finds it hasn't what it needs says `skipped: …` and passes. So each NAME
has to be in the name of a test that ran, and with none named one test has to have run; and a line a test skips itself by
fails this, but where it holds the WORDS of a `--may-skip`. What the command fails with, this does.
"""
import re
import subprocess
import sys

# libtest's line for a test: after it has run, or, with one thread and nothing captured, before what it says as it runs.
# Anywhere in its line, where another thread's words may stand before it.
TEST = re.compile(r'\btest (\S+)(?: - should panic)? \.\.\.(?! ignored)')
SKIPPED = re.compile(r'\bskipped: .+')


def wrong(lines, names, may_skip):
    """What is wrong with a run's lines, as errors to say: a name no test that ran has, and each test that skipped itself."""
    ran = {found[1] for line in lines if (found := TEST.search(line))}
    said = {found[0].strip() for line in lines if (found := SKIPPED.search(line))}
    if not names and not ran: return ['No test ran.']
    unmatched = [f'No test ran whose name has `{name}`.' for name in names if not any(name in test for test in ran)]
    return unmatched + [f'A test {line}' for line in sorted(said) if not any(words in line for words in may_skip)]


def main(arguments):
    split = arguments.index('--') if '--' in arguments else len(arguments)
    given, command = arguments[:split], arguments[split + 1:]
    names, may_skip = [], []
    while given:
        word = given.pop(0)
        if word == '--may-skip' and given: may_skip.append(given.pop(0))
        elif word.startswith('-'): sys.exit(f'{word} is nothing this takes.')
        else: names.append(word)
    if not command: sys.exit(__doc__)
    lines = []
    with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as running:
        for raw in running.stdout:
            # As bytes: a runner on Windows writes what it is given in a code page of its own.
            sys.stdout.buffer.write(raw)
            sys.stdout.buffer.flush()
            lines.append(raw.decode('utf-8', 'replace').rstrip('\r\n'))
    if running.returncode: return running.returncode
    problems = wrong(lines, names, may_skip)
    for problem in problems: print(f'::error::{problem}', flush=True)
    return 1 if problems else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
