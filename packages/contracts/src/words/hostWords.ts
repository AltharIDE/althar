import type { CodeOf } from '../versions/errorCodes'
import { sentence } from './sentence'

/*
 * What a client says of the codes about a code host, a tracker and the agents' accounts: a service Althar isn't
 * connected to or that said no, a push its remote didn't take, a command-line tool's sign-in, an account, and the
 * drafts of issues and reviews. Each in the words the runtime said before codes.
 */

/** What a code host or tracker said no to, or why it couldn't be asked, by why, with the last line it said. */
export const connectorFailed = ({ why, service, said = '' }: CodeOf<'ConnectorFailed'>): string | undefined => {
  const what = said === '' ? '' : `: ${said}`
  switch (why) {
    case 'unauthorized':
      return `${service} no longer takes Althar's sign-in. Sign in to it again.`
    case 'forbidden':
      return sentence(`${service} won't let this account do that${what}`)
    case 'not_found':
      return `${service} can't find it any more.`
    case 'rate_limited':
      return `${service} is rate limiting. Try again in a little while.`
    case 'unreachable':
      return `Althar couldn't reach ${service}. Try again in a moment.`
    case 'invalid_response':
      return `${service} answered in a way Althar didn't understand.`
    case 'rejected':
      return sentence(`${service} said no${what}`)
    case 'unknown':
      return undefined
  }
}

/** The project's Repository files switches, as its settings name them. */
const switches = {
  writeSkills: 'Write Althar-managed skills',
  writeOpenSpec: 'Write OpenSpec artifacts',
  pushProtected: 'Push skill/OpenSpec files',
} as const

/** Protected files held back from a push, and the switches that would let them go. */
const heldBack = (held: string, needs: ReadonlyArray<string>) => {
  const many = held.includes(',')
  const named = needs.flatMap((setting) => (Object.hasOwn(switches, setting) ? [`“${switches[setting as keyof typeof switches]}”`] : []))
  const turnOn =
    named.length === 0 ? 'what it needs' : named.length === 1 ? named[0] : `${named.slice(0, -1).join(', ')} and ${named.at(-1)}`
  return `Nothing was pushed: ${held} ${many ? 'are skill or OpenSpec files, which stay' : 'is a skill or OpenSpec file, which stays'} on this computer. To push ${many ? 'them' : 'it'}, turn on ${turnOn} in the project’s Settings, under Repository files.`
}

/** A push its remote didn't take, by why. One a connection's sign-in pushed and its host refused, its home says. */
export const pushRefused = ({ why, remote, said = '', host = '', needs }: CodeOf<'PushRefused'>): string | undefined => {
  // Where the person's own git pushed, the host by name: GitLab, not origin/a-long-branch-name.
  const where = host === '' ? remote : host
  switch (why) {
    case 'behind':
      return `${remote} has commits that aren’t here yet, so it didn’t take the push. Bring them in, then push again.`
    case 'moved':
      return `${remote} has commits pushed since you looked, so nothing was replaced. Look again before replacing them.`
    case 'never':
      return `The project’s rules never allow force pushes, so ${remote}’s commits stay. Ask the lead to merge instead.`
    case 'contributor_force_push':
      return `Althar never force-pushes to a contributor’s branch. Ask the lead to bring in ${remote}’s commits, then push again.`
    case 'maintainer_edits_disabled':
      return `Maintainer edits are disabled on ${remote}. Ask the author to allow maintainer edits, then push again.`
    case 'protected':
      if (needs !== undefined) return heldBack(said, needs)
      return `${host === '' ? `The branch is protected, so ${remote} didn’t take the push.` : `The branch is protected on ${host}, so it didn’t take the push.`} Push to another branch or a fork, or ask its owners to let you push to it.`
    case 'queued':
      // Its own pull request, held by the merge queue: nothing to push elsewhere, only to take it out first.
      return `${remote} is in the merge queue, which locks its branch, so the new commits didn’t go up. Take it out of the queue and push.`
    case 'fork_gone':
      return `${remote}’s branch was on a fork that is gone, so nothing was pushed. Close it, and what’s here goes in a new pull request.`
    case 'unplaced':
      return `The host doesn’t say where ${remote}’s branch is, and this project’s remotes don’t settle it, so nothing was pushed.`
    case 'no_push_address':
      return `This clone’s push address for ${remote} is ‘${said}’, which isn’t a repository, so nothing was pushed. Set another with git remote set-url --push.`
    case 'refused':
      return sentence(`${remote} refused the push${said === '' ? '' : `: ${said}`}`)
    case 'forbidden':
      return `Your account can’t push to this repository on ${where}, so nothing was pushed. Push to a fork of it, or ask its owners for access.`
    case 'unreachable':
      return `Althar couldn’t reach ${where}, so nothing was pushed. Check this computer’s connection, then try again.`
    case 'unanswered':
      return `${where} didn’t answer in time, so Althar stopped waiting for the push. git may have been waiting for a sign-in it couldn’t ask for here: sign git in to ${where} from a terminal, then try again.`
    case 'failed':
      return `Althar couldn’t push to ${where}. What git said is under Details.`
    case 'denied':
      // The person's own git pushed: signing git in is what puts it right, as connecting doesn't change how it pushes.
      return host !== ''
        ? `${host} didn’t accept your sign-in, so nothing was pushed. Sign git in to ${host} from a terminal, then try again.`
        : `git couldn’t sign in to push to ${remote}. Push once from a terminal so your sign-in is kept, then push again here.`
    case 'sign_in_denied':
    case 'sign_in_forbidden':
    case 'unknown':
      return undefined
  }
}

/** Why an account can't be added, renamed or removed, by why. */
export const accountRefused = {
  no_room: "Althar has nowhere to keep a new account's folder here. Choose a folder the agent signed in with instead.",
  not_a_folder: "That isn't a folder. Choose the folder the agent keeps the account's sign-in in.",
  usual: "That's the agent's usual sign-in: it stays.",
  taken: 'That folder is an account already.',
  no_name: 'Give the account a name.',
  one: "This agent can't have a second account yet.",
  no_terminal: 'This agent signs in only inside Althar: sign in with the browser.',
  host: 'Enter a GitHub Enterprise hostname or HTTPS address for GitHub Copilot CLI.',
  no_sign_out: 'This agent has no command that signs it out. Sign in again to switch accounts.',
  unknown: undefined,
} as const satisfies Record<CodeOf<'AccountRefused'>['why'], string | undefined>

/** Why an issue draft can't change, by where it stands. */
export const draftClosed = {
  filed: 'That issue is filed already. Change it on its tracker.',
  discarded: 'That issue draft was discarded.',
  filing: 'That issue is being filed now.',
  unknown: undefined,
} as const satisfies Record<NonNullable<CodeOf<'DraftClosed'>['state']>, string | undefined>

/** Why a review draft can't change, by where it stands. */
export const reviewDraftClosed = {
  posted: 'That review is posted already. Change it on GitHub.',
  discarded: 'That review draft was discarded.',
  posting: 'That review is being posted now.',
  unknown: undefined,
} as const satisfies Record<NonNullable<CodeOf<'ReviewDraftClosed'>['state']>, string | undefined>

/** Why changes to issues can't be applied or discarded now, by where they stand. */
export const changesClosed = {
  applied: 'Those changes are applied already.',
  discarded: 'Those changes were discarded.',
  applying: 'Those changes are being applied.',
  unknown: undefined,
} as const satisfies Record<NonNullable<CodeOf<'ChangesClosed'>['state']>, string | undefined>

/** What a review draft lacks to be kept or posted. */
export const reviewDraftIncomplete = {
  verdict: 'Choose a verdict before you post the review.',
  summary: 'A review needs a summary.',
  comment: 'Write the comment, or drop it.',
  unknown: undefined,
} as const satisfies Record<CodeOf<'ReviewDraftIncomplete'>['missing'], string | undefined>
