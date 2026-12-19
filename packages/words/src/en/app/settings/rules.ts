/* A project's rules (features/rules). */

import { formats } from '../../../formats'

const { list, number, plural } = formats('en-GB')

export const rules = {
  /** The rules section of a project's settings. */
  rules: {
    mayTitle: 'Agents may',
    reachWeb: {
      title: 'Reach the web',
      /** The trade-off stays in sight. */
      line: 'Pages could steer a lead into sending private code in a URL.',
      more: 'Search and read websites without asking. Outside pull request reviews stay offline. From new sessions on.',
    },
    allowAll: {
      title: 'Do anything without asking',
      /** `note` is what allowing everything does in this project. */
      more: (note: string) => `${note} Your commands’ own rules hold too.`,
      line: 'Only what can’t be undone asks',
    },
    /** The project, where its name isn't read yet. */
    thisProject: 'this project',
    wantsTitle: 'An agent wants to',
    asksTitle: 'What still asks',
    /** `fixed` is what is always so, whatever the rules say. */
    checked: (fixed: string) => `Each is checked as an agent asks, in every task of this project, from its next request on. ${fixed}`,
    /** What an agent may want to do, named as a person would. */
    kinds: {
      'default-branch': 'Push to the default branch',
      'force-push': 'Force push',
      'many-branches': 'Push every branch, tags, or a pattern',
      'delete-branch': 'Delete other branches',
      deploy: 'Deploy or publish',
      outside: 'Write outside the task’s folder',
      speak: 'Post for you',
    },
    /** Under a kind's ⓘ: what it catches, after `lead` (Catches), and what it leaves. */
    catches: (lead: string, catches: ReadonlyArray<string>, except: string | undefined) =>
      except === undefined ? `${lead} ${list(catches, 'unit')}.` : `${lead} ${list(catches, 'unit')}; ${except}.`,
    /** While everything is allowed, what still asks: what can't be undone, in three kinds. */
    asks: {
      history: {
        name: 'Rewrite or remove git history',
        more: 'Pushing to the default branch, force pushes, pushing many branches or tags, and deleting other branches.',
      },
      publish: { name: 'Deploy or publish', more: (catches: ReadonlyArray<string>) => `Catches ${list(catches, 'unit')}.` },
      speak: { name: 'Post for you', more: (catches: ReadonlyArray<string>) => `Catches ${list(catches, 'unit')}.` },
    },
    place: { ask: 'Ask me', allow: 'Go ahead', never: 'Never', rest: 'As anything else' },
    rest: {
      name: 'Anything else',
      mode: { rules: 'Go ahead', coordinator: 'Coordinator decides', ask: 'Ask me' },
    },
    commands: {
      title: 'Commands',
      more: 'A command with a rule of its own, matched by how it starts (or the whole line, where it says so). Never and Ask me come before Go ahead.',
      add: 'Add a command',
      none: 'No command has a rule of its own.',
      exact: 'The whole line',
      remove: (pattern: string) => `Take out ${pattern}`,
      composer: 'New command',
    },
    sandbox: {
      title: 'Outside the sandbox',
      more: 'Agents work in a sandbox: it keeps them to the task’s folder, and asks before anything leaves it. What’s here goes past it from the start, without asking; everything else meets the rules above.',
      commands: {
        name: 'Full access',
        more: 'These commands run outside the sandbox, as if you ran them: with all of this Mac and the network. However they’re started, npx vite as vite.',
      },
      hosts: { name: 'Sites without asking', more: 'Agents reach these from the sandbox without asking. Any other site asks first.' },
      /** While anything else asks, the sites ask too: they go in only while the rules let the rest through. */
      held: (count: string) => `${count}, asking while anything else does`,
      show: 'Show',
      /** The button that opens a list, as a screen reader names it: the list's name. */
      showNamed: (name: string) => `Show ${name.toLowerCase()}`,
    },
    tally: {
      title: 'Last 14 days',
      asked: (allowed: number) => `asked you, ${number(allowed)} allowed`,
      refused: (around: number) => `refused, ${number(around)} done another way`,
      most: (kind: string, times: number) =>
        plural(times, {
          one: `Most refused: ${kind.toLowerCase()}, 1 time.`,
          other: `Most refused: ${kind.toLowerCase()}, ${number(times)} times.`,
        }),
      /** A kind's line: its name, then what was asked and refused of it. */
      line: (kind: string, said: ReadonlyArray<string>) => `${kind}: ${said.join('; ')}.`,
    },
    back: 'Rules',
    /** The title of the task names are shown for. */
    exampleTitle: 'Fix login',
  },
  /** Why a command can't go on a list. */
  ruleLists: {
    /** Why a command can't go ahead: a rule that comes first has it. */
    onOtherList: (pattern: string, on: 'ask' | 'never') =>
      on === 'never'
        ? `“${pattern}” is already under Never. Take it out there first.`
        : `“${pattern}” is already under Ask me. Take it out there first.`,
  },
  /** Adding a command with a rule of its own. */
  commandComposer: {
    field: 'The command',
    placeholder: 'gh pr merge',
    matches: 'Matches',
    prefix: 'How it starts',
    exact: 'The whole line',
    runs: 'When an agent runs it',
    add: 'Add the command',
    cancel: 'Cancel',
    name: { ask: 'Ask me', allow: 'Go ahead', never: 'Never' },
    line: { ask: 'Yes or no, each time', allow: 'It runs without asking', never: 'Refused, every time' },
    /* What the rule will do, as it's typed, around the command: `exact` for the whole line, else how it starts. */
    doing: {
      ask: {
        exact: <T>(pattern: T) => ['Asks you before exactly ', pattern],
        prefix: <T>(pattern: T) => ['Asks you before ', pattern, ' and anything after it'],
      },
      allow: {
        exact: <T>(pattern: T) => ['Runs exactly ', pattern, ' without asking'],
        prefix: <T>(pattern: T) => ['Runs ', pattern, ' and anything after it without asking'],
      },
      never: {
        exact: <T>(pattern: T) => ['Refuses exactly ', pattern, ', every time'],
        prefix: <T>(pattern: T) => ['Refuses ', pattern, ' and anything after it, every time'],
      },
    },
    /* How it sits beside a broader rule there; `name` is that rule's choice: Ask me, Go ahead or Never. */
    losesTo: <T>(pattern: T, name: string) => [pattern, ` says ${name}, which wins: this would change nothing`],
    sameAs: <T>(pattern: T, name: string) => [pattern, ` already says ${name}: this would change nothing`],
    winsOver: <T>(pattern: T, name: string) => ['Wins over ', pattern, `, which says ${name}`],
    /** The command is there already, with the same choice. */
    already: <T>(pattern: T, name: string) => [pattern, ` already says ${name}`],
    changes: (name: string) => `Its rule now says ${name}; this changes it`,
  },
  /** A sandbox list, opened. */
  sandboxList: {
    commands: {
      add: 'Add a command, as it starts',
      count: (n: number) => plural(n, { one: '1 command', other: `${number(n)} commands` }),
    },
    hosts: {
      add: 'Add a site, such as registry.npmjs.org',
      count: (n: number) => plural(n, { one: '1 site', other: `${number(n)} sites` }),
    },
    goes: 'Goes in',
    already: 'Already in',
    remove: (value: string) => `Take out ${value}`,
    /** Why what's typed can't go in, in a line. */
    refused: {
      notASite: 'Not a site: a name such as registry.npmjs.org',
      wildSite: 'One site at a time, such as pkgs.example.com',
      bun: 'A line that starts with bun always runs in the sandbox; bunx ones can go',
      noCommand: 'How the command starts, such as vite or bunx vp test',
    },
  },
  /** The names of the groups a sandbox list is sorted into, by the name each is kept by. */
  /** A project's repositories' own agent settings, in its Rules (AgentSettingsPart). */
  agentSettings: {
    title: 'Repositories’ agent settings',
    note: 'Hooks, helpers and plugins a repository brings for its agents. A lead starts without them until you trust them as they are.',
  },
  sandboxGroups: {
    Tests: 'Tests',
    'Servers and apps': 'Servers and apps',
    'Builds and packages': 'Builds and packages',
    'Apple and Android': 'Apple and Android',
    Git: 'Git',
    'This Mac': 'This Mac',
    Other: 'Other',
  },
}
