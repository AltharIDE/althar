import type { PermissionOption } from '@agentclientprotocol/sdk'
import { vectors } from '@althar/testing/vectors'
import { describe, it } from '@effect/vitest'

import {
  answerFor,
  carriedRefusal,
  type PermissionDecision,
  promptBlocks,
  type PromptPart,
  refusalLine,
  refusalSaid,
} from '../../src/connection/agentConnection'
import { agents, type PermissionMeanings } from '../../src/registry/registry'
import { codexLikeMeanings } from '../../src/testing'

/*
 * What Althar sends an agent, for the Rust to send the same (apps/runtime/crates/agents/tests/agents/vectors/answers.rs):
 * the option that carries a decision out, among whatever an agent offers, a refusal in words, and what goes in a prompt.
 */

const file = new URL('../../../../apps/runtime/crates/agents/tests/vectors/answers.json', import.meta.url)

const KINDS = ['allow_once', 'allow_always', 'reject_once', 'reject_always'] as const

/** Every id an agent's entry gives a meaning, and some it gives none, each with a kind an agent could say of it. */
const offers = (meanings: PermissionMeanings): ReadonlyArray<ReadonlyArray<PermissionOption>> => {
  const option = (optionId: string, kind: PermissionOption['kind']): PermissionOption => ({ optionId, name: optionId, kind })
  const allows = Object.keys(meanings.allowScopes).map((id) => option(id, 'allow_once'))
  const rejects = [...meanings.rejectAndContinue, ...meanings.rejectAndStop].map((id) => option(id, 'reject_once'))
  const plain = KINDS.map((kind) => option(`a-${kind}`, kind))
  const each = [...allows, ...rejects, ...plain].map((one) => [one])
  return [[], ...each, [...allows, ...rejects], [...rejects, ...plain], [...plain].reverse(), rejects.toReversed(), allows.toReversed()]
}

/** Names a system takes that an address has to write otherwise. */
const NAMES = [
  'plain.txt',
  'with space.txt',
  'a#b?c.md',
  '100%.txt',
  '%41.txt',
  'back\\slash.txt',
  'tab\there',
  'line\nfeed\rreturn',
  'quote"\'`.txt',
  '<a>{b}[c]|^~.txt',
  'é ü 日本 🎉.png',
  'semi;colon,comma@at&and=eq+plus$!*().txt',
  'trailing/',
  '../up/./here.txt',
  'double//slash.txt',
  '\u0001\u007f.bin',
]

// Left out on Windows, whose own paths Node would read these made-up ones by.
describe.skipIf(process.platform === 'win32')('what Althar sends an agent, for the Rust', () => {
  it('is the same option, the same words and the same prompt', () => {
    const { vector, kept } = vectors(file)
    const meant: Readonly<Record<string, PermissionMeanings>> = {
      none: { rejectAndContinue: [], rejectAndStop: [], allowScopes: {} },
      'codex-like': codexLikeMeanings,
      ...Object.fromEntries(Object.values(agents).map((agent) => [agent.id, agent.permissions])),
    }
    for (const [name, meanings] of Object.entries(meant))
      offers(meanings).forEach((options, at) => {
        for (const decision of ['allow', 'reject'] as const)
          vector(
            `${name}, offer ${at}, ${decision}`,
            { ask: 'option', options, decision, meanings },
            answerFor(options, decision, meanings),
          )
      })

    for (const title of ['Run git push', ''])
      for (const reason of [undefined, '', 'Not now', 'Not now.', 'Not now..', '.'])
        for (const decidedBy of [undefined, 'rules', 'coordinator'] as const) {
          const decided: PermissionDecision = {
            decision: 'reject',
            ...(reason === undefined ? {} : { reason }),
            ...(decidedBy === undefined ? {} : { decidedBy }),
          }
          vector(`${title || 'no title'}, ${reason ?? 'no reason'}, ${decidedBy ?? 'a person'}`, { ask: 'refusal', title, decided }, [
            refusalLine(title, decided),
            refusalSaid(title, decided),
            carriedRefusal(refusalSaid(title, decided), 'Go on.'),
          ])
        }

    const image: PromptPart = { data: 'aGk=', mimeType: 'image/png' }
    const parts = (path: string): ReadonlyArray<PromptPart> => [
      { path, name: 'a file', mimeType: null, bytes: 3, folder: false },
      image,
      { path, name: 'a text', mimeType: 'text/plain', bytes: 3, folder: false, text: '' },
      { path, name: 'a text', mimeType: null, bytes: 3, folder: false, text: 'its words' },
      { path, name: 'a folder', mimeType: 'text/plain', bytes: 3, folder: true, text: 'none of its own' },
    ]
    for (const name of NAMES)
      for (const takes of [true, false]) {
        const path = `/home/someone/${name}`
        const info = { images: takes, embeddedContext: takes }
        vector(`${JSON.stringify(name)}, ${takes ? 'taken' : 'not taken'}`, { ask: 'prompt', parts: parts(path), takes: info }, [
          ...promptBlocks('Look.', parts(path), info),
        ])
      }
    kept()
  })
})
