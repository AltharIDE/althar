import type { Check, CheckState, Product } from '@althar/connectors'
import { makeFakeService } from '@althar/connectors/testing'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from 'vitest'

import { afterOthers } from '../../../src/workflow/changes/listening'
import { agentOf, askedIn, fixesCode } from '../../../src/workflow/changes/othersAtWork'

/*
 * What a look at a pull request judges by itself: who words on it ask, whether they fix code, and which failed checks waited
 * on others that recovered, for the Rust to say the same (apps/runtime/crates/workflow/tests/listening.rs).
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/workflow/tests/vectors/listening.json', import.meta.url))
afterAll(kept)

const HOSTS = ['github', 'gitlab', 'bitbucket_cloud', 'bitbucket_dc'] satisfies ReadonlyArray<Product>

const BOTS = [
  { login: 'coderabbitai[bot]', name: 'coderabbitai[bot]' },
  { login: 'fixer-bot', name: 'Fixer [bot]' },
  { login: 'Copilot', name: ' ' },
  { login: 'group_1_bot', name: '[bot]' },
]

describe('who words on a pull request ask', () => {
  it('is an agent Althar knows, or a bot that spoke', () => {
    for (const product of HOSTS) {
      const { hosting } = makeFakeService({ product })
      const bodies = [
        '@claude fix the lint, please',
        'Over to @copilot.',
        '@coderabbitai review',
        '@CodeRabbitAI[bot] review',
        '@fixer-bot go',
        'cc @group_1_bot',
        '@dana could you look?',
        '> @claude fix it\n\nNo need, I did.',
        'Comment `@claude` to ask it.',
        '```\n@claude\n```',
        'mail@claude.test',
        '@claude-code-bot and @claude',
        '@codex',
        '/gemini review',
        '',
      ]
      for (const [index, body] of bodies.entries())
        for (const spoke of [[], BOTS])
          vector(
            `asked: ${product}, ${index}, ${spoke.length}`,
            { product, body, bots: spoke },
            askedIn(
              hosting,
              body,
              spoke.map((bot) => ({ ...bot, id: bot.login, bot: true })),
            ),
          )
      for (const { login, name } of [...BOTS, { login: 'claude[bot]', name: null }, { login: 'copilot-swe-agent[bot]', name: null }])
        for (const pushers of [[], ['Fixer-Bot[bot]'], ['CodeRabbitAI']])
          vector(
            `agent: ${product}, ${login}, ${pushers.join()}`,
            { product, login, name, pushers },
            { ...agentOf({ login, name }), fixes: fixesCode(hosting, agentOf({ login, name }), pushers) },
          )
    }
  })
})

describe('a check that failed with others', () => {
  it('is run again once they recovered, and it is all that is left', () => {
    const at = (minute: number) => `2026-08-01T09:${String(minute).padStart(2, '0')}:00.000Z`
    const check = (name: string, state: CheckState, ended?: string | null): Check =>
      ({ id: name, name, state, url: null, startedAt: null, ...(ended === undefined ? {} : { completedAt: ended }) }) as Check
    const gate = check('gate', 'failed', at(10))
    const cases: ReadonlyArray<readonly [string, ReadonlyArray<Check>, ReadonlyArray<string>]> = [
      ['recovered', [gate, check('test', 'passed', at(20))], ['test']],
      ['recovered beside a skipped one', [gate, check('test', 'passed', at(20)), check('docs', 'skipped')], ['test']],
      ['never in trouble', [gate, check('test', 'passed', at(20))], []],
      ['passed before it', [gate, check('test', 'passed', at(5))], ['test']],
      ['at the same moment', [gate, check('test', 'passed', at(10))], ['test']],
      ['another still running', [gate, check('test', 'passed', at(20)), check('e2e', 'running', null)], ['test']],
      ['another failing still', [gate, check('test', 'passed', at(20)), check('lint', 'failed', at(30))], ['test']],
      ['two gates', [gate, check('second', 'failed', at(12)), check('test', 'passed', at(20))], ['test']],
      ['no end said', [check('gate', 'failed'), check('test', 'passed', at(20))], ['test']],
      ['an end that is no date', [check('gate', 'failed', 'soon'), check('test', 'passed', at(20))], ['test']],
      ['itself run again', [gate, check('gate', 'passed', at(20))], ['gate']],
      ['cancelled', [check('gate', 'cancelled', at(10)), check('test', 'passed', at(20))], ['test']],
    ]
    for (const [name, all, troubled] of cases)
      for (const counted of [all, all.slice(1)])
        vector(
          `behind: ${name}, ${counted.length}`,
          { all, counted: counted.length, troubled },
          afterOthers(counted, all, new Set(troubled)).map((one) => one.name),
        )
  })
})
