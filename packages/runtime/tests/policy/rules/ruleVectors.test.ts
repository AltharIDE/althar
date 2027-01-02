import type { PermissionRequest } from '@althar/provider-adapters'
import { budget } from '@althar/testing'
import { vectors } from '@althar/testing/vectors'
import { describe, it } from '@effect/vitest'

import { irreversibleOf } from '../../../src/policy/rules/irreversible'
import { decideReader } from '../../../src/policy/rules/readerRules'
import { alwaysOf, alwaysRuleOf, decide, decideInside, gitRunsOf, lastingKept, tallyKindOf } from '../../../src/policy/rules/rules'
import { parseCommandLine, programOf, readsWeb, shortCommand, splitCommandLine } from '../../../src/policy/rules/shellCommands'
import { commandsOf, CONTEXTS, READERS, type Tool, toolsOf, wellFormed } from '../../support/ruleCorpus'
import { DISK, onDisk } from '../../support/ruleDisk'

/*
 * What the rules answer to commands no test would think of, kept for the Rust to answer the same
 * (apps/runtime/crates/rules/tests/corpus.rs; docs/plans/native/runtime.md, 4c). Every command of a seeded corpus
 * (ruleCorpus.ts) is asked every question the runtime asks: each context's decision and each reader's, what an "always"
 * would keep, what can't be taken back, the git it runs, its short name. Each answer is written once, at the file's end,
 * as many commands have the same, and a command names its own by their places there. How each is read, word by word, is
 * long, so it is kept for fewer.
 */

const FOLDER = '../../../../../apps/runtime/crates/rules/tests/vectors/'

/** Every question about a request, in the order the Rust answers them. */
const answersTo = (request: PermissionRequest): ReadonlyArray<unknown> => [
  ...Object.values(CONTEXTS).map((context) => decide(request, context)),
  ...Object.values(READERS).map((options) => decideReader(request, options)),
  decideInside(request, CONTEXTS.allowed),
  alwaysOf(request, CONTEXTS.plain),
  tallyKindOf(request, CONTEXTS.plain),
  lastingKept(request, CONTEXTS.allowed),
  irreversibleOf(request, CONTEXTS.allowed),
]

/** Every question about a command's text. */
const answersOf = (command: string): ReadonlyArray<unknown> => [
  gitRunsOf(command, CONTEXTS.plain),
  shortCommand(command),
  programOf(command),
  readsWeb(command),
]

const asked = (request: Partial<PermissionRequest>) =>
  ({ toolCallId: 'call', kind: 'execute', title: '', options: [], paths: [], ...request }) as PermissionRequest

/** The rules each "always" answer would keep: let through or never, this command, its like or its kind. */
const rulesOf = (command: string) => {
  const always = alwaysOf(asked({ title: command, rawInput: { command } }), CONTEXTS.plain)
  return (['allow', 'never'] as const).map((decision) =>
    (['exact', 'prefix', 'kind'] as const).map((scope) => alwaysRuleOf(always, decision, scope) ?? null),
  )
}

/** An answer as the file holds it: `=` where it says the command itself, `text`. */
const written = (answer: unknown, text?: string) =>
  JSON.stringify(answer ?? null, (_, value: unknown) => {
    if (typeof value === 'string') return value === text ? '=' : wellFormed(value)
    return value instanceof Set ? [...value] : value
  })

/** Keeps what a corpus is answered in `file`. */
const keep = (file: string | URL, commands: ReadonlyArray<string>, tools: ReadonlyArray<Tool>) => {
  const kept = vectors(file)
  const answers = new Map<string, number>()
  const place = (answer: unknown, command: string) => {
    const text = written(answer, command.trim())
    if (!answers.has(text)) answers.set(text, answers.size)
    return answers.get(text)!
  }
  kept.vector('asked', { contexts: Object.values(CONTEXTS), readers: Object.values(READERS), disk: DISK }, null)
  onDisk(() => {
    for (const [index, command] of commands.entries()) {
      const answered = [...answersTo(asked({ title: command, rawInput: { command } })), ...answersOf(command)]
      kept.vector(
        `c${index}`,
        command,
        answered.map((answer) => place(answer, command)),
      )
    }
    for (const [index, tool] of tools.entries())
      kept.vector(
        `t${index}`,
        tool,
        answersTo(asked(tool)).map((answer) => place(answer, tool.title)),
      )
  })
  kept.vector(
    'answers',
    null,
    [...answers.keys()].map((text) => JSON.parse(text) as unknown),
  )
  kept.kept()
}

// The disk they are asked on is made up of Linux's paths, which Node reads otherwise on Windows; the Rust answers for them on
// every system.
describe.skipIf(process.platform === 'win32')('the rules, kept for the Rust to answer the same', () => {
  it(
    'answer every command of the corpus',
    () => {
      keep(new URL(`${FOLDER}corpus.json`, import.meta.url), commandsOf(20_261_228, 2_600), toolsOf(20_261_228, 400))
    },
    budget.large,
  )

  it('read a command’s words', () => {
    const kept = vectors(new URL(`${FOLDER}parsed.json`, import.meta.url))
    for (const [index, command] of commandsOf(7, 300).entries())
      kept.vector(
        `c${index}`,
        command,
        JSON.parse(written([parseCommandLine(command), splitCommandLine(command), onDisk(() => rulesOf(command))])),
      )
    kept.kept()
  })
})
