/*
 * Moves files as the reorganization's mappings say, and rewrites what names them (mover.ts; docs/decisions/
 * foundations.md, "How the code is laid out").
 *
 *   bun scripts/structure/move.ts [--dry-run] [--issues] [mapping files…]
 *
 * With no mapping named it reads every one in scripts/structure/moves. --dry-run says what it would do and changes
 * nothing. --issues reads the open flaky issues with `gh` and says how to retitle those whose test moved, so its
 * quarantine still finds it. It exits 1 where the run was refused, and nothing moved.
 */
import { execFileSync } from 'node:child_process'
import { resolve } from 'node:path'

import { move, report, retitled } from './mover'

const args = process.argv.slice(2)
const root = execFileSync('git', ['rev-parse', '--show-toplevel'], { encoding: 'utf8' }).trim()
const summary = move({
  root,
  mappings: args.filter((arg) => !arg.startsWith('--')).map((file) => resolve(file)),
  dryRun: args.includes('--dry-run'),
})
process.stdout.write(`${report(summary)}\n`)

if (args.includes('--issues') && summary.moved.length > 0) {
  try {
    const issues = JSON.parse(
      execFileSync(
        'gh',
        ['api', '-X', 'GET', 'repos/{owner}/{repo}/issues', '-f', 'labels=flaky', '-f', 'state=open', '-f', 'per_page=100'],
        {
          cwd: root,
          encoding: 'utf8',
        },
      ),
    ) as ReadonlyArray<{ readonly number: number; readonly title: string }>
    const renamed = retitled(issues, summary.moved)
    process.stdout.write(
      `${
        renamed.length === 0
          ? 'No open flaky issue names a moved test.'
          : [
              'Retitle these flaky issues, so their quarantines find their tests:',
              ...renamed.map(({ number, title }) => `  gh issue edit ${number} --title ${JSON.stringify(title)}`),
            ].join('\n')
      }\n`,
    )
  } catch (error) {
    console.error(`The flaky issues couldn't be read with gh: ${error instanceof Error ? error.message : String(error)}`)
  }
}

process.exitCode = summary.refused.length > 0 ? 1 : 0
