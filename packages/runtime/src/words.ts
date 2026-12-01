import { basename, dirname } from 'node:path'

import { MESSAGE_FILES, MESSAGE_IMAGES, NOTE_LENGTH } from '@althar/contracts'
import { products } from '@althar/connectors'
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

import { thisDevice } from './device'
import { redact } from './diagnostics'
import { type GitFailure, gitLine, gitSummary, redacted, subcommandOf } from './gitSaid'
import type { AccountRefused } from './Accounts'
import type {
  CantMerge,
  DocumentRefused,
  FileRefused,
  ImageRefused,
  NoChangeToOpen,
  ProjectRefused,
  ShipRefused,
  TaskRefused,
} from './errors'
import { type NoteRefused, NOTES_KEPT } from './notes'
import { pushDetailOf, secondsOf } from './pushFailure'
import type { ReviewDraftIncomplete } from './Reviews'

/*
 * What went wrong, in words a person reads in the window. The runtime's
 * errors carry what happened for the log; these say it the way the interface
 * does (docs/glossary.md: tasks, leads and agents, never sessions, runs or
 * failures). Anything not listed here says only that the runtime couldn't do
 * it; the log has the rest.
 */

const tagOf = (error: unknown): string =>
  typeof error === 'object' && error !== null && '_tag' in error && typeof error._tag === 'string' ? error._tag : 'Unknown'

const fieldOf = (error: unknown, key: string): unknown =>
  typeof error === 'object' && error !== null && key in error ? (error as Record<string, unknown>)[key] : undefined

/** The project's Repository files switches, as its settings name them. */
const repositorySwitches = {
  writeSkills: 'Write Althar-managed skills',
  writeOpenSpec: 'Write OpenSpec artifacts',
  pushProtected: 'Push skill/OpenSpec files',
} as const

const text = (error: unknown, key: string): string => {
  const value = fieldOf(error, key)
  return typeof value === 'string' ? value : ''
}

/** The last line of an agent's error output, which usually says why. */
const lastLine = (output: string): string =>
  output
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line !== '')
    .at(-1) ?? ''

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

/** What the home sent a worker as a task started there, for the thread: its size, and what it carried. */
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
    case 'OptionUnavailable':
      return `The agent doesn't offer ${text(error, 'value')}.`
    case 'TurnInProgress':
      return 'The lead is still on its last turn.'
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

/** A cause, summed up for a person: what the agent said, what the host said no to, or the first line of what went wrong. */
export const summarize = (cause: Cause.Cause<unknown>, whose?: Whose): string => {
  const error = Cause.findErrorOption(cause)
  const said = Option.isSome(error)
    ? (agentSaid(error.value, whose) ?? hostFailed(error.value) ?? pushFailed(error.value) ?? gitFailed(error.value))
    : undefined
  if (said !== undefined) return said
  const first = lastLine(Cause.pretty(cause).split('\n')[0] ?? '').replace(/^\w*Error: /, '')
  return first === '' ? '' : sentence(first)
}

const kinds: Readonly<Record<string, string>> = {
  project: 'project',
  task: 'task',
  'task thread': 'task',
  thread: 'task',
  'task thread with a ready worktree': 'task’s worktree',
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
}

/** What went wrong, for the window: the error's tag as its reason, and words for the person. */
export const words = (
  error: unknown,
  agentName: (agentId: string) => string,
): { readonly reason: string; readonly message: string; readonly why?: string; readonly detail?: string } => {
  const reason = tagOf(error)
  const message = ((): string => {
    switch (reason) {
      case 'NotARepository':
        return `${text(error, 'path')} isn't a git repository. Choose another folder.`
      case 'FolderRefused': {
        const folder = basename(text(error, 'path'))
        switch (text(error, 'reason')) {
          case 'unreadable':
            return `Althar can’t read ${folder}. Give it access to the folder, then choose it again.`
          case 'too_wide':
            return `${folder} holds too much to be one project. Choose the folder its code is in.`
          case 'too_many': {
            const count = fieldOf(error, 'count')
            return `${folder} has ${typeof count === 'number' ? count.toLocaleString('en') : 'too many'} files, too many to start a repository with. Choose the folder its code is in.`
          }
          case 'broken_repository':
            return `${folder} has a .git that git can’t read. Mend it, or choose another folder.`
          case 'repositories_inside': {
            const names = fieldOf(error, 'names')
            const listed = Array.isArray(names) ? names.filter((one): one is string => typeof one === 'string') : []
            return listed.length === 0
              ? `${folder} has git repositories inside it. Choose one of them instead.`
              : `${folder} has git repositories inside it: ${listed.slice(0, 3).join(', ')}${listed.length > 3 ? ` and ${listed.length - 3} more` : ''}. Choose one of them, or the folder each is in.`
          }
          default:
            return `There’s a folder named ${folder} in ${basename(dirname(text(error, 'path')))} already, with something in it. Choose another place.`
        }
      }
      case 'CloneRefused': {
        const remote = text(error, 'remote')
        const host = text(error, 'host')
        switch (text(error, 'reason')) {
          case 'sso':
            return `${host} wants you signed in to its organization’s single sign-on before ${remote} can be cloned.`
          case 'not_found':
            return host === '' ? `${remote} isn’t a repository’s address.` : `${host} has no ${remote} that Althar can see.`
          default:
            return `${remote} couldn’t be cloned from ${host}.`
        }
      }
      case 'PublishRefused': {
        const remote = text(error, 'remote')
        const host = text(error, 'host')
        switch (text(error, 'reason')) {
          case 'has_remote':
            return `Its repository is on ${remote} already.`
          case 'taken':
            return `There’s a ${remote} on ${host} already. Choose another name.`
          default:
            return `${remote} is made on ${host}, but pushing to it didn’t work. Try again.`
        }
      }
      case 'RepositoryRefused':
        return text(error, 'reason') === 'taken'
          ? `There’s a folder named ${text(error, 'name')} in ${basename(text(error, 'parent'))} already. Choose another place, or rename the project.`
          : 'Name the project first: its repository is named after it.'
      case 'RepositoriesNeeded': {
        const unknown = (error as { readonly unknown?: ReadonlyArray<string> }).unknown ?? []
        const choices = ((error as { readonly choices?: ReadonlyArray<string> }).choices ?? []).join(', ')
        return unknown.length > 0
          ? `The project has no repository called ${unknown.join(' or ')}. It has ${choices}.`
          : `Say which of the project's repositories the task changes: ${choices}.`
      }
      case 'BranchNotFound':
        return `${text(error, 'repository')} has no branch ${text(error, 'branch')}, on its remote or here.`
      case 'BranchRefused':
        return text(error, 'message')
      case 'ProjectRefused':
        return projectRefused[text(error, 'reason') as ProjectRefused['reason']] ?? "Althar can't change the project that way."
      case 'NotFound':
        // A push with nowhere to go: none of its repositories has a remote.
        if (text(error, 'kind') === 'remote') return 'Its repositories have no remote to push to. Add one with git, then push again.'
        // A model only an account the project keeps out offers.
        if (text(error, 'kind') === 'offered_model')
          return 'No account this project uses offers that model. Allow the account that does in the project’s settings, or pick another model.'
        return `That ${kinds[text(error, 'kind')] ?? 'thing'} isn't there any more.`
      case 'UnknownAgent':
        return `Althar has no agent called ${text(error, 'agentId')}.`
      case 'DocumentRefused':
        return documentRefused[text(error, 'reason') as DocumentRefused['reason']] ?? 'Althar can’t show that file here.'
      case 'ImageRefused': {
        const name = text(error, 'name')
        return (
          imageRefused[text(error, 'reason') as ImageRefused['reason']]?.(name === '' ? 'An image' : name) ??
          "Althar can't send that image."
        )
      }
      case 'FileRefused': {
        const name = text(error, 'name')
        return (
          fileRefused[text(error, 'reason') as FileRefused['reason']]?.(name === '' ? 'A file' : name) ?? "Althar can't send that file."
        )
      }
      case 'NoteRefused':
        return noteRefused[text(error, 'why') as NoteRefused['why']] ?? 'Althar can’t keep that note.'
      case 'SessionRunning':
        return 'An agent is already working on this task.'
      case 'RetryRefused':
        return 'There is no failed turn or lost connection to try again.'
      case 'UndoRefused':
        return `${text(error, 'message')}${Array.isArray(fieldOf(error, 'files')) ? ` ${(fieldOf(error, 'files') as unknown[]).join(', ')}` : ''}`.trim()
      case 'NoSession':
        return 'The task isn’t running.'
      case 'NothingToClear':
        return 'The view is already clear.'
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
      case 'CoordinatorUnavailable':
        return `${text(error, 'agentName')} isn't signed in. Sign it in, or pick another agent for the coordinator.`
      case 'AttentionClosed':
        return 'That call is closed.'
      case 'RuleOnAnotherList': {
        const words = fieldOf(error, 'exact') === true ? `“${text(error, 'pattern')}”` : `Commands starting “${text(error, 'pattern')}”`
        const list = text(error, 'list') === 'never' ? '“Never”' : '“Always ask me”'
        return `${words} ${fieldOf(error, 'exact') === true ? 'is' : 'are'} on ${list}. Take ${fieldOf(error, 'exact') === true ? 'it' : 'them'} off ${list} first.`
      }
      case 'RulesChanged':
        return "The project's rules changed meanwhile. Make the change again."
      case 'AlwaysNotOffered':
        return "That can't be kept as a rule. Answer it once."
      case 'QuestionUnanswered':
        return 'Answer each question: pick an option, or write your own.'
      case 'NothingToWaitFor':
        return "The agent didn't say when its limit resets. Pick another model, or try again."
      case 'NotHeld':
        return "The step isn't waiting for its usage limit any more."
      case 'AlreadyDelivered':
        return 'The agent already has that message.'
      case 'GitFailed': {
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
      case 'CommandIdReused':
        return 'Something went wrong. Try again.'
      case 'DatabaseInUse':
        return 'Another copy of Althar is using this profile.'
      case 'PushRefused': {
        // Every field shown is redacted here, for a refusal kept before Althar hid secrets in what git said.
        const remote = redacted(text(error, 'remote'))
        const said = redacted(text(error, 'said'))
        const why = text(error, 'why')
        if (why === 'behind')
          return `${remote} has commits that aren’t here yet, so it didn’t take the push. Bring them in, then push again.`
        if (why === 'moved')
          return `${remote} has commits pushed since you looked, so nothing was replaced. Look again before replacing them.`
        if (why === 'never')
          return `The project’s rules never allow force pushes, so ${remote}’s commits stay. Ask the lead to merge instead.`
        if (why === 'contributor_force_push')
          return `Althar never force-pushes to a contributor’s branch. Ask the lead to bring in ${remote}’s commits, then push again.`
        if (why === 'maintainer_edits_disabled')
          return `Maintainer edits are disabled on ${remote}. Ask the author to allow maintainer edits, then push again.`
        if (why === 'protected') {
          const needs = fieldOf(error, 'needs')
          if (Array.isArray(needs)) {
            const held = said
            const many = held.includes(',')
            const named = needs
              .map((setting) => repositorySwitches[setting as keyof typeof repositorySwitches])
              .filter((name) => name !== undefined)
              .map((name) => `“${name}”`)
            const turnOn =
              named.length === 0 ? 'what it needs' : named.length === 1 ? named[0] : `${named.slice(0, -1).join(', ')} and ${named.at(-1)}`
            return `Nothing was pushed: ${held} ${many ? 'are skill or OpenSpec files, which stay' : 'is a skill or OpenSpec file, which stays'} on this computer. To push ${many ? 'them' : 'it'}, turn on ${turnOn} in the project’s Settings, under Repository files.`
          }
        }
        if (why === 'fork_gone')
          return `${remote}’s branch was on a fork that is gone, so nothing was pushed. Close it, and what’s here goes in a new pull request.`
        if (why === 'unplaced')
          return `The host doesn’t say where ${remote}’s branch is, and this project’s remotes don’t settle it, so nothing was pushed.`
        if (why === 'no_push_address')
          return `This clone’s push address for ${remote} is ‘${said}’, which isn’t a repository, so nothing was pushed. Set another with git remote set-url --push.`
        if (why === 'refused') return sentence(`${remote} refused the push${said === '' ? '' : `: ${said}`}`)
        // Pushed with a connection's sign-in: whose, for which repository, and what puts it right.
        const signIn = fieldOf(error, 'signIn')
        if ((why === 'forbidden' || why === 'denied') && typeof signIn === 'object' && signIn !== null) {
          const { account, kind, product, repository, cause } = signIn as Record<string, unknown>
          const service = redacted(text(error, 'host')) || 'The code host'
          return refusedSignIn(why, {
            service,
            product: typeof product === 'string' ? product : '',
            account: typeof account === 'string' ? account : '',
            kind: kind === 'app' ? 'app' : 'token',
            repository: typeof repository === 'string' ? repository : '',
            cause: cause === 'role' || cause === 'token' ? cause : null,
            said,
          })
        }
        // Where the person's own git pushed, the host by name: GitLab, not origin/a-long-branch-name.
        const host = redacted(text(error, 'host'))
        const where = host === '' ? remote : host
        if (why === 'forbidden')
          return `Your account can’t push to this repository on ${where}, so nothing was pushed. Push to a fork of it, or ask its owners for access.`
        if (why === 'protected')
          return `${host === '' ? `The branch is protected, so ${remote} didn’t take the push.` : `The branch is protected on ${host}, so it didn’t take the push.`} Push to another branch or a fork, or ask its owners to let you push to it.`
        if (why === 'unreachable')
          return `Althar couldn’t reach ${where}, so nothing was pushed. Check this computer’s connection, then try again.`
        if (why === 'unanswered')
          return `${where} didn’t answer in time, so Althar stopped waiting for the push. git may have been waiting for a sign-in it couldn’t ask for here: sign git in to ${where} from a terminal, then try again.`
        if (why === 'failed') return `Althar couldn’t push to ${where}. What git said is under Details.`
        // The person's own git pushed: signing git in is what puts it right, as connecting doesn't change how it pushes.
        if (host !== '')
          return `${host} didn’t accept your sign-in, so nothing was pushed. Sign git in to ${host} from a terminal, then try again.`
        return `git couldn’t sign in to push to ${remote}. Push once from a terminal so your sign-in is kept, then push again here.`
      }
      case 'CantMerge': {
        const detail = text(error, 'detail')
        const files = fieldOf(error, 'files')
        const said = {
          detail,
          into: text(error, 'into') === '' ? 'the default branch' : text(error, 'into'),
          files: Array.isArray(files) ? files.filter((file): file is string => typeof file === 'string') : [],
        }
        return cantMerge[text(error, 'why') as CantMerge['why']]?.(said) ?? `Althar couldn't merge it. ${detail}`
      }
      case 'NoChangeToOpen':
        return (noChangeToOpen[text(error, 'why') as NoChangeToOpen['why']] ?? noChangeToOpen.working)(text(error, 'detail'))
      case 'ShipRefused':
        return shipRefused[text(error, 'why') as ShipRefused['why']] ?? shipRefused.working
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
        return taskRefused[text(error, 'why') as TaskRefused['why']] ?? "Althar can't change the task that way."
      case 'SignOutFailed':
        return fieldOf(error, 'staying') === true
          ? `Couldn't sign this account out. Try again, or run ${text(error, 'line')} in Terminal.`
          : `Couldn't sign this account out. Try again, or remove it anyway: its sign-in may stay on ${thisDevice()}.`
      case 'AccountRefused':
        return accountRefused[text(error, 'reason') as AccountRefused['reason']] ?? "Althar can't add that account."
      case 'ChangedSinceSeen':
        return text(error, 'what') === 'branch'
          ? 'The branch changed since you looked. Look again, then push.'
          : text(error, 'what') === 'folder'
            ? 'The task’s folder changed since you looked. Look again, then remove it.'
            : 'The pull request changed since you looked. Look again, then accept it.'
      case 'NotConnected':
        return `Althar isn't connected to ${productOf(text(error, 'product'))}. Connect it, then try again.`
      case 'NotAnIssue':
        return `That link is to a ${text(error, 'what')}, not an issue.`
      case 'DraftClosed':
        return draftClosed[text(error, 'state')] ?? 'That issue draft can’t change now.'
      case 'DraftUntitled':
        return 'An issue needs a title.'
      case 'ChangesClosed':
        return changesClosed[text(error, 'state')] ?? 'Those issue changes can’t change now.'
      case 'ReviewDraftClosed':
        return reviewClosed[text(error, 'state')] ?? 'That review draft can’t change now.'
      case 'ReviewDraftIncomplete':
        return reviewIncomplete[text(error, 'missing') as ReviewDraftIncomplete['missing']]
      case 'OutwardUncertain':
        return 'That may have gone through. Check on the host before trying again.'
      case 'ConnectorFailed':
        return hostSaid(productOf(text(error, 'product')), text(error, 'reason'), text(error, 'message'))
      // The keychain's own words, where main marked its refusal; anything else of its own — a file that won't write, a bad name, an empty reason — gets the generic sentence.
      case 'SecretsUnavailable': {
        const reason = text(error, 'reason')
        return fieldOf(error, 'keyring') === true && reason !== '' ? reason : "Althar's runtime couldn't do that. Its log has the details."
      }
      case 'SkillRefused':
      case 'ServerRefused':
        return sentence(text(error, 'message'))
      case 'CliSignedOut':
        return `${text(error, 'tool')} isn't signed in to ${text(error, 'host')} on ${thisDevice()}.`
      case 'CliUnanswered':
        return `${text(error, 'tool')} didn't answer in time. Try again in a moment.`
      case 'CliElsewhere':
        return `Althar only gives ${text(error, 'tool')}'s sign-in to a server it knows, over HTTPS. ${text(error, 'address')} isn't one.`
      case 'OtherAccount':
        return `This token is ${text(error, 'login')}'s. Make one as ${text(error, 'expected')}, or connect ${text(error, 'login')} as well from the list.`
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

/** What a code host or tracker said no to, when that is what the error is: in the person's words, not the error's name. */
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
  const fix =
    kind === 'app'
      ? `Give Althar’s app access to ${repository} on ${owner}`
      : product === 'github'
        ? `Give the token write access to ${repository} (a fine-grained token’s Contents: Read and write, made for ${owner}), or connect ${service} with one that can push there`
        : `Give the token write access to ${repository}, or connect ${service} with one that can push there`
  // The host said it is about writing: the sign-in reads there, and may not push.
  if (cause === 'token' || /write access|permission to \S+ denied|not allowed to push/i.test(said))
    return `${service} refused ${whose} for ${repository}: it can read the repository but not push to it. ${fix}, then try again.`
  // Only a refusal, with no word why: said as that, with the host's own line where it gave another.
  const words = said === '' ? '' : ` It said: ${sentence(said)}`
  return `${service} refused a push to ${repository} with ${whose}.${words} ${fix}, then try again.`
}

const hostFailed = (error: unknown): string | undefined =>
  tagOf(error) === 'ConnectorFailed'
    ? hostSaid(productOf(text(error, 'product')), text(error, 'reason'), text(error, 'message'))
    : undefined

/** A product's name, by its id: GitHub, Linear. */
const productOf = (product: string) => Object.values(products).find((info) => info.product === product)?.name ?? 'The service'

/** What a code host or tracker said no to, or why it couldn't be asked, in the person's words. */
const hostSaid = (host: string, reason: string, said: string) => {
  const what = said === '' ? '' : `: ${lastLine(said)}`
  switch (reason) {
    case 'unauthorized':
      return `${host} no longer takes Althar's sign-in. Sign in to it again.`
    case 'forbidden':
      return sentence(`${host} won't let this account do that${what}`)
    case 'not_found':
      return `${host} can't find it any more.`
    case 'rate_limited':
      return `${host} is rate limiting. Try again in a little while.`
    case 'unreachable':
      return `Althar couldn't reach ${host}. Try again in a moment.`
    case 'invalid_response':
      return `${host} answered in a way Althar didn't understand.`
    default:
      return sentence(`${host} said no${what}`)
  }
}

/** A couple of files by name, the rest counted: a.ts, b.ts and 3 more. */
const fewOf = (files: ReadonlyArray<string>) => {
  const names = files.map((file) => file.slice(file.lastIndexOf('/') + 1))
  if (names.length <= 2) return names.join(' and ')
  return `${names.slice(0, 2).join(', ')} and ${names.length - 2} more`
}

/** What a refused merge says of itself: the branch, and the files in the way. */
interface MergeSaid {
  readonly detail: string
  readonly into: string
  readonly files: ReadonlyArray<string>
}

/** Why Althar won't merge a task here, by reason: in a few words, a couple of files by name. */
const cantMerge = {
  pull_request: () => 'The task has a pull request: merge it there.',
  settled: () => 'The task is settled.',
  changed: () => 'The task’s branch changed since you looked. Look again, then merge.',
  conflicts: ({ into, files, detail }) => `It conflicts with ${into} in ${files.length > 0 ? fewOf(files) : detail}.`,
  resolving: ({ into, files, detail }) =>
    `It conflicts with ${into} in ${files.length > 0 ? fewOf(files) : detail}. The lead is resolving it.`,
  busy: ({ into, files }) =>
    files.length > 0
      ? `Your ${into} checkout has uncommitted changes to ${fewOf(files)}.`
      : `Your ${into} checkout has changes in the way.`,
  submodule: ({ files, detail }) => `Submodule ${files[0] ?? detail} has uncommitted changes, or isn’t at the commit recorded for it.`,
  unreadable: () => 'Couldn’t read the default branch’s checkout. Nothing was merged.',
  untracked: ({ into, files }) =>
    `Your ${into} checkout has ${files.length === 1 ? 'an untracked file' : 'untracked files'} in the way: ${fewOf(files)}.`,
  moved: ({ detail }) => `${detail} moved meanwhile. Merge again.`,
  missing: ({ detail }) => `${thisDevice().replace(/^t/, 'T')} has no ${detail} branch to merge into.`,
  nothing: ({ into }) => `Its work is already in ${into}: there's nothing to merge.`,
} as const satisfies Record<CantMerge['why'], (said: MergeSaid) => string>

/** Why a task has no pull request to open, by reason, with the files it concerns where it says them. */
const noChangeToOpen = {
  working: () => "The task's work isn't done yet.",
  settled: () => 'The task is settled.',
  opened: () => 'The task already has its pull request.',
  nothing: () => 'Every commit is in a pull request already.',
  uncommitted: (files: string) =>
    `The lead left changes it didn’t commit${files === '' ? '' : `, in ${files}`}. Ask it to commit them, then open the pull request again.`,
  conflicts: (files: string) =>
    `It conflicts with the default branch${files === '' ? '' : `, in ${files}`}. Ask the lead to merge the default branch in, then open the pull request again.`,
} as const satisfies Record<NoChangeToOpen['why'], (detail: string) => string>

/** Why a task can't ship as asked, by reason (a task is a conversation plus parts, "A tweak waits for Ship"). */
const shipRefused = {
  held: 'These commits wait for Ship, which runs the review first.',
  working: 'The task is at work. Ship once it’s done.',
  nothing: 'Nothing waits to ship.',
  not_shipping: 'The task isn’t shipping now, so there is no route to change.',
  merging: 'It’s merging already: the merge reached its host before the change.',
} as const satisfies Record<ShipRefused['why'], string>

/** Why a task can't be abandoned, reopened or renamed, by reason. */
const taskRefused = {
  merged: 'The task is merged.',
  branch_gone: 'The task’s worktree and branch are gone.',
  abandoned: 'The task is abandoned. Reopen it to carry on.',
  no_title: 'Give the task a title.',
  title_too_long: 'Keep the title to a few words.',
  folder_in_use: 'Something is running in the task’s folder. Stop it, then remove the folder.',
  folder_in_way: 'Something else is where the task’s folder goes. Move it away, then try again.',
  no_lead: 'The task has no lead to change.',
  pull_open: 'Its pull request is open, so it waits there: merge or close it first.',
} as const satisfies Record<TaskRefused['why'], string>

/** Why an issue draft can't change, by where it stands. */
const draftClosed: Readonly<Record<string, string>> = {
  filed: 'That issue is filed already. Change it on its tracker.',
  discarded: 'That issue draft was discarded.',
  filing: 'That issue is being filed now.',
}

/** Why a review draft can't change, by where it stands. */
const reviewClosed: Readonly<Record<string, string>> = {
  posted: 'That review is posted already. Change it on GitHub.',
  discarded: 'That review draft was discarded.',
  posting: 'That review is being posted now.',
}

/** Why changes to issues can't be applied or discarded now, by where they stand. */
const changesClosed: Readonly<Record<string, string>> = {
  applied: 'Those changes are applied already.',
  discarded: 'Those changes were discarded.',
  applying: 'Those changes are being applied.',
}

/** What a review draft lacks to be kept or posted. */
const reviewIncomplete = {
  verdict: 'Choose a verdict before you post the review.',
  summary: 'A review needs a summary.',
  comment: 'Write the comment, or drop it.',
} as const satisfies Record<ReviewDraftIncomplete['missing'], string>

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
  'CantMerge',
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

/** Why a note can't be kept as it is said, by reason. */
const noteRefused: Readonly<Record<NoteRefused['why'], string>> = {
  empty: 'A note needs some words.',
  long: `A note is at most ${NOTE_LENGTH} characters.`,
  full: `A project keeps at most ${NOTES_KEPT} notes. Remove one first.`,
}

/** Why a document isn't shown, by reason. */
const documentRefused: Readonly<Record<DocumentRefused['reason'], string>> = {
  not_markdown: 'Only markdown documents open here. Open the file in your editor.',
  outside: 'This file isn’t in the task’s worktree.',
  too_large: 'This document is too large to show here. Open it in your editor.',
}

/** Why an image sent with a message isn't sent, by reason, of the image by its name. */
const imageRefused = {
  unsupported: (name) => `${name} isn't a PNG, JPEG, GIF or WebP image.`,
  too_large: (name) => `${name} is over ${MESSAGE_IMAGES.bytes / (1024 * 1024)} MB.`,
  too_many: () => `A message can carry at most ${MESSAGE_IMAGES.count} images.`,
  missing: (name) => `${name} isn't kept any more. Add it again.`,
  unkept: () => 'Images can’t be sent here.',
} as const satisfies Record<ImageRefused['reason'], (name: string) => string>

/** Why a file or folder sent with a message isn't sent, by reason, of it by its name. */
const fileRefused = {
  too_large: (name) => `${name} is over ${MESSAGE_FILES.bytes / (1024 * 1024)} MB.`,
  too_many_files: (name) => `${name} holds over ${MESSAGE_FILES.entries.toLocaleString('en')} files.`,
  too_many: () => `A message can carry at most ${MESSAGE_FILES.count} files and folders.`,
  too_much: () => `A message's files come to at most ${MESSAGE_FILES.total / (1024 * 1024)} MB together.`,
  unreadable: (name) => `Althar couldn't read ${name}.`,
  missing: (name) => `${name} isn't there any more. Add it again.`,
  nowhere: () => "The task's folder isn't ready yet.",
  gone: () => 'The task’s worktree and branch are gone, so there is nowhere to put the file.',
  in_way: () => 'Something else is where the task’s folder goes. Move it away, then send the file again.',
} as const satisfies Record<FileRefused['reason'], (name: string) => string>

/** Why a project can't be changed so, by reason. */
const projectRefused = {
  no_name: 'Give the project a name.',
  last_repository: 'A project needs a repository. Add another first.',
  no_role: "That isn't a role a repository can have.",
  not_a_fork: "That repository isn't a fork.",
  no_upstream_access: "You can't push to the repository it was forked from yet. Its owners can give you access.",
  id_taken: "Couldn't make the project. Close the tab and start again.",
  bad_setup: 'Name each file from the repository’s root, inside it and not in .git, and give at most 20 commands.',
} as const satisfies Record<ProjectRefused['reason'], string>

/** Why an account can't be added, renamed or removed, by reason. */
const accountRefused = {
  no_room: "Althar has nowhere to keep a new account's folder here. Choose a folder the agent signed in with instead.",
  not_a_folder: "That isn't a folder. Choose the folder the agent keeps the account's sign-in in.",
  usual: "That's the agent's usual sign-in: it stays.",
  taken: 'That folder is an account already.',
  no_name: 'Give the account a name.',
  one: "This agent can't have a second account yet.",
  no_terminal: 'This agent signs in only inside Althar: sign in with the browser.',
  host: 'Enter a GitHub Enterprise hostname or HTTPS address for GitHub Copilot CLI.',
  no_sign_out: 'This agent has no command that signs it out. Sign in again to switch accounts.',
} as const satisfies Record<AccountRefused['reason'], string>
