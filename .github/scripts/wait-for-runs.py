"""Waits for workflows to pass on a commit, for a release's guard (release.yml, host-release.yml).

  python3 .github/scripts/wait-for-runs.py --error MESSAGE WORKFLOW...

A tag may be pushed while a workflow is still running on its commit (GITHUB_SHA): this reads them all every 30 s until
each has passed. It fails with MESSAGE, `{workflow}` naming the one, as soon as one has no run on the commit or only
runs that didn't pass, and for one still running after two hours.

A WORKFLOW written `native.yml#JOB` counts only a run whose job of that name passed too: one that can be run in part, by
its inputs, passes in part, and has a job that runs only where all of it did.
"""
import argparse
import json
import os
import subprocess
import sys
import time

# post-merge has taken up to 50 minutes, and it can wait its turn behind the merge before. The jobs that run this give
# it ten minutes more (timeout-minutes).
LIMIT = 120 * 60
EVERY = 30
# Reads of one workflow's runs that may fail in a row before it gives up: one that fails during a long wait says
# nothing of the runs.
FAILED_READS = 5


class Failed(Exception):
    pass


def asked(*command):
    result = subprocess.run(['gh', *command], capture_output=True, text=True, timeout=60)
    if result.returncode:
        raise RuntimeError(result.stderr.strip())
    return json.loads(result.stdout)


def passed_in(run, job):
    """Whether the job of that name passed in a run, by the run's latest attempt."""
    page = 1
    while True:
        jobs = asked('api', f"repos/{{owner}}/{{repo}}/actions/runs/{run['databaseId']}/jobs?per_page=100&page={page}")['jobs']
        if any(one['name'] == job and one['conclusion'] == 'success' for one in jobs): return True
        if len(jobs) < 100: return False
        page += 1


def runs(workflow, sha):
    file, _, job = workflow.partition('#')
    found = asked('run', 'list', '--workflow', file, '--commit', sha, '--limit', '100',
                  '--json', 'status,conclusion,url,databaseId')
    for run in found if job else []:
        if run['conclusion'] == 'success' and not passed_in(run, job):
            run['conclusion'] = f'having run only a part (no `{job}`)'
    return found


def wait(workflows, sha, error, read=runs, clock=time.monotonic, sleep=time.sleep):
    deadline = clock() + LIMIT
    pending = list(workflows)
    failed_reads = dict.fromkeys(pending, 0)
    said = set()
    while True:
        started = clock()
        for workflow in list(pending):
            try:
                found = read(workflow, sha)
            except (RuntimeError, subprocess.TimeoutExpired, ValueError) as problem:
                failed_reads[workflow] += 1
                print(f"Couldn't read {workflow}'s runs: {problem}", flush=True)
                if failed_reads[workflow] >= FAILED_READS:
                    raise Failed(f"Couldn't read {workflow}'s runs on {sha[:8]} from GitHub. Re-run this.")
                continue
            failed_reads[workflow] = 0
            # One pass is enough, whatever other runs on the commit did.
            if any(run['conclusion'] == 'success' for run in found):
                print(f'{workflow} passed on {sha[:8]}', flush=True)
                pending.remove(workflow)
                continue
            running = [run for run in found if run['status'] != 'completed']
            if not running:
                for run in found:
                    print(f"{workflow} ended {run['conclusion']}: {run['url']}", flush=True)
                if not found:
                    print(f'{workflow} has no run on {sha[:8]}', flush=True)
                raise Failed(error.format(workflow=workflow.partition('#')[0]))
            for run in running:
                if run['url'] not in said:
                    said.add(run['url'])
                    print(f"Waiting for {workflow}: {run['url']}", flush=True)
        if not pending:
            return
        # Only a poll begun at the deadline or after is the last: one begun before it, however late it returns, may have
        # read a run that passed since.
        if started >= deadline:
            waited = ' and '.join(pending)
            raise Failed(f'Gave up on {waited} after {LIMIT // 60} minutes. ' + error.format(workflow=pending[0].partition('#')[0]))
        sleep(max(0, min(EVERY, deadline - clock())))


def main():
    arguments = argparse.ArgumentParser()
    arguments.add_argument('--error', required=True)
    arguments.add_argument('workflows', nargs='+')
    given = arguments.parse_args()
    try:
        wait(given.workflows, os.environ['GITHUB_SHA'], given.error)
    except Failed as failure:
        print(f'::error::{failure}', flush=True)
        sys.exit(1)


if __name__ == '__main__':
    main()
