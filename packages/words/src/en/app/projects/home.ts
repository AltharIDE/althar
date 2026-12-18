/* The workspace (features/home). */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

/** Home’s chats (features/home/useChats.ts). */
const chats = {
  untitled: 'New chat',
  /** A chat named in a sentence: by its title, where it has one. */
  quoted: (title: string) => (title === '' ? 'the chat' : `“${title}”`),
  pinFailed: (title: string, why: string) => `Couldn’t pin ${title}. ${why}`,
  unpinFailed: (title: string, why: string) => `Couldn’t unpin ${title}. ${why}`,
  renameFailed: (title: string, why: string) => `Couldn’t rename ${title}. ${why}`,
  archiveFailed: (title: string, why: string) => `Couldn’t archive ${title}. ${why}`,
  startFailed: (why: string) => `Couldn’t start the chat. ${why}`,
  handOffFailed: (title: string, project: string, why: string) => `Couldn’t hand ${title} to ${project}. ${why}`,
  nothingSaid: 'Nothing you said in it was found to hand over.',
  notTaken: 'Its coordinator didn’t take the message.',
  notReached: 'The message didn’t reach its coordinator.',
}

/** The workspace itself (features/home/HomeView.tsx). */
const homeView = {
  lastWork: (when: string) => `Last task ${when}`,
  noWork: 'No tasks yet',
  dismiss: 'Dismiss',
  /** Before the person ever left the home here, it shows the last day. */
  firstLook: 'the last day',
  event: {
    opened: (noun: string, number: string) => `${noun.charAt(0).toUpperCase()}${noun.slice(1)} ${number} opened`,
    implemented: 'Implement finished',
    passed: 'Review passed',
    found: (n: number) => plural(n, { one: 'Review found 1 issue', other: `Review found ${number(n)} issues` }),
    asked: 'Review asked for changes',
    settled: 'Review settled',
    answered: (n: number) => plural(n, { one: 'Answered 1 permission ask', other: `Answered ${number(n)} permission asks` }),
    coordinatorAnswered: (n: number) =>
      plural(n, { one: 'Coordinator answered 1 permission ask', other: `Coordinator answered ${number(n)} permission asks` }),
    since: (at: string) => `since ${at}`,
  },
}

/** A line of Needs you on the home (features/home/needs.tsx). */
const needs = {
  /** A call answered here, as its line then says it: which way, and in a word what was said. */
  settled: {
    allowed: 'Allowed',
    denied: 'Denied',
    once: 'Once',
    always: 'Always',
    never: 'Never',
    /** Where an always or a never was kept. */
    keptIn: (project: string) => `kept in ${project}’s rules`,
    answeredIn: (project: string) => `in ${project}`,
  },
  allow: 'Allow once',
  deny: 'Deny',
  look: 'Open',
  review: 'Review',
  /** A stuck step whose agent is signed out: Settings, at its sign-in, started. */
  signIn: 'Sign in again',
  /** An agent's question, opened where it was asked to answer it. */
  answer: 'Answer',
  /** A change on its branch alone, by its size. */
  onBranch: 'On its branch',
  /** Commits after its last pull request, in none yet, and how big they are. */
  inNone: (commits: number, add: number, del: number) =>
    `${plural(commits, { one: '1 commit', other: `${number(commits)} commits` })} in no pull request · +${number(add)} −${number(del)}`,
  branchSize: (files: number, add: number, del: number) =>
    files === 0
      ? 'Nothing changed on its branch'
      : `On its branch: ${plural(files, { one: '1 file', other: `${number(files)} files` })}, +${number(add)} −${number(del)}`,
  /** A review drafted, in a line: whose pull request, and what the draft found. */
  by: (author: string) => `by ${author}`,
  findings: (n: number) => (n === 0 ? 'no findings' : plural(n, { one: '1 finding', other: `${number(n)} findings` })),
  /** Who is stuck, where its agent has no name. */
  theAgent: 'The agent',
  /** What a trusted review bot found after its pull request's rounds ran out: the person's answers, and what the line says once chosen. */
  botHold: {
    again: 'Let the lead take another',
    leave: 'Leave them',
    sent: 'Sent to the lead.',
    left: 'Left.',
  },
}

/** The composer on the home (features/home/HomeAsk.tsx). */
const homeAsk = {
  placeholder: 'Ask anything',
  placeholderIn: (project: string) => `Ask anything in ${project}`,
  /** Whose pick the model picker is. */
  lead: 'Chat',
  needsAgent: 'No agent is signed in. Sign one in from Settings.',
}

/** A chat open beside the workspace (features/home/ChatOpen.tsx). */
const chatOpen = {
  placeholder: 'Reply',
}

/** A chat handed to a project’s coordinator (features/home/handOff.ts): said as the person’s own message. */
const handOff = {
  ask: (title: string) => `Make a task of my chat “${title}”. What I said in it:`,
}

export const home = { chats, homeView, needs, homeAsk, chatOpen, handOff }
