import { ErrorCode, type SentCode } from '@althar/contracts'
import { Option, Schema } from 'effect'

/*
 * The code of an error the runtime tells a client of (docs/plans/refactor.md, 3.6): its stable name and the facts
 * its words need, which a client says in its own words (@althar/contracts' errorWords). store/words/words.ts says the error's
 * message in the same words, for clients already released and for agents. An error with no code yet is said by its
 * message alone; a new one gets its code in the contract, and its case here.
 */

type Gone = NonNullable<Extract<ErrorCode, { readonly _tag: 'NotFound' }>['what']>

/** What isn't there any more, by the runtime's kind for it: the word the interface names it with. A kind not here has none. */
const gone: Readonly<Record<string, Gone>> = {
  project: 'project',
  task: 'task',
  'task thread': 'task',
  thread: 'task',
  'task thread with a ready worktree': 'worktree',
  'thread item': 'message',
  plan: 'plan',
  automation: 'automation',
  attention_request: 'call',
  provider_session: 'agent',
  folder: 'folder',
  account: 'account',
  repository: 'repository',
  output: 'output',
  document: 'document',
  file: 'file',
  note: 'note',
  preset: 'preset',
  helper: 'helper',
  change: 'change',
  remote: 'remote',
  offered_model: 'offered_model',
}

/** The codes whose words need no fact: the error's tag is its code. */
const BARE = [
  'SessionRunning',
  'NoSession',
  'RetryRefused',
  'NothingToClear',
  'AlreadyDelivered',
  'AttentionClosed',
  'QuestionUnanswered',
  'AlwaysNotOffered',
  'NothingToWaitFor',
  'NotHeld',
  'RulesChanged',
] as const satisfies ReadonlyArray<ErrorCode['_tag']>

const fieldOf = (error: object, key: string): unknown => (key in error ? Reflect.get(error, key) : undefined)

const text = (error: object, key: string): string => {
  const value = fieldOf(error, key)
  return typeof value === 'string' ? value : ''
}

/** What an error's fields say as its code, by its tag; nothing for one with none yet. */
const made = (error: unknown): unknown => {
  if (typeof error !== 'object' || error === null) return undefined
  const tag = fieldOf(error, '_tag')
  if ((BARE as ReadonlyArray<unknown>).includes(tag)) return { _tag: tag }
  switch (tag) {
    case 'NotFound': {
      const kind = text(error, 'kind')
      const what = Object.hasOwn(gone, kind) ? gone[kind] : undefined
      return { _tag: tag, ...(what === undefined ? {} : { what }) }
    }
    case 'TaskRefused':
    case 'ShipRefused':
      return { _tag: tag, why: fieldOf(error, 'why') }
    case 'CantMerge': {
      const files = fieldOf(error, 'files')
      return {
        _tag: tag,
        why: fieldOf(error, 'why'),
        ...(text(error, 'into') === '' ? {} : { into: text(error, 'into') }),
        files: Array.isArray(files) ? files.filter((file): file is string => typeof file === 'string') : [],
        detail: text(error, 'detail'),
      }
    }
    case 'NoChangeToOpen':
      return { _tag: tag, why: fieldOf(error, 'why'), ...(text(error, 'detail') === '' ? {} : { files: text(error, 'detail') }) }
    case 'ChangedSinceSeen': {
      const what = fieldOf(error, 'what')
      return { _tag: tag, ...(what === undefined ? {} : { what }) }
    }
    case 'DraftChanged':
      return { _tag: tag, what: fieldOf(error, 'what') }
    case 'NoRoom':
      return { _tag: tag, free: fieldOf(error, 'free'), needed: fieldOf(error, 'needed') }
    default:
      return undefined
  }
}

/** Whether a code is one the contract lists, with facts it lists: what a client can read, and so all the runtime sends. */
const listed = Schema.encodeUnknownOption(ErrorCode)

/**
 * The code of an error a client is told of, where it has one. An error of a coded tag whose facts the contract doesn't
 * list (a why added to the runtime's error and not to the code) has none, and is said by its message.
 */
export const codeOf = (error: unknown): SentCode | undefined => {
  const code = made(error)
  return code !== undefined && Option.isSome(listed(code)) ? (code as SentCode) : undefined
}
