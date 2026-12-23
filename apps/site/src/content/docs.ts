import type { IconName } from '@althar/ui/foundations'

import type { Os } from '../shared/OsMark'
import { Agent } from './agents'
import { INSTALL, LINKS } from './facts'

/*
 * What the docs say, page by page, and the contents down their side
 * (src/docs/). A page is its sections, each a run of blocks; running text
 * takes **bold** for words on screen (a settings path, Settings › Agents,
 * is set as one), [[a button]] for one to press, `code` for what's typed,
 * and [a link](https://…). Pages arrive one at a time.
 */

export type Block =
  | { p: string }
  /** A command, in a terminal, with a copy button. */
  | { terminal: string }
  /** Several lines to type or keep, as a file or a terminal shows them, with a copy button; `#` lines are comments. */
  | { code: string; file?: string }
  /** A card for each system, with what it installs from. */
  | { systems: readonly { os: Os; files: string }[] }
  /** Steps in order, numbered. */
  | { steps: readonly string[] }
  /** A note set apart: cobalt for what's worth knowing, violet where the call is the reader's. */
  | { note: string; yours?: true }
  /** A screen from the brand pack, framed as the home page frames them (src/docs/pictures/). */
  | { shot: Shot; alt: string; caption: string }
  /** A drawing of how Althar's parts fit (src/docs/Drawing.tsx). */
  | { drawing: Drawing; caption: string }
  /** A table: its head, then its rows, each cell running text. */
  | { table: { head: readonly string[]; rows: readonly (readonly string[])[] } }
  /** Words on screen, each with what it means: a board's lanes, a project's views. */
  | { terms: readonly { term: string; says: string }[] }
  /** A card for each agent Althar runs (AGENT_DOCS). */
  | { agents: true }

/** The brand pack's screens the docs show (brand/src/pages/screenshots.ts). */
export type Drawing = 'how-it-fits' | 'setups' | 'trip'

export type Shot = 'first-run' | 'project-home' | 'plan' | 'graph' | 'review'

export interface Section {
  /** Its anchor on the page: /docs#homebrew. */
  id: string
  title: string
  blocks: readonly Block[]
}

export interface DocPage {
  path:
    | '/docs'
    | '/docs/agents'
    | '/docs/projects'
    | '/docs/coordinator'
    | '/docs/asides'
    | '/docs/tasks'
    | '/docs/ship'
    | '/docs/homes'
    | '/docs/workers'
  title: string
  lede: string
  sections: readonly Section[]
}

export type DocPath = DocPage['path']

export interface DocGroup {
  name: string
  icon: IconName
  pages: readonly DocPage[]
  /** Docs that live elsewhere: the repository's own, the thesis. */
  out: readonly { name: string; href: string }[]
}

export const INSTALLING: DocPage = {
  path: '/docs',
  title: 'Install Althar',
  lede: 'Althar runs on macOS, Windows and Linux. It’s tested most on macOS and Linux.',
  sections: [
    {
      id: 'download',
      title: 'Download',
      blocks: [
        {
          p: 'Download the latest release for your system from GitHub: a `.dmg` for macOS, the installer for Windows, or an AppImage, `.deb` or `.rpm` for Linux.',
        },
        {
          systems: [
            { os: 'mac', files: '.dmg, or Homebrew' },
            { os: 'windows', files: 'The installer' },
            { os: 'linux', files: 'AppImage, .deb or .rpm' },
          ],
        },
      ],
    },
    { id: 'homebrew', title: 'On a Mac, with Homebrew', blocks: [{ terminal: INSTALL.brew }] },
    {
      id: 'first-screen',
      title: 'The first screen',
      blocks: [
        {
          p: 'The first time Althar opens, it shows in a few pages how it works, then finds the agents on your computer and signs in the ones that aren’t yet, each with its own sign-in. Then you pick the repositories your first project works in, and connect its code host and its issues.',
        },
        {
          p: 'Crash reports and usage data go to Althar’s team, never with your code or any name. Turn crash reports off on the first screen, or either in **Settings › About Althar**, under **Help improve Althar**.',
        },
      ],
    },
    {
      id: 'source',
      title: 'Building from source',
      blocks: [{ p: `To build Althar yourself, follow [DEVELOPMENT.md](${LINKS.repo}/blob/main/DEVELOPMENT.md) in the repository.` }],
    },
  ],
}

/** How each agent Althar runs is paid for, got and signed in, as its entry in the agents' registry has it (packages/provider-adapters/src/registry/registry.ts). */
export interface AgentDoc {
  agent: Agent
  /** Its name, where it isn't the site's own for its mark (src/content/agents.ts): Copilot CLI shares Copilot's. */
  name?: string
  /** What pays for it, as the README says: a plan, a key, or either. */
  plan: string
  /** Where its program comes from: a download Althar makes, inside Althar itself, or the person's own install. */
  install: { kind: 'download'; from?: string } | { kind: 'inside' } | { kind: 'yours'; guide: string }
  /** Its sign-in: one Althar runs, by the ways it offers, or the agent's own command, in Terminal. */
  signIn: { kind: 'althar'; ways: string } | { kind: 'terminal'; line: string }
}

export const AGENT_DOCS: readonly AgentDoc[] = [
  {
    agent: Agent.Claude,
    plan: 'Claude Pro, Max, Team or Enterprise, or an API key',
    install: { kind: 'download' },
    signIn: { kind: 'althar', ways: 'In your browser' },
  },
  {
    agent: Agent.Codex,
    plan: 'ChatGPT Plus, Pro, Business or Enterprise, or an API key',
    install: { kind: 'download' },
    signIn: { kind: 'althar', ways: 'In your browser, or with a one-time code' },
  },
  {
    agent: Agent.Copilot,
    plan: 'Copilot Pro, Pro+, Business or Enterprise',
    install: { kind: 'inside' },
    signIn: { kind: 'althar', ways: 'With GitHub, in your browser' },
  },
  {
    agent: Agent.Copilot,
    name: 'GitHub Copilot CLI',
    plan: 'Copilot Pro, Pro+, Business or Enterprise',
    install: { kind: 'download', from: 'GitHub' },
    signIn: { kind: 'terminal', line: 'copilot login' },
  },
  {
    agent: Agent.OpenCode,
    plan: 'Any API key, or a local model',
    install: { kind: 'download' },
    signIn: { kind: 'terminal', line: 'opencode auth login --standalone' },
  },
  {
    agent: Agent.Antigravity,
    plan: 'A Google account',
    install: { kind: 'download', from: 'Google' },
    signIn: { kind: 'althar', ways: 'With Google, in your browser' },
  },
  {
    agent: Agent.Junie,
    plan: 'JetBrains AI Pro or Ultimate, or a Junie key',
    install: { kind: 'yours', guide: 'https://junie.jetbrains.com/' },
    signIn: { kind: 'terminal', line: 'junie' },
  },
  {
    agent: Agent.Grok,
    plan: 'SuperGrok or X Premium+, or an xAI key',
    install: { kind: 'yours', guide: 'https://www.npmjs.com/package/@xai-official/grok' },
    signIn: { kind: 'terminal', line: 'grok login' },
  },
  {
    agent: Agent.Kimi,
    plan: 'A Kimi Code membership',
    install: { kind: 'yours', guide: 'https://www.kimi.com/code/docs/en/' },
    signIn: { kind: 'terminal', line: 'kimi login' },
  },
  {
    agent: Agent.Mistral,
    plan: 'Le Chat Pro or Team, or a Mistral key',
    install: { kind: 'yours', guide: 'https://github.com/mistralai/mistral-vibe' },
    signIn: { kind: 'terminal', line: 'vibe --setup' },
  },
  {
    agent: Agent.Qwen,
    plan: 'Alibaba Cloud Coding Plan, or any API key',
    install: { kind: 'yours', guide: 'https://github.com/QwenLM/qwen-code' },
    signIn: { kind: 'terminal', line: 'qwen' },
  },
]

export const AGENTS_PAGE: DocPage = {
  path: '/docs/agents',
  title: 'Agents',
  lede: 'Althar runs the coding agents you already pay for, each under your own sign-in: your Claude plan, your ChatGPT plan, your keys. No new account, no new bill, and nothing of ours between you and the model.',
  sections: [
    {
      id: 'agents',
      title: 'The agents Althar runs',
      blocks: [
        {
          p: 'These eleven are built in. Althar downloads some of their programs the first time they’re used; the rest are yours to install, and where you have your own install of any of them, Althar uses yours. GitHub Copilot runs inside Althar, with nothing to install; GitHub Copilot CLI is GitHub’s own program, for those who have it.',
        },
        { agents: true },
      ],
    },
    {
      id: 'signing-in',
      title: 'Signing in',
      blocks: [
        { p: 'Althar finds the agents on your computer. One signed in is enough to start.' },
        {
          steps: [
            'On the first screen, or in **Settings › Agents**, find the agent.',
            'Press [[Sign in]]. Where Althar runs the agent’s sign-in, it opens in your browser, or gives you a one-time code to type on another device. For the others, Terminal opens with the agent’s own command.',
            'Back in Althar, the agent says **Signed in**, with its account, whether it’s on a plan or paid per use, and its version.',
          ],
        },
        {
          shot: 'first-run',
          alt: 'Althar’s first screen, Your agents: Claude Code, Codex, GitHub Copilot and OpenCode signed in, each on its own plan, and Kimi Code and Junie not on this computer yet',
          caption: 'The first screen: four agents signed in, each on its own plan, and two not on this computer yet.',
        },
        {
          note: 'Each agent keeps its own sign-in, and Althar never holds it. GitHub Copilot is the one exception: it runs inside Althar, so Althar keeps its sign-in, encrypted, and deletes it when you remove the account.',
        },
      ],
    },
    {
      id: 'accounts',
      title: 'More than one account',
      blocks: [
        {
          p: 'An agent can have more than one account, each a sign-in kept in a folder of its own. Its usual sign-in is its first. Press [[Add an account]] in **Settings › Agents**, and name each one: it shows after the agent’s name, as in **Codex (work)**. Copilot CLI, Junie and Mistral Vibe keep one account each.',
        },
        {
          p: 'Order the accounts there, since work starts at the top, and sign one out or remove it. **Account strategy**, among a new project’s defaults, says which account a new conversation takes: **Least depleted first** unless you choose another.',
        },
        {
          p: 'To stop using an agent without signing it out, turn off **Use** and its name. No work goes to it: its models leave every picker, and its steps go to the next agent with room.',
        },
      ],
    },
    {
      id: 'out-of-usage',
      title: 'When an account runs out',
      blocks: [
        {
          p: '**Out of usage** means an account has used its allowance until it resets. The work goes on with the agent’s next account first, where it has one. After that, the project’s **When an account runs out**, in its **Settings › Tasks**, decides:',
        },
        {
          terms: [
            {
              term: 'Move to the strongest model with usage left',
              says: 'The default. On any of your plans; with none left, it waits for the reset.',
            },
            { term: 'Wait for the reset', says: 'It runs again at the reset.' },
            { term: 'Ask me', says: 'It waits for you to move it to a model with usage left, or to wait for the reset.' },
          ],
        },
        {
          p: 'A task that moves to another account or model carries on in the same thread and on the same branch. A project can also keep an agent to some of its accounts.',
        },
      ],
    },
    {
      id: 'more',
      title: 'More agents',
      blocks: [
        {
          p: `Other agents that speak the [Agent Client Protocol](${LINKS.acp}), such as Cursor, Gemini CLI or Goose, join from **Settings › Agents**, under **More agents**: [[Browse agents]] lists the ACP registry’s, and [[Add command]] takes a command of your own. Sign in with the agent’s own tools first, then press [[Check compatibility]]: it sends a few short prompts on the agent’s account, to check it asks before it acts, and says **Available for work** once it passes. [Which, and why](${LINKS.repo}/blob/main/docs/decisions/agents.md#which-agents-join).`,
        },
      ],
    },
  ],
}

export const PROJECTS: DocPage = {
  path: '/docs/projects',
  title: 'Projects',
  lede: 'A project is a body of work with its own rules, notes and history: the repositories its tasks change, a coordinator that plans the work, and a board of every task in it.',
  sections: [
    {
      id: 'how-it-fits',
      title: 'How it fits together',
      blocks: [
        {
          p: 'A project holds its repositories, its rules and its notes. You tell its coordinator what you want; the coordinator plans tasks and hands each to a lead, an agent that does the work on a branch of its own while a model from another maker reviews it. What needs you comes back to you, under **Needs you**.',
        },
        {
          drawing: 'how-it-fits',
          caption:
            'You, a project’s coordinator, and the tasks it hands out, each to a lead: one being implemented, one in review, one ready for you to accept.',
        },
        {
          p: 'The [coordinator](/docs/coordinator), [asides](/docs/asides), [tasks and their lead](/docs/tasks) and [Ship](/docs/ship) have pages of their own. This one is about the project around them.',
        },
      ],
    },
    {
      id: 'making',
      title: 'Making a project',
      blocks: [
        {
          p: 'Press [[+]] at the end of the tabs, or **New project** on Home (⌘N, or Ctrl+N on Windows and Linux). A folder dropped on Home starts one with that folder in it. The project opens in a tab of its own.',
        },
        {
          steps: [
            'Name it. Its colour is picked for you, the first one no other project has. You can change either later.',
            'Say where its code comes from: **Clone** a repository from GitHub, GitLab or Bitbucket, choose **A folder** on your computer, or **Start empty** with a new repository.',
            'If its repository has nowhere to push yet, say **Where its code lives**: a new repository on your code host, private unless you say otherwise, or only on your computer.',
            'Under **Issues**, connect a tracker, such as Linear or Jira, or your code host’s own issues, or choose **None for now**.',
            'Press [[Create]], which says the project’s name. Althar says beside it what it does first: clone the repository, start git in the folder, or put it on your code host.',
          ],
        },
        { note: 'Nothing is made until you press Create. Press Escape or close the tab, and nothing is.' },
      ],
    },
    {
      id: 'reading',
      title: 'What Althar reads first',
      blocks: [
        { p: 'Before it makes anything, Althar reads each folder you give it, and reading changes nothing. It says what it found:' },
        {
          terms: [
            {
              term: 'The code host',
              says: 'Where the code is hosted, and who you’re connected as. Until the host is connected, tasks push their branch; connected, they open pull requests.',
            },
            { term: 'Git', says: 'Whether the folder has git yet. An empty folder gets git on `main`, with a first commit.' },
            {
              term: 'Other projects',
              says: 'Whether another project works in it too. Each project’s tasks then work in worktrees of their own.',
            },
            { term: 'Already under way', says: 'What other tools left in the folder. Nothing there changes.' },
          ],
        },
        {
          p: 'It also lists the repositories on your computer named like the project, to add with a press. A folder that’s already a project opens that project instead.',
        },
      ],
    },
    {
      id: 'repositories',
      title: 'Repositories',
      blocks: [
        {
          p: 'A project’s repositories are in its **Settings › Code and issues**. Add one with [[Add a folder]] or [[Clone]], or drop a folder there. Each change is kept at once.',
        },
        {
          p: 'Each repository has a page of its own, with where it is on your computer and **Work toward**: the branch new tasks in it start from and open their pull requests into.',
        },
        {
          p: 'To take one out, press **Leave** and its name **out of the project**, at the foot of its page. New tasks can’t change it; tasks already using it keep it, and nothing in its folder changes. A project keeps at least one.',
        },
        {
          p: 'For a fork, **Pull requests open on** says where tasks open theirs: on your fork, until you say otherwise, or on the repository it forks, from your fork’s branches or its own. Althar never rewrites your remotes.',
        },
      ],
    },
    {
      id: 'views',
      title: 'A project’s views',
      blocks: [
        { p: 'A project’s header has four views, in this order:' },
        {
          terms: [
            {
              term: 'Tasks',
              says: 'The coordinator’s conversation and the board of every task, side by side or either alone. Pick in its **⋯** menu, under **Layout**, or press `c` or `b`.',
            },
            { term: 'Artifacts', says: 'What the project’s agents made to keep that isn’t in a repository: pages, documents, pictures.' },
            { term: 'Automations', says: 'Work that starts itself, on a schedule, while Althar is open.' },
            { term: 'Settings', says: 'What the project decides, below.' },
          ],
        },
        {
          shot: 'project-home',
          alt: 'Meridian’s Tasks view: the coordinator’s conversation on the left, with a plan to fix the VAT rate on EU invoice PDFs starting in 23 seconds, and the board on the right, with two tasks up next, three running and one question that needs you',
          caption: 'A project’s Tasks view: the coordinator’s conversation beside the board.',
        },
        {
          p: 'Each project you keep open has a tab at the top of the window, after Home’s, with a violet dot while something in it waits on you. Drag tabs to order them. ⌘1 goes to Home, ⌘2 to ⌘8 to your projects in order, and ⌘9 to the last tab; on Windows and Linux, Ctrl. Tabs are kept between launches, each going back to where you were.',
        },
      ],
    },
    {
      id: 'settings',
      title: 'Its settings',
      blocks: [
        { p: 'A project’s **Settings** has seven sections:' },
        {
          terms: [
            { term: 'General', says: 'Its name and colour, and where it lives: the computer it’s kept on, and its tasks’ folders.' },
            { term: 'Code and issues', says: 'Its repositories and trackers, and where artifacts saved to a repository go.' },
            {
              term: 'Tasks',
              says: 'Where new tasks start, in a worktree of their own or in your own checkout, and the branch they work toward. What happens when an account runs out. How branches and pull requests are named, and what a task does when it’s done.',
            },
            { term: 'Rules', says: 'What agents may do without asking you.' },
            {
              term: 'Running',
              says: 'What the project runs, from **Run** in its header; the setup that runs in each new task’s folder before its lead starts, and the teardown as its folder goes; and where its tasks’ work goes.',
            },
            {
              term: 'Instructions',
              says: 'Your own instructions for this project’s coordinator and leads, on top of those for every project, in Althar’s own **Settings › Instructions**. A change reaches each from its next turn.',
            },
            { term: 'Notes', says: 'What the coordinator keeps of what you decided.' },
          ],
        },
      ],
    },
    {
      id: 'rules',
      title: 'What agents may do',
      blocks: [
        {
          p: 'In a project’s **Settings › Rules**, under **Agents may**, a project starts with **Do anything without asking** on: only what can’t be undone asks. **What still asks** lists three kinds of request, **Rewrite or remove git history**, **Deploy or publish** and **Post for you**, and each can be set to **Ask me** or **Never**.',
        },
        {
          p: 'For more say, turn **Do anything without asking** off. Then each thing **An agent wants to** do is a row, from **Push to the default branch** and **Force push** to **Write outside the task’s folder**, set to **Ask me**, **Go ahead**, **Never** or **As anything else**. **Anything else** is **Go ahead**, **Ask me**, or **Coordinator decides**, which hands you what it can’t decide.',
        },
        {
          p: 'Below them: **Commands** with a rule of their own, matched by how they start; **Outside the sandbox**, the commands that run with **Full access** and the **Sites without asking**; **Reach the web**; and what was asked and refused in the **Last 14 days**.',
        },
        {
          note: 'Never holds whatever else is allowed: what it names is refused without asking anyone. And no agent, in any project, reads your credentials or keys, or reaches the code host except through Althar.',
        },
      ],
    },
    {
      id: 'when-done',
      title: 'When a task is done',
      blocks: [
        { p: 'In **Settings › Tasks**, **When a task is done** says how a finished change ends:' },
        {
          terms: [
            { term: 'Open a draft pull request', says: 'The default. You mark it ready for review when you’ve looked.' },
            { term: 'Open a pull request for review', says: 'Ready for review as soon as its last step passes.' },
            { term: 'Push the branch only', says: 'The branch goes to your code host, with no pull request.' },
            {
              term: 'Keep it on this Mac',
              says: 'Or this PC, or this computer, as Althar names the one it’s on. Nothing is pushed: the work stays committed on its branch until you [ship](/docs/ship) it.',
            },
          ],
        },
        {
          p: 'Without a connected code host, a task leaves its work on its branch. Each plan the coordinator proposes can change the ending for that task alone.',
        },
      ],
    },
    {
      id: 'notes',
      title: 'Notes',
      blocks: [
        {
          p: 'When you decide something with the coordinator that the code doesn’t show, it keeps a note of it, a sentence long, and every session of the coordinator starts with its notes. They’re in **Settings › Notes**, each marked as kept by the coordinator or by you. Reword one, or remove it once it no longer holds. A project keeps up to 40.',
        },
      ],
    },
    {
      id: 'removing',
      title: 'Removing a project',
      blocks: [
        {
          p: '**Remove from Althar…** is at the foot of a project’s settings, and in its menu on Home. Its tasks under way stop, and its conversation and tasks go. Its folders, worktrees and branches stay. Add its folder again and the project comes back as you left it: its conversation, its tasks with their worktrees, and its settings.',
        },
        {
          p: 'Finished tasks’ folders go by themselves, as **Remove finished tasks’ folders** says in **Settings › Work on this computer** (this Mac, or this PC): **Smart**, the default, removes each as its task finishes, unless something still needs it, and a wait of a day, a week or a month gives way sooner when space runs low. A folder with work not committed or never pushed, something running in it, opened today or that git can’t read is held back until you remove it yourself. A removed project’s worktrees stay until you delete them.',
        },
      ],
    },
  ],
}

export const COORDINATOR: DocPage = {
  path: '/docs/coordinator',
  title: 'The coordinator',
  lede: 'Each project has a coordinator: an agent you tell what you want, as you would a project manager. It knows the project, splits the work into tasks, picks an agent to lead each, and starts them unless you change or hold the plan. It writes no code itself.',
  sections: [
    {
      id: 'talking',
      title: 'Talking to it',
      blocks: [
        {
          p: 'The coordinator is in a project’s **Tasks** view, in the conversation beside the board: write to it where it says **Tell the coordinator something**. With the conversation hidden, its box stays under the board. It answers questions itself, and for a quick question on the side that leaves this conversation as it was, open an [aside](/docs/asides). A change, or anything to try out, becomes a task.',
        },
        { p: 'It’s always on, though tasks don’t all come from it: a lead can start tasks too, and so can an automation.' },
      ],
    },
    {
      id: 'agent',
      title: 'Its agent and model',
      blocks: [
        {
          p: 'The coordinator is an agent session like any other, on an agent you’ve signed in and on your own plan. Pick its agent and model in the picker under its box, named **Coordinator**, or type `/model`. Another agent takes over the whole conversation when you next send.',
        },
        {
          p: 'Until you pick, it uses the agent its conversation used last, or else the one you used last anywhere. If that agent isn’t signed in, it says so and uses another.',
        },
      ],
    },
    {
      id: 'knows',
      title: 'What it knows',
      blocks: [
        { p: 'Each session of the coordinator starts with the project:' },
        {
          terms: [
            {
              term: 'Code',
              says: 'A copy of each repository of its own, at the branch new tasks work toward, fetched as each of its turns ends and again after any merge or push Althar sees.',
            },
            {
              term: 'Instructions',
              says: 'Each repository’s `AGENTS.md` and `CLAUDE.md`, and your own, for every project and for this one, from **Settings › Instructions**.',
            },
            { term: 'Rules and notes', says: 'What the project’s rules say, and what you decided with it before.' },
            {
              term: 'Tasks',
              says: 'Every open task, with what waits on you and its lead’s last report, and the ten finished last. It can read any earlier task, its conversation and its diff.',
            },
          ],
        },
        { p: 'Each turn, it also hears what happened since you last spoke: plans held or started, checks passed, pull requests merged.' },
      ],
    },
    {
      id: 'plans',
      title: 'From a request to a plan',
      blocks: [
        { p: 'Ask for a change and the coordinator drafts a task, then proposes its plan as a card in the conversation:' },
        {
          terms: [
            { term: 'Implement', says: 'The lead: the agent and model that does the work and owns the task, and how hard it thinks.' },
            {
              term: 'Review',
              says: 'A model from another maker checks the lead’s work, Claude’s by GPT or GPT’s by Claude. Something trivial may go without.',
            },
            { term: 'When the work is done', says: 'How it ends: a draft pull request, unless the project’s rules say otherwise.' },
            {
              term: 'Works in',
              says: 'A **Worktree** of its own, beside other tasks, or **Local**, your own checkout, one task at a time. With a worker added, **Runs on** says which computer.',
            },
            { term: 'Works toward', says: 'The branch it starts from and opens its pull request into, for this task only.' },
          ],
        },
        {
          p: 'Over its title, the card names the kind of plan it started from, **Change**, **Small change**, **Prototype**, **Chat** or **Review a PR**, or one of your own; press it, under **Start from**, to start from another. A **Prototype** has no review, and ends on its branch.',
        },
        {
          shot: 'plan',
          alt: 'A request to fix the wrong VAT rate on EU invoice PDFs, the coordinator’s answer in one line, and its plan: Implement with Opus 5 on high effort as the lead, Review with Codex, then open a draft pull request. About 25 minutes and about $1 on your subscriptions, starting in 29 seconds, with Hold and Start now.',
          caption: 'A plan, about to start on its own unless you change it or hold it.',
        },
      ],
    },
    {
      id: 'before-it-starts',
      title: 'Before a plan starts',
      blocks: [
        {
          p: 'A plan starts on its own when its countdown ends, **Starts in 25s** by default; a **Small change** starts at once, with no countdown. Until then:',
        },
        {
          terms: [
            {
              term: 'Change it',
              says: 'Each row is a menu: another agent or model, how hard it thinks, no review (**Skip the review**), another ending. Or tell the coordinator.',
            },
            { term: 'Hold', says: 'Stops the countdown. The plan waits, **Held**, until you press [[Start]].' },
            { term: 'Start now', says: 'Starts it at once.' },
          ],
        },
        {
          p: 'Choose how long plans wait in **Settings › Tasks**, under **Start a plan after**: **Right away**, **10 seconds**, **25 seconds** or **1 minute**. Althar keeps the countdown, not the window, so a plan starts with the window closed. One that came due while Althar wasn’t running waits for you, held.',
        },
        {
          p: 'A plan can wait on other tasks, and then it starts once they merge (**Starts when it merges**). To drop a plan, abandon it from its row on the board, or tell the coordinator.',
        },
      ],
    },
    {
      id: 'while-tasks-run',
      title: 'While tasks run',
      blocks: [
        {
          p: 'The coordinator never changes anything itself, not even a one-line fix. It directs the tasks’ leads instead. It can pass a lead a message, which the lead’s conversation shows as **From the coordinator**; change who leads or reviews; hold, stop or restart a task; and settle it. Each shows as a line in both conversations.',
        },
        {
          p: 'It doesn’t answer a lead’s questions: those come to you, as calls. What you tell the coordinator for a task, it passes on as your words.',
        },
        {
          p: 'Tasks run side by side, each in a worktree of its own, as many as Althar runs at once; the rest wait in **Up next**. What you write to the coordinator while it works waits for its turn to end, as it does for a lead: see [Talking to a lead](/docs/tasks#talking).',
        },
      ],
    },
    {
      id: 'asks',
      title: 'What it asks you',
      blocks: [
        {
          p: 'The coordinator works under the project’s rules, as a lead does. What can’t be undone, such as merging, accepting a change or publishing a release, it does only when your own message asked; otherwise it asks on a card, with **Not now** to say no. A change to settings that would have Althar ask you less comes as a card too.',
        },
        {
          p: 'Where the rules leave the rest to **The coordinator decides**, it judges each request in a session of its own, with no tools. What it can’t decide waits for you, and it never decides what can’t be undone.',
        },
        {
          note: 'A call is something only you can decide, in violet: on its card, under **Needs you** on the board, and as the dot on the project’s tab.',
          yours: true,
        },
      ],
    },
  ],
}

export const ASIDES: DocPage = {
  path: '/docs/asides',
  title: 'Asides',
  lede: 'An aside is a quick conversation on the side of a project’s coordinator: its own thread and its own copy of the code, with the coordinator’s tools, kept off the board so the main conversation stays as it was.',
  sections: [
    {
      id: 'what-an-aside-is',
      title: 'What an aside is',
      blocks: [
        {
          p: 'Each aside is a light chat kept on **Scratch**, off the board’s lanes. It opens in the coordinator’s place in the **Tasks** view, its replies signed **Coordinator** with Althar’s mark, and its agent has both the coordinator’s tools and a lead’s.',
        },
        {
          p: 'Nothing you ask in an aside goes into the coordinator’s conversation or its news. The coordinator’s starting brief and its list of open tasks leave asides out; it still finds one when you ask it to search past work, marked as an aside on **Scratch**.',
        },
        {
          p: 'Conversations brought in from Claude Code or Codex without an imported worktree arrive as asides too, with their history so far and a copy of the code made when you next write to them.',
        },
      ],
    },
    {
      id: 'starting',
      title: 'Starting one',
      blocks: [
        { p: 'Start an aside in any of four ways:' },
        {
          terms: [
            {
              term: 'Over the conversation',
              says: 'Press [[+]] (**New aside**) at the top right of the conversation, or choose **New aside** at the foot of **Search conversations** (⌘J, or Ctrl+J on Windows and Linux), then write where it says **Ask on the side**.',
            },
            {
              term: 'From the composer',
              says: 'Type `/aside` followed by what to ask in the coordinator’s box, and press Enter.',
            },
            {
              term: 'From the coordinator’s words',
              says: 'Select words in a reply from the coordinator and press [[Ask in an aside]] beside [[Quote]] (`Q` quotes into the conversation you’re in). What you selected sits over the box, up to 600 characters, with **Drop the quote** ([[×]]), and goes above your first message.',
            },
            {
              term: 'By the coordinator, or from a task',
              says: 'The coordinator can start a quick job on **Scratch** itself, shown in its conversation as an **Aside on Scratch** card with [[Open aside]] (or [[Answer]] when it waits on you). An open quick task with no pull request can also move there with **Move to Scratch** in its **⋯** menu, or `/scratch`.',
            },
          ],
        },
        {
          p: 'Pressing [[+]] gets the aside’s copy and agent ready while you write, and your first line names it. Closing an unsaid aside with [[×]] returns to **Coordinator** and keeps it ready for the next [[+]].',
        },
        {
          p: 'A new aside starts on the agent, model and effort picked in the coordinator’s box. Change **Lead** under the box before or after you send to pick another for this aside alone, without changing the coordinator’s.',
        },
      ],
    },
    {
      id: 'finding-and-switching',
      title: 'Finding and switching',
      blocks: [
        {
          p: 'One pill floats over the top of the conversation, naming what’s open, **Coordinator** or the aside, with the count of asides and a pulsing dot while another is running. Opening an aside swaps the conversation in place and puts [[< Coordinator]] and [[×]] beside the pill; nothing reorders into a row of tabs.',
        },
        {
          p: 'Press the pill, or ⌘J (Ctrl+J on Windows and Linux), to open **Search conversations**. With nothing typed, it lists **Coordinator**, recent asides from the last seven days, and any untouched for longer under **older**. Type to search across the coordinator and every aside by title or by anything said in them, with title matches first.',
        },
        {
          p: 'With the conversation pane hidden in the board-only view, asides sit behind **Asides ·** and their count at the head of **Up next**, opening a list in place; choosing one there opens it on its own task screen.',
        },
      ],
    },
    {
      id: 'how-it-runs',
      title: 'How it runs',
      blocks: [
        {
          p: 'An aside runs on the [home](/docs/homes), never on a [worker](/docs/workers). It gets a detached git worktree for each of the project’s repositories at the branch new tasks work toward, as last fetched, with no wait on the network.',
        },
        {
          terms: [
            {
              term: 'No queue',
              says: 'Asides take none of **Agents at once** and never wait behind tasks in **Up next**.',
            },
            {
              term: 'No setup or Run',
              says: 'Althar skips dependency installs and repository setup on **Scratch**, so an aside answers in seconds. **Run** isn’t available until you make it a task. If an aside you started needs dependencies installed or the project running, its agent asks you to press [[Make it a task]]; one the coordinator started moves to the board on its own and carries on.',
            },
            {
              term: 'One turn at a time',
              says: 'The first reply ends the step, with no review or pull request. Follow up as in any conversation, with file drops, dictation, context and commands (`/model`, `/compact`, `/goal`, `/rename`, `/done`, `/keep`, `/board`, `/change`).',
            },
          ],
        },
        {
          note: 'Asides stay out of **Needs you**, the board’s lanes, tab dots, the menu bar or notch, Dock badges and notifications — unless an aside raises a call (such as a permission or a question), which shows in **Needs you** and counts until you answer or clear it.',
          yours: true,
        },
      ],
    },
    {
      id: 'making-it-a-task',
      title: 'Making it a task',
      blocks: [
        {
          p: 'An aside leaves **Scratch** and joins the board as a [task](/docs/tasks) when you move it, or when its work outgrows a chat:',
        },
        {
          terms: [
            {
              term: 'By hand',
              says: 'Press [[Make it a task]] over its box, type `/board`, or choose **Move to the board** from its **⋯** menu on its task screen. The pane returns to **Coordinator** and opens the task.',
            },
            {
              term: 'By what its agent does',
              says: 'Writing or committing to the repository (outside `.althar/scratch/` and screenshots), opening or attaching a pull request, or drafting a review creates a branch of its own and moves the aside to the board on its own, its pill flying to its new card.',
            },
          ],
        },
        {
          p: 'Either way, the coordinator’s conversation notes **An aside became a task**, Althar runs the repository’s setup in its folder, its next turn gets a full task lead’s brief, and it counts toward **Agents at once** like any other task. If its agent was waiting only for you to make it a task, it carries on by itself.',
        },
        {
          p: 'On the board it starts as a quick task, kept on your computer with no review. Choose **Make it a change** or type `/change` to give it a reviewer and a pull request. Nothing moves a task back to **Scratch** on its own, though you can while it’s an open quick task with no pull request.',
        },
      ],
    },
    {
      id: 'clearing',
      title: 'Clearing',
      blocks: [
        {
          p: 'Press [[×]] beside the open aside’s pill (or Delete or Backspace while the pill is focused), [[×]] on its row in **Asides** on the board, or [[Clear it]] / [[Clear these]] next to **older** in **Search conversations** for asides untouched for a week.',
        },
        {
          p: 'Clearing settles the aside as **Done** at once, stopping a running turn and withdrawing any open call. One the coordinator started in your own **Local** checkout, cleared before it began while waiting on that checkout, isn’t thrown away: its checkout prompt closes and it waits **Held** in **Up next** on the board.',
        },
        {
          p: 'Cleared asides leave the pill and **Scratch**, and stay findable in **Find a task** (⌘K, or Ctrl+K on Windows and Linux).',
        },
        {
          note: 'Chats started on **Home** with **No project** picked are separate: they run only on your own computer in a folder of their own, sign turns with their model rather than **Coordinator**, can be pinned, archive themselves after a quiet week, and never move to a board — **Make it a task** sends what you asked to a project’s coordinator instead.',
        },
      ],
    },
  ],
}

export const TASKS: DocPage = {
  path: '/docs/tasks',
  title: 'Tasks and their lead',
  lede: 'A task is one piece of work with an outcome, usually one change. Its lead is the agent that owns it: it does the work, runs the steps and settles what comes back. You talk to the lead, and decide what to do with what it made.',
  sections: [
    {
      id: 'kinds',
      title: 'Kinds of task',
      blocks: [
        { p: 'A task’s kind comes from what it has. You never set it:' },
        {
          terms: [
            {
              term: 'Change',
              says: 'Every planned task, and any with a pull request. It works on a branch of its own, is reviewed, and ends as the project’s rules say: a draft pull request, by default.',
            },
            { term: 'Review', says: 'It reads someone else’s pull request, with no change of its own.' },
            {
              term: 'Quick task',
              says: 'A question, a prototype, a release from your computer: started at once, with no plan to look over, and no word on its card. Its branch, made when its lead first writes, stays on your computer.',
            },
          ],
        },
        {
          p: 'A chat, the lightest of them, is kept on **Scratch** as an [aside](/docs/asides), off the board, until you press [[Make it a task]], choose **Move to the board**, or its lead writes to the repository.',
        },
        {
          p: 'To make a quick task a change, choose **Make it a change** in its menu, type `/change`, or ask its lead. It gains a reviewer and a pull request, and its conversation says so: **This task is a change now**.',
        },
      ],
    },
    {
      id: 'lead',
      title: 'The lead',
      blocks: [
        {
          p: 'The lead is the agent and model the plan names for **Implement**. It owns the task: it does the work, runs each step, and settles what the steps bring back.',
        },
        {
          p: 'Change it under the task’s box, where it says **Lead** and its model. Another model or effort on the same agent takes over from the lead’s next turn. Another agent takes over when you next send, from a brief of the task so far. **Change the team…** changes the reviewer too.',
        },
      ],
    },
    {
      id: 'steps',
      title: 'Steps',
      blocks: [
        { p: 'A change goes through its steps in order, each reporting back to the lead:' },
        {
          terms: [
            { term: 'Implement', says: 'The lead does the work.' },
            { term: 'Review', says: 'The plan’s reviewer, a model from another maker, reads a copy of the work and files findings.' },
            {
              term: 'Settle',
              says: 'The lead settles each finding: fixed, with its commit, or set aside, with its reason. A fix of ten lines or fewer isn’t read again; a bigger one gets one more short look.',
            },
            { term: 'Pull request', says: 'Althar opens it, as the project’s rules or the plan say.' },
          ],
        },
        {
          p: 'What you ask of a lead after that is a turn of the conversation, not another round. What it commits waits, **Not shipped**, until you press [[Ship]] or type `/ship`: the plan’s review reads the new commits, then they go up to the pull request. See [Ship](/docs/ship).',
        },
        {
          shot: 'review',
          alt: 'A review settled: Sonnet 5 and Gemini 3 Pro found three things, by severity and file. The lead fixed the high one and the low one in round 2, and set the medium one aside with its reason, which can be reopened.',
          caption: 'A review settled: what the reviewers found, and what the lead fixed or set aside, and why.',
        },
        {
          p: 'A task’s **Graph** shows what it went through: a lane for each agent and model, Althar’s last, each step a card in the order it ran, and where each round of work began, **You asked**, **You followed up**, **You shipped** or **From the coordinator**.',
        },
        {
          shot: 'graph',
          alt: 'A task as a graph: Opus 5 implements, Codex’s first review finds two things, Opus 5 settles both, Codex’s second review passes, and Althar opens draft pull request 1214',
          caption: 'A task as a graph: a lane for each agent, round until the review passes.',
        },
      ],
    },
    {
      id: 'views',
      title: 'A task’s views',
      blocks: [
        {
          terms: [
            { term: 'Conversation', says: 'You and the lead: what it did and said, its review, and every call it raises. Press `c`.' },
            {
              term: 'Outputs',
              says: 'What it made: **What changed**, **What it looks like**, what it checked and what it didn’t, and its change, with its pull requests, their checks and the one button to press now. Press `o`.',
            },
            { term: 'Graph', says: 'What it went through, step by step. Press `g`.' },
          ],
        },
        { p: 'A change ready to accept opens on its outputs; a task that waits on you opens on its conversation.' },
      ],
    },
    {
      id: 'talking',
      title: 'Talking to a lead',
      blocks: [
        {
          p: 'Write to a lead at any time. While it works, what you write waits in the queue until its turn ends; press [[Send now]] and it reads your message at once, then carries on with both.',
        },
        {
          p: 'The square under the box interrupts the lead (⌘. on a Mac, Ctrl+. elsewhere): its turn ends, the task stays open, and the conversation says **Interrupted by you**. To steer an agent with what you send, rather than queue it, change **When I send while an agent is working** in Settings.',
        },
        {
          p: 'Drop files on the box to add them to your message. While a task has pull requests, Althar listens to them for review comments and checks, and says so over the box: **Listening to PR #142**, with **Stop**.',
        },
      ],
    },
    {
      id: 'calls',
      title: 'When it needs you',
      blocks: [
        { p: 'A lead stops for you only with a call, in violet, under **Needs you**:' },
        {
          terms: [
            {
              term: 'Permission',
              says: 'It asks to do something the project’s rules keep for you: **Yes, this once** or **Yes, and always allow**; **No, and say what to do instead** or **No, and never allow**.',
            },
            {
              term: 'Question',
              says: 'It asks you to choose, between its options or **Something else**. A question waits for you even after the lead’s session ends.',
            },
            { term: 'Waiting on you', says: 'It ended its turn to wait for your answer.' },
            {
              term: 'Out of usage',
              says: 'Its account ran out: continue the step with another model, wait for the reset, or try the agent again.',
            },
            {
              term: 'Stuck',
              says: 'It can’t finish without you, and Althar has tried already: told it to carry on, or to try another way, and started the agent afresh. The card says what it tried and why; tell the lead what to do, continue with another model, try again, or abandon the step.',
            },
          ],
        },
        { note: 'There’s no Failed in Althar: a task that can’t finish without you is Stuck, and waits for you.' },
        {
          p: 'A step that loses its connection pauses and tries again, after 15 seconds, a minute and four minutes, before it asks you. What a task does when an account runs out is the project’s rule: [When an account runs out](/docs/agents#out-of-usage).',
        },
      ],
    },
    {
      id: 'where',
      title: 'Where the work happens',
      blocks: [
        {
          p: 'Each task works in a worktree of its own, a folder for each repository, on its own branch, so tasks run side by side. A project can start its tasks in your own checkout instead, one at a time, beside your own edits.',
        },
        {
          p: 'A finished task’s folder is removed as it finishes, or on the wait you chose, and its branch stays; open the task again, and its folder comes back from its last commit.',
        },
        {
          p: 'With a worker added, a task in a worktree can run on it instead of your computer: **Runs on** picks a worker, or **Any free worker**. Workers are in early access: see [Workers](/docs/workers).',
        },
      ],
    },
    {
      id: 'done',
      title: 'When it’s done',
      blocks: [
        {
          p: 'A finished change waits in **Needs you**, **Ready to accept**, with its diff, its checks and pictures of it working. Press [[Accept and merge]], or tell the lead what should change and it takes the work up again. Where only checks still running keep an open pull request from merging, the button is [[Merge when checks pass]]: it then says **Merges after checks**, with **Don’t merge** to call it off. A draft, a conflict, [commits still to ship](/docs/ship), a pull request stacked on another, and Bitbucket Cloud don’t offer it. Nothing merges without you, unless the project’s rules say so.',
        },
        {
          p: 'A quick task whose lead is done is **Finished**. Settle it with **Done**, which stops what it left running, or **Keep for later**, which keeps its page up. Write to its lead again, and it opens once more.',
        },
        { p: 'Every task in a project is on its board, in one of four lanes:' },
        {
          terms: [
            { term: 'Up next', says: 'Planned tasks waiting to start: on their countdown, on other tasks to merge, or on a free agent.' },
            { term: 'Running', says: 'Tasks under way, each with its steps, its branch or pull request, and its lead.' },
            { term: 'Needs you', says: 'Calls, and work ready for you to accept or settle.' },
            { term: 'Settled', says: 'Calls answered, changes accepted, tasks abandoned, and finished tasks marked done.' },
          ],
        },
      ],
    },
  ],
}

export const SHIP: DocPage = {
  path: '/docs/ship',
  title: 'Ship',
  lede: 'Ship is how commits waiting on a task’s branch go out: reviewed from where the last review left off, pushed to an open or new pull request, and optionally marked ready for review or merged once required checks pass.',
  sections: [
    {
      id: 'when-commits-wait',
      title: 'When commits wait for Ship',
      blocks: [
        { p: 'A task stands in **Needs you** as **Not shipped** whenever commits on its branch are held back from going up:' },
        {
          terms: [
            {
              term: 'Follow-up commits',
              says: 'After a plan finishes, what you ask of a lead is a turn of the conversation, not a full round. Any commit the turn makes — or that you commit in the task’s worktree yourself — is held for **Ship**, even when **Push the lead’s commits as it works** is on.',
            },
            {
              term: 'Kept on your computer, or newly a change',
              says: 'Work that ended with **Keep it on this Mac** (this PC, or this computer), a quick task or prototype turned into a change with **Make it a change** or `/change`, or a stopped task with committed work waits for **Ship** to open its pull request.',
            },
            {
              term: 'Commits after a pull request merged or closed',
              says: 'New commits after the last pull request keep the task open and wait for **Ship** to open the next one.',
            },
          ],
        },
        {
          p: 'While commits are held for **Ship**, plain **Push**, the lead’s own push and **Accept and merge** are held back so unreviewed commits aren’t sent up or merged over. Failing checks on the older pushed head aren’t sent to the lead, since **Ship** replaces it; comments on the pull request still reach the lead at once.',
        },
        {
          p: 'A clean merge of the base branch that settled no conflict isn’t the task’s own work: it isn’t held for **Ship**, and goes straight to an open pull request without starting a review. A merge that settled a conflict is held and reviewed.',
        },
      ],
    },
    {
      id: 'where-to-ship',
      title: 'Where to start it',
      blocks: [
        {
          p: 'Start **Ship** from the split [[Ship]] button on the **Change** card in **Outputs** — which shows its stops on the button and says in a sentence on hover what it will do — or press [[Ship]] in the task’s header chip (**N commits not shipped**), on its card on the board or **Home**, in the board’s peek, in the **Abandon task** dialog, or type `/ship` in the task’s box.',
        },
        {
          p: 'Where the repository’s code host isn’t connected yet, the **Change** card offers [[Connect]] for that host first; with no known code host on its remotes, the work stays local to merge or push from your own git instead.',
        },
      ],
    },
    {
      id: 'stops-and-routes',
      title: 'How far it goes',
      blocks: [
        {
          p: 'Open the menu beside [[Ship]] (**How far it goes**) to choose what runs before you press it, or **How Ship works** to toggle stops one by one for this **Ship** alone:',
        },
        {
          terms: [
            {
              term: 'Review first',
              says: 'On when the task has a reviewer: the reviewer reads the waiting commits before anything is pushed. Turn it off to send the commits up as they are.',
            },
            {
              term: 'Push',
              says: 'Always runs. Pushes the commits to the open pull request, or opens a draft pull request when there isn’t one yet (for a task whose ending is **Push the branch only**, it pushes the branch with no pull request). Omitted as a final stop once an open pull request is already ready for review.',
            },
            {
              term: 'Ready',
              says: 'Opens the pull request ready for review, or marks an open draft ready.',
            },
            {
              term: 'Merged',
              says: 'Marks the pull request ready if needed, then merges it (or puts it in the host’s merge queue) as soon as the checks the base branch requires pass. When the base branch needs someone else’s approval first, the default route stops at **Ready** and says why.',
            },
          ],
        },
        {
          p: 'Choose **Make this my default** in the menu to keep the selected route (**Review and push**, **Review and mark ready**, **Review and merge**, **Push now**, **Push and mark ready** or **Push and merge**) for future Ships across tasks. Without a saved default, **Ship** reviews when the task has a reviewer and goes as far as the task’s ending (**Push** for a draft or work kept on your computer, **Ready** for a pull request opened for review).',
        },
        {
          p: 'While **Ship** is under way, the button shows the stop it’s on (**Reviewing**, **Fixing what the review found**, **Pushing**, **Marking ready** or **Merges once checks pass**). Open its menu at any point to change **Goes as far as**, choose **Skip the review** while the review runs, or press [[Don’t merge]] while waiting on checks so it stops at **Ready** instead.',
        },
      ],
    },
    {
      id: 'what-happens',
      title: 'What happens at each stop',
      blocks: [
        {
          p: '**Ship** pins the exact commit on each worktree as it starts (and updates that mark only to what its review read or its lead fixed for that review). Any commits made after that stay local on the branch, held for the next **Ship**, and uncommitted files are left untouched.',
        },
        {
          p: 'In the task’s **Graph**, **Ship** appears as its own round marked **You shipped**, with no **Implement** step. Its review reads only what changed since the commit the last review read — even across rebases — and the lead settles findings as in [Steps](/docs/tasks#steps): a fix of ten lines or fewer isn’t read again, and a larger fix gets one short check.',
        },
        {
          note: 'If the lead sets any finding of **Ship**’s review aside rather than fixing it, **Ship** stops at **Ready** instead of merging automatically, and says so in the conversation so you can read the reason and merge it yourself.',
          yours: true,
        },
        {
          p: 'When the pull request is in the host’s merge queue, **Ship** takes it out of the queue before pushing; when it was waiting on **Merge when checks pass**, shipping new commits calls that merge off. After an earlier pull request merged, **Ship** starts a fresh branch (`-2`, `-3`, and so on) from the target branch, cherry-picks the accepted commits onto it, and opens a pull request titled **After #N**; after a pull request closed unmerged, it pushes the branch under a new name.',
        },
      ],
    },
    {
      id: 'several-changes',
      title: 'Several changes, workers, and who may ship',
      blocks: [
        {
          p: 'When a task holds several changes or a stack of branches, [[Ship]] ships every waiting change in turn from the bottom of the stack up, each in its own **Ship** with its own scoped review, stamping **Shipped** in the conversation as each finishes. Each change’s row in the task’s header also has its own [[Ship]], which ships that change and any waiting changes beneath it in its stack.',
        },
        {
          p: 'On a [worker](/docs/workers#what-moves), **Ship** brings the worker’s new commits back to the [home](/docs/homes) as a git bundle before the review and again after any fixes, then lends the home’s sign-in for the worker to push (or pushes from the home if the worker is offline), and opens or updates the pull request from the home.',
        },
        {
          p: 'Pressing [[Ship]] or running `/ship` takes [your word](/docs/homes#your-word): it works from Althar’s window on the home itself, and is refused over SSH, a paired device or the command line. You can also ask the coordinator or a task’s lead to ship: a lead asked mid-turn waits for its turn to end so its latest commits go with it, and an agent-started **Ship** goes at most as far as **Ready** — merging stays yours.',
        },
      ],
    },
  ],
}

export const HOMES: DocPage = {
  path: '/docs/homes',
  title: 'Homes',
  lede: 'A home is the computer that runs Althar’s runtime for you: your projects, their tasks, the coordinator and the agents at work. This computer is your first. A Linux server that stays on can be another, so work carries on while your computer sleeps.',
  sections: [
    {
      id: 'what-a-home-is',
      title: 'What a home is',
      blocks: [
        {
          p: 'A home is one runtime and its profile: a SQLite database of its projects, tasks and their history, the tasks’ worktrees, what its agents made, and its backups. The runtime holds the database locked, so one runtime writes a profile at a time. A window is a client of a home: it reads and asks, and the work stays where the home is.',
        },
        {
          note: 'Nothing syncs between homes. A project lives on the home it was made on, its code stays there, and a project doesn’t move from one home to another.',
        },
      ],
    },
    {
      id: 'setups',
      title: 'Four ways to set it up',
      blocks: [
        {
          p: 'Where you look, where the home is, and where its agents work can be one computer or several. Start with the first; each of the others adds a machine for a reason.',
        },
        {
          drawing: 'setups',
          caption: 'Four setups, from one computer to a server home with workers, and which keep working while your computer sleeps.',
        },
      ],
    },
    {
      id: 'connecting',
      title: 'How a window reaches a home',
      blocks: [
        {
          table: {
            head: ['', 'How it connects', 'Who it speaks as'],
            rows: [
              ['This computer’s window', 'To the runtime in a process of its own beside it.', 'You: what you write there is your word.'],
              [
                'Over SSH',
                'Your own OpenSSH, keys and known hosts, with no forwarding, runs `althar-host connect-stdio` on the server. The home’s ID and API version are checked before any call.',
                'A socket: it can’t speak for you.',
              ],
              [
                'With a pairing code',
                'HTTPS and WebSocket to the home’s listener, port 6769 by default, its certificate pinned by the code. Each reconnect signs a fresh challenge with a device key kept in your OS keyring.',
                'A socket: it can’t speak for you.',
              ],
            ],
          },
        },
        {
          p: 'Disconnecting never cancels anything. Work the home took on carries on, and a window comes back from where its history left off. Each command carries an ID: sent again, it returns the result it had, and one cut off before its result was known is marked unknown rather than run twice.',
        },
      ],
    },
    {
      id: 'your-word',
      title: 'Who may do what',
      blocks: [
        {
          p: 'Who a call comes from is set by the connection, never by the call. Your own window on this computer speaks for you. A socket, which is what a window over SSH, a paired device and the command line are, can’t: nothing on a computer can tell your client apart from an agent running as your user.',
        },
        {
          terms: [
            {
              term: 'A socket can',
              says: 'Read everything, start tasks, talk to leads, make and remove projects, sign the home’s agents in, connect its code hosts, change its settings and its projects’ rules, set a task’s goal, remove tasks’ folders, settle, reshape and stop tasks.',
            },
            {
              term: 'Only your word can',
              says: 'Answer a permission or a question; push, merge, [ship](/docs/ship) or post; run outside code; make, change, turn on or run an automation; let a task do anything without asking; undo a turn; and change your own instructions.',
            },
          ],
        },
        {
          note: 'On a server’s home, permissions can be answered from a paired window with a FIDO2 security key the server’s administrator registers in `/etc/althar`: each answer is confirmed in the browser with the key and its PIN.',
          yours: true,
        },
      ],
    },
    {
      id: 'this-computer',
      title: 'This computer as a home',
      blocks: [
        {
          p: 'On this computer, the runtime runs beside the window, in a process of its own. Work outlives the window, not the app: on a Mac, Althar keeps working when its last window closes; on Windows and Linux, it keeps working in the system tray, where the desktop has one, and otherwise asks as Quit does. Quit asks first while leads, reviews, runs, terminals or what agents left running are at work. Quitting stops every agent, and each carries on with its turn at the next launch.',
        },
        {
          p: '**Open Althar at login, in the background** starts it with no window on a Mac and on Windows, so automations run. **Keep this Mac awake while work runs**, in **Settings › Work on this Mac** (this PC, or this computer, elsewhere), stops idle sleep, though not on battery unless you turn on **Stay awake on battery**. Closing a laptop’s lid still sleeps it, and that stops every agent.',
        },
        {
          p: 'While Althar is open, the command line reaches its home here through a private socket only your user can open. So can anything else running as you, agents included. None of it can speak for you or let a device in: pairing a phone or a computer and adding a worker stay in its window. Turn off **Let the command line reach Althar**, in the same section, to close it.',
        },
      ],
    },
    {
      id: 'setting-up',
      title: 'Setting up a home on a server',
      blocks: [
        {
          p: 'A server’s home is `althar-host`: the same runtime, run by Node as a systemd user service of a login on a 64-bit Linux machine, x64 or arm64. It needs that login’s user service manager, and lingering, so it keeps running after you log out and starts after a reboot.',
        },
        {
          steps: [
            'In Althar, open **File › Computers…** (⌘⇧H, or Ctrl+Shift+H) and choose **Connect a home…**. For your first, choose **Set one up**; once you have one, choose **Not set up yet?** under the code. Then choose **Over SSH**.',
            'Type the server’s address as you would after `ssh`, and press [[Set it up]]. Althar checks a signed release of the host against its pinned release key, installs it there and starts its service, a step at a time. Logged in as root, it makes a login of its own, `althar`, with lingering on, and connects as that. Setting up carries on with the dialog closed, and after Althar restarts.',
            'The home opens in the window you’re in, on its welcome: sign its agents in and connect its code hosts there. The home you were on stays connected behind it.',
          ],
        },
        {
          p: 'Each home you’ve connected is in the Computers menu, which a chip at the head of the bar opens, with a violet dot when something needs you in another home. Choosing one takes your window there; hold ⌘, Ctrl or Shift, or choose **Open in a new window** in **Manage homes…**, to open it in a window of its own.',
        },
        {
          p: `By hand, download \`althar-host-<version>-linux-<arch>.tar.gz\`, x64 or arm64, from the newest \`host-v\` [release](${LINKS.releases}), or [build it from source](${LINKS.repo}/blob/main/apps/host/README.md#build-and-initialize). Unpack it where it can stay, since its service runs it from there, and give it a launcher:`,
        },
        {
          code: `mkdir -p ~/althar-host && cd ~/althar-host
tar -xzf ~/althar-host-<version>-linux-<arch>.tar.gz
printf '#!/bin/sh\\nexec "%s/node/bin/node" "%s/dist/althar-host.js" "$@"\\n' "$PWD" "$PWD" > althar-host
chmod 700 althar-host`,
        },
        { p: 'Then initialise a profile, install the service and wait for it:' },
        {
          code: `./althar-host init --project /absolute/path/to/repository --json
./althar-host install-service --start
./althar-host status --wait --json   # "state":"ready", and the home's ID`,
        },
        {
          p: 'Then connect to it over SSH, with the launcher’s whole path as **althar-host on the host** under **Connection options**, or [pair it](#pairing).',
        },
        { note: 'Homes are still experimental. Expect some rough edges, and use Report a problem to tell us what you run into.' },
      ],
    },
    {
      id: 'the-service',
      title: 'The service',
      blocks: [
        {
          p: 'The service is `althar-host.service`, a systemd user unit. systemd delivers its master key, it announces itself ready only once its API answers, restart loops are rate-limited, and stopping it stops its whole process group, detached agents included.',
        },
        {
          code: `journalctl --user -u althar-host.service -n 60
systemctl --user restart althar-host.service
sudo loginctl enable-linger <user>   # keep it running after you log out`,
        },
        {
          p: 'As it starts, the home asks its login’s shell what a terminal there has (`$SHELL -i -l`, for up to ten seconds) and runs its agents and their MCP servers with that PATH and those variables. Put what they need in `~/.profile`, `~/.bashrc` or `~/.zshrc`, and restart the home. Each agent’s errors go to the journal:',
        },
        { code: `journalctl --user -u althar-host.service -g 'agent stderr' -n 100` },
        {
          p: 'Its MCP servers and skills are that login’s own. A window on the home offers the ones your computer has that it hasn’t, at the top of **Settings › MCP servers** and **Settings › Skills**.',
        },
      ],
    },
    {
      id: 'files',
      title: 'Where a server’s home keeps its files',
      blocks: [
        {
          table: {
            head: ['What', 'Where'],
            rows: [
              ['Its profile: database, artifacts, encrypted secrets, backups', '`~/.local/share/althar-host`'],
              ['Its tasks’ worktrees', '`<profile>/worktrees`'],
              ['The master key for its secrets', '`~/.config/althar-host/master-key`'],
              ['Its service', '`~/.config/systemd/user/althar-host.service`'],
              ['The release it runs, and updates', '`~/.local/share/althar-host-program`'],
            ],
          },
        },
        {
          p: 'Each follows `XDG_DATA_HOME` and `XDG_CONFIG_HOME`, and `--profile`, `--worktrees` and `--key-file` move them. The home records its worktrees’ path and expects it at the next start: to move them, stop it, repair git’s worktree links and update the recorded path first.',
        },
      ],
    },
    {
      id: 'pairing',
      title: 'Pairing over HTTPS',
      blocks: [
        {
          p: 'Over a network your computer can reach, such as Tailscale, a home can listen for paired windows and phones. Give it its address and a certificate for it, which can be self-signed:',
        },
        {
          code: `althar-host configure-network --profile /path/to/profile \\
  --origin https://home.example:6769 --listen-address 0.0.0.0 \\
  --tls-certificate /private/tls/certificate.pem --tls-key /private/tls/key.pem
systemctl --user restart althar-host.service
althar-host pair --profile /path/to/profile`,
        },
        {
          p: '`pair` prints a code. In Althar, **Connect a home…** with the code: it pins the home’s certificate and enrolls one device. A code expires after five minutes, or when the home restarts. `althar-host devices` lists paired devices and `revoke-device` ends one’s connections at once. Changing the TLS key means pairing again; a renewal with the same key doesn’t.',
        },
      ],
    },
    {
      id: 'sleep-and-offline',
      title: 'When a computer sleeps or goes offline',
      blocks: [
        {
          table: {
            head: ['', 'This computer as home', 'A home on a server'],
            rows: [
              [
                'You close the window',
                'Work carries on, on a Mac, and elsewhere while Althar is in the system tray',
                'Work carries on, and the window reconnects where it was',
              ],
              ['You quit Althar', 'Every agent stops, and carries on at the next launch', 'Nothing stops: only your window closes'],
              ['Your computer sleeps', 'Every agent stops', 'Work carries on'],
              [
                'Your computer goes offline',
                'Work under way waits for the connection, then carries on in the same session; new work waits too',
                'Your window reconnects when you’re back',
              ],
              [
                'The home restarts',
                'Interrupted turns carry on; nothing outside is done twice',
                'The same, and windows reconnect by themselves',
              ],
            ],
          },
        },
        {
          p: 'What runs on a worker carries on while its home is away, and waits for it to come back for anything new: see [Workers](/docs/workers#when-a-worker-drops).',
        },
      ],
    },
    {
      id: 'updates',
      title: 'Updates',
      blocks: [
        {
          p: 'Each home updates on its own. A server’s home checks hourly, downloads a release, verifies its Ed25519 signature against the release key it was set up with, and stages it. It applies a release when you say: from its window, under the Updates glyph, which asks first where a restart would stop tasks, or by hand:',
        },
        {
          code: `launcher="$HOME/.local/share/althar-host-program/launcher"
sh "$launcher" update-status
sh "$launcher" update --apply --wait`,
        },
        {
          p: 'A release that changes the API or the database’s format is never applied on its own (`--allow-incompatible`); a window over SSH applies one that only moves the data, after asking once. Before applying, the updater snapshots the database and checks storage. If preparing fails, it restores the snapshot and restarts the release before; if a compatible release fails to start, it switches back and keeps newer writes.',
        },
        {
          p: 'A window and a home of the same major version work together, whichever is newer. A newer window greys out what an older home can’t do yet, and says so; across major versions, it says which one to update.',
        },
      ],
    },
    {
      id: 'secrets-and-backups',
      title: 'Secrets and backups',
      blocks: [
        {
          p: 'A server’s home keeps the secrets of its code hosts and trackers in a vault of AES-256-GCM envelopes, encrypted with a 32-byte master key kept outside its profile, backups and worktrees. The home checks the key’s permissions and fingerprint as it starts, and refuses a wrong or missing one rather than start without its secrets. Where `systemd-creds` is available, the key can be sealed to the machine. Agents’ sign-ins aren’t in the vault: each agent keeps its own.',
        },
        {
          p: 'To back a home up, stop it, and copy its profile, its projects’ repositories and its worktrees with their owners and permissions. Keep the master key apart: a copy of both together is a copy anyone can open. On a restored machine, sign the agents in again.',
        },
      ],
    },
    {
      id: 'trust',
      title: 'What a home trusts',
      blocks: [
        {
          p: 'The home and its agents run as the login it’s installed for, and share that login’s files: file modes and a stripped environment don’t isolate one process of a user from another. Give a home a login of its own, with only what its projects need.',
        },
      ],
    },
    {
      id: 'troubleshooting',
      title: 'Troubleshooting',
      blocks: [
        {
          table: {
            head: ['What you see', 'What to do'],
            rows: [
              [
                'The service doesn’t start',
                'Read `journalctl --user -u althar-host.service -n 60`. A missing or wrongly owned master key stops it on purpose.',
              ],
              ['It stops when you log out', 'Turn lingering on: `sudo loginctl enable-linger <user>`.'],
              [
                'An MCP server won’t start in a task',
                'Look for `agent stderr` in the journal, and check the login shell gives it its PATH and variables.',
              ],
              ['The window says the home is older', 'Apply its update from the window, or with `update --apply`.'],
              [
                'A paired window can’t connect after a certificate change',
                'A new TLS key needs a new pairing: run `althar-host pair` again.',
              ],
            ],
          },
        },
        { p: 'Every command and option is in the host’s [README](https://github.com/AltharIDE/althar/tree/main/apps/host#readme).' },
      ],
    },
  ],
}

export const WORKERS: DocPage = {
  path: '/docs/workers',
  title: 'Workers',
  lede: 'A worker is a Linux machine of yours that runs a home’s tasks: their leads, reviews, setup, tests and dev servers, there instead of on the home. The worker fetches the code from your code host and pushes the branch; the home keeps the conversation, decides what goes up and when, and opens the pull request. Workers are in early access.',
  sections: [
    {
      id: 'what-runs-where',
      title: 'What runs where',
      blocks: [
        {
          drawing: 'trip',
          caption: 'A task on a worker: the code is fetched, worked on, reviewed and pushed there, and the home says when.',
        },
        {
          note: 'A worker never speaks for you. It runs what its home sends, for the projects picked for it, and pushes only when the home tells it to, with a sign-in the home lends it for that push. An agent’s own push there is refused.',
        },
      ],
    },
    {
      id: 'requirements',
      title: 'What a worker needs',
      blocks: [
        {
          table: {
            head: ['', 'What it needs'],
            rows: [
              ['System', '64-bit Linux, x64 or arm64, with systemd 254 or later and a user service manager'],
              ['Its login', 'Lingering, so the worker keeps running once setup’s SSH session ends'],
              [
                'Network',
                'It must reach its home on the home’s worker port, 6770 where that’s free, and its code host; a home on your laptop means the same network, or one such as Tailscale',
              ],
              ['Disk', 'Room for each project’s history and a folder for each task'],
              [
                'Tools',
                'Git, which every task fetches and pushes with. Its release brings Node, the agents’ adapters, and bubblewrap, ripgrep and socat for the sandbox; agents’ programs aren’t in it (see [Adding a worker](#adding))',
              ],
            ],
          },
        },
      ],
    },
    {
      id: 'adding',
      title: 'Adding a worker',
      blocks: [
        {
          steps: [
            'In the home’s window, open **Settings › Computers**, choose [[Add a worker]], and type its **SSH address** as you would after `ssh`. Press [[Add worker]].',
            'Althar reaches the machine with your own OpenSSH and looks it over. Logged in as root, it makes a login of its own, `althar`, with your key and lingering on. Otherwise it turns lingering on where `sudo` needs no password, or shows the line for the machine’s administrator.',
            'It installs the worker’s signed release, which the machine downloads or your computer sends, checked against Althar’s release key before anything runs.',
            'The release makes the worker’s own key; the home signs it and enrolls the worker under the name you gave. Althar starts `althar-worker.service`, which starts with the machine, checks it can run a task, and waits for it to connect.',
            'Once it connects, the dialog gives way to the worker’s sheet: pick the projects it works on and sign its agents in there. It’s in **Settings › Computers** afterwards too. A worker takes no task until it has a project.',
          ],
        },
        {
          p: 'Of the [built-in agents](/docs/agents#agents), a worker runs every one but GitHub Copilot, which runs inside Althar; GitHub Copilot CLI runs there. Claude Code and Google Antigravity sign in from your browser, Codex with a code to enter at its page, and the rest with a line to run in a terminal on the worker, then [[Check]]. Althar downloads the programs of Claude Code, Codex, OpenCode, Copilot CLI and Antigravity to the worker as each signs in. Junie, Grok Build, Kimi Code, Mistral Vibe and Qwen Code you install on the worker yourself first.',
        },
        {
          p: 'For a machine you can’t reach over SSH, choose **With a code** and run the line it shows there. The code works once, for ten minutes or until the home restarts. Once the worker connects, its sheet opens too. This window can’t sign its agents in without SSH, so do that on the machine, as the worker’s login:',
        },
        {
          code: `program="\${XDG_DATA_HOME:-$HOME/.local/share}/althar-worker-program/current"
"$program/node/bin/node" "$program/dist/althar-worker.js" sign-in --agent codex --way device`,
        },
      ],
    },
    {
      id: 'ready',
      title: 'When it’s ready',
      blocks: [
        {
          p: 'A worker checks itself as setup ends, each time its service starts, and when you press [[Check again]]: its sandbox, its tools, and each agent signed in there, started once. Its row in **Settings › Computers** says how it stands, such as **Free**, **2 of 3 at work**, **Not ready** with why, or **Offline**.',
        },
        {
          p: 'It also checks it can fetch each repository of its projects that has a remote, with `git ls-remote`. One it can’t is **Can’t fetch** and the repository, and the worker takes none of that project’s tasks: its sheet shows the commands that sign its git in to the code host there, such as `gh auth login` and then `gh auth setup-git`. Once you’ve run them, look at the workers again: a failed check is kept for 30 seconds, and the first look after that checks afresh.',
        },
        {
          p: 'Before a task’s setup, the worker installs the Bun, Node, pnpm or uv its project’s files ask for into its own folder, with no root. What else a project needs, the lead installs there and records in the project’s setup.',
        },
        {
          p: 'The load in the window’s bar lists each worker with its **CPU** and **Mem**, how many of its agents are at work, and whether it’s **At work**, **Free**, **Full**, **Not ready**, **Offline** or **Updating**.',
        },
      ],
    },
    {
      id: 'trust',
      title: 'How a worker and its home trust each other',
      blocks: [
        {
          terms: [
            {
              term: 'The home',
              says: 'Is its workers’ certificate authority. The first time it takes a worker, it makes the authority and its worker port’s certificate, kept in `<profile>/workers/authority.json`, and opens its worker port.',
            },
            {
              term: 'A worker',
              says: 'Is its key: a P-256 key that never leaves it. The home signs it as a client certificate and enrolls the worker by it. Removing the worker refuses the key.',
            },
            {
              term: 'The connection',
              says: 'Mutual TLS. The worker checks the home’s certificate names `home.althar.invalid`, whatever address it dials, and tries the home’s addresses in turn.',
            },
            {
              term: 'A code',
              says: 'Carries the home’s ID, its addresses, its authority’s certificate and a random token, of which the home keeps only a SHA-256 hash, in memory, for ten minutes.',
            },
            {
              term: 'Releases',
              says: 'Signed. Set up over SSH, your computer checks the release against its pinned key; from a code, the machine trusts the first release’s key, and every update must be signed by it.',
            },
            {
              term: 'Sign-ins',
              says: 'Lent. For each fetch and push, the home lends the worker its own sign-in to the code host, its connection’s or its git’s, for that command only and never written down there. Only where the home has none to lend, as with an SSH key alone, does the worker’s own git sign in.',
            },
          ],
        },
        {
          p: 'Only your own window, or a window on the home over SSH, may add, change or remove workers; a device paired over the network may not.',
        },
      ],
    },
    {
      id: 'running-a-task',
      title: 'Running a task on one',
      blocks: [
        {
          p: 'A plan’s **Runs on** picks a worker, or **Any free worker**, which passes over one that isn’t ready or can’t fetch the project, then prefers the most free memory, disk and cores. A task in **Local** can’t run on a worker: choose **Worktree** first. The home checks the lead and the repositories again at Start, and reserves the worker before sending anything. A task with up to eight repositories can run on a worker.',
        },
        {
          p: 'Its review runs on the worker too, in a copy of its own beside the task’s folder, where it can build and run what it reads. It runs on the home instead, and the conversation says why, where the reviewer’s agent isn’t signed in on that worker or offered its model, or the task has several repositories.',
        },
        {
          p: 'Each worker has its own **Agents at once**, set in **Settings › Computers**, so workers add to what a home runs. The task menu’s **Runs on** moves a running task, with its work, once its lead’s turn ends; back to the home, at once, where its lead never opened on the worker.',
        },
      ],
    },
    {
      id: 'what-moves',
      title: 'What moves between them',
      blocks: [
        {
          terms: [
            {
              term: 'Out to the worker',
              says: 'Nothing the code host has. The worker fetches the repository from it, into its copy of the project’s history, `.althar-history.git`, and the home sends only what the host doesn’t have, as a small git bundle, or nothing at all. A repository with no remote, or an older worker, takes the whole of the task’s code from the home.',
            },
            {
              term: 'Back to the home',
              says: 'Commits, when they’re needed: before [Ship](/docs/ship), a merge or a push, a conflict to settle or a move, and as a turn ends in a project that pushes by itself. The worker sends the commits the home doesn’t have as a git bundle. What isn’t committed stays on the worker.',
            },
            {
              term: 'Pushes',
              says: 'From the worker, when the home says: [Ship](/docs/ship), a push to the task’s pull request, and the branch’s first push. The home pushes the same commits itself where the worker is offline or can’t reach the code host, and opens the pull request either way.',
            },
          ],
        },
        {
          p: 'Anything the home’s copy had of its own is kept under `refs/althar/left/` before the worker’s commits come in; where it can’t be kept, nothing moves, and the task’s card says why. A send that fails says git’s words on the card, with [[Try again]].',
        },
      ],
    },
    {
      id: 'when-a-worker-drops',
      title: 'When a worker or its home drops off',
      blocks: [
        {
          p: 'Losing touch ends nothing. A worker that loses its home, through a dropped connection or a home asleep or away for any time, keeps each task’s leads, helpers, commands and terminals going, holds what they print, and dials again. The home holds its runs as away, and takes each up where it was once the worker is back. A Stop you give meanwhile is carried out when it returns.',
        },
        {
          p: 'Nothing new starts while they’re apart: a lead on a worker needs its home for its next turn. For work that carries on while your computer sleeps, give the workers a [home on a server](/docs/homes#setting-up).',
        },
        {
          p: 'A worker keeps one folder for each task, across its runs and restarts, until the task settles or moves. Anything in the folder the home never had, as after a crash, is set aside under `refs/althar/set-aside/`, and the task’s conversation says how to bring it back with `git stash apply`.',
        },
      ],
    },
    {
      id: 'agents-and-servers',
      title: 'Its agents and servers',
      blocks: [
        {
          p: 'A worker’s agents sign in there, on accounts of their own, so what they use counts against those accounts, and a task on it offers only the models signed in there. The worker keeps the programs of its agents under `~/.local/share/althar-worker/programs`.',
        },
        {
          p: 'MCP servers reached over HTTP connect through the home, where their credentials stay. One that starts as a command must be on the worker too, under the same name, with its own configuration; the conversation says which aren’t. Skills selected for a lead reach it there.',
        },
        {
          p: 'Agents on a worker run as its login and can read what that login can. On newer Ubuntu, their sandbox needs an AppArmor rule, which setup adds where it may, or with [[Allow with sudo]]; **Check again** in **Settings › Computers** reruns the worker’s own check.',
        },
      ],
    },
    {
      id: 'previews-and-copies',
      title: 'Previews and local copies',
      blocks: [
        {
          p: 'A dev server on the worker that prints its HTTP address opens in the page beside the conversation, through the home, with forms and WebSocket live reload. Its address shows as the worker’s name and port, such as `hermes:5173`, and the page says so when the run stops.',
        },
        {
          p: 'To have a task’s files on your computer, choose **Copy to this Mac…** (this PC, or this computer) in its **Worktree** part, and pick a folder. Althar verifies the download and saves a fresh checkout with the worker’s commits, staged files and edits; with the worker offline, it offers to **Copy the home’s files** instead. Each copy carries `althar-snapshot.json`, saying which one it is.',
        },
      ],
    },
    {
      id: 'files',
      title: 'Where a worker keeps its files',
      blocks: [
        {
          table: {
            head: ['What', 'Where'],
            rows: [
              ['Its key, certificate, home’s authority and addresses, journal, and task folders', '`~/.local/share/althar-worker`'],
              ['The release it runs, and the one before', '`~/.local/share/althar-worker-program`'],
              [
                'Its services',
                '`althar-worker.service`, `althar-worker-check.service`, `althar-worker-update.service`, in `~/.config/systemd/user`',
              ],
            ],
          },
        },
        {
          p: 'A task’s folder goes once the home stops naming it, as the task settles or moves. A folder whose work hasn’t all come home stays until it has.',
        },
      ],
    },
    {
      id: 'updates-and-removing',
      title: 'Updates, and removing one',
      blocks: [
        {
          p: 'A worker runs its home’s release. Each time it connects on another, as when its home has just updated, the home names its own; the worker gets that release, signed by the same key, into a folder of its own, and switches to it once no task runs there, taking no new task meanwhile. One that doesn’t stay up goes back to the release before. **Update anyway**, under the Updates glyph and in **Settings › Computers**, stops the work running there and updates it now. A worker set up by hand runs the update its home last named with:',
        },
        {
          code: `systemctl --user start althar-worker-update.service
journalctl --user -u althar-worker.service        # what the worker did
journalctl --user -u althar-worker-update.service # what its updates did`,
        },
        {
          p: '**Remove** stops the home giving it work and refuses its key, and the worker takes itself off: its services, its folders and its releases, and the AppArmor rule where it may. Offline at the time, it does so when it next reaches its home, or now, as its login:',
        },
        { code: `"\${XDG_DATA_HOME:-$HOME/.local/share}/althar-worker-program/current/althar-worker" uninstall` },
        { p: 'Its agents’ sign-ins stay, since they’re the agents’ own; so do its login and its lingering.' },
      ],
    },
    {
      id: 'troubleshooting',
      title: 'Troubleshooting',
      blocks: [
        {
          table: {
            head: ['What you see', 'What to do'],
            rows: [
              [
                'It never connects',
                'Read `journalctl --user -u althar-worker.service`, and check the worker can reach its home on its worker port. Adding it over SSH says which of the home’s addresses it reached.',
              ],
              [
                'It stops when setup’s SSH session ends',
                'Its login doesn’t linger: run the `loginctl enable-linger` line Althar shows, then **Try again**.',
              ],
              ['Can’t fetch a repository', 'Run the sign-in commands its sheet shows, on the worker, as its login.'],
              [
                'Its sandbox fails on Ubuntu',
                'The AppArmor rule is missing: press **Allow with sudo**, or run the line setup showed for the administrator, then **Check again**.',
              ],
              ['A start says the send is too large', 'Commit or ignore the large file it names, or update an older worker.'],
              [
                'Its work is on it while it’s offline',
                'It comes home when the worker’s back; meanwhile, **Copy to this Mac…** offers the home’s files.',
              ],
            ],
          },
        },
      ],
    },
  ],
}

export const DOC_GROUPS: readonly DocGroup[] = [
  { name: 'Get started', icon: 'goal', pages: [INSTALLING, AGENTS_PAGE], out: [] },
  { name: 'Working in Althar', icon: 'work', pages: [PROJECTS, COORDINATOR, ASIDES, TASKS, SHIP], out: [] },
  { name: 'Where work runs', icon: 'computer', pages: [HOMES, WORKERS], out: [] },
  {
    name: 'Building Althar',
    icon: 'terminal',
    pages: [],
    out: [
      { name: 'Development', href: `${LINKS.repo}/blob/main/DEVELOPMENT.md` },
      { name: 'Architecture', href: LINKS.architecture },
      { name: 'Decisions', href: `${LINKS.repo}/tree/main/docs/decisions` },
      { name: 'The thesis', href: '/thesis' },
    ],
  },
]

/** Every page, in the contents' order. */
export const DOC_PAGES: readonly DocPage[] = DOC_GROUPS.flatMap((group) => group.pages)

/** The page at a path; the first page for /docs or any other. */
export const docPage = (path: string): DocPage => DOC_PAGES.find((page) => page.path === path) ?? INSTALLING

/** The group a page is in, for the words over its title. */
export const groupOf = (page: DocPage): DocGroup => DOC_GROUPS.find((group) => group.pages.includes(page))!
