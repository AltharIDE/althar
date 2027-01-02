import { basename, dirname } from 'node:path'

import { codeWords, ErrorCode, type SentCode } from '@althar/contracts'
import { products } from '@althar/connectors'
import { Option, Schema } from 'effect'

import { redacted } from '../git/gitSaid'
import { saysFull } from './diskFull'

/*
 * The code of an error the runtime tells a client of (docs/plans/refactor.md, 3.6): its stable name and the facts
 * its words need, which a client says in its own words (@althar/contracts' errorWords). store/words/words.ts says the error's
 * message in the same words, for clients already released and for agents. An error with no code yet is said by its
 * message alone; a new one gets its code in the contract, and its case here.
 */

type Gone = NonNullable<Extract<ErrorCode, { readonly _tag: 'NotFound' }>['what']>

/** What isn't there any more, by the runtime's kind for it: the word the interface names it with. A kind not here has none. */
export const gone: Readonly<Record<string, Gone>> = {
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
export const BARE = [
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
  'OutwardUncertain',
  'DraftUntitled',
  'CommandIdReused',
  'TurnInProgress',
  'DatabaseInUse',
] as const satisfies ReadonlyArray<ErrorCode['_tag']>

/** The runtime's errors that carry their code whole, made as they are refused, and are said by it. */
export const CARRIED = [
  'ChangeRefused',
  'MergeReviewRefused',
  'ServerRefused',
  'UndoRefused',
  'BranchRefused',
  'ScreenshotsRefused',
  'AttachRefused',
  'ReviewRefused',
  'LaunchRefused',
] as const satisfies ReadonlyArray<string>

/** A code of one of `tags`, as an error the runtime refuses with carries it. */
export type Carried<T extends SentCode['_tag']> = Extract<SentCode, { readonly _tag: T }>

/** The field an error that carries its code holds it in: one of `tags`, as the contract lists it. */
export const carried = <T extends SentCode['_tag']>() =>
  Schema.declare((value: unknown): value is Carried<T> => typeof value === 'object' && value !== null && '_tag' in value)

/**
 * What an error that carries its code says: the code's words, else, for a code whose words only the workspace has (its
 * computer's name, or what a worker, git or a host said), the workspace's own (`said`).
 */
export const saidOf = (code: SentCode, said = ''): string => codeWords(code) ?? said

const fieldOf = (error: object, key: string): unknown => (key in error ? Reflect.get(error, key) : undefined)

const text = (error: object, key: string): string => {
  const value = fieldOf(error, key)
  return typeof value === 'string' ? value : ''
}

const strings = (error: object, key: string): ReadonlyArray<string> => {
  const value = fieldOf(error, key)
  return Array.isArray(value) ? value.filter((one): one is string => typeof one === 'string') : []
}

/** A fact said only where there is one: left out where it is empty. */
const some = <K extends string>(key: K, value: string): { readonly [P in K]?: string } =>
  (value === '' ? {} : { [key]: value }) as { readonly [P in K]?: string }

/** A value of `literals`, else `otherwise`: what the runtime said a value it doesn't list as, before codes. */
const oneOf = (value: unknown, literals: ReadonlyArray<string>, otherwise: string): string =>
  typeof value === 'string' && literals.includes(value) ? value : otherwise

/** The last line of what a program said, which usually says why. */
export const lastLine = (output: string): string =>
  output
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line !== '')
    .at(-1) ?? ''

/** A product's name, by its id: GitHub, Linear; none for one Althar doesn't know. */
const productName = (product: string): string | undefined => Object.values(products).find((info) => info.product === product)?.name

/** A state of a draft its code lists, else none: the draft said as one that can't change now. */
const stateOf = (error: object, states: ReadonlyArray<string>) => {
  const state = text(error, 'state')
  return states.includes(state) ? { state } : {}
}

/** What an error's fields say as its code, by its tag; nothing for one with none yet. */
const made = (error: unknown): unknown => {
  if (typeof error !== 'object' || error === null) return undefined
  const tag = fieldOf(error, '_tag')
  if ((BARE as ReadonlyArray<unknown>).includes(tag)) return { _tag: tag }
  switch (tag) {
    // The store's own failures say nothing to a person, but for the one they can put right.
    case 'SqlError':
      return saysFull(error) ? { _tag: 'DiskFull' } : undefined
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
        ...some('change', text(error, 'change')),
      }
    }
    case 'NotInWorkspace': {
      const said = fieldOf(error, 'said')
      return { _tag: tag, why: fieldOf(error, 'why'), name: text(error, 'name'), ...(typeof said === 'string' ? { said } : {}) }
    }
    case 'NoChangeToOpen': {
      // The files by their paths, and in the words a workspace of the release before sent them in, for its clients.
      const paths = fieldOf(error, 'files')
      return {
        _tag: tag,
        why: fieldOf(error, 'why'),
        ...(text(error, 'detail') === '' ? {} : { files: text(error, 'detail') }),
        ...(Array.isArray(paths) && paths.length > 0 ? { paths: strings(error, 'files') } : {}),
        ...(text(error, 'branch') === '' ? {} : { branch: text(error, 'branch') }),
        ...(text(error, 'on') === '' ? {} : { on: text(error, 'on') }),
      }
    }
    case 'ChangedSinceSeen': {
      const what = fieldOf(error, 'what')
      return { _tag: tag, ...(what === undefined ? {} : { what }) }
    }
    case 'DraftChanged':
      return { _tag: tag, what: fieldOf(error, 'what') }
    case 'NoRoom':
      return { _tag: tag, free: fieldOf(error, 'free'), needed: fieldOf(error, 'needed') }
    case 'NotARepository':
      return { _tag: tag, path: text(error, 'path') }
    case 'FolderRefused': {
      const why = oneOf(
        fieldOf(error, 'reason'),
        ['unreadable', 'too_wide', 'too_many', 'broken_repository', 'repositories_inside'],
        'taken',
      )
      const count = fieldOf(error, 'count')
      const path = text(error, 'path')
      return {
        _tag: tag,
        why,
        folder: basename(path),
        ...(why === 'taken' ? { in: basename(dirname(path)) } : {}),
        ...(why === 'too_many' && typeof count === 'number' ? { count } : {}),
        ...(why === 'repositories_inside' && Array.isArray(fieldOf(error, 'names')) ? { names: strings(error, 'names') } : {}),
      }
    }
    case 'GitFailed': {
      const on = text(error, 'missing')
      return on === '' ? { _tag: tag } : { _tag: 'GitMissing', on }
    }
    case 'CloneRefused':
      return {
        _tag: tag,
        why: oneOf(fieldOf(error, 'reason'), ['sso', 'not_found', 'unreachable'], 'failed'),
        remote: text(error, 'remote'),
        host: text(error, 'host'),
      }
    case 'PublishRefused': {
      const why = oneOf(fieldOf(error, 'reason'), ['has_remote', 'taken'], 'push_failed')
      return { _tag: tag, why, remote: text(error, 'remote'), ...(why === 'has_remote' ? {} : { host: text(error, 'host') }) }
    }
    case 'RepositoryRefused':
      return text(error, 'reason') === 'taken'
        ? { _tag: tag, why: 'taken', name: text(error, 'name'), in: basename(text(error, 'parent')) }
        : { _tag: tag, why: 'no_name' }
    case 'RepositoriesNeeded':
      return { _tag: tag, unknown: strings(error, 'unknown'), choices: strings(error, 'choices') }
    case 'BranchNotFound':
      return { _tag: tag, repository: text(error, 'repository'), branch: text(error, 'branch') }
    case 'ProjectRefused':
    case 'DocumentRefused':
    case 'AccountRefused':
      return { _tag: tag, why: fieldOf(error, 'reason') }
    case 'TableRefused': {
      const line = fieldOf(error, 'line')
      return { _tag: tag, why: fieldOf(error, 'reason'), ...(typeof line === 'number' ? { line } : {}) }
    }
    case 'UnknownAgent':
      return { _tag: tag, agentId: text(error, 'agentId') }
    case 'OptionUnavailable':
      return { _tag: tag, value: text(error, 'value') }
    case 'CoordinatorUnavailable':
      return { _tag: tag, name: text(error, 'agentName') }
    // Each by its name, where its words name it.
    case 'ImageRefused':
    case 'FileRefused': {
      const why = fieldOf(error, 'reason')
      const named = (
        tag === 'ImageRefused' ? ['unsupported', 'too_large', 'missing'] : ['too_large', 'too_many_files', 'unreadable', 'missing']
      ).includes(String(why))
      return { _tag: tag, why, ...(named ? some('name', text(error, 'name')) : {}) }
    }
    case 'NoteRefused': {
      const most = fieldOf(error, 'most')
      return { _tag: tag, why: fieldOf(error, 'why'), ...(typeof most === 'number' ? { most } : {}) }
    }
    case 'NotConnected':
      return { _tag: tag, ...some('service', productName(text(error, 'product')) ?? '') }
    case 'NotAnIssue':
      return { _tag: tag, what: text(error, 'what') }
    // Said by the workspace, naming its computer: nothing of it crosses that the code's words would need.
    case 'CliSignedOut':
      return { _tag: tag }
    case 'CliUnanswered':
      return { _tag: tag, tool: text(error, 'tool') }
    case 'CliElsewhere':
      return { _tag: tag, tool: text(error, 'tool'), address: text(error, 'address') }
    case 'OtherAccount':
      return { _tag: tag, login: text(error, 'login'), expected: text(error, 'expected') }
    case 'ConnectorFailed': {
      const why = oneOf(
        fieldOf(error, 'reason'),
        ['unauthorized', 'forbidden', 'not_found', 'rate_limited', 'unreachable', 'invalid_response'],
        'rejected',
      )
      // What the service said, only for a refusal its words quote: elsewhere it is a request's own error, or a page's body.
      const said = why === 'forbidden' || why === 'rejected' ? lastLine(text(error, 'message')) : ''
      return { _tag: tag, why, service: productName(text(error, 'product')) ?? 'The service', ...some('said', said) }
    }
    case 'PushRefused': {
      // Every fact is redacted here, for a refusal kept before Althar hid secrets in what git said.
      const why = text(error, 'why')
      const signIn = fieldOf(error, 'signIn')
      const needs = fieldOf(error, 'needs')
      // Pushed with a connection's sign-in and refused: whose, and what its host's tokens need, which only its workspace says.
      const withSignIn = (why === 'forbidden' || why === 'denied') && typeof signIn === 'object' && signIn !== null
      const held = why === 'protected' && Array.isArray(needs)
      // Only what its words say: what the remote said, for one it refused, or its push address, or the files held back; the host
      // by name, where the person's own git pushed there.
      const saysSaid = why === 'refused' || why === 'no_push_address' || held
      const saysHost = !withSignIn && ['forbidden', 'denied', 'protected', 'unreachable', 'unanswered', 'failed'].includes(why)
      return {
        _tag: tag,
        why: withSignIn ? `sign_in_${why}` : why,
        remote: redacted(text(error, 'remote')),
        ...(saysSaid ? some('said', redacted(text(error, 'said'))) : {}),
        ...(saysHost ? some('host', redacted(text(error, 'host'))) : {}),
        ...(held ? { needs: strings(error, 'needs') } : {}),
      }
    }
    // The command that signs it out, only where it stays: the words say it then, and it names a folder on the workspace's computer.
    case 'SignOutFailed':
      return fieldOf(error, 'staying') === true ? { _tag: tag, staying: true, line: text(error, 'line') } : { _tag: tag, staying: false }
    case 'DraftClosed':
      return { _tag: tag, ...stateOf(error, ['filed', 'discarded', 'filing']) }
    case 'ChangesClosed':
      return { _tag: tag, ...stateOf(error, ['applied', 'discarded', 'applying']) }
    case 'ReviewDraftClosed':
      return { _tag: tag, ...stateOf(error, ['posted', 'discarded', 'posting']) }
    case 'ReviewDraftIncomplete':
      return { _tag: tag, missing: fieldOf(error, 'missing') }
    case 'RuleOnAnotherList':
      return {
        _tag: tag,
        pattern: text(error, 'pattern'),
        exact: fieldOf(error, 'exact') === true,
        list: fieldOf(error, 'list') === 'never' ? 'never' : 'ask',
      }
    default:
      return (CARRIED as ReadonlyArray<unknown>).includes(tag) ? fieldOf(error, 'code') : undefined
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
