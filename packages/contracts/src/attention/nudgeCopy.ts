import { words } from '@althar/words'

import type { StuckStep } from '../api/shared'
import { READY_WORDS, type ReadyKind, readyKindWord, type ReadyWord } from './waiting'

/*
 * Which sentence a notification's body is, and what it places: a nudge carries it beside the body it says in the workspace's
 * language (`AttentionEvent`'s `copy`), so the app says it in its own. A newer workspace may send a sentence an older app
 * doesn't know, or a fact it doesn't read: that app says the body as the workspace wrote it (`nudgeWordsOf` answers nothing).
 */

type Step = StuckStep['step']

/** A notification's sentence, by what it places. */
export type NudgeCopy =
  | { readonly key: 'usage'; readonly agent: string; readonly step: Step }
  | { readonly key: 'stuck'; readonly step: Step }
  | { readonly key: 'waiting'; readonly asked: string }
  | { readonly key: 'question'; readonly asked: string; readonly more: number }
  | { readonly key: 'command'; readonly program: string }
  | { readonly key: 'reason'; readonly reason: string }
  | { readonly key: 'issues'; readonly drafts: number; readonly changes: number }
  | { readonly key: 'abandoned'; readonly title?: string | undefined }
  | { readonly key: 'ready'; readonly said: string }
  | { readonly key: 'drafted'; readonly number: number; readonly author: string }
  /** A ready task said in its card's word. */
  | { readonly key: 'word'; readonly word: ReadyKind }

/** A sentence as the wire carries it: its key, and each fact it places as text. */
export interface NudgeCopyWire {
  readonly key: string
  readonly with?: Readonly<Record<string, string>> | undefined
}

const STEPS: ReadonlyArray<Step> = ['implement', 'review', 'settle', 'publish']

/** A sentence, in the language in use. */
export const nudgeWords = (copy: NudgeCopy): string => {
  const said = words.errors.work.nudges
  switch (copy.key) {
    case 'usage':
      return said.usage(copy.agent, said.during[copy.step])
    case 'stuck':
      return said.stuck(said.steps[copy.step])
    case 'waiting':
      return said.waiting(copy.asked)
    case 'question':
      return said.question(copy.asked, copy.more)
    case 'command':
      return said.command(copy.program)
    case 'reason':
      return said.reason(copy.reason)
    case 'issues':
      return said.issues(copy.drafts, copy.changes)
    case 'abandoned':
      return said.abandoned(copy.title)
    case 'ready':
      return said.ready(copy.said)
    case 'drafted':
      return said.drafted(copy.number, copy.author)
    case 'word':
      return readyKindWord(copy.word)
  }
}

/** A sentence for the wire. */
export const nudgeCopyWire = (copy: NudgeCopy): NudgeCopyWire => {
  const { key, ...facts } = copy
  if (copy.key === 'word')
    return { key, with: copy.word.key === 'found' ? { word: 'found', findings: String(copy.word.findings) } : { word: copy.word.key } }
  const placed: Record<string, string> = {}
  for (const [name, value] of Object.entries(facts)) if (value !== undefined) placed[name] = String(value)
  return { key, with: placed }
}

const count = (value: string | undefined): number | undefined => (value !== undefined && /^\d+$/.test(value) ? Number(value) : undefined)

/** A sentence as the wire carries it, where this app knows it and each fact it places; nothing otherwise. */
export const nudgeCopyOf = (wire: NudgeCopyWire | undefined): NudgeCopy | undefined => {
  if (wire === undefined) return undefined
  const facts = wire.with ?? {}
  const step = STEPS.find((one) => one === facts.step)
  const text = (name: string) => facts[name]
  switch (wire.key) {
    case 'usage': {
      const agent = text('agent')
      return agent !== undefined && step !== undefined ? { key: 'usage', agent, step } : undefined
    }
    case 'stuck':
      return step !== undefined ? { key: 'stuck', step } : undefined
    case 'waiting': {
      const asked = text('asked')
      return asked !== undefined ? { key: 'waiting', asked } : undefined
    }
    case 'question': {
      const asked = text('asked')
      const more = count(text('more'))
      return asked !== undefined && more !== undefined ? { key: 'question', asked, more } : undefined
    }
    case 'command': {
      const program = text('program')
      return program !== undefined ? { key: 'command', program } : undefined
    }
    case 'reason': {
      const reason = text('reason')
      return reason !== undefined ? { key: 'reason', reason } : undefined
    }
    case 'issues': {
      const drafts = count(text('drafts'))
      const changes = count(text('changes'))
      return drafts !== undefined && changes !== undefined ? { key: 'issues', drafts, changes } : undefined
    }
    case 'abandoned':
      return { key: 'abandoned', title: text('title') }
    case 'ready': {
      const said = text('said')
      return said !== undefined ? { key: 'ready', said } : undefined
    }
    case 'drafted': {
      const number = count(text('number'))
      const author = text('author')
      return number !== undefined && author !== undefined ? { key: 'drafted', number, author } : undefined
    }
    case 'word': {
      const word = READY_WORDS.find((one): one is ReadyWord => one === text('word'))
      if (word === undefined) return undefined
      if (word !== 'found') return { key: 'word', word: { key: word } }
      const findings = count(text('findings'))
      return findings !== undefined ? { key: 'word', word: { key: 'found', findings } } : undefined
    }
    default:
      return undefined
  }
}

/** A notification's body in the language in use, from the sentence a workspace sent; its body as the workspace wrote it where this app doesn't know that sentence. */
export const nudgeBodyOf = (event: { readonly body: string; readonly copy?: NudgeCopyWire | undefined }): string => {
  const copy = nudgeCopyOf(event.copy)
  return copy === undefined ? event.body : nudgeWords(copy)
}
