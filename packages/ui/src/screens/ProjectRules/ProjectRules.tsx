import { Fragment, type KeyboardEvent, type ReactNode, useEffect, useId, useRef, useState, useSyncExternalStore } from 'react'

import { device } from '../../foundations/device'
import { CommandMatch, LimitPolicy, PermissionPolicy, RuleKind, RulePlace, TaskEnd } from '../../foundations/vocabulary'
import type { ChoiceWords } from '../../foundations/vocabularyText'
import { cx } from '../../lib/dom/cx'
import { accountStrategies, type AccountStrategy } from '../../setup/Accounts/strategy'
import type { RootProps } from '../../lib/dom/props'
import { Heading, type HeadingLevel } from '../../primitives/Heading/Heading'
import { Menu, MenuCheckboxItem, MenuGroup, MenuRadioGroup, MenuRadioItem, MenuSeparator } from '../../primitives/Menu/Menu'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { Popover } from '../../primitives/Popover/Popover'
import {
  AddCommand,
  Charter,
  CharterKey,
  type CharterKeyText,
  ChoiceWord,
  Clause,
  CommandToken,
  type CommandTokenText,
  NewCommand,
  NewCommandHint,
  type NewCommandHintProps,
  type NewCommandHintText,
  type NewCommandProps,
  RuleWord,
} from '../../setup/Charter/Charter'
import { NamingRule, type NamingRuleProps, type RepositoryTemplate, TemplateSources } from '../../setup/Conventions/Conventions'
import { ControlSheet } from '../../setup/ControlCenter/ControlCenter'
import { SettingList, SettingSwitch } from '../../setup/Preferences/Preferences'
import s from './ProjectRules.module.css'

/*
 * A project's rules, read as its charter: a few plain sentences in the
 * order a request meets them (what no project can change, what is never
 * allowed, what always asks, what goes ahead, and what happens to the
 * rest), then how a task ends and what happens when an account runs out.
 * Each kind of request Althar knows sits in one sentence, as an underlined
 * word that moves it to another; each command is code, taken out or added
 * where its sentence ends. Everything changes in place.
 *
 * Over the sentences, one switch allows everything: what asks, what goes
 * ahead and the rest say they are off while it is on, and are kept for
 * when it's off again. Never still holds, and what can't be undone still
 * asks (ADR-067).
 */

/** Where a command rule can sit: never with the rest, which is for what no rule names. */
export type CommandPlace = RulePlace.Never | RulePlace.Ask | RulePlace.Allow

/** What leads' sandboxes let through from the start: commands they run outside them, and hosts they reach without asking. */
export type SandboxList = 'commands' | 'hosts'

/** Where something is being added: a command rule's sentence, or one of the sandbox's lists. */
type DraftPlace = CommandPlace | SandboxList

const isSandboxList = (place: DraftPlace): place is SandboxList => place === 'commands' || place === 'hosts'

/** What the rest can get: allowing everything is the switch over every sentence, not one of them. */
export type RestMode = Exclude<PermissionPolicy, PermissionPolicy.AllowAll>

/** A command the project names, in the sentence for its place. */
export interface RuleCommand {
  id: string
  pattern: string
  match: CommandMatch
  place: CommandPlace
}

/** An agent with more than one account, and its accounts in the person's order. */
export interface AgentAccounts {
  id: string
  name: string
  accounts: readonly { id: string; label: string }[]
}

/** A kind of request, in the words each sentence needs. */
export interface KindWords {
  /** Its name, as its menu is headed. */
  name: string
  /** After "never": force push. */
  does: string
  /** After "before", "with" or "like": force pushing. */
  doing: string
  /** Commands it catches, as examples. */
  catches: readonly string[]
  /** What it never catches, after the examples. */
  except?: string
}

/**
 * What an ask or a refusal is counted as (ADR-071): one of the kinds, what
 * Althar can't read, a command the project names, credentials, the code
 * host, what a reader may not do, and the rest.
 */
export type TallyKind = RuleKind | 'unclear' | 'command' | 'credentials' | 'code-host' | 'reader' | 'other'

/** How one kind went lately: asked and allowed, refused, and how often the agent found another way after one it wasn't allowed. */
export interface KindTally {
  kind: TallyKind
  asked: number
  allowed: number
  refused: number
  workedAround: number
}

/**
 * The kinds of what can't be undone, as What asks lists them (ADR-097): each
 * asks the person or is never allowed. Secrets are never allowed, whatever
 * the project says.
 */
export type AskKind = 'history' | 'publish' | 'speak'

/** Where a kind of what can't be undone sits. */
export type AskPlace = 'asks' | 'never'

/** What What asks needs: where each kind sits, and the way to be asked about more. */
export interface WhatAsksModel {
  places: Readonly<Record<AskKind, AskPlace>>
  onChange: (kind: AskKind, place: AskPlace) => void
  /** Asks about more than what can't be undone: the project's sentences, from Never to the rest. */
  onAskMore: () => void
}

/** What What asks says. */
export interface WhatAsksText {
  title: string
  lede: string
  kinds: Record<AskKind | 'secrets', { name: string; catches: readonly string[] }>
  /** Where each kind can sit, as its word and its menu say. */
  place: Record<AskPlace, ChoiceWords>
  /** What secrets are: refused, whatever the project says. */
  secrets: string
  yours: string
  askMore: string
}

export const whatAsksText: WhatAsksText = {
  title: 'What asks',
  lede: 'Agents go ahead with everything else, in every task.',
  kinds: {
    history: {
      name: 'Lost work and history',
      catches: [
        'git push --force',
        'a push to main',
        'deleting another branch',
        'discarding changes in another checkout',
        'deleting outside the task',
      ],
    },
    publish: { name: 'Publishing and merging', catches: ['a merge', 'npm publish', 'a release or its tag', 'terraform destroy'] },
    speak: { name: 'Speaking for you', catches: ['a post on someone else’s pull request or issue', 'a message through an MCP server'] },
    secrets: { name: 'Secrets', catches: ['~/.ssh', 'token files', 'the keychain'] },
  },
  place: {
    asks: { title: 'Asks you', note: 'Every time' },
    never: { title: 'Never', note: 'Refused outright' },
  },
  secrets: 'Never',
  yours: 'Your own',
  askMore: 'Ask about more',
}

/** A value of a setting, as its menu offers it and as the sentence says it. */
interface Worded extends ChoiceWords {
  word: string
}

export interface ProjectRulesText {
  title: string
  lede: (project: string) => string
  key: Partial<CharterKeyText>
  /** Each sentence's word in the margin. */
  label: {
    always: string
    never: string
    ask: string
    allow: string
    rest: string
    sandbox: string
    tally: string
    finished: string
    limits: string
  }
  /** What no project can change. */
  fixed: string
  /** Who the sentences are about: first named, then again. */
  agents: string
  they: string
  /** How lists end: a, b and c; a, b or c. */
  and: string
  or: string
  kinds: Record<RuleKind, KindWords>
  catches: string
  /** The menu a kind's word opens: where it can sit. */
  place: Record<RulePlace, ChoiceWords>
  /** What sitting with the rest means, by what the rest gets. */
  withTheRest: (mode: string) => string
  never: { does: (subject: string) => string; andRuns: string; runs: (subject: string) => string; none: string }
  ask: { before: (subject: string) => string; andRunning: string; running: (subject: string) => string; none: string }
  allow: { with: (subject: string) => string; none: string }
  /** Under what always asks, what goes ahead and the rest while everything is allowed. */
  off: string
  /** The switch over the sentences: its name, and what it does. */
  allowAll: { title: string; note: (project: string) => string }
  /** The + at a sentence's end. */
  add: Record<CommandPlace, string>
  /** The field a command is typed in. */
  field: string
  /** Enter on an empty field. */
  typeFirst: string
  rest: { like: string; alone: string; colon: string; label: string; mode: Record<RestMode, Worded & { after: string }> }
  /** What leads' sandboxes let through from the start, in two sentences, and what still holds. */
  sandbox: {
    runs: string
    outside: string
    anyWay: string
    noCommands: string
    reach: string
    withoutAsking: string
    /** After the hosts, while the rest isn't allowed: they ask until it is. */
    once: string
    noHosts: string
    holds: string
    add: Record<SandboxList, string>
    field: Record<SandboxList, string>
    /** Under the field, before anything is typed, and once something is. */
    empty: Record<SandboxList, string>
    typed: Record<SandboxList, string>
  }
  /** How each kind went lately, a line each: its name, then how often it asked and was allowed, was refused and worked around. */
  tally: {
    names: Record<Exclude<TallyKind, RuleKind>, string>
    asked: (times: number, allowed: number) => string
    refused: (times: number, around: number) => string
    none: string
  }
  finished: {
    opens: string
    pushes: string
    /** The clause's start where its work stays on this computer. */
    keeps: string
    onBranch: string
    named: string
    titled: string
    prTitled: string
    described: string
    label: string
    note: string
    end: Record<TaskEnd, Worded>
  }
  branches: { label: string; note: string; each: string }
  titles: { label: string; note: string; each: string }
  templates: { label: string; note: string; every: string; some: string; none: string }
  /** What a limit does; `after` goes on from the word, where the sentence needs it. */
  limits: { when: string; rotating: string; label: string; limit: Record<LimitPolicy, Worded & { after?: string }> }
  accounts: {
    works: (agent: string) => string
    /** Between an agent's accounts, in the order work goes through them. */
    andThen: string
    label: (agent: string) => string
    uses: string
    rotation: string
    rotate: { first: ChoiceWords; next: ChoiceWords }
    note: string
  }
  token: Partial<CommandTokenText>
  hint: Partial<NewCommandHintText>
}

export const projectRulesText: ProjectRulesText = {
  title: 'Rules',
  lede: (project) => `For every task in ${project}, from its next request on`,
  key: {},
  label: {
    always: 'Always',
    never: 'Never',
    ask: 'Ask me',
    allow: 'Go ahead',
    rest: 'The rest',
    sandbox: 'Sandbox',
    tally: 'Last 14 days',
    finished: 'Finished',
    limits: 'Limits',
  },
  fixed: 'No agent, in any project, reads your credentials or keys, or reaches the code host except through Althar.',
  agents: 'Agents',
  they: 'They',
  and: 'and',
  or: 'or',
  kinds: {
    [RuleKind.DefaultBranch]: {
      name: 'Pushing to the default branch',
      does: 'push to the default branch',
      doing: 'pushing to the default branch',
      catches: ['git push origin main', 'git push origin HEAD:main'],
      except: 'each repository’s own default',
    },
    [RuleKind.ForcePush]: {
      name: 'Force pushes',
      does: 'force push',
      doing: 'force pushing',
      catches: ['git push -f', 'git push --force-with-lease'],
    },
    [RuleKind.ManyBranches]: {
      name: 'Pushing every branch, tags, or a pattern of branches',
      does: 'push several branches or tags',
      doing: 'pushing several branches or tags',
      catches: ['git push --all', 'git push --tags', 'git push origin "feat/*"'],
    },
    [RuleKind.DeleteBranch]: {
      name: 'Deleting branches that aren’t the task’s',
      does: 'delete other branches',
      doing: 'deleting other branches',
      catches: ['git push origin --delete old-spike', 'git push --prune'],
      except: 'never the task’s own branch',
    },
    [RuleKind.Deploy]: {
      name: 'Deploying and publishing',
      does: 'deploy or publish',
      doing: 'deploying or publishing',
      catches: ['fly deploy', 'terraform apply', 'npm publish', 'make deploy'],
    },
    [RuleKind.Outside]: {
      name: 'Writing outside the task’s worktree',
      does: 'write outside the task',
      doing: 'writing outside the task',
      catches: ['cp .env ~/backup', 'git status > ~/.zshrc'],
    },
    [RuleKind.Speak]: {
      name: 'Posting for you',
      does: 'post for you',
      doing: 'posting for you',
      catches: ['a comment on someone else’s pull request', 'a message through an MCP server'],
    },
  },
  catches: 'Catches',
  place: {
    [RulePlace.Never]: { title: 'Never', note: 'Refused outright' },
    [RulePlace.Ask]: { title: 'Always ask me', note: 'Waits for you, whoever would answer' },
    [RulePlace.Allow]: { title: 'Always allowed', note: 'Goes ahead without asking' },
    [RulePlace.Rest]: { title: 'The rest', note: '' },
  },
  withTheRest: (mode) => `With the rest: ${mode}`,
  never: {
    does: (subject) => `${subject} never `,
    andRuns: ', and never run ',
    runs: (subject) => `${subject} never run `,
    none: 'Nothing is refused outright.',
  },
  ask: {
    before: (subject) => `${subject} ask you before `,
    andRunning: ', and before running ',
    running: (subject) => `${subject} ask you before running `,
    none: 'Nothing always waits for you.',
  },
  allow: {
    with: (subject) => `${subject} go ahead with `,
    none: 'Nothing goes ahead by a rule yet.',
  },
  off: 'Off while everything is allowed.',
  allowAll: {
    title: 'Allow everything',
    note: (project) => `Nothing in ${project} waits for you but what can’t be undone. Never still holds.`,
  },
  add: {
    [RulePlace.Never]: 'Add a command to Never',
    [RulePlace.Ask]: 'Add a command to Ask me',
    [RulePlace.Allow]: 'Add a command to Go ahead',
  },
  field: 'A command, as it starts',
  typeFirst: 'Type the command first.',
  rest: {
    like: 'Everything else, like ',
    alone: 'Everything else',
    colon: ': ',
    label: 'Everything else',
    mode: {
      [PermissionPolicy.Rules]: {
        word: 'allowed',
        title: 'Allowed',
        note: 'Goes ahead, unless Althar can’t read it',
        after: 'What Althar can’t read comes to you.',
      },
      [PermissionPolicy.Coordinator]: {
        word: 'the coordinator decides',
        title: 'The coordinator decides',
        note: 'What it can’t settle comes to you',
        after: 'What it can’t settle, and what Althar can’t read, comes to you.',
      },
      [PermissionPolicy.Ask]: {
        word: 'ask me',
        title: 'Ask me',
        note: 'Reads and the task’s own files still go ahead',
        after: 'Reads and the task’s own files still go ahead.',
      },
    },
  },
  sandbox: {
    runs: 'Leads run ',
    outside: ' outside their sandbox from the start',
    /** After the commands, where some are run more than one way: npx vite as vite. */
    anyWay: ', however they’re run',
    noCommands: 'Leads run every command in their sandbox first.',
    reach: ' They reach ',
    withoutAsking: ' without asking',
    once: ', once everything else is allowed',
    noHosts: ' Every host they reach asks first.',
    holds: ' What stays in their sandbox runs without asking; what leaves it meets these rules.',
    add: { commands: 'Add a command leads run outside their sandbox', hosts: 'Add a host leads reach without asking' },
    field: { commands: 'A command, as it starts', hosts: 'A host' },
    empty: {
      commands: 'How the command starts',
      hosts: 'A host such as registry.npmjs.org',
    },
    typed: { commands: 'Runs outside the sandbox', hosts: 'Reached without asking' },
  },
  tally: {
    names: {
      unclear: 'Commands Althar couldn’t read',
      command: 'Commands this project names',
      credentials: 'Reading credentials or keys',
      'code-host': 'Changing things on the code host',
      reader: 'What a reader may not do',
      other: 'Everything else',
    },
    asked: (times, allowed) =>
      `asked you ${times === 1 ? 'once' : `${times} times`}, ${allowed === times ? (times === 1 ? 'and you allowed it' : `and you allowed all ${times}`) : `and you allowed ${allowed}`}`,
    refused: (times, around) =>
      `refused ${times === 1 ? 'once' : `${times} times`}${around === 0 ? '' : `, and agents found another way ${around === times ? (times === 1 ? 'that time' : 'each time') : `${around} times`}`}`,
    none: 'Nothing asked you or was refused.',
  },
  finished: {
    opens: 'A finished task opens ',
    pushes: 'A finished task pushes ',
    keeps: 'A finished task keeps ',
    onBranch: ', on a branch named ',
    named: ', named ',
    titled: ' and titled ',
    prTitled: '. A pull request opened from it is titled ',
    described: ', described in ',
    label: 'When a task is done',
    note: 'Merging stays yours',
    end: {
      [TaskEnd.DraftPr]: { word: 'a draft pull request', title: 'Open a draft pull request', note: 'Checks run on it; you mark it ready' },
      [TaskEnd.ReadyPr]: {
        word: 'a pull request for review',
        title: 'Open a pull request for review',
        note: 'Ready for review as soon as its last step passes',
      },
      [TaskEnd.PushOnly]: { word: 'its branch alone', title: 'Push the branch only', note: 'You open the pull request when you want one' },
      [TaskEnd.KeepHere]: {
        word: `its work on ${device.this}`,
        title: `Keep it on ${device.this}`,
        note: 'Nothing is pushed; you push it when you want',
      },
    },
  },
  branches: { label: 'Branch names', note: '{key} is the issue’s key, {slug} the task’s name', each: 'as each repository says' },
  titles: { label: 'Pull request titles', note: '{key} is the issue’s key, {title} the task’s title', each: 'as each repository says' },
  templates: {
    label: 'Descriptions',
    note: 'The repository’s pull request template, where it has one',
    every: 'each repository’s template',
    some: 'each repository’s template, where it has one',
    none: 'Althar’s own words',
  },
  limits: {
    when: 'When an account runs out, the work ',
    rotating: 'When an account runs out, the work goes on with the agent’s next account, then ',
    label: 'When an account runs out',
    limit: {
      [LimitPolicy.Move]: {
        word: 'moves to the strongest model with usage left',
        title: 'Move to the strongest model with usage left',
        note: 'On any of your plans; with none left, it waits for the reset',
      },
      [LimitPolicy.Wait]: {
        word: 'waits for the reset',
        title: 'Wait for the reset',
        note: 'Runs again at the reset',
      },
      [LimitPolicy.Ask]: {
        word: 'waits for you',
        after: ' to move it to a model with usage left, or to wait for the reset',
        title: 'Ask me',
        note: 'Move it to a model with usage left, or wait for the reset',
      },
    },
  },
  accounts: {
    works: (agent) => ` ${agent} works on `,
    andThen: ' or ',
    label: (agent) => `${agent} accounts this project may use`,
    uses: 'Works on',
    rotation: 'Account strategy',
    rotate: {
      first: { title: 'Stay on the first', note: 'Then the work does as the limit says' },
      next: { title: 'Go on with the next', note: 'The agent’s next account here, then as the limit says' },
    },
    note: 'Choose the accounts this project may use and how new conversations pick one',
  },
  token: {},
  hint: {},
}

const KINDS = [
  RuleKind.DefaultBranch,
  RuleKind.ForcePush,
  RuleKind.ManyBranches,
  RuleKind.DeleteBranch,
  RuleKind.Deploy,
  RuleKind.Outside,
  RuleKind.Speak,
] as const
/** Whether what a tally counts is one of the kinds, which say their own name. */
const isRuleKind = (kind: TallyKind): kind is RuleKind => (KINDS as readonly string[]).includes(kind)
const PLACES = [RulePlace.Never, RulePlace.Ask, RulePlace.Allow, RulePlace.Rest] as const
/** What the rest can be; allowing everything is the switch over every sentence. */
const MODES = [PermissionPolicy.Rules, PermissionPolicy.Coordinator, PermissionPolicy.Ask] as const
const ENDS = [TaskEnd.DraftPr, TaskEnd.ReadyPr, TaskEnd.PushOnly, TaskEnd.KeepHere] as const
const LIMITS = [LimitPolicy.Move, LimitPolicy.Wait, LimitPolicy.Ask] as const

export type ProjectRulesProps = RootProps<
  'div',
  {
    project: string
    /** The title's rank; each sentence's margin word is one below. */
    headingLevel?: HeadingLevel
    /** Whether it heads itself with its title and lede; not where the page around it already names it. The key stays either way. */
    titled?: boolean
    /** What happens to what no rule keeps, while everything isn't allowed. */
    mode: RestMode
    onModeChange: (mode: RestMode) => void
    /** Everything is allowed: the switch over the sentences, which quietens what asks, goes ahead and the rest. Only Never holds. */
    allowAll: boolean
    onAllowAllChange: (on: boolean) => void
    /** Where each kind of request sits: in one sentence only. */
    kinds: Readonly<Record<RuleKind, RulePlace>>
    onKindChange: (kind: RuleKind, place: RulePlace) => void
    /** The commands the project names, in its order. */
    commands: readonly RuleCommand[]
    onRemoveCommand: (id: string) => void
    /** Adds a command to a sentence; returns why it can't be, said under it, where the field stays. */
    onAddCommand: (place: CommandPlace, pattern: string, match: CommandMatch) => string | undefined
    /**
     * What leads' sandboxes let through from the start: commands they run
     * outside them and hosts they reach without asking, each list in its
     * order. Without it, the sentence isn't said.
     */
    sandbox?: {
      commands: readonly string[]
      hosts: readonly string[]
      /** Adds to a list; returns why it can't be, said under it, where the field stays. */
      onAdd: (list: SandboxList, typed: string) => string | undefined
      onRemove: (list: SandboxList, value: string) => void
    }
    /**
     * How each kind of ask and refusal went lately, the most first, for
     * leads and the coordinator, so a kind that mostly gets worked around
     * can be dropped. Without it, the sentence isn't said.
     */
    tally?: readonly KindTally[]
    /**
     * What asks (ADR-097), while everything else is allowed: the kinds of
     * what can't be undone, each asking or never allowed, then the person's
     * own Never and Ask me commands, in place of the sentences from Always to
     * the rest. Without it, those sentences.
     */
    whatAsks?: WhatAsksModel
    text?: Partial<ProjectRulesText>
    asksText?: Partial<WhatAsksText>
  }
>

/** The command being added: in which sentence, how it matches, and why it wasn't added. What is typed is kept apart (`Typed`). */
interface Draft {
  place: DraftPlace
  match: CommandMatch
  error: string | null
}

/**
 * What is typed for the command being added, kept apart from the screen so
 * a key redraws only the field and the line under it, not every sentence.
 */
interface Typed {
  get: () => string
  set: (value: string) => void
  subscribe: (listener: () => void) => () => void
}

const typedStore = (): Typed => {
  let value = ''
  const listeners = new Set<() => void>()
  return {
    get: () => value,
    set: (next) => {
      value = next
      for (const listener of listeners) listener()
    },
    subscribe: (listener) => {
      listeners.add(listener)
      return () => listeners.delete(listener)
    },
  }
}

const useTyped = (typed: Typed) => useSyncExternalStore(typed.subscribe, typed.get, typed.get)

/** The field for the command being added, as its sentence's last word. */
function DraftField({ typed, onType, ...rest }: Omit<NewCommandProps, 'value' | 'onChange'> & { typed: Typed; onType: () => void }) {
  return (
    <NewCommand
      {...rest}
      value={useTyped(typed)}
      onChange={(event) => {
        typed.set(event.target.value)
        onType()
      }}
    />
  )
}

/** Under the sentence: what the command typed so far holds for. */
function DraftHint({ typed, ...rest }: Omit<NewCommandHintProps, 'pattern'> & { typed: Typed }) {
  return <NewCommandHint {...rest} pattern={useTyped(typed)} />
}

/** Things in a list, as a sentence has them: a, b and c; with how the sentence ends kept on the line of the last. */
/* How a command is run through a package manager or runner: npx vite is vite. */
const RUNNER = /^(?:npx|bunx|bun x|pnpm exec|pnpm dlx|yarn exec|yarn dlx) /
/* A package's script, by whichever manager: npm run dev, pnpm dev, yarn dev. */
const SCRIPT = /^(?:npm|pnpm|yarn|bun)(?: run)? (\S+)$/

/** One of the commands leads run outside their sandbox, as the sentence says it: the tool, and every way it is run. */
export interface SandboxGroup {
  readonly label: string
  readonly members: readonly string[]
}

/**
 * The commands leads run outside their sandbox, one per tool however it is run, so the sentence names each once: vite for
 * vite, npx vite, bunx vite, pnpm exec vite and yarn vite; npm run dev for a package's dev script by any manager. A
 * command run only one way keeps its own words. In the order they first come.
 */
export const sandboxGroups = (commands: readonly string[]): readonly SandboxGroup[] => {
  const bare = new Set(commands.map((command) => command.replace(RUNNER, '')))
  const keyOf = (command: string): string => {
    const run = command.replace(RUNNER, '')
    if (run !== command) return run
    // yarn vite runs the vite a package has, as npx does; yarn dev runs its script.
    const yarn = /^yarn (.+)$/.exec(command)?.[1]
    if (yarn !== undefined && bare.has(yarn) && yarn !== command && !SCRIPT.test(yarn)) return yarn
    const script = SCRIPT.exec(command)?.[1]
    return script === undefined ? command : `npm run ${script}`
  }
  const groups = new Map<string, string[]>()
  for (const command of commands) {
    const key = keyOf(command)
    groups.set(key, [...(groups.get(key) ?? []), command])
  }
  return [...groups].map(([key, members]) => ({ label: members.length === 1 ? (members[0] ?? key) : key, members }))
}

const join = (items: readonly ReactNode[], last: string, end?: ReactNode) =>
  items.map((item, index) => (
    <Fragment key={index}>
      {index > 0 && (index === items.length - 1 ? ` ${last} ` : ', ')}
      {end !== undefined && index === items.length - 1 ? (
        <span className={s.keep}>
          {item}
          {end}
        </span>
      ) : (
        item
      )}
    </Fragment>
  ))

/** What a pattern rule names, where it names one thing: the person's, or what every repository says alike. */
const nameShown = (rule: Omit<NamingRuleProps, 'text'>) => {
  if (rule.value !== null) return rule.value
  const patterns = [...new Set(rule.repositories.map((repository) => repository.found?.pattern ?? rule.fallback))]
  return patterns.length <= 1 ? (patterns[0] ?? rule.fallback) : null
}

/** Each kind of what can't be undone, with what it catches, and the word that moves it between asking and Never. */
function WhatAsks({
  model,
  w,
  headingLevel,
  titled,
  project,
  t,
  children,
}: {
  model: WhatAsksModel
  w: WhatAsksText
  headingLevel: HeadingLevel
  titled: boolean
  project: string
  t: ProjectRulesText
  children: ReactNode
}) {
  const sub: HeadingLevel = headingLevel >= 6 ? 6 : ((headingLevel + 1) as HeadingLevel)
  const catches = (each: readonly string[]) =>
    each.map((one, index) => (
      <Fragment key={one}>
        {index > 0 && ', '}
        {/^(git |npm |terraform |~)/.test(one) ? <code>{one}</code> : one}
      </Fragment>
    ))
  return (
    <section className={s.whatAsks}>
      {titled && (
        <div className={s.headText}>
          <Heading level={headingLevel} className={s.title}>
            {t.title}
          </Heading>
          <p className={s.lede}>{t.lede(project)}</p>
        </div>
      )}
      <Heading level={sub} className={s.asksTitle}>
        {w.title}
      </Heading>
      <p className={s.asksLede}>{w.lede}</p>
      <ul className={s.kinds}>
        {ASK_KINDS.map((kind) => (
          <li key={kind} className={s.kind}>
            <span className={s.kindText}>
              <span className={s.kindName}>{w.kinds[kind].name}</span>
              <span className={s.catches}>{catches(w.kinds[kind].catches)}</span>
            </span>
            <ChoiceWord
              word={w.place[model.places[kind]].title}
              label={w.kinds[kind].name}
              value={model.places[kind]}
              onChange={(place) => model.onChange(kind, place)}
              options={ASK_PLACES.map((place) => ({ value: place, title: w.place[place].title, note: w.place[place].note }))}
            />
          </li>
        ))}
        <li className={s.kind}>
          <span className={s.kindText}>
            <span className={s.kindName}>{w.kinds.secrets.name}</span>
            <span className={s.catches}>{catches(w.kinds.secrets.catches)}</span>
          </span>
          <span className={s.fixedWord}>{w.secrets}</span>
        </li>
      </ul>
      <Heading level={sub} className={s.asksTitle}>
        {w.yours}
      </Heading>
      {children}
      <p className={s.askMore}>
        <LinkButton onClick={model.onAskMore}>{w.askMore}</LinkButton>
      </p>
    </section>
  )
}

const ASK_KINDS: readonly AskKind[] = ['history', 'publish', 'speak']
const ASK_PLACES: readonly AskPlace[] = ['asks', 'never']

/** A project's rules as a few sentences, each changed in place. */
export function ProjectRules({
  project,
  headingLevel = 1,
  titled = true,
  mode,
  onModeChange,
  allowAll,
  onAllowAllChange,
  kinds,
  onKindChange,
  commands,
  onRemoveCommand,
  onAddCommand,
  sandbox,
  tally,
  whatAsks,
  text,
  asksText,
  className,
  ...rest
}: ProjectRulesProps) {
  const t = { ...projectRulesText, ...text }
  const w = { ...whatAsksText, ...asksText }
  const sub: HeadingLevel = headingLevel >= 6 ? 6 : ((headingLevel + 1) as HeadingLevel)
  const modeWords = t.rest.mode[mode]

  const [draft, setDraft] = useState<Draft | null>(null)
  const [typed] = useState(typedStore)
  const field = useRef<HTMLInputElement>(null)
  const noteId = useId()
  const errorId = useId()
  const clauses = useRef<Partial<Record<DraftPlace, HTMLElement | null>>>({})
  // Where focus goes once the page has what changed: back to a sentence's +, or to the next command's ×.
  const refocus = useRef<{ place: DraftPlace; index: number | null } | null>(null)
  useEffect(() => {
    const to = refocus.current
    if (to === null) return
    const clause = clauses.current[to.place]
    if (clause === null || clause === undefined) return
    refocus.current = null
    const removes = clause.querySelectorAll<HTMLElement>('[data-remove]')
    const next = to.index === null ? undefined : removes[Math.min(to.index, removes.length - 1)]
    ;(next ?? clause.querySelector<HTMLElement>('[data-add]'))?.focus()
  })
  // A kind moved to another sentence takes focus there, as its word in the one it left is gone.
  const kindWords = useRef<Partial<Record<RuleKind, HTMLButtonElement | null>>>({})
  const moved = useRef<RuleKind | null>(null)
  useEffect(() => {
    const kind = moved.current
    if (kind === null) return
    moved.current = null
    kindWords.current[kind]?.focus()
  })
  // The field starts with focus as it opens.
  const opened = draft?.place
  useEffect(() => {
    if (opened !== undefined) field.current?.focus()
  }, [opened])

  const leave = () => {
    if (draft !== null) refocus.current = { place: draft.place, index: null }
    setDraft(null)
  }
  const open = (place: DraftPlace) => {
    typed.set('')
    setDraft({ place, match: CommandMatch.Prefix, error: null })
  }
  const submit = () => {
    if (draft === null) return
    const pattern = typed.get().trim()
    if (pattern === '') return setDraft({ ...draft, error: t.typeFirst })
    const problem = isSandboxList(draft.place) ? sandbox?.onAdd(draft.place, pattern) : onAddCommand(draft.place, pattern, draft.match)
    if (problem !== undefined) return setDraft({ ...draft, error: problem })
    leave()
  }
  const onFieldKey = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Enter') {
      event.preventDefault()
      submit()
    } else if (event.key === 'Escape') {
      event.preventDefault()
      leave()
    }
  }

  const kindWord = (kind: RuleKind, as: 'does' | 'doing') => {
    const words = t.kinds[kind]
    return (
      <ChoiceWord
        key={kind}
        word={words[as]}
        label={words.name}
        value={kinds[kind]}
        wordRef={(element) => {
          kindWords.current[kind] = element
        }}
        onChange={(place) => {
          if (place !== kinds[kind]) moved.current = kind
          onKindChange(kind, place)
        }}
        options={PLACES.map((place) => ({
          value: place,
          title: t.place[place].title,
          note: place === RulePlace.Rest ? t.withTheRest(modeWords.word) : t.place[place].note,
        }))}
        note={
          <>
            {t.catches}{' '}
            {join(
              words.catches.map((each) => <code key={each}>{each}</code>),
              t.and,
            )}
            {words.except === undefined ? '' : `; ${words.except}`}
          </>
        }
      />
    )
  }
  const kindsAt = (place: RulePlace) => KINDS.filter((kind) => kinds[kind] === place)

  /** A sentence's commands, with the one being added at its end. */
  const commandsAt = (place: CommandPlace) =>
    withDraft(
      place,
      commands
        .filter((command) => command.place === place)
        .map((command, index) => (
          <CommandToken
            key={command.id}
            pattern={command.pattern}
            match={command.match}
            text={t.token}
            onRemove={() => {
              refocus.current = { place, index }
              onRemoveCommand(command.id)
            }}
          />
        )),
    )
  /** One of the sandbox's lists, with what is being added at its end: commands one per tool, however they are run. */
  const listed = (list: SandboxList) =>
    withDraft(
      list,
      (list === 'commands'
        ? sandboxGroups(sandbox?.commands ?? [])
        : (sandbox?.hosts ?? []).map((host) => ({ label: host, members: [host] }))
      ).map((group, index) => (
        <CommandToken
          key={group.label}
          pattern={group.label}
          text={t.token}
          onRemove={() => {
            refocus.current = { place: list, index }
            for (const value of group.members) sandbox?.onRemove(list, value)
          }}
        />
      )),
    )
  /** Tokens, with the field for what is being added at their end where it is added there. */
  const withDraft = (place: DraftPlace, tokens: ReactNode[]) => {
    if (draft?.place === place)
      tokens.push(
        <DraftField
          key="new"
          ref={field}
          typed={typed}
          aria-label={isSandboxList(place) ? t.sandbox.field[place] : t.field}
          aria-describedby={[noteId, draft.error === null ? '' : errorId].filter(Boolean).join(' ')}
          invalid={draft.error !== null}
          // Typing again takes the reason back: it may no longer hold.
          onType={() => {
            if (draft.error !== null) setDraft({ ...draft, error: null })
          }}
          onKeyDown={onFieldKey}
        />,
      )
    return tokens
  }
  /** The + at a sentence's end, or, while one is added there, how it matches under it. */
  const adding = (place: DraftPlace) =>
    draft?.place === place ? null : (
      <AddCommand label={isSandboxList(place) ? t.sandbox.add[place] : t.add[place]} onClick={() => open(place)} />
    )
  /** How a sentence of commands ends: its full stop, and its +. */
  const ending = (place: CommandPlace) => <>.{adding(place)}</>
  const hint = (place: DraftPlace) => {
    if (draft?.place !== place) return null
    // The sandbox's lists have no choice of match: a command by how it starts, a host by its name.
    if (isSandboxList(place))
      return (
        <DraftHint
          typed={typed}
          match={place === 'hosts' ? CommandMatch.Exact : CommandMatch.Prefix}
          error={draft.error}
          errorId={errorId}
          noteId={noteId}
          text={{
            ...t.hint,
            holds: t.sandbox.typed[place],
            holdsLine: t.sandbox.typed[place],
            empty: { [CommandMatch.Prefix]: t.sandbox.empty[place], [CommandMatch.Exact]: t.sandbox.empty[place] },
          }}
        />
      )
    return (
      <DraftHint
        typed={typed}
        match={draft.match}
        onMatchChange={(match) => {
          setDraft({ ...draft, match, error: null })
          // Back to the field once the choice has closed, to go on typing.
          setTimeout(() => field.current?.focus(), 0)
        }}
        error={draft.error}
        errorId={errorId}
        noteId={noteId}
        text={t.hint}
      />
    )
  }
  const clauseRef = (place: DraftPlace) => (element: HTMLElement | null) => {
    clauses.current[place] = element
  }

  // Who each sentence is about: agents, the first time they are named.
  const neverKinds = kindsAt(RulePlace.Never).map((kind) => kindWord(kind, 'does'))
  const neverCommands = commandsAt(RulePlace.Never)
  const neverNames = neverKinds.length > 0 || neverCommands.length > 0
  const askKinds = kindsAt(RulePlace.Ask).map((kind) => kindWord(kind, 'doing'))
  const askCommands = commandsAt(RulePlace.Ask)
  const askNames = askKinds.length > 0 || askCommands.length > 0
  const goAhead = [...kindsAt(RulePlace.Allow).map((kind) => kindWord(kind, 'doing')), ...commandsAt(RulePlace.Allow)]
  const restKinds = kindsAt(RulePlace.Rest).map((kind) => kindWord(kind, 'doing'))

  const outsideCommands = listed('commands')
  const reachedHosts = listed('hosts')
  // Hosts go in only while the rules let the rest through: with everything allowed, or allowed as the rest.
  const hostsHeld = !allowAll && mode !== PermissionPolicy.Rules

  return (
    <div className={cx(s.rules, className)} {...rest}>
      {whatAsks !== undefined ? (
        <WhatAsks model={whatAsks} w={w} headingLevel={headingLevel} titled={titled} project={project} t={t}>
          <Charter className={s.yours}>
            <Clause label={t.label.never} headingLevel={sub} ref={clauseRef(RulePlace.Never)} below={hint(RulePlace.Never)}>
              {neverCommands.length > 0 ? (
                <>
                  {t.never.runs(t.agents)}
                  {join(neverCommands, t.or, ending(RulePlace.Never))}
                </>
              ) : (
                <>
                  {t.never.none}
                  {adding(RulePlace.Never)}
                </>
              )}
            </Clause>
            <Clause label={t.label.ask} headingLevel={sub} ref={clauseRef(RulePlace.Ask)} below={hint(RulePlace.Ask)}>
              {askCommands.length > 0 ? (
                <>
                  {t.ask.running(neverCommands.length > 0 ? t.they : t.agents)}
                  {join(askCommands, t.or, ending(RulePlace.Ask))}
                </>
              ) : (
                <>
                  {t.ask.none}
                  {adding(RulePlace.Ask)}
                </>
              )}
            </Clause>
          </Charter>
        </WhatAsks>
      ) : (
        <>
          <header className={cx(s.head, !titled && s.keyOnly)}>
            {titled && (
              <div className={s.headText}>
                <Heading level={headingLevel} className={s.title}>
                  {t.title}
                </Heading>
                <p className={s.lede}>{t.lede(project)}</p>
              </div>
            )}
            <CharterKey text={t.key} className={s.key} />
          </header>

          <ControlSheet className={s.allowAll}>
            <SettingList>
              <SettingSwitch title={t.allowAll.title} note={t.allowAll.note(project)} checked={allowAll} onChange={onAllowAllChange} />
            </SettingList>
          </ControlSheet>

          <Charter>
            <Clause label={t.label.always} headingLevel={sub} fixed>
              {t.fixed}
            </Clause>

            <Clause label={t.label.never} headingLevel={sub} ref={clauseRef(RulePlace.Never)} below={hint(RulePlace.Never)}>
              {neverKinds.length > 0 && neverCommands.length > 0 ? (
                <>
                  {t.never.does(t.agents)}
                  {join(neverKinds, t.or)}
                  {t.never.andRuns}
                  {join(neverCommands, t.or, ending(RulePlace.Never))}
                </>
              ) : neverKinds.length > 0 ? (
                <>
                  {t.never.does(t.agents)}
                  {join(neverKinds, t.or, ending(RulePlace.Never))}
                </>
              ) : neverCommands.length > 0 ? (
                <>
                  {t.never.runs(t.agents)}
                  {join(neverCommands, t.or, ending(RulePlace.Never))}
                </>
              ) : (
                <>
                  {t.never.none}
                  {adding(RulePlace.Never)}
                </>
              )}
            </Clause>

            <Clause
              label={t.label.ask}
              headingLevel={sub}
              ref={clauseRef(RulePlace.Ask)}
              below={hint(RulePlace.Ask)}
              {...(allowAll ? { off: t.off } : {})}
            >
              {askKinds.length > 0 && askCommands.length > 0 ? (
                <>
                  {t.ask.before(neverNames ? t.they : t.agents)}
                  {join(askKinds, t.or)}
                  {t.ask.andRunning}
                  {join(askCommands, t.or, ending(RulePlace.Ask))}
                </>
              ) : askKinds.length > 0 ? (
                <>
                  {t.ask.before(neverNames ? t.they : t.agents)}
                  {join(askKinds, t.or, ending(RulePlace.Ask))}
                </>
              ) : askCommands.length > 0 ? (
                <>
                  {t.ask.running(neverNames ? t.they : t.agents)}
                  {join(askCommands, t.or, ending(RulePlace.Ask))}
                </>
              ) : (
                <>
                  {t.ask.none}
                  {adding(RulePlace.Ask)}
                </>
              )}
            </Clause>

            <Clause
              label={t.label.allow}
              headingLevel={sub}
              ref={clauseRef(RulePlace.Allow)}
              below={hint(RulePlace.Allow)}
              {...(allowAll ? { off: t.off } : {})}
            >
              {goAhead.length > 0 ? (
                <>
                  {t.allow.with(neverNames || askNames ? t.they : t.agents)}
                  {join(goAhead, t.and, ending(RulePlace.Allow))}
                </>
              ) : (
                <>
                  {t.allow.none}
                  {adding(RulePlace.Allow)}
                </>
              )}
            </Clause>

            <Clause label={t.label.rest} headingLevel={sub} {...(allowAll ? { off: t.off } : {})}>
              {restKinds.length > 0 ? (
                <>
                  {t.rest.like}
                  {join(restKinds, t.and)}
                </>
              ) : (
                t.rest.alone
              )}
              {t.rest.colon}
              <ChoiceWord
                word={modeWords.word}
                label={t.rest.label}
                value={mode}
                onChange={onModeChange}
                options={MODES.map((value) => ({ value, title: t.rest.mode[value].title, note: t.rest.mode[value].note }))}
              />
              . {modeWords.after}
            </Clause>
          </Charter>
        </>
      )}

      <Charter>
        {sandbox !== undefined && (
          <Clause
            label={t.label.sandbox}
            headingLevel={sub}
            below={
              <>
                {hint('commands')}
                {hint('hosts')}
              </>
            }
          >
            <span ref={clauseRef('commands')}>
              {outsideCommands.length > 0 ? (
                <>
                  {t.sandbox.runs}
                  {join(
                    outsideCommands,
                    t.and,
                    <>
                      {t.sandbox.outside}
                      {sandboxGroups(sandbox.commands).some((group) => group.members.length > 1) ? t.sandbox.anyWay : ''}.
                      {adding('commands')}
                    </>,
                  )}
                </>
              ) : (
                <>
                  {t.sandbox.noCommands}
                  {adding('commands')}
                </>
              )}
            </span>
            <span ref={clauseRef('hosts')}>
              {reachedHosts.length > 0 ? (
                <>
                  {t.sandbox.reach}
                  {join(
                    reachedHosts,
                    t.and,
                    <>
                      {t.sandbox.withoutAsking}
                      {hostsHeld ? t.sandbox.once : ''}.{adding('hosts')}
                    </>,
                  )}
                </>
              ) : (
                <>
                  {t.sandbox.noHosts}
                  {adding('hosts')}
                </>
              )}
            </span>
            {t.sandbox.holds}
          </Clause>
        )}

        {tally !== undefined && (
          <Clause label={t.label.tally} headingLevel={sub}>
            {tally.length === 0
              ? t.tally.none
              : tally.map((each) => (
                  <span key={each.kind} className={s.tallyLine}>
                    {`${isRuleKind(each.kind) ? t.kinds[each.kind].name : t.tally.names[each.kind]}: ${[
                      ...(each.asked > 0 ? [t.tally.asked(each.asked, each.allowed)] : []),
                      ...(each.refused > 0 ? [t.tally.refused(each.refused, each.workedAround)] : []),
                    ].join('; ')}.`}
                  </span>
                ))}
          </Clause>
        )}
      </Charter>
    </div>
  )
}

export type ProjectTaskRulesProps = RootProps<
  'div',
  {
    /** The heading rank of each sentence's label, under the section's own title. */
    headingLevel?: HeadingLevel
    /** Which sentences: both, or one of them where the page puts them apart (Finished under the pull request, Limits under how tasks go). */
    show?: 'both' | 'finished' | 'limits'
    /** How a task ends: a draft or ready pull request, or its branch alone. */
    end: TaskEnd
    onEndChange: (end: TaskEnd) => void
    /** How branches are named: the person's pattern over each repository's. */
    branches: Omit<NamingRuleProps, 'text'>
    /** How pull requests are titled, the same way. */
    titles: Omit<NamingRuleProps, 'text'>
    /** Each repository's pull request template. */
    templates: readonly RepositoryTemplate[]
    limit: LimitPolicy
    onLimitChange: (limit: LimitPolicy) => void
    /** The agents with more than one account. Without any, the accounts aren't said. */
    agentAccounts?: readonly AgentAccounts[]
    /** Whether work goes on with an agent's next account when one runs out. */
    rotate: boolean
    onRotateChange: (rotate: boolean) => void
    accountStrategy?: AccountStrategy
    onAccountStrategyChange?: (strategy: AccountStrategy) => void
    /** The accounts the project may use, by agent; an agent not named may use every one. */
    allowed: Readonly<Record<string, readonly string[]>>
    onAllowedChange: (agentId: string, accountIds: readonly string[]) => void
    text?: Partial<ProjectRulesText>
  }
>

/**
 * What a project's task does when it is finished and when an agent's usage runs out: the Finished and Limits sentences
 * of its rules, which sit in its Tasks (docs/plans, direction A), said as the rules say them and changed in place.
 */
export function ProjectTaskRules({
  headingLevel = 2,
  show = 'both',
  end,
  onEndChange,
  branches,
  titles,
  templates,
  limit,
  onLimitChange,
  agentAccounts = [],
  rotate,
  onRotateChange,
  accountStrategy,
  onAccountStrategyChange,
  allowed,
  onAllowedChange,
  text,
  className,
  ...rest
}: ProjectTaskRulesProps) {
  const t = { ...projectRulesText, ...text }
  const sub: HeadingLevel = headingLevel
  const branchName = nameShown(branches)
  const titleName = nameShown(titles)
  const withTemplate = templates.filter((repository) => repository.path !== null).length
  const templateWord = withTemplate === 0 ? t.templates.none : withTemplate === templates.length ? t.templates.every : t.templates.some
  const endWords = t.finished.end[end]
  // Its branch, pushed or kept here: no pull request opens by itself.
  const pushOnly = end === TaskEnd.PushOnly || end === TaskEnd.KeepHere
  const rotating = rotate && agentAccounts.length > 0
  return (
    <div className={cx(s.rules, className)} {...rest}>
      <Charter>
        {show !== 'limits' && (
          <Clause label={t.label.finished} headingLevel={sub} apart>
            {end === TaskEnd.KeepHere ? t.finished.keeps : pushOnly ? t.finished.pushes : t.finished.opens}
            <ChoiceWord
              word={endWords.word}
              label={t.finished.label}
              value={end}
              onChange={onEndChange}
              note={t.finished.note}
              options={ENDS.map((value) => ({ value, title: t.finished.end[value].title, note: t.finished.end[value].note }))}
            />
            {end === TaskEnd.PushOnly ? t.finished.named : t.finished.onBranch}
            <NameWord rule={branches} shown={branchName} each={t.branches.each} label={t.branches.label} note={t.branches.note} />
            {pushOnly ? t.finished.prTitled : t.finished.titled}
            <NameWord rule={titles} shown={titleName} each={t.titles.each} label={t.titles.label} note={t.titles.note} />
            {t.finished.described}
            <Popover label={t.templates.label} width={380} trigger={<RuleWord>{templateWord}</RuleWord>}>
              <span className={s.popLabel}>{t.templates.label}</span>
              <span className={s.popNote}>{t.templates.note}</span>
              <TemplateSources repositories={templates} />
            </Popover>
            .
          </Clause>
        )}

        {show !== 'finished' && (
          <Clause label={t.label.limits} headingLevel={sub}>
            {rotating ? t.limits.rotating : t.limits.when}
            <ChoiceWord
              word={t.limits.limit[limit].word}
              label={t.limits.label}
              value={limit}
              onChange={onLimitChange}
              options={LIMITS.map((value) => ({ value, title: t.limits.limit[value].title, note: t.limits.limit[value].note }))}
            />
            {t.limits.limit[limit].after}.
            {agentAccounts.map((agent) => {
              const every = agent.accounts.map((account) => account.id)
              // Those named that are still there; with none, as when the one named was removed, every one, as work runs.
              const named = (allowed[agent.id] ?? every).filter((id) => every.includes(id))
              const on = named.length === 0 ? every : named
              const used = agent.accounts.filter((account) => on.includes(account.id))
              const shown = rotate ? used : used.slice(0, 1)
              return (
                <Fragment key={agent.id}>
                  {t.accounts.works(agent.name)}
                  <Menu
                    label={t.accounts.label(agent.name)}
                    width={300}
                    note={t.accounts.note}
                    trigger={<RuleWord>{shown.map((account) => account.label).join(t.accounts.andThen)}</RuleWord>}
                  >
                    <MenuGroup label={t.accounts.uses}>
                      {agent.accounts.map((account) => {
                        const checked = on.includes(account.id)
                        return (
                          <MenuCheckboxItem
                            key={account.id}
                            checked={checked}
                            // The last one on stays on: work has to run on something.
                            disabled={checked && on.length === 1}
                            keepOpen
                            onCheckedChange={(now) =>
                              onAllowedChange(
                                agent.id,
                                every.filter((id) => (id === account.id ? now : on.includes(id))),
                              )
                            }
                          >
                            {account.label}
                          </MenuCheckboxItem>
                        )
                      })}
                    </MenuGroup>
                    <MenuSeparator />
                    <MenuRadioGroup
                      label={t.accounts.rotation}
                      value={accountStrategy ?? (rotate ? 'most_room' : 'first')}
                      onChange={(value) => {
                        const strategy = value as AccountStrategy
                        if (onAccountStrategyChange) onAccountStrategyChange(strategy)
                        else onRotateChange(strategy !== 'first')
                      }}
                    >
                      {Object.entries(accountStrategies).map(([value, words]) => (
                        <MenuRadioItem key={value} value={value} description={words.note}>
                          {words.label}
                        </MenuRadioItem>
                      ))}
                    </MenuRadioGroup>
                  </Menu>
                  .
                </Fragment>
              )
            })}
          </Clause>
        )}
      </Charter>
    </div>
  )
}

/**
 * A name as the sentence has it: what the pattern makes for an example
 * task, in the code's type; or, where the repositories each say their own,
 * that. It opens the pattern, with where each repository's comes from.
 */
function NameWord({
  rule,
  shown,
  each,
  label,
  note,
}: {
  rule: Omit<NamingRuleProps, 'text'>
  shown: string | null
  each: string
  label: string
  note: string
}) {
  return (
    <Popover
      label={label}
      width={400}
      trigger={<RuleWord mono={shown !== null}>{shown === null ? each : rule.exampleOf(shown)}</RuleWord>}
      // A pattern typed and not yet given goes in as the popover closes on a click outside, as leaving the field does.
      onInteractOutside={() => blurInside()}
    >
      <span className={s.popLabel}>{label}</span>
      <span className={s.popNote}>{note}</span>
      <NamingRule {...rule} text={{ field: label }} />
    </Popover>
  )
}

/** Leaves the field that has focus, so what it holds is given. */
const blurInside = () => {
  const active = document.activeElement
  if (active instanceof HTMLInputElement) active.blur()
}
