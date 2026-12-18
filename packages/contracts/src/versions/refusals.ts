import { inEnglish } from '@althar/words'
import { SchemaAST } from 'effect'

import { ApiError } from '../api/shared'
import { codeWords } from '../words/errorWords'
import { ErrorCode } from './errorCodes'

/*
 * What a client decides an error by (docs/plans/refactor.md, 3.6): its code, never the words it came in. A screen that
 * acts on one failure and not another (a name taken, a sign-in to make again, a merge that conflicts) asks for its
 * code's name and why here. A workspace of an older release sends no code, and a newer one may send one this client doesn't
 * know: either is decided by what it sent before codes, in this one place: the reason, which names the code or one it
 * was renamed to; the why it sent, for the refusals that sent one; and else its words, which say a why where they are
 * the code's own sentence for it. Where its words can't tell, the refusal has no why: never a wrong one.
 */

/** A failure as a client decides it: its code's name, and its why, where it has one. */
export interface Refusal {
  readonly name: string
  readonly why?: string
}

/** The facts a code is told apart by within its kind: its why, what isn't there, a draft's state, the agent holding it. */
const WHYS = ['why', 'what', 'state', 'missing', 'agent'] as const

const whyOf = (code: object): string | undefined => {
  for (const key of WHYS) {
    // An issue link's `what` is its host's word for what it is, not a kind of refusal.
    if (key === 'what' && Reflect.get(code, '_tag') === 'NotAnIssue') continue
    const value: unknown = Reflect.get(code, key)
    if (typeof value === 'string') return value
  }
  return undefined
}

/**
 * How the release before codes sent a refusal a code says now, by its reason: the codes it may be (`names`, the first
 * where its words don't tell), a why its reason always meant (`why`), and what it is where nothing else tells
 * (`otherwise`).
 */
interface Before {
  readonly names: ReadonlyArray<ErrorCode['_tag']>
  readonly why?: string
  readonly otherwise?: Refusal
}

/** The reasons whose code has another name, or more than one, or whose reason meant one why. */
const BEFORE: Readonly<Record<string, Before>> = {
  CommandOutcomeUnknown: { names: ['CommandRefused'], why: 'outcome_unknown' },
  CommandUnavailable: { names: ['CommandRefused'], why: 'unrecorded' },
  CommandCapacity: { names: ['CommandRefused'], why: 'too_many' },
  InvalidCommand: { names: ['CommandRefused'] },
  // The API's receipt of a command id used for another action, or Althar's own record of one made twice.
  CommandIdReused: { names: ['CommandRefused', 'CommandIdReused'], otherwise: { name: 'CommandIdReused' } },
  // A device's, or a connection's; else the client's own end of a connection, which is no code of the workspace's.
  AuthenticationFailed: { names: ['DeviceRefused'], otherwise: { name: 'AuthenticationFailed' } },
  IdentityUnavailable: { names: ['DeviceRefused'], why: 'unreadable' },
  InvalidRequest: { names: ['DeviceRefused'], why: 'bad_request' },
  ClientAlreadyRegistered: { names: ['DeviceRefused'], why: 'key_taken' },
  ClientLimit: { names: ['DeviceRefused'], why: 'too_many' },
  ClientNotFound: { names: ['DeviceRefused'] },
  ClientRevoked: { names: ['DeviceRefused'], why: 'revoked' },
  SocketUnavailable: { names: ['ConnectionRefused'], why: 'no_socket' },
  PairingLimit: { names: ['PairingRefused'], why: 'too_many' },
  // The workspace's pairing, or the desktop's switch for phones.
  PhonesCantReach: { names: ['PairingRefused', 'PhonesRefused'], otherwise: { name: 'PhonesRefused' } },
  ApprovalUnavailable: { names: ['ApprovalRefused'], why: 'unavailable' },
  ApprovalEnrollmentRefused: { names: ['ApprovalRefused'], why: 'key_refused' },
  WorkerUnavailable: { names: ['FolderSnapshotRefused'] },
  WorkerNotRemoved: { names: ['WorkerRefused'], why: 'not_removed' },
  WorkerNotUpdated: { names: ['WorkerRefused'], why: 'not_updated' },
  WorkerNotAdded: { names: ['WorkerRefused'], why: 'not_added' },
  WorkerNotChanged: { names: ['WorkerRefused'], why: 'not_changed' },
  // What a workspace's workers and windows elsewhere asked for that isn't there; else a file a worker couldn't give, in its words.
  // A file a worker couldn't give was sent as not found, in the worker's own words, which tell it from no other.
  NotFound: { names: ['NotFound'] },
  // The agents' catalog's words for an agent it blocks are its own.
  AcpConnectionRefused: { names: ['AgentConnectionRefused'], otherwise: { name: 'AgentConnectionRefused', why: 'blocked' } },
  // A preset, a goal, or where a task runs: by its words alone.
  Invalid: { names: ['PresetRefused', 'GoalRefused', 'PlacementRefused'], otherwise: { name: 'Invalid' } },
  ChangeRefused: { names: ['ChangeRefused', 'PresetRefused'] },
}

/** A code's schema, by its name. */
const memberOf = (name: string): SchemaAST.Objects | undefined =>
  (ErrorCode.ast as SchemaAST.Union).types
    .filter(SchemaAST.isObjects)
    .find((member) =>
      member.propertySignatures.some((field) => field.name === '_tag' && SchemaAST.isLiteral(field.type) && field.type.literal === name),
    )

const literalsIn = (ast: SchemaAST.AST): ReadonlyArray<string> =>
  SchemaAST.isUnion(ast) ? ast.types.flatMap(literalsIn) : SchemaAST.isLiteral(ast) && typeof ast.literal === 'string' ? [ast.literal] : []

/** A fact as empty as its type allows, for words that need none of it: a code's own sentence says nothing of them. */
const blankOf = (ast: SchemaAST.AST): unknown =>
  SchemaAST.isString(ast)
    ? ''
    : SchemaAST.isNumber(ast)
      ? 0
      : SchemaAST.isBoolean(ast)
        ? false
        : SchemaAST.isArrays(ast)
          ? []
          : literalsIn(ast)[0]

/**
 * A code of that name with no facts but its why: each of its whys, and none, with what its words need left empty.
 * Undefined for a name the contract doesn't list.
 */
const shapesOf = (name: string): ReadonlyArray<{ readonly why?: string; readonly code: ErrorCode }> | undefined => {
  const member = memberOf(name)
  if (member === undefined) return undefined
  const fields = member.propertySignatures.filter((field) => field.name !== '_tag')
  const optional = (field: (typeof fields)[number]) =>
    SchemaAST.isUnion(field.type) && field.type.types.some((type) => type._tag === 'Undefined')
  const key = WHYS.find((one) => fields.some((field) => field.name === one))
  const keyed = fields.find((field) => field.name === key)
  const required = fields.filter((field) => field.name !== key && !optional(field))
  const blank = Object.fromEntries(required.map((field) => [String(field.name), blankOf(field.type)]))
  const whys = key === undefined ? [] : literalsIn(keyed?.type ?? SchemaAST.never).filter((why) => why !== 'unknown')
  return [
    ...whys.map((why) => ({ why, code: { _tag: name, ...blank, [key ?? 'why']: why } as unknown as ErrorCode })),
    // Without one, where a code may leave it out.
    ...(keyed === undefined || optional(keyed) ? [{ code: { _tag: name, ...blank } as unknown as ErrorCode }] : []),
  ]
}

/**
 * Words the release before said with facts in them, and the why each is of, by the code: where a task runs, as a
 * worker's own check or the task's plan said it; what a workspace's workers and windows elsewhere asked for; a push a
 * connection's sign-in made; a folder taken; and a preset's name taken.
 */
const SAID: Readonly<Partial<Record<ErrorCode['_tag'], ReadonlyArray<readonly [RegExp, string]>>>> = {
  PlacementRefused: [
    [/^This task runs on .+\. Move it to .+ first, then to Local\.$/, 'on_worker'],
    [/^This task runs on .+\.$/, 'workspace'],
    [/^Reviews of pull requests run on .+\.$/, 'review'],
    [/ (needs a repository to work in|takes one repository at a time|takes up to \d+ repositories at a time)\.$/, 'repositories'],
    [/ isn’t connected to this project now\.$/, 'gone'],
    [/ has no room for another task now\.$/, 'busy'],
    [/ is out of disk space or memory\.$/, 'full'],
    [/ doesn’t have the lead’s agent\.$/, 'agent'],
    [/^The lead’s agent isn’t signed in on /, 'signed_out'],
    [/ hasn’t checked it can run a task yet\. /, 'unchecked'],
    [/ hasn’t started the lead’s agent once yet: |^The lead’s agent couldn’t start on /, 'agent_starts'],
    [/ can’t start its agents’ sandbox/, 'sandbox'],
    [/ GB free, too little for a task\.$/, 'disk'],
    [/ has no git, which a task’s checkout needs\.$/, 'git'],
    [/ doesn’t offer .+\. Pick a model it has\.$/, 'model'],
    [/ couldn’t bring its work home just now, so it stays there\. /, 'not_brought_back'],
    [/ Reconnect it and move it again, or move it from what its last turn brought home\.$/, 'close_failed'],
  ],
  NotFound: [
    [/^The task has no file at .+\.$/, 'task_file'],
    [/^No terminal .+\.$/, 'terminal'],
  ],
  PushRefused: [
    [/ didn’t take .+ for a push to .+\. Connect .+ again in Settings › Code hosts, then try again\.$/, 'sign_in_denied'],
    [
      / won’t take a push to .+: the account may only read there\. | refused .+: it can read the repository but not push to it\. | refused a push to .+ with /,
      'sign_in_forbidden',
    ],
  ],
  RepositoryRefused: [[/^There’s a folder named .+ already\. Choose another place, or rename the project\.$/, 'taken']],
  PresetRefused: [[/^Another preset is called .+\.$/, 'name_taken']],
  CloudRefused: [[/^@.+ is taken\.$/, 'handle_taken']],
}

/**
 * A sentence whichever word it has for the workspace or a task's folder: a release before 0.13 said "home" where this one
 * says "workspace", and "workspace" where it says "folder", and its refusals are still told by their words. A project was
 * on its home, and is in its workspace.
 */
const unnamed = (sentence: string) =>
  sentence.replace(/\b(?:home|workspace|folder)(?=s?\b)/giu, 'place').replace(/\b(?:on|in)(?= this place\b)/giu, 'in')

/** The why a refusal's words say of a code of that name: none where they're that code's without one; undefined where they aren't that code's. */
const byWords = (name: ErrorCode['_tag'], message: string): { readonly why?: string } | undefined => {
  for (const [pattern, why] of SAID[name] ?? []) if (pattern.test(message)) return { why }
  const told = unnamed(message)
  for (const { why, code } of shapesOf(name) ?? []) {
    // A workspace says its message in English, whatever language this client is in.
    const said = inEnglish(() => codeWords(code))
    if (said === undefined || said === '') continue
    // Undo's words are followed by the files it names.
    if (said === message || unnamed(said) === told || (name === 'UndoRefused' && message.startsWith(`${said} `)))
      return why === undefined ? {} : { why }
  }
  return undefined
}

/** The whys a refusal sent before codes, as its code says each now: a push a connection's sign-in made is told by its words. */
const sentWhy = (name: string, why: string, message: string): string => {
  if (name === 'PushRefused' && (why === 'forbidden' || why === 'denied')) {
    const signedIn = byWords('PushRefused', message)?.why
    if (signedIn?.startsWith('sign_in_') === true) return signedIn
  }
  return why
}

/** What a client decides an error by from what a workspace sent before codes: its reason, its why, and else its words. */
const before = (error: ApiError): Refusal => {
  const known = BEFORE[error.reason]
  const names: ReadonlyArray<string> = known?.names ?? [error.reason]
  const [first = error.reason] = names
  if (known?.why !== undefined) return { name: first, why: known.why }
  for (const name of names) {
    if (memberOf(name) === undefined) continue
    const told = byWords(name as ErrorCode['_tag'], error.message)
    if (told !== undefined) return told.why === undefined ? { name } : { name, why: told.why }
  }
  if (error.why !== undefined) return { name: first, why: sentWhy(first, error.why, error.message) }
  return known?.otherwise ?? { name: first }
}

/**
 * What a client decides an error by: its code's name and why, as this release reads them; from a workspace that sends none,
 * or a code this release doesn't know, what it sent before codes. Undefined for what isn't the API's error.
 */
export const refusalOf = (error: unknown): Refusal | undefined => {
  if (!(error instanceof ApiError)) return undefined
  if (error.code !== undefined && error.code._tag !== 'Unknown') {
    const why = whyOf(error.code)
    return why === undefined ? { name: error.code._tag } : { name: error.code._tag, why }
  }
  return before(error)
}

/** Whether an error is the refusal of that name, and, where given, of one of those whys. */
export const refusedAs = (error: unknown, name: ErrorCode['_tag'], ...whys: ReadonlyArray<string>): boolean => {
  const refusal = refusalOf(error)
  return refusal?.name === name && (whys.length === 0 || (refusal.why !== undefined && whys.includes(refusal.why)))
}
