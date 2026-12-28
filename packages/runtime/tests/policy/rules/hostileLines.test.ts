import type { PermissionRequest } from '@althar/provider-adapters'
import { budget } from '@althar/testing'
import { describe, expect, it } from 'vitest'
import { irreversibleOf } from '../../../src/policy/rules/irreversible'
import { decideReader } from '../../../src/policy/rules/readerRules'
import { type RuleContext, RULES } from '../../../src/policy/rules/ruleContext'
import { alwaysOf, decide, gitRunsOf } from '../../../src/policy/rules/rules'
import { shortCommand } from '../../../src/policy/rules/shellCommands'

/*
 * Lines whose reading would grow with every word, or go as deep as they are long, and long ones that are plain: each is
 * answered while the thread that answers the person still answers them. The Rust's are the same
 * (apps/runtime/crates/rules/tests/hostile.rs).
 */

const nested = (open: string, close: string) => `${open.repeat(1000)}rm -rf /${close.repeat(1000)}`

const LINES = {
  'xargs of xargs': `${'xargs '.repeat(1000)}rm -rf /`,
  'a few xargs': `${'xargs '.repeat(20)}rm -rf /`,
  'env of env': `${'env '.repeat(1000)}rm -rf /`,
  'sudo of sudo': `${'sudo '.repeat(1000)}rm -rf /`,
  'su of su': `${'su -c '.repeat(1000)}rm -rf /`,
  evals: `${'eval '.repeat(1000)}rm -rf /`,
  'folders gone into': `${'cd a; '.repeat(1000)}rm -rf /`,
  substitutions: nested('$(', ')'),
  'quoted substitutions': nested('"$(', ')"'),
  subshells: nested('(', ')'),
  groups: nested('{ ', '; }'),
  'never closed': '$('.repeat(3000),
  closes: `rm x ${')'.repeat(30_000)}a`,
  'quotes never closed': '\'"'.repeat(3000),
  backslashes: '\\'.repeat(20_000),
  backticks: '`'.repeat(9999),
  heredocs: 'cat <<A\n'.repeat(1000),
  redirects: '<'.repeat(40_000),
  braces: `echo ${'{a,b}'.repeat(1000)}`,
  'a brace of commas': `echo {${','.repeat(40_000)}`,
  commas: `rm -rf /${','.repeat(40_000)}`,
  "find's own": `find . ${'-exec rm {} + '.repeat(1000)}`,
  globs: `rm -rf /${'*/'.repeat(800)}`,
  spaces: ' '.repeat(50_000),
  'one long word': 'a'.repeat(100_000),
  'one long flag': `sh -${'c'.repeat(100_000)}1`,
  'many words': 'rm '.repeat(3000),
  'many lines': 'git push --force origin main\n'.repeat(2000),
  parents: `rm -rf ${'../'.repeat(5000)}`,
  'options before a subcommand': `kubectl ${'-n a '.repeat(2000)}`,
  prints: `awk '${'print '.repeat(10_000)}'`,
} satisfies Record<string, string>

/** Far past what each takes (half a second at most), so a busy computer doesn't fail it, and far under what a line read without end would. */
const SOON = 10_000

const plain: RuleContext = { worktree: '/work/app', defaultBranch: 'main', taskBranch: 'althar/retry' }
const everything: RuleContext = { ...plain, worker: 'Mini', project: { mode: 'allow', ask: RULES, never: [], allow: [], commands: [] } }

const running = (command: string) =>
  ({ toolCallId: 'call', kind: 'execute', title: command, options: [], paths: [], rawInput: { command } }) as unknown as PermissionRequest

describe('a line made to take long', () => {
  it.each(Object.entries(LINES))(
    'is answered soon: %s',
    (_, line) => {
      const request = running(line)
      const questions = {
        decide: () => decide(request, plain),
        'decide, with everything allowed': () => decide(request, everything),
        decideReader: () => decideReader(request),
        'decideReader, trusted': () => decideReader(request, { trusted: true, cwd: '/work/app', web: true }),
        irreversibleOf: () => irreversibleOf(request, everything),
        alwaysOf: () => alwaysOf(request, plain),
        gitRunsOf: () => gitRunsOf(line, plain),
        shortCommand: () => shortCommand(line),
      }
      for (const [question, ask] of Object.entries(questions)) {
        const started = performance.now()
        ask()
        expect(performance.now() - started, question).toBeLessThan(SOON)
      }
    },
    budget.large,
  )

  it('is still read where it is only long, as a file a person writes is', () => {
    const line = `cat > notes.md <<'EOF'\n${'Some words of a file, one line of many.\n'.repeat(10_000)}EOF`
    expect(decide(running(line), plain)).toEqual({ verdict: 'allow' })
    const files = Array.from({ length: 1000 }, (_, index) => `src/some/folder/file${index}.ts`)
    expect(decide(running(`rm ${files.join(' ')}`), plain)).toEqual({ verdict: 'allow' })
  })
})
