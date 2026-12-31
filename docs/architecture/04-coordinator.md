# Coordinator

## Decision

Each project has a coordinator: the agent you talk to about the project as a
whole. It plans work, hands it out and directs the leads. It never writes
code. It is always on: there is no switch, setting or mode to turn it off. A
task can also start from the board, the composer or a
lead, and the coordinator stays the place for triage, routing, launching a
batch from the tracker, and merging ([ADR-097](../decisions/what-agents-may-do.md#what-asks)).

> The coordinator is an ordinary agent session with Althar's tools and
> read-only access to the repositories. Althar keeps its conversation. The
> provider session is disposable. Leads and the coordinator share one pool
> of tools, the person's MCP servers and skills; the coordinator changes no
> code, for tidiness, not safety (ADR-097, from its second phase).

See [ADR-004](../decisions/coordinator.md#always-on).

## What it does

- answers questions about the project, its code, and its work;
- plans work, drafts tasks, and orders a batch of them;
- triages and refines tickets, once a tracker connector exists
  ([06](06-integrations-and-skills.md));
- recommends a lead model per task, with its reasons, from the models it can
  use now and what is known of each ([05](05-workflow-engine.md),
  [ADR-015](../decisions/agents.md#how-models-are-picked));
- shows a task's plan before it starts: steps, a model per step, optional
  steps, and a short countdown after which the plan starts on its own. In the
  MVP the plan is always one fixed graph with its choices filled in
  ([MVP plan](../plans/mvp.md)); composing a graph per task comes next;
- starts something small at once, without a plan (a mini task): trying
  something out, checking how something behaves. One lead it picks, no
  review, nothing outside the project when it is done, and no countdown
  (`start_task`). It is a plain task, in a worktree with no branch until its
  lead changes the repository, when its work goes on a branch of its own
  that stays on this Mac. It stays plain until the person asks its lead to
  make it a real change (`make_it_a_change`), which the coordinator hears of
  at its next turn
  ([ADR-035](../decisions/tasks.md#kinds-read-from-what-a-task-has));
- runs the project for the person, with no agent, when they ask, and keeps how
  it runs when Althar can't tell (ADR-023);
- follows the work, and passes messages to a task's lead;
- directs leads: tells one what to do next or to push, coordinates several,
  and does on a task what the person can in the window (accept, merge on
  their word, stop, hold, restart, settle, review again, and so on). Leads
  can do most of it too (ADR-097, its second phase);
- changes the project's settings and Althar's own, as the person can on the
  Settings screens: at once, each with a line and Undo, except that what
  loosens what asks goes only on the person's own message in the turn
  ([ADR-097](../decisions/what-agents-may-do.md#what-asks), its second phase; leads have it too);
- keeps the project's notes: decisions the person makes in conversation that
  the code doesn't show, which every session of it starts with
  ([ADR-031](../decisions/coordinator.md#compaction-and-session-recovery));
- judges task permission requests when the project selects that mode, in a
  fresh read-only session using its agent and model, without delaying the
  conversation ([ADR-019](../decisions/what-agents-may-do.md#ask-about-more-and-the-coordinator-decides)).

It never edits a repository, even for a one-line change: a change is always
a task with a lead, with a branch, a review and a record. That is tidiness,
not safety (ADR-097). It merges only on the person's word
([below](#merging-on-the-persons-word)). Until ADR-097's second phase it
doesn't install or build either, so trying something out that needs the
project set up is a task; from then it may, in its copies. Althar refuses the coordinator's
commands that change anything beyond its own copies, for its role, and its
brief says so, so it doesn't take that for the person saying no. What a task has built is in that task's worktree, so the coordinator
asks its lead to try it.

## Shape

```mermaid
flowchart LR
    You["You"] <--> Thread["Coordinator thread<br/>Althar's record"]
    Thread --> Brief["Brief"]
    Brief --> Session["Coordinator session<br/>any agent, over ACP"]
    Session <-->|"MCP"| Tools["Althar tools"]
    Session <-->|"MCP"| Own["The person's MCP servers (ADR-097)"]
    Tools --> Runtime["Runtime commands and queries"]
    Session -.->|"reads"| Repos["Copies of its own"]
    Runtime --> Tasks["Tasks, leads, and steps"]
```

The coordinator runs on the same adapter as every other agent
([03](03-agent-runtime-and-auth.md)). What makes it the coordinator is its
role: its brief, its tools, and its read-only rule.

## Its folder and permissions

The coordinator leaves implementation to task leads for tidiness, not safety.
It works in disposable copies, refreshed before each turn. Ordinary files may
be read anywhere; secret files and the keychain remain protected.

Where Claude Code's OS sandbox starts, commands run in it with writes held to
its folder and temporary files, and every command reaches Althar's rules, which
answer it at once. Network and localhost are open; only the SSH agent's own
socket is allowed. It loads selected skills, but no repository settings or
hooks, and its edit tools stay denied. Claude's native sandbox still refuses
opening process-substitution pipes under `/dev/fd`; the coordinator may run any
command outside the sandbox when it asks to, and the same read-only rules
decide it: a read runs, a visible write outside its folder is refused. Codex uses
its ordinary workspace sandbox. Without an OS sandbox, commands run unless they
visibly write outside the coordinator's folder. Scripts, variables, loops and
process substitutions are not refused for being unreadable.

The coordinator uses the project's rules, including the person's Never and Ask
rules. Visible irreversible crossings ask as for a lead. A refusal is explained
in the same turn, with the command and its reason; it is never held silently
for the next message.

```mermaid
flowchart LR
  C[Coordinator command] --> S{OS sandbox holds it?}
  S -->|yes| R[Run inside its folder boundary]
  S -->|no| W{Visible write outside its folder?}
  W -->|yes| D[Refuse and explain why]
  W -->|no| P[Project rules and irreversible asks]
```

Review folders and review-only tool lists remain with the task-as-parts work.
An outside author's code still does not run without the person's word.

## Althar tools

Althar gives the coordinator an MCP server at `session/new`. Names are
provisional. From ADR-097's second phase leads get the same tools, the
commands to start and move tasks included, and the coordinator gets the
leads' (below): one pool, with only a lead's own task and worktree, and the
coordinator's disposable folder, apart.

| Tool | What it does | Kind |
|---|---|---|
| `project_overview` | Rules, repositories, notes | Read |
| `list_tasks`, `read_task` | Status, plan, steps, lead, and how its pull request stands: draft or ready, checks, unpushed commits, merged or closed, read from the same data as the task's card (never asked of the host; said as last seen where it may be stale or unknown). A task whose pull requests are all merged reads as finished; a closed one is said as last seen, since nothing watches it for reopening. Asides aren't listed: the open ones are named on a line after, with where each stands ([tasks](../decisions/tasks.md#asides)) | Read |
| `find_tasks` | The project's tasks found by what they were about: words from a title, what the person asked, what a lead reported or built, a pull request's number, an issue's key, a branch or a file; best first, a line each with where it stands (an aside said to be one), its pull request, its id and what matched ([02](02-desktop-runtime.md#queries)) | Read |
| `read_thread` | A task's thread, or, without a task, its own conversation: the latest part, then further back a part at a time | Read |
| `read_task_diff` | A task's change as it stands in its worktree, what isn't committed included | Read |
| `read_pull_request` | Any of the project's pull requests, whoever opened it, by its number or link, as its host has it now: state, where it goes and whether it conflicts there, size, description, checks with the end of a failed one's log, and what everyone said on it, as data ([ADR-058](../decisions/coordinator.md#its-copies-of-the-repositories)) | Read |
| `read_check_log` | A check's whole log on one of the project's pull requests, a page at a time ([ADR-041](../decisions/code-hosts.md#checks-althar-sees-them-through)) | Read |
| `rerun_check` | Runs a failed check on a pull request of the project's, or on the default branch's latest commit, once more: the one named, or each that failed. GitHub's Actions job, GitLab's pipeline job, Bitbucket Cloud's pipeline whole on the same commit; Bitbucket Data Center's builds are another service's, so it says whose and links the build ([ADR-081](../decisions/code-hosts.md#acting-on-the-host)) | Command, undone in a step |
| `read_default_branch_checks` | The checks on a repository's default branch's latest commit, with the end of the first failed ones' logs | Read |
| `mark_ready`, `close_pull_request`, `reopen_pull_request` | Marks ready, closes unmerged, or opens again any of the project's pull requests, by its number or link: unasked on Althar's own and the person's own, on anyone else's at once on the person's word (their message in the turn, `message` from `read_turn`). Each can be taken back in a step. Bitbucket Cloud can't reopen a declined one, so closing there goes only on the person's word, whoever opened it | Command, undone in a step |
| `update_branch` | Merges the pull request's target branch into its branch, at the head just read, on any of the project's pull requests: GitHub's update-branch, and on GitLab and both Bitbucket editions a merge in a copy of Althar's own, pushed plainly. A merge commit, never a rebase or a forced push. A conflict stops and names the files; a branch pushed to meanwhile is left as it is; a fork's branch the account can't push to is left for its author, whom only the person's word asks ([ADR-081](../decisions/code-hosts.md#acting-on-the-host)) | Command, undone in a step |
| `reply_on_pull_request` | Replies, signed as from Althar, in a thread or a pull request's conversation: on any of the project's pull requests: unasked on one Althar opened, or whose author is the connected account or one of the repository's own people; an outside author's at once on the person's word, since the notification can't be taken back | Command, undone in a step |
| `edit_pull_request` | Gives a pull request another title, description, or both, on the same pull requests as a reply: on one a task follows, by the project's naming, the task's title following, as its lead's `edit_pull_request` does; elsewhere as given. What Althar put around a description it wrote (the review, the issue, its credit) stays. `rename_task` retitles a task's open pull request too. An outside author's goes on the person's word | Command, undone in a step |
| `push_tag` | Tags the commit the person's words name, or the default branch's latest, on any of the project's hosts; made by Althar, never forced. A tag already on that commit is done; one on another commit is refused unless they asked to move it; deleting one is asked for too ([ADR-081](../decisions/code-hosts.md#acting-on-the-host)) | Asked-for |
| `read_release` | A tag's release as its host has it (GitHub's draft or published one, GitLab's release, Bitbucket's tag and Downloads), and the CI runs on the tag, with what each waits on and whose press it is, linked | Read |
| `approve_release_run` | Approves what a run on a tag waits on: GitHub's environment, GitLab's deployment approval or manual job. Where the account can't, or only the person can (Bitbucket's manual steps), it does nothing and says so with the host's button | Asked-for |
| `publish_release` | Publishes a tag's release as its host does: GitHub's draft made public, GitLab's release made, Bitbucket Cloud's files put in Downloads from the project's repository; Data Center's tag is the release | Asked-for |
| `rerun_failed_jobs` | Runs the failed jobs of a tag's newest failed run again: GitHub's and GitLab's jobs, Bitbucket Cloud's pipeline whole | Command, undone in a step |
| `read_release_steps` | How one of the project's repositories says it is released, from its CI files and release docs, to say as a line a step and keep as a project note | Read |
| `draft_task` | Creates a task in draft, with its repositories and intent: a title of a few words (at most 60 characters), and what the person last said to it kept as what they asked for, which the task's thread opens with and its lead reads | Command |
| `read_issue`, `find_issues` | An issue on a connected tracker or in the project's repository, with who has it, its fields and latest comments; and issues found by words, tracker, where, state or a run of keys, the person's open ones without ([06](06-integrations-and-skills.md#finding-and-reading-issues)) | Read |
| `draft_issue` | Drafts an issue on a connected tracker with every field it has, as a card the person files, changes or discards; or files it at once where the project's notes say so or the person just did, its card the receipt ([06](06-integrations-and-skills.md#drafting-issues)) | Command |
| `list_models` | The models it can use now, by maker, with their scores and each one's efforts: the ids a step takes, the one it starts at by itself, and the person's default where they set one | Query |
| `propose_plan` | Steps, a model per step and, where it matters, an effort that model offers, optional steps. An effort it doesn't offer is refused with the ones it does; left out, the step starts at the person's default for the model, or else the model's own | Command |
| `start_task` | Drafts a mini task and starts it at once: one lead, at an effort as `propose_plan` takes one, no review, nothing outside the project when it is done; a plain task (a quick task), with no branch until its lead changes the repository, and then one that stays on this Mac | Command |
| `find_pull_requests` | The pull requests in the project's repositories, whoever opened them: open unless said, by author, words in the title, those asking the person's review, or drafts; at most 30 a repository, newest change first. A line each, with its title quoted as data and never its description, and whether Althar opened it (for which task) or a task reviews it already. Each host's list call (`CodeHost.listChanges`), read-only | Read |
| `review_pull_request` | Starts a review of someone else's pull request, by its link or its number in the project's repository, with the lead it picks, any model: a task on a read-only copy of the pull request's head, whose lead drafts a review the person posts (ADR-097: an outside author's; a team's gets a worktree and runs its code, from its fourth phase) ([06](06-integrations-and-skills.md#reviewing-someone-elses-pull-request)). Asked again, the task still reviewing it; once that one is done, a new review | Command |
| `list_automations` | The project's automations on this computer: when each runs, what each run does, where it stands, and how its last run went ([ADR-061](../decisions/scheduling.md#automations)) | Read |
| `propose_automation`, `change_automation` | An automation as the person asked for it, or a change to one: a name, the prompt each run is asked, days and a time or every hour, the lead, and what each run ends in (nothing, a draft or ready pull request, or reviews of each new pull request). Each on a card in its thread; nothing runs until the person turns it on, and a change that reaches further needs them to turn it on again, with Undo while it is still what it made. The card marks each change against what they last approved | Command |
| `pause_automation` | Pauses one when the person says, since it only stops | Command |
| `resume_automation` | A small card the person presses, whatever they said: only they turn one on. Asked only of one that is paused and that they approved as it is now; any other waits on its own card, which shows it whole, and a card whose automation changed since says so and does nothing | Command |
| `run_automation_now` | At once in a turn the person's message started, with a line in the thread, where the automation is on as they made or approved it; otherwise a small card the person presses, since a run spends their plan and the coordinator reads text from outside ([ADR-086](../decisions/coordinator.md#moving-a-task)). One they haven't approved as it is now waits on its own card | Command |
| `stop_task`, `hold_task`, `restart_task`, `settle_task` | The person's own buttons on a task, by its slug: Stop (or with `turn`, only its lead's turn), Hold a plan counting down, Start, Resume or Reopen, and done, keep for later or discard (done only for a task that isn't a change; keep for any with no pull request open). In a turn the person's message started, at once, with a line quoting their words in the coordinator's thread and the task's; in any other, a `task_ask` card with one button that does it as their press, and Not now (ADR-097's second phase: at once in any turn, with the lines, since each can be undone). Discarding keeps the worktree and branch (ADR-056). `taskActions.ts` ([ADR-086](../decisions/coordinator.md#moving-a-task)) | Command |
| `rename_task` | Gives a task another title, as the person can, where its title no longer says what it does; its slug and branch stay, and what the person asked stays in its thread | Command |
| `make_it_a_change` | A lead's, not the coordinator's: offered only on a quick task not made a change yet, and refused, with why, on any other. Called when the person asks to turn what the lead made into a real thing: a title for what it does now, a reviewer named as `propose_plan` names one (none only where the person said so), and a pull request, a draft or ready for review. Makes its branch where it has none; renames the task and gives its plan, and the run under way, the review and the ending, or opens a round with them where its last run had ended; its thread and the coordinator's news say so. The lead's next `finish_step` goes through the review, then the pull request opens ([ADR-035](../decisions/tasks.md#kinds-read-from-what-a-task-has)) | Command |
| `run_project` | Runs the project with no agent, its default or one of what it runs by name: the default branch in a copy of its own, or a task's worktree (ADR-023, ADR-044) | Command |
| `screenshot` | A picture of a page served on this computer (any address, from ADR-097's first phase), a run's or a dev server's, drawn offscreen by the desktop app at a viewport, whole or one element; leads have it too (ADR-057) | Read |
| `page_state`, `page_snapshot`, `page_screenshot`, `page_logs` | Reads the page the person has beside the conversation, in its own session (a lead's is its task's, the coordinator's its project's): what is open and how it is shown; its accessibility tree, each element with a reference; a picture of it as the person sees it, whole or one element; and its console messages and failed requests since a point. Never asks, though the page's session may be signed in to the dev app or a company's single sign-on; leads have it too (ADR-100) | Read |
| `page_open`, `page_move`, `page_viewport`, `page_click`, `page_hover`, `page_type`, `page_press`, `page_scroll`, `page_select`, `page_wait`, `page_evaluate`, `page_dialog` | Drives that page: opens an address beside the conversation where none is open, goes back, forward or again, sets the bar's viewport, and clicks, hovers, types, presses keys, scrolls and chooses by a reference from its snapshot, with real input the person sees as it happens; waits for words or an element; runs a script in an isolated world of the page; answers an alert or a confirm the page opened, which the other tools say holds it. The owner is the session's own task or project, never the agent's say; the page's guards hold (only http and https; sign-ins to Claude, GitHub, GitLab and Linear go to the person's browser; no permissions; downloads refused), and an answer says when one refused something. The person using the page comes first: the action in flight stops. Without a window, a page or a task still going, the answer says so. Leads have it too (ADR-100; `pageTools.ts`, `RuntimeOptions.page`) | Command |
| `set_run_command` | Keeps how a repository runs, its own way to run, for Althar to run it; leads have it too (ADR-023) | Command |
| `keep_run` | Keeps something more for the project to run by a name and a command, or drops it; leads have it too (ADR-044) | Command |
| `move_to_front` | Moves a task that waits for a place among the agents at work to the front of the line, as its card's Move to front does | Command |
| `message_lead` | Sends a message to a task's lead, queued or as an interrupt | Command |
| `keep_note`, `list_notes`, `drop_note` | The project's notes: a decision the person made, in a sentence; at most 40 (ADR-031) | Command |
| `read_settings` | From ADR-097's second phase: a section of the project's settings or Althar's, or all of them, each setting with its words as the screen shows them, its value, the values it takes, and whether changing it loosens what asks; leads have it too | Read |
| `change_settings` | From ADR-097's second phase: changes a section's settings through the call its screen makes, with a line and Undo in the thread. Tightening and every plain change at once; a change that loosens what asks (Rules, Never and Ask me, a server switched back on, the team's reviews posted unasked) only where it names the person's own message in the turn, else a card; signing out, leaving a repository out and removing the project on their word; signing in, connecting and adding a repository open the walk-in or the picker for them ([ADR-097](../decisions/what-agents-may-do.md#what-asks)); leads have it too | Command |

A lead's own tools, beside `finish_step` and its pull request's, do what its
sandbox would refuse, outside it (ADR-057): `install_dependencies` runs its
worktree's setup again; `run_project` and `stop_project` run the project in
its worktree, as the run the person sees; `screenshot`, as above; and
`page_*` read and drive the page beside its task's conversation, in the desktop app's main process, where the page is (a pipe from the runtime's utility process that no window, page or agent can write to); `rerun_check` runs checks on its pull request again (the coordinator's
runs them on any of the project's, and on the default branch). For checks that fail,
`read_default_branch_checks` reads those on its default branch's latest
commit, and `hand_checks_to_person` brings a failure that isn't the change's
to the person, with a line on why (ADR-070). `show_pictures` shows
the person pictures from its worktree in its thread at any time, a step open
or none, each with a caption: checked as `finish_step`'s screenshots are
(inside the worktree, what its name says it is, up to 20 MB), and kept in
the artifact store as they are, so they stay once the worktree goes. A
review's lead doesn't have it: its draft is what it hands the person.

The same server serves every session. The read tools are how a lead, a step,
or an agent that took over a task reads the record its brief left out. Command
tools are granted per role; a lead gets none of the coordinator's commands,
and reads the project's other tasks as below. ADR-097's second phase ends
that split: leads may start tasks and act on them.

## What a lead sees of other tasks

Two tasks often touch the same code. Rather than the coordinator telling
each lead by hand to read the other's branch, every task's lead, and the
reviewer of a task's change, sees the project's other tasks, read-only.
They get the coordinator's own read tools, which say more of each task's
work to them, and one more:

| Tool | What a lead reads |
|---|---|
| `list_tasks`, `find_tasks` | As the coordinator does, and under each task: whether it is the lead's own, where it works (Local, in the person's checkout, or a worktree), its branch, and, for an open task, the files it changes now, uncommitted ones too |
| `read_task` | Its brief (title and description), where it stands, its plan, what it built and couldn't show working, its branch and folder, each step's report, its pull request, and what its review found |
| `read_thread` | Its thread, the person's messages included, the latest part first, then further back a page at a time |
| `read_task_diff` | Its change against where its branch started, as it stands in its folder now, uncommitted work and new files nobody has added included; all of it or the paths asked for, with the list of files first and a long diff a page at a time. A new file is read up to 2 MiB, as the Changes view reads one, and a longer one says so |

Only tasks of the same project are found (`taskOf` reads by project). Nothing
among these tools messages another lead, changes another task or writes in
another folder: leads still talk to each other only through the coordinator,
until ADR-097's second phase gives them the coordinator's commands.
A review of someone else's pull request isn't given them, since its lead
reads that pull request's untrusted words and reaches the web, and so reads
none of the person's work in progress.

The runtime reads another task's folder on the lead's behalf, outside the
lead's sandbox (`otherTasks.ts`), so the sandbox needn't widen to reach
another worktree. It reads without disturbing whoever works there: every git
command runs on a copy of that folder's index with git's optional locks off
(`untouched` in `git.ts`), because `git diff` and `git status` refresh the
index as they read and write it back under its lock. Files themselves are
only read. A Local task's checkout is read as it stands only while the task
holds it and it is on the task's branch: the person's own edits there show
with it, and once they switch it away, only the branch's commits are read.
A task whose folder was removed is read from its branch's commits too.

Leads whose work meets get a heads-up (`overlaps.ts`). When a lead's edit
or command ends, or a lead's turn starts or ends, Althar compares
the paths in its change with those of the project's other running tasks (open,
with a lead's session here). For each task changing a file it changes too,
the lead is told once which task and which files, and to read that task's work
before going on, and the other lead is told the same. A lead is told only while
it is still in a turn as it is told, at work on the task. One between turns
isn't woken for it: it hears of the overlap as its next turn starts.
What was told is kept in the record (`task.overlap_noticed`, for each pair
and direction), so further edits and later launches say nothing more. Looks
run one at a time, and a task asking again while it waits is looked at once.

```mermaid
sequenceDiagram
  participant A as Lead A (in a turn)
  participant R as Runtime
  participant B as Lead B (in a turn)
  A->>R: edit ends (live event)
  R->>R: A's and B's changes, read untouched
  R-->>A: Heads-up: B changes README.md too
  R-->>B: Heads-up: A changes README.md too
  R->>R: keep task.overlap_noticed for both directions
  A->>R: read_task_diff B
  R-->>A: B's diff, uncommitted work included
```

Each lead's brief says these tools exist, and to read another task's work
before changing code it changes, and where the brief names another task.

## Conversation and context

The conversation with you is Althar's record, kept in full with the
project. The provider session is a working copy of it.

The session is rebuilt from a brief ([03](03-agent-runtime-and-auth.md)) when:

- the coordinator is first opened;
- the app restarts and the agent can't load the old session;
- you switch the coordinator's agent;
- its context is filling up (below).

Every one of these starts from the same brief, written from Althar's
records (`coordinatorRecord`, `handover.ts`): its instructions for the role,
the project as `project_overview` gives it, the project's notes, what its
repositories tell agents (below), every open task, the ten finished last
(done, merged or discarded, with what each lead last said), its errands,
then the conversation. Of the conversation it carries the last part word for
word, as much as fits in 60,000 characters, and before that the earlier part
in short: every line the person wrote, up to 500 characters, and the start of
everything else, up to 200, with the tasks, issues and questions that came of
it, but no tool calls, in up to 20,000 characters, the newest kept. Althar
writes that short part itself, with no agent, so no session waits for one.
Anything older, or cut, is read through its tools.

The brief is written while the agent starts, not after: it reads only the
records and the copies, so the person's first words wait for whichever takes
longer, which is the agent. On a store a tenth the person's size it takes
about 20 ms (`responsiveness.bench.ts`).

**What its repositories tell agents.** The coordinator's agent loads no
settings file from a repository, so no hook or permission of the repository's
reaches it, and it would load no `AGENTS.md` or `CLAUDE.md` either. So Althar
reads them from the coordinator's copies and puts them in its brief: the
repository root's, and the project's folder's where the project is one folder
of its repository. Only a regular file inside the copy is read, never a link.
An import on a line of its own (`@AGENTS.md`) is put in place once, and a
file read already is named instead of said again. Each file is cut at 10,000
characters and all of them at 20,000, with where the rest is.

### Compaction and recovery

Althar uses ACP usage updates to decide when the coordinator reaches 80%
of its window. The idle sweep wakes the delivery loop once a full session
has had an hour of inactivity. The loop sends the agent's own Compact
command as a separate turn when the input queue is empty.
The first ordinary turn after compaction includes the coordinator's role and
current project records alongside the queued messages.
See [ADR-031](../decisions/coordinator.md#compaction-and-session-recovery).

```mermaid
flowchart TD
  A[Message or idle sweep wakes the session] --> B{Session available?}
  B -->|Lost| C[Start a fresh session with Althar's recovery brief]
  B -->|Available, full, idle for an hour| D[Compact if the queue is empty]
  B -->|Message queued| E[Read the next turn]
  D --> F[Keep the session and restore role and project records on the next turn]
  F --> E
  C --> E
```

The recovery brief also carries a bounded transcript, with the last twelve
messages verbatim where they fit. Queued messages are delivered as input.
The full transcript is kept independently of the provider session.

### Notes

A decision the person makes in conversation that the code doesn't show, such
as "issue drafts need an approval card, on every tracker", is kept as one of
the project's notes, a sentence each, at most 40. The coordinator's brief
tells it to keep one when the person decides something like that, and to
drop one they take back; every brief of it holds them, and so does
`project_overview`. The person sees them in the project's settings, says
one in their own words, and removes what no longer holds. Each is a row
with its record; a removed one keeps its row.

### The compaction seam

The agent writes its own compaction summary. For recovery after session loss,
Althar builds the brief from the records, notes and bounded transcript.

Continuous compaction will write summaries as records:

```ts
type ThreadSummary = {
  id: string
  threadId: string
  coversFromSequence: number
  coversToSequence: number
  artifactId: string
  writtenBy: string // agent and model
  createdAt: string
}
```

A brief then uses the latest summaries for what came before its verbatim
turns. The interface can show older conversation at lower detail from the
same records. Nothing else needs to change for this to arrive.

## Task events

Task status changes reach the coordinator thread as task cards that Althar
posts, a projection of task facts. The coordinator agent doesn't write them.

In the MVP the coordinator agent is prompted only by your messages. It reads
task state through its tools when it needs it. Whether it is also prompted
when a batch it planned needs its next task is open.

## Agent, model, and usage

- The coordinator can run on any agent, and switches like a lead: the new
  agent takes over the whole thread.
- It runs on your plan, so its default model matters for cost. Which
  default is open. It is always on, in every project, with no switch to
  turn it off ([the coordinator](../decisions/coordinator.md#always-on)).
  Tasks can also start without going through it, from the board, the
  composer or a lead. Its session starts when the person talks to it, or
  news it acts on wakes it.
- When its account runs out, it switches under the project rule like any
  session. Tasks keep running; the coordinator never blocks a task.

## One per project, then one per person

In the MVP there is one coordinator per project, on this device. Later, each
developer has their own coordinator, with its own thread and session, reading
the shared project state ([07](07-persistence-security-and-cloud.md)). Nothing
in the tools assumes one coordinator: every command carries its actor.

## Open questions

- Its default model.
- Whether task events prompt it, and which.
- When continuous compaction summarises, and with which model.

## Verification gates

- The coordinator cannot change a repository even if its agent tries (for
  tidiness, ADR-097).
- Every tool call is a recorded, idempotent command with an actor.
- Rebuilding the session loses no turn of the thread.
- A handover happens between turns, never in one, and leaves plans, drafts
  and running tasks as they were.
- Switching the coordinator's agent keeps the thread.
- A coordinator out of usage pauses no task.

## The person's word and errands

The host records each message's sender on the connection: `window`,
`paired_device` (with its device id), `socket`, or `internal`. A client never
supplies its own authority in a message payload. Free text supplied with an
`AnswerStuck` tell keeps that connection’s sender,
including while waiting for capacity. Generated quiet notices from Changes,
Reviews and IssueChanges, and structured question-answer summaries, remain
system input: they report a decision rather than authorizing another action.
New RPC calls are refused to a socket until the contract marks them
`SocketAllowed` (ADR-048).
Permission answers and widening rules remain the person's calls: from
ADR-097's second phase an agent's `change_settings` loosens what asks only
where it names the person's own message in the turn, recorded by its
sender as any asked-for tool's word is.

Each delivered turn records `person`, `news`, or `system` as its origin.
`Sessions.send` accepts an explicit `origin: 'news'` for a quiet wake.
`ToolAccess` exposes `byPerson`, `origin`, `turnId` and the person's message
ids, resolved from the live delivery on every call. The `TurnStarted.byPerson`
signal also retains shown messages for the stall watch; it is not tool
authorization. A session's old messages, a socket's visible message, and a
caller-supplied `byPerson` cannot authorize
a new action. `read_turn` gives the agent the same facts.

`Errands` owns durable ordered steps. `keep_errand` requires a person's
message in the live turn and keeps its exact words and id, each tool and its
semantic arguments, target, head, target branch, task and waits. Kept, paused,
resumed and completed errands leave lines in the thread, in plain words
(`errandNotes.ts`): each step's and wait's `says`, as the agent put it, else
words Althar derives from the tool, target and wait kind, never the raw record.
The kept line names the steps in order and what the first waits for, the
person's own words folded under it; each step's note says what comes next, or
that the errand is done. A task's card in the coordinator's thread says its
open wait in one plain line at most; its card on the board says none, its
status alone carrying where it stands. Fresh coordinator and lead briefs
include the open records.
`read_errands` reads the complete steps. Resuming records the fresh message
separately, preserving the original request. An objection uses `pause_errand`;
only fresh word can resume or cancel.

An errand watches what it serves, not only the event it waits for
(`workflow/pullRequests/errandOutcome.ts`). On the merge line's sweep, an open
errand's release steps (a tag, an approval, publishing) are read every ten
minutes, and a held errand's steps every hour, for what has become of them:
done already by someone else (the release published, the run gone past its
gate, the tag on the commit asked for, the pull request merged), the steps are
done with one line, and the errand goes on with its next or ends done; out of
reach (the approval's own workflow run failed or was cancelled, the pull
request closed, the tag on another commit than a fixed one asked for), the
errand closes with one line saying what happened and what the person can do,
its reason kept for the agents. An approval step names its workflow, since a
tag's other runs say nothing of it, and one only the person can give is said
once, with no wakes; publishing is never ended by a run, since which run
drafts the release isn't known. A step whose own call is under way, or whose
answer was lost, is left to that call to read back and finish: lost, the
sweep wakes it once to do so, and `settle` checks again in its transaction.
An approval kept with no workflow, as older versions kept one, waits for its
release rather than wake on another workflow's gate. An open merge
is the merge line's to read.
Nothing repeats itself: a held errand's line is said once, and an open one says
it still waits at most once while it stays open, a `required-check-missing`
wait whose `since` marks an hour after the other checks finished, or three
days without news. A later step an agent offers is kept as an errand in the
same turn, on the person's word, or isn't promised (the briefs'
`KEPT_OR_NOT_PROMISED`). The news watch can read
`errand_steps.waits` and must call `Errands.news(id)` on every poll change
touching an errand’s targets. This refreshes the no-news clock only; it does
not inspect targets or end errands. The news task must also wake the owning
thread for a fresh read when another writer pushes or a target closes, merges
or leaves its queue. Until that watch is connected, those changes are detected
only by the next attempted step, and the no-news clock runs from keep/resume.

An acting tool declares `kind: 'asked-for'` and supplies an `AskedAction`
instead of an ordinary call. The shared tool server owns its authorization,
fresh read and mutation receipt. It accepts a person's message id from this
turn or an exact open errand step in this thread. Steps run in order. A read
reporting an objection pauses the errand; another writer, a changed target
branch or someone else settling the target ends it. A head that moved is
refused, except an errand's head moved by the task's lead or Althar, which the
action receives from that fresh read. A tool binding a branch must return
that branch in its read: omitting it refuses this attempt and leaves the
errand open.

The same tool, target, head, branch and semantic request share a serialized
receipt across messages, errands and sessions. Include an observed task
revision or operation generation in the request where the same operation may
legitimately recur. An action may fail with `ActionNotPerformed` only with
positive proof it neither happened nor remains in flight (such as a host’s definite refusal).
That receipt is failed and permits retry after another fresh read. Every other
`ToolRefused` from the action is conservatively treated as a lost answer.
A lost answer or `{ pending: true, answer }` stays uncertain. Only a read proving it done confirms it; only `absent`, positive
proof it neither happened nor remains in flight, permits another attempt.
A confirmed receipt repairs an interrupted completion and its chat line
without acting again. This foundation is shared by every host and agent; the
first acting tool on it is the merge, below.

## Merging on the person's word

`merge_pull_request` (`mergeLine.ts`) merges any of the project's pull
requests, in any of its repositories, at the head the coordinator read and
in a way the repository allows. A task's lead calls it too, on the person's
word in its own thread, for its task's pull requests, all it has open, where
it names none, or any other they ask for: the same errand and line. Every
merge is an errand kept from the person's message, with a step for each pull
request (`merge`, `merge-2`, …), so "merge it once it's green" and "merge it"
are the same call:

- **A whole task's merge:** a step kept on `task:<slug>` is of every pull
  request the task has open. Once its run has opened them all and none is a
  draft, the sweep binds it (`bindTaskMerge`): a step for each, in the order
  its card shows them, each at the head it has then. One stacked on another
  is left as a step that still names the task, and is bound once the one
  below is in and it goes where that went. The card and the line share the
  order (`byChange` in the contract), so a pull request that replaces a closed
  one merges in its place. A way to merge the person asked for that one of the
  repositories doesn't allow merges none of them: the errand goes on hold and
  says which. `task_merged`, and a tag of `task:<slug>`, wait until all of them
  are in, those that were in before the errand named any included.
- **Don't merge** calls off the one errand the card shows the pull request
  waiting in (`whenGreen.errand`), with every step of it. Another merge kept
  for the same pull request goes on, shown in its place, and the pull request
  stays in its host's queue for it.
- **A kept merge that can't go on** (it can't be bound, it is on hold, or
  the host refused it) never stands as under way: `whenGreen` reads
  `sent_back` with why, so the task is the person's, its change card says
  what is stuck, and Merge is there to press.

- **The host's own queue** (GitHub's merge queue on the branch, Bitbucket
  Cloud's, GitLab's merge trains): the step puts it there at its head, and
  it is done once a read shows it merged. There is no slot of Althar's.
  Bitbucket Cloud's merge call is what puts one in its queue, and takes no
  head, so the head is read just before. A queue that sends one back for a conflict hands it to the task's lead
  rather than putting it in again.
- **Everywhere else, Althar's line:** one slot for each repository and
  branch, in the order the person asked; their "merge it now" (`now`) goes
  first and waits only for a merge already in flight. The step that holds
  the slot is brought up to date with the branch's head, by a merge, and
  waits for green there; then it merges, with auto-merge as its merge where
  the host has it (GitHub where the repository allows it, GitLab, Data
  Center from 8.15), so the host's own rules have the last word. It holds the slot until a
  read shows the merge landed; the next starts from the branch's new head.
  A step whose checks fail, whose merge conflicts, or that Althar can't
  bring up to date (a protected branch, an account that may not push), steps
  out of line until they pass or its head or the branch moves; a conflict or
  a refused push is said to the task's lead.
  A merge the host refuses (a review it needs, a merge check) pauses its
  errand, said so, and the next goes ahead. A branch is brought up to date
  three times at most, someone else writing to the target in between, then
  its errand pauses for the person.
- **Althar's sweep** (every 30 seconds, and at once after a merge call) does
  only what can be undone: it brings the slot's branch up to date by a merge,
  the connectors' `updateBranch` that `update_branch` uses too (GitHub's
  update-branch; elsewhere a merge in a copy of Althar's own, pushed plainly,
  never forced; where it can't, a fork the account may not push to, a push
  or the host's own update refused,
  the step steps out of line and it is said, once, to the lead too; a host
  that didn't answer is tried again after a few minutes, and only said). For each step that can't be undone, a merge or a
  queue, or settling one that landed, closed or moved, it wakes the thread
  that kept the errand with news naming the errand and step: the
  coordinator's, or a lead's, which is started again where it has no session.
  That turn takes it through `Errands.execute`, which reads again before it acts.
- **Who moved a head:** the very head Althar's update made, as read back
  after it, or one the task's lead pushed, carries the errand on; anyone
  else's push ends it, even one on top of Althar's update, as the person
  asked to merge what they saw.
- **A branch it merged into** is watched for an hour after: a failed check at
  its head is said in the chat and heard as news, "Main is red", which is how
  a write by someone else between the last read and a merge landing shows.
- **What it keeps:** the errands, and the line's own notes (what each step
  did, what it said) as observations of subject `merge_line`, so a restart
  keeps the line. What each server supports is read when first used, kept
  for an hour, and read again once a call is refused.
- `leave_queue`, under the project's lock, pauses a pull request's errand in
  Althar's line, takes it out of the host's queue or train (Bitbucket
  Cloud's too), and turns its auto-merge off: it can be undone, so it needs
  no word. Where the host won't, it says so, with the link.

```mermaid
sequenceDiagram
  participant P as Person
  participant C as Coordinator
  participant L as Merge line
  participant H as Host
  P->>C: "Merge #12 and #14 once they're green"
  C->>L: merge_pull_request(#12, head, message)
  L->>L: keep errand, read: first in line, green, up to date
  L->>H: merge (or auto-merge, or enqueue)
  C->>L: merge_pull_request(#14, head, message)
  L-->>C: 2nd in line, behind #12
  H-->>L: sweep reads #12 merged, main moved
  L->>C: news: errand #12, step merge
  C->>L: merge_pull_request(errand, step): done
  L->>H: sweep brings #14 up to date (a merge)
  H-->>L: green at the new head
  L->>C: news: errand #14, step merge
  C->>L: merge_pull_request(errand, step)
  L->>H: merge #14 at the head that went green
```
