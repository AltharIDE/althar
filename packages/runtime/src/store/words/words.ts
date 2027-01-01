import { posix } from 'node:path'

import { codeWords } from '@althar/contracts'
import { productInfo } from '@althar/connectors'
import {
  closingErrorLine,
  closingFailureOf,
  firstErrorLine,
  localCauseOf,
  type StartFailure,
  startFailureOf,
} from '@althar/provider-adapters'
import { sendSizeWords } from '@althar/worker-protocol/agent-runs'
import { Cause, Option } from 'effect'

import type { LeftOut } from '../../agents/tools/workerMcp'
import { thisDevice } from './device'
import { redact } from '../artifacts/diagnostics'
import { codeOf, lastLine } from '../../kit/errors/errorCodes'
import { type GitFailure, gitLine, gitSummary, redacted, subcommandOf } from '../../kit/git/gitSaid'
import { pushDetailOf, secondsOf } from './pushFailure'

/*
 * What went wrong, in words a person reads in the window. The runtime's
 * errors carry what happened for the log; these say it the way the interface
 * does (docs/glossary.md: tasks, leads and agents, never sessions, runs or
 * failures). An error with a code (kit/errors/errorCodes.ts) is said in the words a
 * client says of it (@althar/contracts' codeWords), so a client already
 * released, which shows these as they are, an agent and the window read one
 * sentence. Anything not listed here says only that the runtime couldn't do
 * it; the log has the rest.
 */

const tagOf = (error: unknown): string =>
  typeof error === 'object' && error !== null && '_tag' in error && typeof error._tag === 'string' ? error._tag : 'Unknown'

const fieldOf = (error: unknown, key: string): unknown =>
  typeof error === 'object' && error !== null && key in error ? (error as Record<string, unknown>)[key] : undefined

const text = (error: unknown, key: string): string => {
  const value = fieldOf(error, key)
  return typeof value === 'string' ? value : ''
}

/**
 * What to do when the sandbox cannot reach the device (a Flatpak's host):
 * the permission, and how it is given. The same sentence the Codex bridge
 * prints, so it reaches the person either way.
 */
const hostDenied =
  'Althar can’t reach this computer from inside its Flatpak sandbox. Give the Flatpak permission to talk to org.freedesktop.Flatpak (flatpak override --user --talk-name=org.freedesktop.Flatpak dev.althar.app), then try again.'

/** A sentence, with its full stop. */
export const sentence = (words: string): string => (/[.!?…]$/.test(words) ? words : `${words}.`)

/**
 * OpenCode 1.x on a data folder OpenCode 2 has migrated: 2's `workspace_domain`
 * rebuilt the `workspace` table without `project_id`, which 1.x still updates
 * when it opens a repository, so it stops on every start there (anomalyco/opencode#42170).
 * Neither `opencode upgrade` nor 1.x's installer moves to 2 (the installer refuses
 * a 2.x version): OpenCode 2 has an installer of its own, which its docs give for
 * each platform. Seen 2 November 2026, 1.18.31 against 2.2.5.
 */
const olderOpenCode = /no such column: project_id/
const olderOpenCodeWords =
  'OpenCode’s own database was moved on by OpenCode 2, and this OpenCode is 1.x, which can’t open it. Install OpenCode 2 (opencode.ai/v2/docs says how), then try again.'

/** An agent that no longer has the session Althar sent to, as its process died: what it said ("Resource not found") stays its detail. */
export const lostWords = (agent: string) => `${agent} had lost this conversation.`

/** The same, where Althar started the agent afresh on the thread for it. */
export const startedAfreshWords = (agent: string) => `${agent} had lost this conversation. Started it afresh.`

/** An agent whose account is signed out, as a step's call says it: the call itself offers signing in again. */
export const signedOutWords = 'The agent is signed out. Sign it in again in Settings, then try again.'

/** An agent whose sign-in was there and has ended: the same way on, signing in again, as a step's call offers. After "<agent> couldn't start.", so its agent isn't named again. */
export const signInEndedWords = 'Its sign-in has ended. Sign it in again in Settings, then try again.'

/** An agent that couldn't reach its servers: nothing to sign in, the connection to look at. */
export const unreachableWords = (device: string) => `Its servers can't be reached. Check ${device}'s connection, then try again.`

/**
 * A start whose agent doesn't list the model it was put on just now, where it listed it lately: an agent's list can come
 * back short for a while, so it is asked again for a while before the work goes elsewhere.
 */
export const modelMissingWords = (agent: string, model: string, within: string) =>
  `${agent} doesn't list ${model} just now. Asking it again for up to ${within} before the work goes to another agent.`

/** A start whose agent stopped listing its model, and still didn't list it when asked again for a while. */
export const modelGoneWords = (model: string, within: string) =>
  `It stopped listing ${model}, and still didn't after ${within} of asking again.`

/** An agent that couldn't start where the folder it starts in is gone: deleted by hand, or a Local task's checkout moved. */
export const folderGoneWords = (path: string) => `Its folder isn't there any more: ${path}.`

/** A program as the line names it: an absolute path of the person's computer by its name alone. */
const programName = (program: string) => posix.basename(program) || program

/** Why an MCP server isn't on a worker, a sentence naming it, as `@althar/words`' `mcpWhy` says it. */
const mcpWhy = (left: LeftOut, worker: string): string => {
  switch (left.why) {
    case 'update':
      return `Update ${worker} to give its leads ${left.name}.`
    case 'missing':
      return `${left.name} starts ${programName(left.program)}, which isn’t installed on ${worker}.`
    case 'checking':
      return `${worker} is still getting ${programName(left.program)} ready for ${left.name}.`
    case 'unreachable':
      return `${left.name} can’t be reached from ${worker}.`
  }
}

/**
 * The quiet line for MCP servers a lead started without on a worker, each with why, in the worker's name as Settings shows
 * it. The window says it in its language by its key (`mcpLeftOut`), with each server's name, why and program as JSON;
 * the title and description are the English an older window shows.
 */
export const missingMcpWords = (worker: string, left: ReadonlyArray<LeftOut>) => ({
  title: left.length === 1 ? `${left[0]?.name} isn’t on ${worker}.` : `${left.length} of its MCP servers aren’t on ${worker}.`,
  description: left.map((one) => mcpWhy(one, worker)).join(' '),
  copy: {
    key: 'mcpLeftOut',
    with: {
      worker,
      servers: JSON.stringify(
        left.map((one) => ({ name: one.name, why: one.why, ...('program' in one ? { program: programName(one.program) } : {}) })),
      ),
    },
  },
})

/** What a start lacked on its worker, to compare with the last: the worker's id, and each server's name and why, sorted; null where nothing was. */
export const missingMcpKey = (workerId: string, left: ReadonlyArray<LeftOut>): string | null =>
  left.length === 0
    ? null
    : JSON.stringify([workerId, left.map(({ name, why }) => [name, why]).sort(([a], [b]) => (a! < b! ? -1 : a! > b! ? 1 : 0))])

/** What the workspace sent a worker as a task started there, for the thread: its size, and what it carried. */
export const sentWords = (sent: { readonly bytes: number; readonly thin: boolean; readonly keeps: boolean }, worker: string): string => {
  const size = sendSizeWords(sent.bytes)
  if (sent.thin) return `Sent ${size} to ${worker}: only what’s new to the history it keeps.`
  if (sent.keeps)
    return `Sent ${size} to ${worker}: the project’s history with the task’s changes. It keeps the history, so later sends carry only what’s new.`
  return `Sent ${size} to ${worker}: the task’s whole history with its changes. Update the worker so later sends carry only what’s new.`
}

/** An agent that isn't there to start, by the command Althar ran: installing it is the way on. */
const notInstalledWords = (command: string) =>
  `${command === '' ? 'The agent' : command} isn't installed, or isn't on ${thisDevice()}'s PATH.`
const notInstalledLine = / isn't installed, or isn't on .+'s PATH\.$/

/**
 * The reason a step stopped where its agent couldn't start, as the step's call
 * offers its way on: signing in again, for one signed out or whose sign-in
 * ended; installing it, for one that isn't there. Undefined for any other words.
 */
export const stuckWhyOf = (words: string | null | undefined): 'signed_out' | 'sign_in_ended' | 'not_installed' | undefined =>
  words === signedOutWords
    ? 'signed_out'
    : words === signInEndedWords
      ? 'sign_in_ended'
      : words != null && notInstalledLine.test(words)
        ? 'not_installed'
        : undefined

/** Where the agent came with Althar, as Claude Code and Codex do, or the person installed it: whose copy to put right. */
export interface Whose {
  readonly bundled: boolean
}

/** Putting right a copy Althar brings: its install again, whichever way it was installed. */
const reinstallWords = 'Reinstall Althar (in a checkout of Althar, run bun install), then try again.'

/** A program and what drives it at different versions, in what it said: the copy to update. */
export const mismatchWords = (said: string, whose?: Whose) =>
  `${sentence(`Its program and what drives it are different versions: ${said}`)} ${whose?.bundled === true ? reinstallWords : 'Update it, then try again.'}`

/** A part of an agent that comes with Althar, missing: Althar's install to finish. */
export const incompleteWords = (said: string) => `${sentence(`A part of it is missing: ${said}`)} ${reinstallWords}`

/** An agent that stopped under its adapter while it started. */
export const crashedWords = (said: string) => sentence(`It stopped while starting: ${said}`)

/** An agent that answered no more than JSON-RPC's "Internal error": where what it wrote is. */
export const noReasonWords = 'It gave no reason. What it wrote is in Althar’s agents log.'

/**
 * Why an agent couldn't start or be reached, in one plain line, where it is a
 * class the person can act on: not installed, not signed in, its sign-in
 * ended, the network in the way (DEV-196), its program at another version
 * than what drives it, a part of it missing, or its stopping on the way.
 * Undefined for anything else, which the agent's own first error line says.
 * `said` is that line, which the last three say too.
 */
const classWords = (failure: StartFailure | undefined, command: string, said: string, whose?: Whose): string | undefined => {
  switch (failure) {
    case 'not_installed':
      return notInstalledWords(command)
    case 'signed_out':
      return signedOutWords
    case 'sign_in_ended':
      return signInEndedWords
    case 'unreachable':
      return unreachableWords(thisDevice())
    case 'version_mismatch':
      return mismatchWords(own(said), whose)
    case 'incomplete':
      return incompleteWords(own(said))
    case 'crashed':
      return crashedWords(own(said))
    case undefined:
      return undefined
  }
}

/** The class of one answer an agent gave, such as a spawn's error or a refused request, in words. */
const classed = (said: string, command: string, authRequired = false, whose?: Whose): string | undefined =>
  classWords(startFailureOf(said, authRequired), command, firstErrorLine(said), whose)

/** JSON-RPC's own words for an error that says nothing more. */
const bareInternal = /^\s*internal error:?\s*$/i

/**
 * A line of an agent's own, as the window and the step's call show it and the
 * record keeps it: a credential it carried taken out, as far as `redact` knows one.
 */
const own = (line: string): string => redact(line)

/** What an agent's own error says, when the runtime can put it in words. */
export const agentSaid = (error: unknown, whose?: Whose): string | undefined => {
  switch (tagOf(error)) {
    case 'StartTimedOut':
    case 'ModelSwitchedOff':
      return text(error, 'message')
    case 'AgentStartFailed': {
      const command = text(error, 'command')
      const reason = text(error, 'reason')
      // The person's own command, where the sandbox cannot reach the device: say what to put right, never "isn't installed".
      if (command === 'flatpak-spawn' || /flatpak|org\.freedesktop\.Flatpak/i.test(reason)) return hostDenied
      if (/ENOENT/.test(reason)) return notInstalledWords(command)
      return classed(reason, command, false, whose) ?? sentence(`${command} wouldn't start: ${own(firstErrorLine(reason))}`)
    }
    case 'AgentExited': {
      const stderr = text(error, 'stderr')
      // A bridge that started and then could not take the command out to the device says so; keep its sentence, not "the agent stopped".
      if (/flatpak-spawn|org\.freedesktop\.Flatpak/i.test(lastLine(stderr))) return hostDenied
      if (olderOpenCode.test(stderr)) return olderOpenCodeWords
      // Its class from its last lines alone, and the line said from them: what it wrote further up, an MCP server's 401 or a
      // hook's "command not found", is no reason it stopped.
      const said = own(closingErrorLine(stderr))
      const classWord = classWords(closingFailureOf(stderr), '', said, whose)
      if (classWord !== undefined) return classWord
      // A reason on this computer in the error it stopped on, such as `ENOTDIR` above its stack: kept in its own words,
      // which the step's call reads again for the path in the way (DEV-285). What it warned of further up is no reason.
      const local = localCauseOf(closingErrorLine(stderr))
      if (local !== undefined) return sentence(`The agent stopped: ${own(local.said)}`)
      return said === '' ? 'The agent stopped.' : sentence(`The agent stopped: ${said}`)
    }
    case 'AgentRequestFailed': {
      const message = text(error, 'message')
      // "Internal error" alone is no reason to show, whatever its class: the log keeps the whole answer.
      const bare = bareInternal.test(message)
      switch (fieldOf(error, 'failure')) {
        case 'auth_required':
          return (bare ? undefined : classed(message, '', true, whose)) ?? signedOutWords
        // A connection that failed, said as what to look at; a server's own trouble stays in its words.
        case 'transient':
          if (bare) return noReasonWords
          return classed(message, '', false, whose) ?? sentence(own(firstErrorLine(message)))
        case 'usage_limit': {
          const until = text(error, 'resetsAt')
          return until === '' ? "The agent's usage limit is reached." : `The agent's usage limit is reached until ${until}.`
        }
        case 'context_full':
          return "The agent's context is full."
        case 'session_lost':
          return lostWords('The agent')
        default:
          if (bare) return noReasonWords
          return classed(message, '', false, whose) ?? sentence(own(firstErrorLine(message)))
      }
    }
    // In the words of their codes, which a step's call and the log say too.
    case 'OptionUnavailable':
    case 'TurnInProgress': {
      const code = codeOf(error)
      return code === undefined ? undefined : codeWords(code)
    }
    // An agent that couldn't start: the sentence Althar wrote when it failed, or nothing where there was none to say.
    case 'SessionFailed':
      return text(error, 'summary')
    // What the fast lane couldn't do, as it was written for the person.
    case 'FastLaneRefused':
    case 'MergeReviewRefused':
    case 'ChangeRefused':
      return text(error, 'message')
    default:
      return undefined
  }
}

/** A git failure, summed up: the subcommand and git's most telling line, `git rev-parse: gitfile does not point to a valid repository: ~/….` */
/** A push refused, in the words the window gives it. */
const pushFailed = (error: unknown): string | undefined => (tagOf(error) === 'PushRefused' ? words(error, (id) => id).message : undefined)

const gitFailed = (error: unknown): string | undefined =>
  tagOf(error) === 'GitFailed' ? sentence(gitSummary(error as GitFailure)) : undefined

/**
 * A disk without room for a task's folder, a task's work its worker couldn't push, or a service Althar isn't connected to, in the
 * words a client says it by.
 */
const saidByCode = (error: unknown): string | undefined => {
  const code = ['NoRoom', 'NotInWorkspace', 'NotConnected'].includes(tagOf(error)) ? codeOf(error) : undefined
  return code === undefined ? undefined : codeWords(code)
}

/** A write or a read of the store that failed: SQLite's words are the log's. */
const storeFailed = (error: unknown): string | undefined => (tagOf(error) === 'SqlError' ? words(error, (id) => id).message : undefined)

/** A cause, summed up for a person: what the agent said, what the host said no to, or the first line of what went wrong. */
export const summarize = (cause: Cause.Cause<unknown>, whose?: Whose): string => {
  const error = Cause.findErrorOption(cause)
  const said = Option.isSome(error)
    ? (agentSaid(error.value, whose) ??
      hostFailed(error.value) ??
      pushFailed(error.value) ??
      gitFailed(error.value) ??
      saidByCode(error.value) ??
      storeFailed(error.value))
    : undefined
  if (said !== undefined) return said
  const first = lastLine(Cause.pretty(cause).split('\n')[0] ?? '').replace(/^\w*Error: /, '')
  // An error with words of its own is said in them, never by its name before them.
  const named = Option.isSome(error) ? `${tagOf(error.value)}: ` : undefined
  const own = named !== undefined && first.startsWith(named) ? first.slice(named.length) : first
  return own === '' ? '' : sentence(own)
}

/** What went wrong, for the window: the error's tag as its reason, and words for the person. */
export const words = (
  error: unknown,
  agentName: (agentId: string) => string,
): { readonly reason: string; readonly message: string; readonly why?: string; readonly detail?: string } => {
  const reason = tagOf(error)
  const code = codeOf(error)
  const message = ((): string => {
    if (code !== undefined) {
      const coded = codeWords(code)
      if (coded !== undefined) return coded
    }
    switch (reason) {
      case 'BranchRefused':
        return text(error, 'message')
      // Said by their codes, but for a why the contract doesn't list: as one of their kind.
      case 'ProjectRefused':
        return "Althar can't change the project that way."
      case 'DocumentRefused':
      case 'TableRefused':
        return 'Althar can’t show that file here.'
      case 'ImageRefused':
        return "Althar can't send that image."
      case 'FileRefused':
        return "Althar can't send that file."
      case 'NoteRefused':
        return 'Althar can’t keep that note.'
      // One that carries its code has its files in its words already; one kept from before codes, its sentence alone.
      case 'UndoRefused':
        return fieldOf(error, 'code') !== undefined
          ? text(error, 'message')
          : `${text(error, 'message')}${Array.isArray(fieldOf(error, 'files')) ? ` ${(fieldOf(error, 'files') as unknown[]).join(', ')}` : ''}`.trim()
      case 'InstallFailed':
        return text(error, 'summary')
      case 'SessionFailed': {
        const summary = text(error, 'summary')
        return `${agentName(text(error, 'agentId'))} couldn't start.${summary === '' ? '' : ` ${summary}`}`
      }
      case 'EffortUnchanged': {
        const summary = text(error, 'summary')
        return `${agentName(text(error, 'agentId'))}’s effort didn't change.${summary === '' ? '' : ` ${summary}`}`
      }
      case 'ModelUnchanged': {
        const summary = text(error, 'summary')
        return `${agentName(text(error, 'agentId'))}’s model didn't change.${summary === '' ? '' : ` ${summary}`}`
      }
      case 'GitFailed': {
        // A repository moved or deleted since, which git says as if it weren't there itself.
        if (fieldOf(error, 'gone') === true) return `${text(error, 'cwd')} isn’t there any more. Put it back, then try again.`
        const args = fieldOf(error, 'args')
        const command = `git ${Array.isArray(args) ? subcommandOf(args.map(String)) : ''}`
        const said = gitLine(text(error, 'stderr'))
        if (said !== '') return sentence(`${command} didn't work: ${said}`)
        const reason = text(error, 'reason')
        if (reason !== '') return sentence(`${command} couldn't complete: ${redacted(reason)}`)
        // git said nothing: what Althar knows of how it ended.
        if (fieldOf(error, 'timedOut') === true) {
          const timeout = fieldOf(error, 'timeout')
          return `${command} got no answer in ${secondsOf(typeof timeout === 'number' ? timeout : undefined)}, so Althar stopped waiting. Try again.`
        }
        const signal = text(error, 'signal')
        if (signal !== '') return `${command} was stopped (${signal}) before it was done. Try again.`
        const code = fieldOf(error, 'code')
        return typeof code === 'number' ? `${command} failed with code ${code}, without saying why.` : `${command} didn't work.`
      }
      // Said by its code, but where a connection's sign-in pushed: whose, and what the host's tokens need, which its adapter says.
      case 'PushRefused': {
        const why = text(error, 'why')
        const signIn = fieldOf(error, 'signIn')
        if ((why === 'forbidden' || why === 'denied') && typeof signIn === 'object' && signIn !== null) {
          const { account, kind, product, repository, cause } = signIn as Record<string, unknown>
          return refusedSignIn(why, {
            service: redacted(text(error, 'host')) || 'The code host',
            product: typeof product === 'string' ? product : '',
            account: typeof account === 'string' ? account : '',
            kind: kind === 'app' ? 'app' : 'token',
            repository: typeof repository === 'string' ? repository : '',
            cause: cause === 'role' || cause === 'token' ? cause : null,
            said: redacted(text(error, 'said')),
          })
        }
        // A why the contract doesn't list: as git's sign-in, as before codes.
        const host = redacted(text(error, 'host'))
        return (
          codeWords({ _tag: 'PushRefused', why: 'denied', remote: redacted(text(error, 'remote')), ...(host === '' ? {} : { host }) }) ?? ''
        )
      }
      // Said by its code, but where this computer has no branch to merge into, which only the runtime here can name.
      case 'CantMerge':
        return text(error, 'why') === 'missing'
          ? `${thisDevice().replace(/^t/, 'T')} has no ${text(error, 'detail')} branch to merge into.`
          : `Althar couldn't merge it. ${text(error, 'detail')}`
      // Said by their codes, but for a why the contract doesn't list: as the task at work, or the pull request.
      case 'NoChangeToOpen':
        return codeWords({ _tag: 'NoChangeToOpen', why: 'working' }) ?? ''
      case 'ShipRefused':
        return codeWords({ _tag: 'ShipRefused', why: 'working' }) ?? ''
      case 'ChangedSinceSeen':
        return codeWords({ _tag: 'ChangedSinceSeen' }) ?? ''
      case 'LaunchRefused':
      case 'AttachRefused':
      case 'ReviewRefused':
      case 'FastLaneRefused':
      case 'MergeReviewRefused':
      case 'ChangeRefused':
      // A tool's refusal, said as the agents' tools say it: Keep them together and Drop it, from the window, are those tools'.
      case 'ToolRefused':
      case 'ScreenshotsRefused':
        return text(error, 'message')
      case 'AutomationRefused':
        return text(error, 'message')
      case 'TaskRefused':
        return "Althar can't change the task that way."
      // Said by its code, but where it is about to be removed, naming this computer, where its sign-in may stay.
      case 'SignOutFailed':
        return `Couldn't sign this account out. Try again, or remove it anyway: its sign-in may stay on ${thisDevice()}.`
      case 'AccountRefused':
        return "Althar can't add that account."
      // The keychain's own words, where main marked its refusal; anything else of its own — a file that won't write, a bad name, an empty reason — gets the generic sentence.
      case 'SecretsUnavailable': {
        const reason = text(error, 'reason')
        return fieldOf(error, 'keyring') === true && reason !== '' ? reason : "Althar's runtime couldn't do that. Its log has the details."
      }
      case 'SkillRefused':
      case 'ServerRefused':
        return sentence(text(error, 'message'))
      // Said by its code, but naming this computer, as only the runtime here can.
      case 'CliSignedOut':
        return `${text(error, 'tool')} isn't signed in to ${text(error, 'host')} on ${thisDevice()}.`
      // Worded already, for the window (`@althar/contracts`' ApiError): the runtime's own sentence, as the window shows it.
      case 'ApiError':
        return text(error, 'message') === '' ? "Althar's runtime couldn't do that. Its log has the details." : text(error, 'message')
      default:
        return agentSaid(error) ?? "Althar's runtime couldn't do that. Its log has the details."
    }
  })()
  // Undo names its affected files separately, so the window can open their changes without parsing prose.
  if (reason === 'UndoRefused') {
    const files = fieldOf(error, 'files')
    return {
      reason,
      message,
      ...(text(error, 'why') === '' ? {} : { why: text(error, 'why') }),
      ...(Array.isArray(files) && files.length > 0 ? { detail: JSON.stringify(files) } : {}),
    }
  }
  // A folder, clone or publish refused says why, for the window to offer what puts it right; with git's words, where git said any.
  if (reason === 'FolderRefused' || reason === 'CloneRefused' || reason === 'PublishRefused') {
    const url = text(error, 'url')
    const detail = url !== '' ? url : text(error, 'detail')
    return { reason, message, why: text(error, 'reason'), ...(detail === '' ? {} : { detail }) }
  }
  // A merge that conflicts says in which files, for the window to have the lead settle them, or say it is.
  if (reason === 'CantMerge') return { reason, message, why: text(error, 'why'), detail: text(error, 'detail') }
  // A push refused says why, for the window to offer what puts it right: bringing the remote's commits in.
  // Its Details are redacted as they were kept, and again here, for one kept before Althar hid secrets in them.
  if (reason === 'PushRefused')
    return {
      reason,
      message,
      why: text(error, 'why'),
      ...(text(error, 'detail') === '' ? {} : { detail: redacted(text(error, 'detail')) }),
    }
  // A git failure that said anything keeps it all, and how it ended, for a quiet Details under its line.
  if (reason === 'GitFailed') {
    const code = fieldOf(error, 'code')
    const timeout = fieldOf(error, 'timeout')
    const detail =
      text(error, 'stderr').trim() === ''
        ? ''
        : pushDetailOf({
            stderr: text(error, 'stderr'),
            ...(typeof code === 'number' ? { code } : {}),
            ...(text(error, 'signal') === '' ? {} : { signal: text(error, 'signal') }),
            ...(fieldOf(error, 'timedOut') === true ? { timedOut: true } : {}),
            ...(typeof timeout === 'number' ? { timeout } : {}),
          })
    return { reason, message, ...(detail === '' ? {} : { detail }) }
  }
  // A service's refusal says which, for the window to say it where it happened: a token it didn't take, as against one it took and limits.
  if (reason === 'ConnectorFailed') return { reason, message, why: text(error, 'reason') }
  return { reason, message }
}

/**
 * A push with a connection's sign-in, refused: whose sign-in, for which repository, and what to do about it, in a line. A
 * sign-in the host didn't take is connected again; one it took but that may not write there is given write access, or swapped
 * for one that has it. Never git's own words, which stay under Details.
 */
export const refusedSignIn = (
  why: 'forbidden' | 'denied',
  refused: {
    readonly service: string
    readonly product: string
    readonly account: string
    readonly kind: 'token' | 'app'
    readonly repository: string
    /** Why, where the host established it: the account's role, or the sign-in while the account may push; null where it didn't. */
    readonly cause: 'role' | 'token' | null
    /** The host's own line, where it gave one. */
    readonly said: string
  },
): string => {
  const { service, product, account, kind, repository, cause, said } = refused
  const whose = kind === 'app' ? `Althar’s ${service} app, signed in as ${account}` : `${account}’s token`
  if (why === 'denied')
    return `${service} didn’t take ${whose} for a push to ${repository}. Connect ${service} again in Settings › Code hosts, then try again.`
  // The account itself may not write there, as the host said when it was asked: a role, which no token of it changes.
  if (cause === 'role')
    return `${service} won’t take a push to ${repository} from ${account}: the account may only read there. Ask its owners for write access, or connect ${service} as an account that can push, then try again.`
  const owner = repository.split('/')[0] ?? repository
  // What a token needs to push, where the host's tokens say it.
  const writes = productInfo(product)?.hosting?.says.tokenWrites
  const fix =
    kind === 'app'
      ? `Give Althar’s app access to ${repository} on ${owner}`
      : writes != null
        ? `Give the token write access to ${repository} (${writes(owner)}), or connect ${service} with one that can push there`
        : `Give the token write access to ${repository}, or connect ${service} with one that can push there`
  // The host said it is about writing: the sign-in reads there, and may not push.
  if (cause === 'token' || /write access|permission to \S+ denied|not allowed to push/i.test(said))
    return `${service} refused ${whose} for ${repository}: it can read the repository but not push to it. ${fix}, then try again.`
  // Only a refusal, with no word why: said as that, with the host's own line where it gave another.
  const words = said === '' ? '' : ` It said: ${sentence(said)}`
  return `${service} refused a push to ${repository} with ${whose}.${words} ${fix}, then try again.`
}

/** What a code host or tracker said no to, when that is what the error is: in the person's words, not the error's name. */
const hostFailed = (error: unknown): string | undefined => {
  const code = tagOf(error) === 'ConnectorFailed' ? codeOf(error) : undefined
  return code === undefined ? undefined : codeWords(code)
}

/** Errors the person caused or can put right; anything else is worth the log. */
export const expected = new Set([
  'FolderRefused',
  'CloneRefused',
  'PublishRefused',
  'ChangeRefused',
  'MergeReviewRefused',
  'ToolRefused',
  'SkillRefused',
  'ServerRefused',
  'LaunchRefused',
  'AttachRefused',
  'ScreenshotsRefused',
  'DraftClosed',
  'DraftUntitled',
  'ChangesClosed',
  'ReviewDraftClosed',
  'ReviewDraftIncomplete',
  'ReviewRefused',
  'ChangedSinceSeen',
  'DraftChanged',
  'NoRoom',
  'CantMerge',
  'NotInWorkspace',
  'NoChangeToOpen',
  'TaskRefused',
  'NotConnected',
  'CliSignedOut',
  'CliUnanswered',
  'CliElsewhere',
  'OtherAccount',
  'NotAnIssue',
  'NotARepository',
  'RepositoriesNeeded',
  'BranchNotFound',
  'BranchRefused',
  'RepositoryRefused',
  'ProjectRefused',
  'DocumentRefused',
  'TableRefused',
  'ImageRefused',
  'FileRefused',
  'NotFound',
  'NoteRefused',
  'UnknownAgent',
  'SessionRunning',
  'NoSession',
  'RetryRefused',
  'UndoRefused',
  'NothingToClear',
  'AttentionClosed',
  'AlwaysNotOffered',
  'QuestionUnanswered',
  'NothingToWaitFor',
  'NotHeld',
  'RuleOnAnotherList',
  'RulesChanged',
  'AlreadyDelivered',
  'CommandIdReused',
])

/**
 * What an agent's tool says of a failure on a task (coordinator/taskActions.ts), in the words the window says it in: that
 * nothing changed where that is certain, as for a refusal the person can put right or one a call made in the window's own
 * words (`ApiError`); only the refusal's words where a call's outcome isn't confirmed (api/clients/apiCommands.ts), or where a
 * move off a worker may have stopped what ran there before it was refused (workspace/workers/taskPlaces.ts). None for
 * a failure of Althar's own, which goes on as it came. `begun`: something before it on the task was done already, and stays.
 */
export const toolRefusalWords = (error: unknown, slug: string, begun = false): string | undefined => {
  const said = words(error, (agentId) => agentId)
  if (tagOf(error) === 'ApiError' && ['CommandOutcomeUnknown', 'CommandUnavailable'].includes(text(error, 'reason'))) return said.message
  // A move whose worker couldn't bring its work back may have stopped what ran there first: its own words say where it stays.
  const code =
    typeof error === 'object' && error !== null && 'code' in error ? (error.code as { _tag?: unknown; why?: unknown }) : undefined
  if (code?._tag === 'PlacementRefused' && code.why === 'close_failed') return said.message
  if (!expected.has(said.reason) && tagOf(error) !== 'ApiError') return undefined
  return `${begun ? 'Only part of that was done' : 'Nothing changed'} for ${slug}: ${said.message}`
}
