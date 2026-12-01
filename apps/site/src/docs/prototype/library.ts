import glossarySource from '../../../../../docs/glossary.md?raw'

import { INSTALL, LINKS } from '../../content/facts'
import type { IconName } from '@althar/ui'

import { ACTIONS, MOVES, RULES, SETTLING, STAGES, TASKS, type Section, type Shot } from './content'

/*
 * Every page of the docs, in the order the contents list them: groups of
 * pages, each page its sections. The words are the glossary's and the
 * README's (docs/glossary.md, README.md), written for someone learning
 * Althar rather than building it. [Text](#slug) links to another page,
 * [Text](#slug--section) to one of its sections.
 *
 * A prototype: delete it once the docs are built (DESIGN.md, Designing).
 */

export interface Page {
  slug: string
  title: string
  lede: string
  sections: readonly Section[]
  /** A framed screen of what the page is about, at its head. */
  shot?: { name: Shot; alt: string }
  /** Not out yet: said over its title and beside it in the tree. */
  later?: string
}

export interface Group {
  name: string
  icon: IconName
  pages: readonly Page[]
  /** Pages that live elsewhere, such as the repository's own docs. */
  out?: readonly { name: string; href: string }[]
}

/* ---- Get started ---------------------------------------------------------- */

const install: Page = {
  slug: 'install',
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
        { download: true },
      ],
    },
    { id: 'homebrew', title: 'On a Mac, with Homebrew', blocks: [{ code: INSTALL.brew }] },
    {
      id: 'first-screen',
      title: 'The first screen',
      blocks: [
        {
          p: 'The first time Althar opens, it finds the agents on your computer and signs in the ones that aren’t yet, each with its own sign-in. Then you pick the repositories your first project works in. [Agents and accounts](#agents) covers signing in.',
        },
        {
          p: 'Crash reports go to Althar’s team, never with your code or any name. Turn them off on the first screen, or in **Settings › About Althar**.',
        },
      ],
    },
    {
      id: 'source',
      title: 'Building from source',
      blocks: [{ p: 'To build Althar yourself, follow `DEVELOPMENT.md` in the repository.' }],
    },
  ],
}

const agents: Page = {
  slug: 'agents',
  shot: { name: 'first-run', alt: 'Althar’s first screen: four agents signed in, each on its own plan, and two not on this computer yet' },
  title: 'Agents and accounts',
  lede: 'Althar runs the coding agents you already pay for, on your own plans.',
  sections: [
    {
      id: 'signing-in',
      title: 'Signing in',
      blocks: [
        { p: 'Althar finds the agents on your computer. One signed in is enough to start.' },
        {
          steps: [
            'On the first screen, or in **Settings › Agents**, find the agent.',
            'Press **Sign in**. The agent’s own sign-in opens.',
            'Back in Althar, the agent shows who it’s signed in as, its plan and its version.',
          ],
        },
        {
          p: 'GitHub Copilot signs in inside Althar, for personal and work accounts, with no Copilot CLI to install. Your organization’s application and model policies still apply.',
        },
        { note: 'Althar never holds an agent’s credential. Each agent keeps its own sign-in.' },
      ],
    },
    {
      id: 'accounts',
      title: 'More than one account',
      blocks: [
        {
          p: 'An agent can have more than one account, each a sign-in kept in a folder of its own. Its usual sign-in is its first. Add more in **Settings › Agents**, and name each one: it shows after the agent’s name, as in **Codex (work)**.',
        },
      ],
    },
    {
      id: 'out-of-usage',
      title: 'Out of usage',
      blocks: [
        {
          p: '**Out of usage** means an account has used its allowance until it resets. What happens next is the project’s rule: the task pauses, moves to another of the agent’s accounts, then to another agent, or waits for you.',
        },
        {
          p: 'When a task moves to another account, it carries on in the same thread and on the same branch, unless the project keeps to its first.',
        },
      ],
    },
    { id: 'which', title: 'The agents Althar runs', blocks: [{ agents: true }] },
  ],
}

const project: Page = {
  slug: 'project',
  shot: { name: 'project-rules', alt: 'A project’s rules: what agents may do without asking, and what waits for you' },
  title: 'Projects',
  lede: 'A project is a body of work with its own rules, knowledge and history. It usually has repositories, but doesn’t have to.',
  sections: [
    {
      id: 'repositories',
      title: 'Repositories',
      blocks: [
        {
          p: 'A project’s repositories are the ones its tasks may change. They’re shared by everyone on the project. Each has a role, suggested from its name and told to tasks and the coordinator; change it in the project’s settings.',
        },
        {
          table: {
            caption: 'A repository’s role',
            head: ['Role', 'For'],
            rows: [
              ['Service', 'A backend or an API.'],
              ['Frontend', 'An app or a site people use.'],
              ['Infrastructure', 'What the rest is deployed with.'],
              ['Library', 'Code other repositories use.'],
              ['Docs', 'Documentation.'],
              ['Other', 'Anything else.'],
            ],
          },
        },
      ],
    },
    {
      id: 'leave-out',
      title: 'Leaving a repository out',
      blocks: [
        {
          p: '**Leave out** takes a repository out of a project: new tasks can’t change it, and the coordinator stops reading it. Tasks made with it keep it. Nothing in its folder changes.',
        },
      ],
    },
    {
      id: 'colour',
      title: 'Name and colour',
      blocks: [
        {
          p: 'Each project has a colour, one of eight, picked when it’s made. Change it under **Name and colour** in the project’s settings.',
        },
      ],
    },
    {
      id: 'remove',
      title: 'Removing a project',
      blocks: [
        {
          p: '**Remove from Althar** takes a project out of the window and the home. Its agents stop and nothing it planned starts. Its folders, its tasks’ worktrees and their branches stay. Opening its folder again makes a new project.',
        },
      ],
    },
  ],
}

/* ---- How work runs -------------------------------------------------------- */

const coordinator: Page = {
  slug: 'coordinator',
  shot: { name: 'project-home', alt: 'A project: the coordinator’s thread with a plan, and the board beside it' },
  title: 'The coordinator',
  lede: 'Each project has a coordinator: the agent you tell what you want, as you would a project manager. It plans tasks and hands them out, but writes no code itself.',
  sections: [
    {
      id: 'what',
      title: 'What it does',
      blocks: [
        {
          p: 'The coordinator knows the project’s repositories, rules and past decisions. It splits work into tasks, picks an agent and a model to lead each, and starts them unless you change or hold them.',
        },
        {
          p: 'It’s always on; there’s no switch to turn it off. Tasks also start from the board, from a task’s composer, or from another task’s lead.',
        },
      ],
    },
    {
      id: 'plans',
      title: 'From a request to a plan',
      blocks: [
        {
          steps: [
            'You write to the coordinator in the project’s thread.',
            'It drafts a task. Until the task’s plan is proposed, it’s **Being planned**, and isn’t on the board.',
            'It proposes the plan as a card: the steps, the agent on each, where the task works, and how it ends.',
            'The plan starts when its countdown ends, unless you **Hold** it or change it first.',
          ],
        },
        { p: '[How a task runs](#tasks) follows the task from there.' },
        { note: 'Everything on the plan is yours to change until it starts.', tone: 'you' },
      ],
    },
    {
      id: 'leads',
      title: 'Directing leads',
      blocks: [
        {
          p: 'The coordinator directs tasks’ leads, and can do on a task what you can in the window. What it passes on to a lead shows in that task’s thread as **From the coordinator**.',
        },
      ],
    },
    {
      id: 'issues',
      title: 'Issue drafts',
      blocks: [
        {
          p: 'With a tracker connected, the coordinator, or a task’s lead, can draft an issue there: its title, description and labels. Nothing is filed until you press **File issue**. **Edit** changes it first; **Discard** drops it.',
        },
      ],
    },
  ],
}

const tasks: Page = {
  slug: 'tasks',
  shot: { name: 'board', alt: 'A project’s board: Up next, Running, Needs you and Settled' },
  title: TASKS.title,
  lede: TASKS.lede,
  sections: [...TASKS.sections, { id: 'in-short', title: 'In short', blocks: [{ list: TASKS.summary }] }],
}

const steps: Page = {
  slug: 'steps',
  shot: { name: 'review', alt: 'A review settled: findings by severity, each fixed by the lead or set aside with its reason' },
  title: 'Steps and review',
  lede: 'A task’s work goes through steps: Implement, Review and, where the plan has it, Verify. Each step reports back to the task’s lead.',
  sections: [
    {
      id: 'steps',
      title: 'The steps',
      blocks: [
        {
          table: {
            caption: 'A task’s steps',
            head: ['Step', 'What happens'],
            rows: [
              ['Implement', 'The lead builds the change in the task’s workspace.'],
              ['Review', 'Another agent reads the change and reports its findings to the lead.'],
              ['Verify', 'Where the plan has it, the work is checked against what was asked.'],
            ],
          },
        },
      ],
    },
    {
      id: 'another-lab',
      title: 'Review by another lab',
      blocks: [
        {
          p: 'A model from another lab checks each task’s work: Claude’s by GPT, or GPT’s by Claude. The lead fixes each finding or sets it aside with its reason, and they go round until the review passes. You decide what merges.',
        },
        {
          p: 'Review is optional. **Skip the review**, in the task’s menu, makes the task ready once its lead is done, unreviewed this time; its next follow-up has its review again.',
        },
      ],
    },
    {
      id: 'team',
      title: 'Changing the team',
      blocks: [
        {
          p: 'Until a plan starts, change any step’s agent and model on its card. After it starts, **Change the team** in the task’s menu changes who does what, until the task merges.',
        },
      ],
    },
    {
      id: 'graph',
      title: 'Seeing what happened',
      blocks: [
        {
          p: 'A task’s **Graph** shows each round of its work: a lane for each agent and model, its steps as cards in the order they ran, and where each round started (You asked, You followed up, From the coordinator). A card opens its report.',
        },
        {
          shot: 'graph',
          caption: 'A lane for each agent, a card for each step, round after round until the review passes.',
          alt: 'A task as a graph: implement, review with two findings, settle them, review again, and a pull request opened',
        },
      ],
    },
  ],
}

const workspaces: Page = {
  slug: 'workspaces',
  title: 'Workspaces and branches',
  lede: 'Every task works somewhere: in your own checkout, or in a folder of its own. And its work goes into a branch.',
  sections: [
    {
      id: 'where',
      title: 'Local and Worktree',
      blocks: [
        {
          table: {
            caption: 'Where a task works',
            head: ['Works in', 'How'],
            rows: [
              ['Local', 'In your own checkout of each repository, beside your own edits. One task at a time.'],
              ['Worktree', 'In a folder of its own, so tasks work side by side without touching each other’s files.'],
            ],
          },
        },
        {
          p: 'A project’s default is **New tasks start in**, in its General settings. A plan’s **Works in** is the coordinator’s choice, and yours to change until it starts. A task started Local while another works there waits for it.',
        },
      ],
    },
    {
      id: 'toward',
      title: 'Work toward',
      blocks: [
        {
          p: '**Work toward** is the branch a task’s work goes into: the task starts from it, and its pull request goes into it. It’s each repository’s default branch unless you set another, beside Run or in the project’s General settings.',
        },
        {
          p: 'A plan’s last row can point one task elsewhere, such as **Open a draft PR into release/0.8.0**. On the board it shows as **→ release/0.8.0**.',
        },
      ],
    },
    {
      id: 'folders',
      title: 'Folders after a task',
      blocks: [
        {
          p: '**Remove finished tasks’ folders**, in **Settings › Work on this computer**, says when a finished task’s folder goes.',
        },
        {
          table: {
            caption: 'When folders go, with the Smart setting',
            head: ['A finished task', 'Its folder goes'],
            rows: [
              ['A review', 'Right away'],
              ['A merged change', 'After 3 days'],
              ['A Done task', 'After a week'],
              ['An abandoned task', 'After 2 weeks'],
            ],
          },
        },
        {
          p: 'Folders go sooner when the disk runs low. A folder is **Held back** while it has changes not committed, commits pushed nowhere, something running from it, was opened today, or git can’t read it. **Clean up** removes every finished folder nothing holds back.',
        },
        { note: 'A finished task’s branch stays when its folder goes. The folder comes back if the task needs it.' },
      ],
    },
  ],
}

/* ---- You and the work ----------------------------------------------------- */

const needsYou: Page = {
  slug: 'needs-you',
  shot: { name: 'home', alt: 'The home: two things need you, across projects' },
  title: 'Needs you',
  lede: 'A call is something only you can decide. Calls, and work that’s done, wait for you in Needs you.',
  sections: [
    {
      id: 'where',
      title: 'Where calls show',
      blocks: [
        {
          p: 'Needs you is a lane on each project’s board, a count at the top of the project’s screen, and a violet number on its tab. The home’s tab counts every project.',
        },
        {
          p: 'While you’re in another app, Althar shows what needs you round the notch or in the menu bar on a Mac, and in the tray on Windows and Linux. Permissions can be answered there, in place.',
        },
      ],
    },
    {
      id: 'kinds',
      title: 'Kinds of call',
      blocks: [
        {
          table: {
            caption: 'The calls, and how each is answered',
            head: ['Call', 'What it asks', 'Answered by'],
            rows: [
              [
                'Permission',
                'Whether an agent may do something, such as run a command or change a file.',
                'Allow once, Allow always, or don’t, with what to do instead. Several at once stack, with Allow all.',
              ],
              [
                'Question',
                'A choice: one or more questions, each with its options and what each means.',
                'Your answer, in the task where it was asked.',
              ],
              ['Waiting on you', 'A lead stopped to wait for your answer.', 'Writing to it. The lead starts again where it stopped.'],
              [
                'Stuck',
                'A task that can’t finish without you.',
                'Try again, or what the call offers to fix it. See [Stuck tasks](#stuck).',
              ],
              [
                'Out of usage',
                'An account has used its allowance.',
                'Moving the task to a model with usage left, or waiting for the reset.',
              ],
            ],
          },
        },
      ],
    },
    {
      id: 'asks',
      title: 'What agents ask about',
      blocks: [
        {
          p: 'Agents work without asking about each command. A project’s rules can ask about more.',
        },
        { note: 'A force push, or a push to the default branch, always waits for you.', tone: 'you' },
      ],
    },
    {
      id: 'done',
      title: 'Work that’s done',
      blocks: [
        {
          p: 'Finished work waits in Needs you with its diff, its checks and screenshots of it working. [Needs you, and settling](#tasks--settling) says how each kind is settled.',
        },
      ],
    },
  ],
}

const reviews: Page = {
  slug: 'reviews',
  shot: { name: 'review-code', alt: 'A review’s findings, each under the line of code it’s about' },
  title: 'Reviewing pull requests',
  lede: 'A review is a task that reads someone else’s pull request and drafts a review for you to post.',
  sections: [
    {
      id: 'start',
      title: 'Starting a review',
      blocks: [
        {
          p: 'Paste a pull request’s link and ask, or ask the coordinator. The review’s lead reads a copy of the pull request’s code that Althar fetched, runs nothing of it, and drafts a review.',
        },
        {
          p: 'A line under the review’s header says what its lead can reach, such as **Reads ninemate’s branch · runs nothing of it · no network · posts nothing until you do**.',
        },
      ],
    },
    {
      id: 'draft',
      title: 'The review draft',
      blocks: [
        {
          p: 'The draft is a card in the review’s thread: your verdict beside the lead’s suggestion, its summary, and its comments on lines, each Kept or Dropped.',
        },
        {
          p: 'The lead suggests a verdict, **Comment**, **Approve** or **Request changes**; yours is what posts. On a pull request from outside the team, Approve is never chosen for you.',
        },
        { note: 'Nothing is on GitHub until you post it.', tone: 'you' },
      ],
    },
    {
      id: 'post',
      title: 'Posting',
      blocks: [
        {
          p: '**Post review** puts it on the pull request with your verdict and the comments you kept. **Edit** rewords it first; **Discard** drops it, posting nothing. If posting fails, the card says why, and **Post again** tries again.',
        },
      ],
    },
    {
      id: 'without-asking',
      title: 'Posting without asking',
      blocks: [
        {
          p: '**Post reviews of my team’s pull requests without asking**, in Settings, is off by default. Turned on, a review of a pull request by one of the repository’s own people posts as soon as its lead drafts it.',
        },
      ],
    },
  ],
}

const run: Page = {
  slug: 'run',
  shot: { name: 'browser', alt: 'A task beside the app it built, open in Althar’s browser' },
  title: 'Running your project',
  lede: 'Run starts what your project runs, such as a dev server, with no agent.',
  sections: [
    {
      id: 'run',
      title: 'Run',
      blocks: [
        {
          p: '**Run** is at the top of the project’s front and in each task’s bar. Pressing it opens the list of what the project runs; nothing runs until you pick one. Each line shows where it stands: starting, where it answers with Stop, or what went wrong. In a task, it runs in the task’s worktree.',
        },
      ],
    },
    {
      id: 'where',
      title: 'Where it runs',
      blocks: [
        {
          p: 'On the project, the picker beside Run says where it runs, as you’d pick a branch: the default branch, a task’s worktree, or a pull request or branch the remote has.',
        },
      ],
    },
    {
      id: 'list',
      title: 'What a project runs',
      blocks: [
        {
          p: 'Each entry is a name and a command, in one of the project’s repositories. Add one by typing its command, from `package.json`, or by asking the coordinator. The first in the list is the default.',
        },
      ],
    },
    {
      id: 'cards',
      title: 'Run cards',
      blocks: [
        {
          p: 'A run leaves a card in the thread it was asked for in: what runs, where it answers, and Stop, with its command and output a press away. It stays when the run is over, saying how it ended, with **Run again**.',
        },
      ],
    },
  ],
}

const canvases: Page = {
  slug: 'canvases',
  shot: { name: 'canvas', alt: 'A sign-in page a lead drew on a canvas, beside the conversation that asked for it' },
  title: 'Canvases',
  lede: 'Leads draw pages, mockups and diagrams on canvases. Comment on a version, and the next one answers it.',
  sections: [
    {
      id: 'what',
      title: 'What a canvas holds',
      blocks: [
        {
          p: 'A canvas is what the project’s agents drew for you to look at and iterate on: a page, a mockup, a diagram, a chart, a document or a picture, with a version for each time it was published.',
        },
        { p: 'It’s the project’s, not a task’s: every lead and the coordinator can open and change it.' },
      ],
    },
    {
      id: 'where',
      title: 'Where to find them',
      blocks: [
        { p: 'A canvas opens beside any conversation from its line (Drew …). Every one is in the project’s **Artifacts** view.' },
        {
          p: 'One whose latest version came after you last opened it has a violet dot on the Artifacts view, and **New** on its card, until you open it.',
        },
      ],
    },
    {
      id: 'boards',
      title: 'Boards and comments',
      blocks: [
        {
          p: 'A canvas of boards shows designs side by side, each a page or picture at its own size. Point at a part of a board and say what to change: the comment is a numbered pin on it, and the next version answers it.',
        },
        {
          p: '**Save to repo** puts a canvas in a folder of one of the project’s repositories, in a pull request of its own or straight to the default branch.',
        },
      ],
    },
  ],
}

/* ---- At scale ------------------------------------------------------------- */

const scheduling: Page = {
  slug: 'scheduling',
  title: 'Running tasks at once',
  lede: 'Althar runs as many tasks at once as you let it and this computer can take. Each task gets a worktree of its own, so no two agents work in the same files.',
  sections: [
    {
      id: 'at-once',
      title: 'Agents at once',
      blocks: [
        { p: 'Your **Agents at once** setting is how many tasks’ agents work at the same time. A task beyond it waits in **Up next**.' },
      ],
    },
    {
      id: 'held',
      title: 'Held back',
      blocks: [
        {
          p: 'While this computer’s memory or CPU allows fewer agents than that, Up next says so, and until when, with a count such as **1 of 4 at a time**. The task’s header says **Held back**, with why on hover.',
        },
        { p: '**Start anyway** starts a held task now, as your own start, with whatever is free.' },
      ],
    },
    {
      id: 'load',
      title: 'This computer’s load',
      blocks: [
        {
          p: 'Two short meters in the window’s bar show how hard the computer is working, Althar’s part of each in cobalt. Click them for the last two minutes.',
        },
      ],
    },
    {
      id: 'offline',
      title: 'Offline',
      blocks: [
        {
          p: 'While the computer is offline, the window’s bar says **Offline**. Work under way carries on once it’s back; new work waits rather than start. A step that lost its connection waits too, and carries on by itself once the service answers.',
        },
      ],
    },
  ],
}

const automations: Page = {
  slug: 'automations',
  shot: { name: 'automations', alt: 'A project’s automations, each with its schedule and how its last runs went' },
  title: 'Automations',
  lede: 'An automation is a kept request and a schedule: work that starts itself, such as a review of each new pull request. It runs on your computer while Althar is open.',
  sections: [
    {
      id: 'what',
      title: 'What an automation holds',
      blocks: [
        {
          table: {
            caption: 'An automation',
            head: ['Part', 'What it says'],
            rows: [
              ['Request', 'What each run is asked.'],
              ['Lead', 'The agent that does each run.'],
              ['Ends in', 'Nothing outside this computer, a draft or ready pull request, or a review of each new pull request.'],
              ['When', 'At set times on the days you pick, or every hour.'],
              ['Limits', 'How far each run may go.'],
            ],
          },
        },
      ],
    },
    {
      id: 'make',
      title: 'Making one',
      blocks: [{ p: 'Ask the coordinator, or press **New automation** on the project’s Automations view.' }],
    },
    {
      id: 'on',
      title: 'Turning it on',
      blocks: [
        {
          p: '**Try it once now** runs it once, as it would run. If the coordinator changes it so it reaches further than before, it waits for you to turn it on again.',
        },
        { note: 'Nothing of an automation runs until you turn it on.', tone: 'you' },
      ],
    },
    {
      id: 'pause',
      title: 'Pausing',
      blocks: [
        {
          p: 'The switch on an automation’s page pauses it: nothing of it starts until it’s on again, and a run under way finishes. After three failures in a row it pauses itself and says why. **Pause all automations**, in Settings, pauses every one.',
        },
      ],
    },
    {
      id: 'login',
      title: 'After a restart',
      blocks: [{ p: '**Open Althar at login** opens Althar with no window when the computer starts, so automations run after a restart.' }],
    },
  ],
}

/* ---- Where Althar runs ---------------------------------------------------- */

const pieces: Page = {
  slug: 'pieces',
  title: 'How the pieces fit',
  lede: 'Althar is three parts: where you look, the home that keeps your projects, and where the work runs. Out of the box all three are on your computer; each can move to a machine of its own.',
  sections: [
    {
      id: 'parts',
      title: 'Three parts',
      blocks: [
        { drawing: 'pieces', caption: 'Where you look, the home, and where work runs.' },
        {
          table: {
            caption: 'Each part, and what it holds',
            head: ['Part', 'Holds', 'Runs on'],
            rows: [
              [
                'The home',
                'Projects, their tasks, conversations and history; the coordinator, always on; scheduling; what needs you.',
                'This computer, or a Linux machine of yours.',
              ],
              [
                'Where work runs',
                'A task’s agents, its worktree, its commands, builds and dev servers.',
                'This computer, and Linux workers of yours.',
              ],
              [
                'Where you look',
                'The window: the board, the conversations, your editor and the built-in browser.',
                'The desktop app; a phone app is being built.',
              ],
            ],
          },
        },
      ],
    },
    {
      id: 'one-computer',
      title: 'Out of the box',
      blocks: [
        {
          p: 'When you install Althar, all three are on your computer: the window, the home in a process of its own beside it, and the agents, each task in a worktree of its own. Nothing needs an account, a relay or another machine.',
        },
        { drawing: 'one-computer', caption: 'All three parts on one computer.' },
      ],
    },
    {
      id: 'spread-out',
      title: 'Spread out',
      blocks: [
        {
          p: 'A home can live on a Linux machine of yours, so work goes on while your laptop sleeps; your window connects to it and catches up when you open it. [Homes](#homes) covers that.',
        },
        {
          p: 'Work can run on Linux workers, so builds and agents don’t compete with what you’re doing. The home hands each worker a task, and the commits come back. [Workers](#workers) covers that.',
        },
      ],
    },
    {
      id: 'what-lives-where',
      title: 'What lives where',
      blocks: [
        {
          table: {
            caption: 'Where each thing is kept',
            head: ['What', 'Where it’s kept'],
            rows: [
              ['Projects, tasks, conversations', 'The home, in its own database.'],
              ['Worktrees, builds, dev servers', 'Wherever the task runs.'],
              ['An agent’s sign-in', 'The machine the agent runs on, in the agent’s own files.'],
              ['Connector secrets', 'The home, encrypted, with the key kept apart.'],
            ],
          },
        },
        { note: 'The home is the only one that writes its projects’ records. Windows and workers ask it; they never open its database.' },
      ],
    },
  ],
}

const homes: Page = {
  slug: 'homes',
  title: 'Homes',
  lede: 'A home is where your projects, task history and running sessions live. Your computer is one. Put a home on a Linux machine if you want your work to keep going when you close the window.',
  sections: [
    {
      id: 'what',
      title: 'What a home keeps',
      blocks: [
        {
          p: 'A home holds its projects and everything about them: tasks, conversations, history and artifacts. Its coordinator is always on there, it decides what runs when, and what needs you waits there until you answer.',
        },
        {
          p: 'On your computer, the home runs in a process of its own beside the window. Elsewhere it’s `althar-host`, a service on a Linux machine.',
        },
      ],
    },
    {
      id: 'away',
      title: 'When your laptop sleeps',
      blocks: [
        { drawing: 'away', caption: 'A home on a server keeps working while your laptop sleeps.' },
        {
          p: 'A home on your laptop works while it’s awake and Althar is running. A home on a server carries on while your laptop sleeps, quits or updates. When you come back, the window catches up, and what waits on you is still in **Needs you**.',
        },
      ],
    },
    {
      id: 'set-up',
      title: 'Setting one up',
      blocks: [
        {
          p: 'On the Linux machine, register a checkout that’s already there, then start the home as a service that restarts if it stops:',
        },
        { code: 'althar-host init --project /absolute/path/to/repository' },
        { code: 'althar-host install-service --start' },
        {
          p: 'You can leave out `--project` and make projects from the desktop once it’s connected: a home with none opens on its welcome, where its agents sign in and its code hosts connect.',
        },
      ],
    },
    {
      id: 'connect',
      title: 'Connecting to a home',
      blocks: [
        {
          p: 'The Computers menu, from the chip at the end of the window’s bar or **File › Computers…**, lists this computer and each home to open, with **Connect a home…** and **Manage homes…**. A window on another home goes by that home’s name, not This Mac.',
        },
        { note: 'Homes are still experimental. The menu says so the first time.' },
      ],
    },
    {
      id: 'files',
      title: 'Where a home keeps its files',
      blocks: [
        {
          table: {
            caption: 'A Linux home’s files',
            head: ['What', 'Where'],
            rows: [
              ['Its profile', 'Database, artifacts, encrypted secrets and backups, in `~/.local/share/althar-host`.'],
              ['Task worktrees', 'The profile’s `worktrees` folder.'],
              ['The secrets’ key', '`~/.config/althar-host/master-key`, apart from the profile.'],
            ],
          },
        },
        {
          note: 'Keep the key out of the profile, its backups and your checkouts, and back it up on its own. The home checks it each time it starts.',
          tone: 'you',
        },
      ],
    },
  ],
}

const workers: Page = {
  slug: 'workers',
  title: 'Workers',
  lede: 'A worker is a Linux machine that runs a home’s tasks, one at a time, with their setup, tests and dev servers. The home keeps the conversation and answers permissions. Workers are in early access.',
  sections: [
    {
      id: 'trip',
      title: 'A task’s trip to a worker',
      blocks: [
        { drawing: 'worker', caption: 'The home hands out the task; the commits come back.' },
        { p: 'A worker runs a task’s setup and its lead. The review runs at the home.' },
      ],
    },
    {
      id: 'needs',
      title: 'What a worker needs',
      blocks: [
        {
          p: 'Any 64-bit Linux machine, x64 or arm64, with systemd 254 or later and a user service manager. Git helps with projects’ setup.',
        },
      ],
    },
    {
      id: 'ssh',
      title: 'Adding one over SSH',
      blocks: [
        {
          p: 'Open **Settings › Computers › Add a worker**, type the machine’s SSH address as you would after `ssh`, and choose **Add worker**. Althar uses your own OpenSSH and its keys, and asks you to trust the machine the first time. Then:',
        },
        {
          steps: [
            'It looks the machine over. Logged in as root, it makes a user of its own, `althar`.',
            'It installs the worker’s signed release, checking the signature before anything runs.',
            'The worker makes its own key, and the home enrolls it by that key.',
            'It starts the worker as a service that restarts if it stops, and a timer that keeps it updated.',
          ],
        },
        {
          p: 'It shows in **Settings › Computers** once it connects. Pick the projects it works on there, and sign its agents in. A worker takes no task until it has a project.',
        },
      ],
    },
    {
      id: 'code',
      title: 'Adding one with a code',
      blocks: [
        {
          p: 'For a machine you can’t reach over SSH, choose **With a code** and run the line it shows on the machine. The code works once, for ten minutes, or until the home restarts. Sign its agents in on the machine itself.',
        },
      ],
    },
    {
      id: 'runs-on',
      title: 'Choosing where a task runs',
      blocks: [
        {
          p: 'A plan’s **Runs on**, beside Works in on its card, says where the task runs: this computer, any free worker, or one worker by name, each with how it stands, such as 12 GB free, At work or Full. **Copy to this Mac…**, in the task’s Worktree part, copies its files from the worker into a folder you pick.',
        },
      ],
    },
    {
      id: 'trust',
      title: 'How a worker and its home trust each other',
      blocks: [
        {
          list: [
            'The home is its own authority: it makes its own certificates, and nobody copies them around.',
            'A worker is its key: the home signs it, and refuses any connection without it.',
            'Removing a worker refuses its key, and the worker takes itself off its machine.',
          ],
        },
      ],
    },
  ],
}

const cloud: Page = {
  slug: 'cloud',
  later: 'Coming later',
  title: 'Althar Cloud',
  lede: 'Teams, in the cloud: shared projects, and work that runs on machines Althar runs, for a team on the same code. Althar on your own computer stays as it is, with no account.',
  sections: [
    {
      id: 'where',
      title: 'Where each part can run',
      blocks: [{ drawing: 'cloud', caption: 'What you can use today, what’s being built, and what Althar Cloud adds later.' }],
    },
    {
      id: 'planned',
      title: 'What’s planned',
      blocks: [
        {
          list: [
            '**Homes Althar hosts**, so a team’s shared projects live in one place that’s always on.',
            '**Workers on Althar’s machines**, beside your own, with each task placed where there’s room.',
            '**Organizations and teams**: people, roles and invitations, and who may work on which project.',
            '**An audit log** of every change, refused attempts included, that can only be added to.',
          ],
        },
      ],
    },
    {
      id: 'open-rules',
      title: 'Open rules',
      blocks: [
        {
          p: 'Who may do what is decided by open code in Althar’s own repository, the same rules a home of your own runs. The cloud issues a signed list of who may do what, and each home enforces it, so you can read the code that enforces access.',
        },
      ],
    },
    {
      id: 'stays',
      title: 'What stays the same',
      blocks: [
        {
          list: [
            'Althar runs on your own computer with no account, relay or other machine.',
            'Your own homes and workers stay yours, beside anything in the cloud.',
            'A project moves between homes as a stopped export and import, never a silent sync.',
          ],
        },
        { note: 'Nothing here has a date yet. Tell us in Issues what your team would need.', tone: 'you' },
      ],
    },
  ],
}

/* ---- Reference ------------------------------------------------------------ */

const states: Page = {
  slug: 'states',
  title: 'Task states and actions',
  lede: 'Every stage a task can be in, what moves it on, and what you can do from its menu. [How a task runs](#tasks) explains them in order.',
  sections: [
    {
      id: 'stages',
      title: 'Stages',
      blocks: [
        {
          table: {
            caption: 'A task’s stages, and what the model calls each',
            head: ['Stage', 'In the model'],
            rows: STAGES.map((s) => [s.name, s.model]),
          },
        },
      ],
    },
    {
      id: 'moves',
      title: 'Moves',
      blocks: [
        { figure: 'lifecycle', caption: 'A task’s stages, and the moves between them.' },
        { table: { caption: 'Each move', head: ['From', 'To', 'When'], rows: MOVES.map((m) => [m.from, m.to, m.when]) } },
      ],
    },
    { id: 'settling', title: 'Settling', blocks: [{ table: SETTLING }] },
    { id: 'actions', title: 'Actions', blocks: [{ table: ACTIONS }] },
    { id: 'rules', title: 'What always holds', blocks: [{ list: RULES }] },
  ],
}

/* The glossary, as reference: each of its parts a section, each word its first sentences. */
const LEFT_OUT = new Set(['Words the interface doesn’t use', "Words the interface doesn't use", 'Still to align'])
const plain = (text: string) =>
  text
    .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    .replace(/<\/?[a-z]+>/g, '')
    .replace(/\s*\((?:[^()]*?(?:ADR|DEV-|\.ts|`|decisions\/|scheduling\.md|foundations)[^()]*?)\)/g, '')
    .replace(/`/g, '')
    .replace(/\s+/g, ' ')
    .trim()
const firstSentences = (text: string) => (text.match(/[^.!?]+[.!?]+(?=\s|$)/g) ?? [text]).slice(0, 2).join('').trim()
const slugOf = (text: string) =>
  text
    .toLowerCase()
    .replace(/[’']/g, '')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '')

function glossary(source: string): Section[] {
  const sections: { id: string; title: string; rows: string[][] }[] = []
  for (const line of source.split('\n')) {
    if (line.startsWith('## ')) {
      const title = line.slice(3).trim()
      sections.push({ id: slugOf(title), title, rows: [] })
      continue
    }
    const section = sections[sections.length - 1]
    if (!section || LEFT_OUT.has(section.title) || !line.startsWith('| ') || line.startsWith('| On screen')) continue
    const [screen, , what] = line.split(' | ').map((c) => c.replace(/^\|\s*|\s*\|$/g, ''))
    if (!screen || !what) continue
    const term = plain(screen)
    if (term.length > 48 || term.includes('…') || /^[a-z]/.test(term)) continue
    section.rows.push([term, firstSentences(plain(what))])
  }
  return sections
    .filter((s) => s.rows.length)
    .map((s) => ({
      id: s.id,
      title: s.title,
      blocks: [{ table: { caption: `Words: ${s.title.toLowerCase()}`, head: ['On screen', 'What it means'], rows: s.rows } }],
    }))
}

const words: Page = {
  slug: 'words',
  title: 'Words',
  lede: 'The words on Althar’s screens, and what each means, grouped as the glossary groups them.',
  sections: glossary(glossarySource),
}

/* ---- When something goes wrong ------------------------------------------- */

const stuck: Page = {
  slug: 'stuck',
  title: 'Stuck tasks',
  lede: 'A task is Stuck when it can’t finish without you. There is no Failed status: a stuck task waits until you answer it.',
  sections: [
    {
      id: 'tried',
      title: 'What Althar tried first',
      blocks: [
        { p: 'Before a task waits on you, Althar tries to get the failing step through:' },
        {
          steps: [
            'It retries the step, with the same agent and the same permissions.',
            'It repairs what it can on this computer, and checks again.',
            'It hands the step to another agent, with no more access than the first.',
          ],
        },
        {
          p: 'A turn that goes quiet is handled the same way: after 10 minutes with no sign of life, or 20 while a command runs, Althar stops the turn and tells the agent to carry on.',
        },
      ],
    },
    {
      id: 'try-again',
      title: 'Try again',
      blocks: [
        {
          p: 'Every Stuck call has **Try again**, which runs the step’s turn again in the session it was in; a review’s says **Review again**. Where something else would fix it, such as signing in, reconnecting or switching model, the call offers that, and takes you to where it’s fixed.',
        },
      ],
    },
    {
      id: 'connection',
      title: 'Waiting for the connection',
      blocks: [
        {
          p: 'A step that lost its connection isn’t Stuck. Its task waits, and carries on by itself once the computer is back and the agent’s service answers. Only after a few failed tries does it become Stuck.',
        },
      ],
    },
    {
      id: 'report',
      title: 'Reporting it',
      blocks: [
        {
          p: 'If it looks like Althar’s fault, **Report this**, at the end of a Stuck call’s answers, sends a report with the task. See [Reporting a problem](#report).',
        },
      ],
    },
  ],
}

const updates: Page = {
  slug: 'updates',
  title: 'Updates and your data',
  lede: 'Before an update changes your data, Althar keeps a copy of it.',
  sections: [
    {
      id: 'copy',
      title: 'The copy before an update',
      blocks: [{ p: 'The copy is a file in your profile’s backups folder. The newest three are kept.' }],
    },
    {
      id: 'failed',
      title: 'If an update couldn’t move your data',
      blocks: [
        {
          p: 'Instead of opening, the window says your data is safe, where the copy from before the update is, and what stopped it. Nothing of Althar runs behind it. **Report this** sends what stopped it.',
        },
      ],
    },
  ],
}

const report: Page = {
  slug: 'report',
  title: 'Reporting a problem',
  lede: 'Report a problem sends what happened to Althar’s team, with paths and repository names hidden.',
  sections: [
    {
      id: 'where',
      title: 'Where to find it',
      blocks: [{ p: 'In Help, in the app’s menu on a Mac; at the foot of the quick settings; or in **Settings › About Althar**.' }],
    },
    {
      id: 'sent',
      title: 'What’s sent',
      blocks: [
        {
          p: 'What you write under **What happened?**, a screenshot of the window and the logs, unless you switch them off. **See what’s sent** lists every item. Add an email if you’d like a reply.',
        },
        {
          p: 'The logs are `main.log`, `runtime.log` and `agents.log`: the last part of each, with paths in your home folder and repository names hidden.',
        },
      ],
    },
    {
      id: 'crash',
      title: 'Crash reports',
      blocks: [
        {
          p: 'Crash reports are sent on their own, masked the same way: never anyone’s code, what’s written, or any name. Turn them off on the first screen, or beside Usage data in **Settings › About Althar**.',
        },
      ],
    },
  ],
}

/* ---- The contents --------------------------------------------------------- */

export const GROUPS: readonly Group[] = [
  { name: 'Get started', icon: 'goal', pages: [install, agents, project] },
  { name: 'How work runs', icon: 'work', pages: [coordinator, tasks, steps, workspaces] },
  { name: 'You and the work', icon: 'hand', pages: [needsYou, reviews, run, canvases] },
  { name: 'At scale', icon: 'automation', pages: [scheduling, automations] },
  { name: 'Where Althar runs', icon: 'home', pages: [pieces, homes, workers, cloud] },
  { name: 'Reference', icon: 'knowledge', pages: [states, words] },
  { name: 'When something goes wrong', icon: 'problem', pages: [stuck, updates, report] },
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

export const PAGES: readonly Page[] = GROUPS.flatMap((g) => g.pages)
export const pageOf = (slug: string): Page | undefined => PAGES.find((p) => p.slug === slug)
export const groupOf = (slug: string): Group => GROUPS.find((g) => g.pages.some((p) => p.slug === slug))!

/* ---- What search finds ---------------------------------------------------- */

export interface Hit {
  kind: 'Page' | 'Section' | 'Word'
  title: string
  /** Where it is: the page, or the page and its group. */
  in: string
  /** The address it opens: #slug, or #slug--section. */
  to: string
  /** A line of what it says. */
  says?: string
}

const INDEX: readonly Hit[] = [
  ...PAGES.map((p): Hit => ({ kind: 'Page', title: p.title, in: groupOf(p.slug).name, to: p.slug, says: p.lede })),
  ...PAGES.flatMap((p) =>
    p.slug === 'words' ? [] : p.sections.map((s): Hit => ({ kind: 'Section', title: s.title, in: p.title, to: `${p.slug}--${s.id}` })),
  ),
  ...words.sections.flatMap((s) =>
    s.blocks.flatMap((b) =>
      'table' in b
        ? b.table.rows.map((row): Hit => ({ kind: 'Word', title: row[0]!, in: `Words › ${s.title}`, to: `words--${s.id}`, says: row[1] }))
        : [],
    ),
  ),
]

/** Pages first, then sections, then words; each word of the query must match. */
export function search(query: string): Hit[] {
  const terms = query.trim().toLowerCase().split(/\s+/).filter(Boolean)
  if (!terms.length) return []
  const score = (h: Hit) => {
    const title = h.title.toLowerCase()
    if (!terms.every((t) => `${title} ${h.says ?? ''} ${h.in}`.toLowerCase().includes(t))) return -1
    const kind = h.kind === 'Page' ? 0 : h.kind === 'Section' ? 1 : 2
    return (title.startsWith(terms[0]!) ? 0 : terms.every((t) => title.includes(t)) ? 1 : 2) * 3 + kind
  }
  return INDEX.map((h) => [h, score(h)] as const)
    .filter(([, s]) => s >= 0)
    .sort((a, b) => a[1] - b[1])
    .map(([h]) => h)
    .slice(0, 40)
}
