/* What a code host, a tracker or an account refuses (contracts’ words/hostWords.ts). */

/** A sentence, with its full stop. */
const sentence = (text: string) => (/[.!?…]$/.test(text) ? text : `${text}.`)

/** What a service said, after what is said of it. */
const after = (said: string) => (said === '' ? '' : `: ${said}`)

/** A service, by its name (GitHub, Linear), and the last line it said, or empty. */
interface Failed {
  readonly service: string
  readonly said: string
}

/** A push that didn't go. */
interface Push {
  readonly remote: string
  /** The code host, or empty where the push isn't known to go to one. */
  readonly host: string
  /** The host, or the remote where there is no host: GitLab, not origin/a-long-branch-name. */
  readonly where: string
  /** What git said, or empty. */
  readonly said: string
  /** The Repository files switches that would let held-back files go. */
  readonly needs?: ReadonlyArray<string> | undefined
}

/** The project's Repository files switches, as its settings name them. */
const SWITCHES: Readonly<Record<string, string>> = {
  writeSkills: 'Write Althar-managed skills',
  writeOpenSpec: 'Write OpenSpec artifacts',
  pushProtected: 'Push skill/OpenSpec files',
}

/** Protected files held back from a push, and the switches that would let them go. */
const heldBack = (held: string, needs: ReadonlyArray<string>) => {
  const many = held.includes(',')
  const named = needs.flatMap((setting) => (Object.hasOwn(SWITCHES, setting) ? [`“${SWITCHES[setting]}”`] : []))
  const turnOn =
    named.length === 0 ? 'what it needs' : named.length === 1 ? named[0] : `${named.slice(0, -1).join(', ')} and ${named.at(-1)}`
  return `Nothing was pushed: ${held} ${many ? 'are skill or OpenSpec files, which stay' : 'is a skill or OpenSpec file, which stays'} on this computer. To push ${many ? 'them' : 'it'}, turn on ${turnOn} in the project’s Settings, under Repository files.`
}

export const host = {
  /** What a code host or tracker said no to, or why it couldn't be asked, by why, with the last line it said. */
  connectorFailed: {
    unauthorized: ({ service }: Failed) => `${service} no longer takes Althar's sign-in. Sign in to it again.`,
    forbidden: ({ service, said }: Failed) => sentence(`${service} won't let this account do that${after(said)}`),
    not_found: ({ service }: Failed) => `${service} can't find it any more.`,
    rate_limited: ({ service }: Failed) => `${service} is rate limiting. Try again in a little while.`,
    unreachable: ({ service }: Failed) => `Althar couldn't reach ${service}. Try again in a moment.`,
    invalid_response: ({ service }: Failed) => `${service} answered in a way Althar didn't understand.`,
    rejected: ({ service, said }: Failed) => sentence(`${service} said no${after(said)}`),
    unknown: () => undefined,
  },

  /** A push its remote didn't take, by why. One a connection's sign-in pushed and its host refused, its home says. */
  pushRefused: {
    behind: ({ remote }: Push) => `${remote} has commits that aren’t here yet, so it didn’t take the push. Bring them in, then push again.`,
    moved: ({ remote }: Push) =>
      `${remote} has commits pushed since you looked, so nothing was replaced. Look again before replacing them.`,
    never: ({ remote }: Push) =>
      `The project’s rules never allow force pushes, so ${remote}’s commits stay. Ask the lead to merge instead.`,
    contributor_force_push: ({ remote }: Push) =>
      `Althar never force-pushes to a contributor’s branch. Ask the lead to bring in ${remote}’s commits, then push again.`,
    maintainer_edits_disabled: ({ remote }: Push) =>
      `Maintainer edits are disabled on ${remote}. Ask the author to allow maintainer edits, then push again.`,
    protected: ({ remote, host, said, needs }: Push) =>
      needs !== undefined
        ? heldBack(said, needs)
        : `${host === '' ? `The branch is protected, so ${remote} didn’t take the push.` : `The branch is protected on ${host}, so it didn’t take the push.`} Push to another branch or a fork, or ask its owners to let you push to it.`,
    // Its own pull request, held by the merge queue: nothing to push elsewhere, only to take it out first.
    queued: ({ remote }: Push) =>
      `${remote} is in the merge queue, which locks its branch, so the new commits didn’t go up. Take it out of the queue and push.`,
    fork_gone: ({ remote }: Push) =>
      `${remote}’s branch was on a fork that is gone, so nothing was pushed. Close it, and what’s here goes in a new pull request.`,
    unplaced: ({ remote }: Push) =>
      `The host doesn’t say where ${remote}’s branch is, and this project’s remotes don’t settle it, so nothing was pushed.`,
    no_push_address: ({ remote, said }: Push) =>
      `This clone’s push address for ${remote} is ‘${said}’, which isn’t a repository, so nothing was pushed. Set another with git remote set-url --push.`,
    refused: ({ remote, said }: Push) => sentence(`${remote} refused the push${after(said)}`),
    forbidden: ({ where }: Push) =>
      `Your account can’t push to this repository on ${where}, so nothing was pushed. Push to a fork of it, or ask its owners for access.`,
    unreachable: ({ where }: Push) =>
      `Althar couldn’t reach ${where}, so nothing was pushed. Check this computer’s connection, then try again.`,
    unanswered: ({ where }: Push) =>
      `${where} didn’t answer in time, so Althar stopped waiting for the push. git may have been waiting for a sign-in it couldn’t ask for here: sign git in to ${where} from a terminal, then try again.`,
    failed: ({ where }: Push) => `Althar couldn’t push to ${where}. What git said is under Details.`,
    // The person's own git pushed: signing git in is what puts it right, as connecting doesn't change how it pushes.
    denied: ({ remote, host }: Push) =>
      host !== ''
        ? `${host} didn’t accept your sign-in, so nothing was pushed. Sign git in to ${host} from a terminal, then try again.`
        : `git couldn’t sign in to push to ${remote}. Push once from a terminal so your sign-in is kept, then push again here.`,
    sign_in_denied: () => undefined,
    sign_in_forbidden: () => undefined,
    unknown: () => undefined,
  },

  /** Why an account can't be added, renamed or removed, by why. */
  accountRefused: {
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
  },

  /** Why an issue draft can't change, by where it stands. */
  draftClosed: {
    filed: 'That issue is filed already. Change it on its tracker.',
    discarded: 'That issue draft was discarded.',
    filing: 'That issue is being filed now.',
    unknown: undefined,
  },

  /** Why a review draft can't change, by where it stands. */
  reviewDraftClosed: {
    posted: 'That review is posted already. Change it on GitHub.',
    discarded: 'That review draft was discarded.',
    posting: 'That review is being posted now.',
    unknown: undefined,
  },

  /** Why changes to issues can't be applied or discarded now, by where they stand. */
  changesClosed: {
    applied: 'Those changes are applied already.',
    discarded: 'Those changes were discarded.',
    applying: 'Those changes are being applied.',
    unknown: undefined,
  },

  /** What a review draft lacks to be kept or posted. */
  reviewDraftIncomplete: {
    verdict: 'Choose a verdict before you post the review.',
    summary: 'A review needs a summary.',
    comment: 'Write the comment, or drop it.',
    unknown: undefined,
  },
}
