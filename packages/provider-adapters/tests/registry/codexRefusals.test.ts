import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { runInNewContext } from 'node:vm'

import { describe, expect, it } from 'vitest'

import { agents } from '../../src/registry/registry'

/*
 * The installed adapter's own code, as Althar's patch of codex-acp leaves it: how it offers a refusal and what it says a
 * command is. Codex 0.169 offers only its `cancel`, which ends its turn, for a command it proposes a rule for and for a
 * file change; on 9 Dec a refused `sed` ended a review that way, and was said to be the person's interruption.
 */
const source = readFileSync(createRequire(import.meta.url).resolve('@agentclientprotocol/codex-acp'), 'utf8')
const between = (from: string, to: string) => source.slice(source.indexOf(from), source.indexOf(to, source.indexOf(from)))

type Option = { readonly option: { readonly optionId: string; readonly kind: string }; readonly decision: unknown }
const options = runInNewContext(
  `${between('// src/permissions/option-ids.ts', '// src/permissions/CodexApprovalHandler.ts')}
  ;({ commandDecisionOptions, fileChangeDecisionOptions })`,
  { isRecord2: (value: unknown) => typeof value === 'object' && value !== null && !Array.isArray(value) },
) as {
  readonly commandDecisionOptions: (params: Record<string, unknown>) => ReadonlyArray<Option> | undefined
  readonly fileChangeDecisionOptions: () => ReadonlyArray<Option>
}

const stripShellPrefix = runInNewContext(
  `${between('function stripShellPrefix(', '// src/AcpV2SessionUpdate.ts')}
  ;stripShellPrefix`,
) as (command: string) => string

describe('a refusal Codex is given', () => {
  it('carries its turn on, offered as `decline` beside its `cancel` for every command and file change', () => {
    const ruled = options.commandDecisionOptions({
      command: '/bin/zsh -lc "sed -n \'1850,1885p;2035,2060p\' f"',
      proposedExecpolicyAmendment: ['sed', '-n'],
      availableDecisions: ['accept', { acceptWithExecpolicyAmendment: { execpolicy_amendment: ['sed', '-n'] } }, 'cancel'],
    })
    for (const offered of [ruled, options.fileChangeDecisionOptions()]) {
      const declined = offered?.find((one) => one.option.optionId === agents.codex.permissions.carryOn)
      expect([declined?.option.kind, declined?.decision]).toEqual(['reject_once', 'decline'])
    }
  })
})

describe('the command Codex asks about', () => {
  it('is the script it runs, unquoted, however its shell quoted it', () => {
    // Quoted in parts, as Codex quotes a script with `!` or `^` in it: once read as a program named by the whole line.
    expect(
      stripShellPrefix(`/bin/zsh -lc "rg -n -A 12 '"'^##+ The UI is instant'"' docs/decisions/foundations.md; head -60 DESIGN.md"`),
    ).toBe("rg -n -A 12 '^##+ The UI is instant' docs/decisions/foundations.md; head -60 DESIGN.md")
    expect(stripShellPrefix(`/bin/zsh -lc "git diff ffaa5eb68"'^ --stat'`)).toBe('git diff ffaa5eb68^ --stat')
    expect(stripShellPrefix(`/bin/zsh -lc 'ls -la'`)).toBe('ls -la')
    expect(stripShellPrefix('/bin/zsh -lc "echo \\"hi\\" \\$HOME"')).toBe('echo "hi" $HOME')
    expect(stripShellPrefix('git status')).toBe('git status')
  })
})
