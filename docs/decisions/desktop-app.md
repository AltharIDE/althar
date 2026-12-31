# The desktop app

This covers what the window does and why: how it reads, the first launch, how
a thread reads, what opens beside a conversation, dictation, the system's
permissions, themes, the window's frame and motion. The look itself (colours,
spacing, copy, motion's feel) is in [DESIGN.md](../../DESIGN.md) and
[packages/ui/ARCHITECTURE.md](../../packages/ui/ARCHITECTURE.md). How the
window, the main process and the runtime fit together is in
[02, the desktop runtime](../architecture/02-desktop-runtime.md).

**Replaces:** ADR-014,
ADR-017,
ADR-025,
ADR-042,
ADR-053,
ADR-054,
ADR-055,
ADR-064,
ADR-069,
ADR-083,
ADR-098,
ADR-099,
ADR-100,
ADR-105

## How the window reads

The window keeps what it has read in one cache for its life (TanStack Query,
in `renderer/data/`), by key: the projects, the agents, Home, a board, a
thread, a project's coordinator, rules and connections. View models read from
it, so a screen shows what was read before at once. The runtime is a local
process with its store on the same disk, so reads are fast; the flicker people
saw came from screens starting empty, not from slow reads.

- **Reads go out of date by change, never by age.** The window watches the
  runtime's change feed once, for every screen. A change reads again every
  whole read it touches that shows; one off screen (a board, the workspace, the
  projects) is marked, and read as the person goes back, behind what was
  read before, which shows at once. A change to a thread only marks it out
  of date; the screen showing it reads what changed, in one call for a
  burst, and a thread not on screen is read when it next opens. A read under
  way is let finish and read once more, never cut short to begin again.
  What the feed reads for a screen that shows goes at once; what it reads
  only for what doesn't show goes behind, where the runtime answers it a
  few at a time, after a press. A screen's own read in that lane waited
  behind every other the window had, and showed seconds late.
- **A board follows its cards, as the runtime says they changed.** The
  runtime works a task's card out again as anything of the task changes,
  whatever kind of record it is, and says `card` on the feed only where it
  came out different, and of a project's own calls (its coordinator's
  questions) as a card of the project. Boards, the workspace and the coordinator's cards read
  again on that, so they keep up with a task as its view does, with no list
  of kinds to keep; a task's header and its card say where it stands from
  one reading (`taskStatusOf`).
- **A screen reads before it shows.** Each route's loader waits for its
  reads, and the screen being left stays until then, so a screen opens whole.
- **A slow read shows the place's outline,** and only past 150 ms, kept at
  least 300 ms so it doesn't flash (`router.tsx`). A screen never shows a
  spinner, and never draws what it hasn't read as empty.
- **The window opens behind its launch,** having read the place it opens on
  and every open tab.
- **Reads stay cheap.** What Home, a board and a thread read from git is kept
  per worktree, and read again only when the worktree moves.

The cache is patched only by what the person does, at once, before the runtime
answers ([foundations § The UI is instant](foundations.md#the-ui-is-instant)).
That change holds until a read that has it lands, and is taken back with a
line where it failed; otherwise the cache is only read again or marked. A full
replica of the store in the window, as Linear keeps, isn't worth a second copy
of the domain while the runtime is on the same machine.
[ADR-103](proposed/103-projects-live-locally-or-on-a-host-and-place-work-in-pools.md)
would change that premise.

## A new project

A new project opens in a tab of its own, beside the projects' tabs: from the
tabs' +, Home's projects, ⌘N (Ctrl+N off the Mac), or folders dropped on
Home. People think of a project as a body of work first and its folders
second, so it is named first. Its folders come after, from the system's
picker (several at once), dropped, or one press from the repositories found
where people keep code. Each is read as it is added, and what reading found
(the code host, whether it is connected) is said before anything is made.

- **The window makes the project's id** (`proj_` and a UUIDv7) as the tab
  opens, and draws the project's mark from it while it is named, so the mark
  the person sees is the one the project keeps. The runtime checks the id's
  shape and that no project has had it, in the same transaction that makes
  the project. The project's ink is picked by the same shared function
  (`inkFor`) on both sides.
- **A project made on purpose is new,** even where its first folder is
  already another project's. A repository may be in several projects.
- **A folder that was a removed project brings that project back,** made on
  purpose or not, from a new project's tab or the welcome alike, where no
  project has the folder now. Nothing asks first: the person chose
  the folder, and the project is theirs as they left it. It comes back under
  its own id, name, ink and settings, with its conversation, its tasks and
  their threads and worktrees; the tab opens on it. The tab says so before
  Create, where the folders chosen are that project's and nothing else (the
  reading says which removed project a folder was, `removed`): its folder
  says "kestrel was removed from Althar. It comes back as it was, with its
  own name, colour and settings.", Create reads "Bring back kestrel", and where its code
  lives and its issues aren't asked, since nothing is put on a host or given
  a tracker for it. What was typed for a new one (its name, its ink) goes
  unused. Its folder chosen beside another makes the new project the tab
  says, and the removed one lets go of the folder. What
  removing it ended stays ended: its runs, plans and calls. What was held
  back only while it was gone starts again: its automations that were on
  run, and its finished tasks' folders go on the wait the person chose. A
  Local task whose checkout went back as it was removed carries on in a
  worktree of its own on its branch as its lead next starts, or in the
  checkout where that is still on its branch. Its conversation
  says so once, in a line across it, as Althar's own lines are: "Back in
  Althar: you added its folder again." "Back in Althar" answers "Remove from
  Althar", the words removing it used, and "back" is what a task's folder
  coming back says ("Folder back from its branch"); the rest says why it is
  back rather than what came back, which the board and the conversation
  show (DEV-108). A project made on purpose comes back only where the window
  says it does (`bringBack`), which it sends only where it said so: an
  earlier release's window, on a newer workspace, gets the new project it asked
  for, as it always did.
- **The draft is the window's, for this launch,** never stored. Closing the
  tab or Escape makes nothing; once made, the tab becomes the project's.

## The welcome

A fresh install opens on the Welcome: one card of steps, the same size from
step to step, with a track of its steps along its head (`features/start`).

- **A tour of four pages comes first,** each a scene of the real components
  at their real size where the window allows: work happens in projects; meet
  the coordinator; agents from different makers (a mark for every agent
  Althar runs, from the runtime's list); and the review a change gets, with
  the seal its pull request carries. Skip leaves it from any page. Once seen
  on this computer (`althar.toured`), it is left out of later first screens.
- **Then setup, one thing a step:** the agents on this computer, each signed
  in from its own row, with the others as tiles to download; the first
  project, a folder first, then the repositories found, with a field that
  finds one by name or place; the code host; and a tracker. The code host and
  the tracker can wait, and where no tracker can be connected there is no
  issues step. Only the project is needed: it can be made with no agent
  ready.
- **The project is made on its step,** and the welcome stays over it until
  its last step, so the code host's walk can name the project's own
  repository. The tabs stay hidden meanwhile. Left once the project is made,
  the welcome is over, and the next launch opens on Home.
- **A new project's empty conversation asks for what its tasks will need**
  (`FirstConnectionsView`): the code host its repositories' remotes name, or
  every host where they name none, and the trackers behind one menu. It goes
  once the conversation begins, once both are connected, or on Not now, kept
  for the project (`althar.firstConnections`).

Its scenes are demo data, not the person's own.

## The workspace

The workspace is where the person asks first: a composer in its middle, what
needs them under it, and at its side the projects and their chats with no
project (`features/home`, the kit's `Home`). Of six directions prototyped
on one branch (a stream, a desk, a quiet room, a centred composer among
them), the person kept the centred composer and its ideas.

- **Ideas over the composer.** While the composer is empty, a line over it
  says "Ask Althar to …" and one idea, and every so often, never often, the
  idea morphs into the next, letter by letter, from a large pool: one of
  the computer itself with no project (its own words for the system it
  runs on, This Mac or This PC), one of a project's code with one. Pressing
  an idea puts it in the composer to go on with. Nothing to press swaps
  them (`Ideas`, `features/home/ideas.ts`).
- **Where it goes, then who answers.** The composer's lower row picks the
  place (`PlacePick`): No project, a chat on this computer, or a project,
  to its coordinator, with the model picker beside it for a chat. The
  last place used is picked again. A workspace that isn't the person's own
  computer offers only the projects.
- **Asked of a project,** the words go to its coordinator as its own
  composer would send them, and the person is taken to its conversation,
  where they show at once and the coordinator starts on them.
- **Asked of no project,** a chat starts, open in the middle at once with
  the person's words, its lead getting ready behind them
  ([tasks](tasks.md#chats-with-no-project)).
- **The chats at the side** (`ChatList`): pinned first, then the latest;
  a live dot while one's lead works, a violet one while it waits on the
  person; archived ones folded under them. Pin and Archive are on each
  row's hover and on the chat open's bar, and show at once.
- **A chat open** takes the middle by the address (`/?chat=`), so the Home
  tab keeps it, under its bar (`ChatBar`), on the conversation's edges:
  the way back workspace, its title, which renames it in place as a task's
  does, then Pin and its options (Rename, Make it a task in a project,
  Archive). Back is the crumb, Escape from the chat, or the Home tab
  pressed on the home. Its composer takes the focus as it opens. A chat
  reached another way (a thread link, a notification, ⌘K, a call in Needs
  you) opens there too, a link opened in a window that holds none of it
  once its thread is read.
- **With no project,** the person's chats keep the workspace: once there is a
  chat, open or archived, the window opens on the home rather than the
  welcome, so removing the last project takes none of them away.

## A thread reads in rounds

A task's thread reads as what was asked, what the lead did, and its handoff.
The runtime pages it the same way, so a task opens on whole rounds.

- **A round starts with an ask:** what the person says, what the coordinator
  passes on, a review's findings, or Althar asking the lead to settle a
  conflict or fix its checks. What the coordinator passed on is written into
  the thread when the lead receives it, at the start of the turn it is
  delivered in, and drawn on the person's side under "From the coordinator".
  What the person says while a turn runs moves to where the lead read it.
- **The lead's work folds under one line,** and what it says last stands open
  under it, with its report: at the latest handoff the task’s complete visual
  collection, at earlier handoffs the screenshots handed then, large, with each
  whole caption, grouped by their names; a view it showed before and took
  again named in a line, not shown twice; then what it checked and what it
  couldn't. No step cards, and no card closes the thread. A picture the
  lead's own tool read to check its work stays small inside the work.
- **Althar's notes.** Housekeeping (a branch made, a loop stopped) stays
  inside the work's line. What the person should know (a conflict, failed
  checks, a pull request opened) is one line in Althar's name.
- **A page starts at a round.** A page of the thread reaches back to the ask
  of the round its first item is in.
- **Leads are asked for it.** Their instructions say to acknowledge an ask
  briefly, say little while working, end with what they did, what to look at
  and what is left, show each screenshot once, and never list screenshots in
  a table. Nothing makes them; the thread reads best when they do.

The coordinator's own thread reads in turns, with the same work line.

### A turn at work

A turn at work, in a task's thread or the coordinator's, is one header, the
agent's words, and one live line (`WorkedFor`).

- Before anything, "Thinking" where the reply will go. Once it works,
  "Working for 8s", counting, then what the agent has said on the way, in
  order, in the thread's own voice, then one quiet line for what it is doing
  now: the tool it runs ("Reading MEMORY.md"), replaced in place, or what it
  is thinking about.
- **Thinking shows only in the trail.** Opened, each thought is a line
  ("Thought for 14s · what about") that opens to its words. What a thought is
  about comes from the thought itself (Codex's latest heading, or the first
  sentence of Claude Code's and OpenCode's thinking), not a model call.
- **Once it answers, it folds** under "Worked for 19s ›", and what it said
  last stands under it, where it was written, so it never draws again. A
  lead's round folds once the lead writes after its report. For the
  coordinator, Codex says which message is its answer, and Althar keeps that
  on the message. Claude Code and OpenCode don't, so a message after the work
  that is longer than 280 characters, or holds a list, heading, table or
  code, is taken for the answer; a short one folds as the turn ends.
- **The line says where its time went** (a task is a conversation plus
  parts, "Where a turn's time goes"): the total, from what the runtime kept
  of each turn (waiting for a place, starting or handing over its session,
  the agent's own work and its tools), and the part that took most where it
  wasn't the agent's own work and took a quarter of it or more: "Worked for
  4m · 3m 10s waiting for a place". Opened, every part comes first in the
  trail. A task adds its turns up under its Usage in Outputs.
- **What needs the person never folds:** a stuck step, a question, a
  permission, an error and its way out.
- **What stands open carries the whole turn.** A lead's last message (or its
  report, where nothing follows it) and the coordinator's answer hold
  everything the person needs from the turn in full: the proposal, every
  question, the findings, the decisions needed, what was built or not. They
  never point back at what folded ("see above"). Each role's brief says so,
  and a lead whose last message, shorter than what folded before it, only
  points back is told once to say it again (`runtime/src/store/threads/lastMessage.ts`).

The person wanted something to watch while an agent works, without the
thinking spilling into the thread. Codex's app was the reference.

### Streamed text

Streamed text is shown on the screen's frames at the pace it has been
arriving, a whole word at a time, and catches up when it falls behind
(`packages/ui/src/lib/motion/pace.ts`). Each new stretch comes in dim and brightens
over 700 ms, so text flows rather than pops (`Markdown/fresh.tsx`).
Half-written Markdown is held back where it would change its mind, and only
the block being written is read again (`Markdown/streaming.ts`,
`Markdown/lexed.ts`). With reduced motion it shows as it arrives, without the
fade.

### A review is a line

In a task's thread each review is one quiet line: who reviewed, what it found
and what became of it ("Review · 3 findings · 2 fixed, 1 declined"). It opens
to its findings. The lead's round settling it folds into that line once a
later round hands the work over again. The lead's latest handoff always
stands open, because it is what the person needs on opening a task. A review
under way is a turning line at the thread's end. Reviews themselves are in
[reviews.md](reviews.md).

## Code beside the conversation

Agents name code all the time. A name in what an agent wrote that reads as
code (a path with its lines, a file's name, a name in code) is a chip
(`CodeRef`), once the runtime says it is code (`FindCode`). Pointing at it
peeks at the lines; pressing it opens the whole file beside the conversation;
⌘-pressing it (Ctrl off the Mac) opens it in the person's editor.

- **It is read where the agent works.** A lead's names are read in its task's
  worktrees as they are, uncommitted work included. The coordinator's are read
  on each repository's default branch as this device last fetched it, with
  its lines followed through `git diff` from the commit the branch was at
  when it spoke, so they still point at what it meant. A name in code opens
  the one file that declares it; several give a choice. Only text is shown;
  nothing is kept.
- **Althar never edits.** The person ruled out Althar becoming an editor: no
  file tree, no tabs of files, no editing. The editor is one press away
  (Settings picks which).
- **Files are coloured by Shiki,** its grammars loaded as a language first
  shows, in the kit's syntax inks, which code blocks in messages share.
- **A markdown file opens rendered.** A `.md` or `.markdown` file is a page
  wherever Althar opens a file: the Changes view, and the panel beside the
  conversation. One switch has three ways, M going through them, kept per file:
  Changes, the page with what the task changed marked; Rendered, the page as it
  is now with nothing marked, to read it; and Source, the diff where the task
  changed it (the file's lines where it didn't, or where lines named in it were
  asked for, and as they were said where they were rewritten since). Changes is the default
  where the task changed it; a file it wrote new has nothing to mark, so it is
  Rendered and Source only, and one it deleted Changes and Source only. The page is the kit's
  `Markdown`, as in the thread, with code, tables, task lists and diagrams as
  they are there. A file's HTML is drawn as GitHub draws it, since a README is
  often mostly HTML (a banner's `<picture>`, centred lines, tables of pictures):
  read inertly and drawn from an allow-list of tags and of the attributes that
  set a page out (align, width, spans), never a script, a style, a handler or a
  frame, its links and pictures going the markdown's own way. In what is said in
  a thread, HTML stays words. GitHub's alerts (`> [!NOTE]`) are callouts, and a
  file's headings step down in size, `#` to `###`. Where the task changed it, the page says what: blocks with an
  added line are tinted and carry a `+`, what was taken out is drawn where it
  stood, tinted and carrying a `−`, never a stripe at the edge. This is read from
  the file's whole-file diff, which holds every line of it, so nothing more is
  asked for. The runtime says it is whole (`FileDiff.whole`), since a diff in
  hunks starts at line one too and ends before the file does; a file too long to
  be read whole stays a diff, and going to a finding's note, which sits under a
  line, opens its file as Source. A change to a link's definition (`[guide]: …`)
  marks the blocks that link through it and shows the old line where it stood;
  a markdown file moved with nothing else changed is read as it is and opens as
  a page. A document an agent handed back opens in the side panel the same way:
  Changes, Rendered or Source (what the task changed, as a diff), a link to a
  file opening on top of it; the file is found by its whole
  path where the task works, so a task of several repositories names it, its
  change and what it links to by their repository. A relative image or link is the file's
  neighbour: its path is resolved from the file's folder, an image is read
  from where the thread's agent works (`ReadCode` with `image`, only an image,
  not past 8 MB: a task's from inside its folders as they are, the
  coordinator's from the default branch at the commit its documents are read at) and drawn in place of its words, and
  a link to a file opens it (a file of the change is picked in Changes; another
  opens in the editor; in the panel it opens there). A picture off the machine is
  never fetched: its words stand in.
- **A CSV or TSV reads as a table.** A `.csv` or `.tsv` an agent points at in
  the task's folder (one it only wrote is the task's change, as any file is)
  is a card of its first rows, five of its first six columns, as a small table
  with numbers to the right, and a quiet line under them saying how many more
  there are ("12,475 more rows · 8 more columns"), which keeps its place while
  they are counted so nothing moves. Read in the panel opens it beside the
  conversation as a table that fills the panel and scrolls both ways, its head
  in sight: each column as wide as its longest value in the first hundred rows,
  4 to 40 characters, a longer value cut short and whole on hover, and kept as
  the rest come; a column's values to the right where every one is a number,
  lined up by digit. A cell is read no further than its first 4,096
  characters, which is more than a table shows; Source has it whole.
  Its head says how many rows it has. Its switch, M going through it, is Table
  or Source, the file as written (`ReadCode`, read only once asked for). The
  runtime reads it, never the window (`ReadTable`): a page of 200 rows, or
  fewer where they pass 256 KB, from the byte and line the last one ended at,
  64 KB at a time with a wait between, or as much again as is held where a row
  runs on past it, so a long row is scanned a few times, never once a piece,
  and nothing holds the thread that answers the person. A task whose folder was
  removed has its table read from the commit kept as it went, whole from git
  for each page and each count, then a piece at a time as a file's is: a
  folder removed is rare, and a blob kept between reads would hold up to 16 MB
  in the runtime. A quoted cell may hold the separator, a doubled quote and line
  ends; a BOM is skipped, and a line ends at LF, CRLF or CR. The panel reads the
  next page as the person scrolls within a screen of the end of the rows read,
  and holds 5,000, fewer where it is wide, so no more than 150,000 cells and
  never fewer than a page: past them a quiet line says "The first 5,000 of
  12,480 rows show here.", and the editor has the rest. As the agent changes
  it, what the panel showed stands while it is read again. How many rows it has is counted
  apart, to the file's end (`CountTableRows`), so the first rows never wait on
  it. A file over 16 MB, or one that stops reading as a table (a quote never
  closed, anything but a separator after a closing quote, a NUL), says so
  plainly on its card ("This file stops reading as a table at line 1,204.")
  and in the panel over its source, which the card still opens to; a source
  past 8 MB can't be shown as written either, and says so. Nothing in it is
  edited, sorted or filtered. Anywhere else one opens (a message's file, the
  Changes view, an artifact), the viewer below shows it as the same table; a
  spreadsheet (`.xlsx`) opens there too. The words are the glossary's: rows, not records or lines; its first
  row is its head; Table and Source, as a markdown file's switch says Rendered
  and Source.

### Files show as what they are

A PDF, a Word, Excel or PowerPoint file (`.docx`, `.xlsx`, `.pptx`), a
notebook (`.ipynb`), a picture (SVG, AVIF and HEIC too), a film or a sound
opens in Althar, to look at. The person reads what a task made without
leaving it, and without the app that made it. One viewer (`@althar/ui/files`,
`FileViewer`) shows them wherever one opens: a file an agent hands back, one
sent with a message, the Changes view, an artifact. Which files it shows is one
table (`lib/files/formats.ts`); any other keeps its plain card, which opens it
in its own app.

- **Only to look at.** Nothing is edited, and nothing in a file runs: not a
  macro, a PDF's script or a notebook's cell, whose outputs are those saved in
  it. Open in its app is on the bar where the file is on this computer, and says
  so where nothing opened. An SVG has none: its app is a browser, which would
  run the scripts in it, so its card opens the editor.
- **What each shows.** Pages and slides scroll, zoom and go by number, their
  words found and copied, a slide's notes under it. A workbook has a tab for
  each sheet, its cells selected, copied and found. A film or a sound plays from
  anywhere in it. A locked PDF asks for its password; a locked Office file says
  only its own app can.
- **Before and after.** In the Changes view, a file the task changed shows as it
  is, with Before a press away; one it added or deleted has the one. A file that
  is text too (an SVG, a CSV, a notebook) has its diff as well, M going between
  them as it does for a markdown file.
- **Opening one contacts nobody.** The window's policy holds for what reads a
  file too, faces ship with the app, and a picture or a style a file names on
  the web isn't fetched ([how](../../packages/documents/ARCHITECTURE.md#principles)).
- **Off the window's thread, loaded when first needed.** Each kind's library
  loads as the first file of it opens, in a worker that goes with the file.
  Limits are what a library can hold (256 MB for Word and Excel, 512 MB for
  PowerPoint, 2 GB or 25,000 pages for a PDF), and one passed says so and offers
  the file's own app.
- **Wherever the work is.** The workspace reads a file's bytes 2 MB at a time
  (`ReadFilePiece`), from the task's folder, from git as it was before the
  change (to 64 MB), or from the worker the task runs on, which sends only the
  part asked for. While the task's folder is open on its worker, what the workspace
  has of the file is never shown in its place: one that can't be read says so.
  A worker from before this sends a file whole, to 16 MB, until it is updated.
- **PDF.js for PDF, BetterOffice for Office**, both Apache-2.0, pinned and
  behind `@althar/documents`, so either can be swapped. They add 46.5 MB
  installed and 21.3 MB to the download, and nothing to starting Althar ([what
  was measured](../research/showing-files.md)). HEIC is read by macOS' own
  converter: the libraries for it are LGPL-3.0. On Windows and Linux a HEIC
  photo opens in its own app.

### The workbench

The right side of a conversation is the workbench (`Workbench`): one column
for what opens beside the thread (a lead's document, a file, a web page), one
at a time, beside it and never over it, as wide as the person drags it, its
width kept per kind. It leaves the conversation at least 420 px, or 440 px
beside a web page. What opens from inside it goes on top, with Back. Beside
the board, where there is no room to share, it opens over the board.

## A web page beside the conversation

A task's run always opens beside its conversation, on the workbench: from its
card in the thread, the Running pill, Run's list, and `p`, which also takes it
away. A link in a thread opens there only where it is a local address (http or
https on `localhost`, `*.localhost`, `127.0.0.1` or `[::1]`, any port): what
Althar and its agents build and run here. The web, such as GitHub, Linear or
docs, opens in the person's browser, where they are signed in. Settings ›
Browser can keep every link beside or every link in their browser instead; a
link pressed with a modifier opens a new tab. Agents' page tools drive the
page beside the conversation whatever its address. From
the coordinator's thread, a project's run opens beside the coordinator's
conversation, and the board steps aside. A page starts at half the window.
The person looks at a page *with* the lead, so it belongs beside the lead's
words, not in place of them.

- **Each task and project keeps its own page** while the window is open. A
  document or file takes the workbench and the page waits behind it. Open as
  a tab docks the page into a tab of its own, with its view, history and
  session; Back beside the task returns it.
- **The bar:** back, forward, reload, the address (with a shield that opens
  the page's session facts), Viewport, Comment, Open in your browser, Open as
  a tab, Close. One quiet line under it says when something was refused,
  sent out or asked for, or that the page's run stopped, with what helps
  ([A run that stopped](folders-and-runs.md#where-runs-show)).

### What a page may do

The page is a `WebContentsView` the main process owns, laid over the window
where the window measures. It runs in its owner's own persistent partition:
`persist:task-<id>`, or `persist:project-<id>` beside the coordinator.

- **It can't reach Althar.** It has no preload, sandbox and context isolation
  are on, and Node and the `webview` tag are off. It can't reach Althar's
  bridge, the runtime's port, or anything Althar keeps. Every IPC call about
  pages checks that it comes from Althar's own windows.
- **Only `http:` and `https:` load.** `file:`, `javascript:`, a top-level
  `data:` or `blob:`, `about:` and other apps' schemes are refused, and the
  page stays where it was. Pop-ups open in the same view. Downloads are
  refused, with an offer to download in the person's browser.
- **Sign-ins stay in the person's browser.** A move to Claude's, GitHub's,
  GitLab's or Linear's sign-in, sign-up or app-granting pages goes to the
  person's browser instead, where they are signed in already. Other sign-ins
  (a company's SSO, a dev app's login) happen in the page's own session.
- **Every web permission is refused** (camera, microphone, location,
  notifications, reading the clipboard, devices, the screen, full screen,
  pointer lock), except writing to the clipboard what the person copies. A
  refusal the person would notice is said, with Open in your browser.
- **Cookies are kept as Settings › Browser says.** By default they last until
  the task is done; the other choices are until the page closes, until Althar
  quits, or as long as each site asks. When the runtime says a task is done
  or abandoned, or a project is removed, the page closes and its session is
  cleared; at start, the folders of sessions for work that is over are
  removed.
- **Viewport:** the panel's size, or Desktop, Laptop, Tablet or Phone, laid
  out at that size through the DevTools protocol, with touch and a phone's
  user agent for the last two. The session's user agent is Chrome's own,
  since some sites refuse Electron's.
- Three hidden pages are kept alive; past that the oldest sleeps, and loads
  again where it was. Pages outlive a window that closes or reloads, which
  asks the main process which it still has.
- While one of the window's menus, popovers or dialogs is over a page, the
  window shows a picture of the page in its place, since the native view
  would otherwise draw over them.

### Point and comment

Comment (⌘⇧C, Ctrl+Shift+C) points at the page. The main process injects an
overlay into an isolated world of the page, never the page's own, drawn in a
closed shadow root that takes the pointer, so the page sees no hover or
press. It outlines the element under the pointer; ↑ and ↓ widen and narrow
it, Enter takes it. Pressed, it describes the element (a selector unique to
it, its words, rect, font and colours, the page's size), and the main process
crops the spot. The comment is written in Althar's own window over a picture
of the page, so the page's scripts never see what the person types. It goes
into the composer as a chip beside the person's other attachments, and the
page keeps numbered pins.

Sent, the person's words go first, then each comment: its note, its element
and words, its size, its selector, the page and the size it was made at, and
which attached picture is its crop. The gathering
(`renderer/shared/composer/comments.ts`, the kit's `CommentChip` and `CommentCard`) is
meant for every comment made beside a conversation.

**Not built yet:** comments on a line of the diff (DEV-175), which would use
the same gathering.

### Leads and the coordinator drive the page

The lead of a task, and the coordinator for its project, read and drive the
page beside their conversation: the very page the person looks at, in its
owner's own session. This overturns DEV-83's "agents driving this browser: not
now". They do it **without asking**, even though the page's session may be
signed in to things (a dev app, a company SSO): the notes allow everything by
default, and only what can't be undone asks. A lead's own `screenshot` tool
stays, for a page nobody has open: it draws a URL headless in a fresh session.

- **The tools** are one more part of the shared pool (ADR-097), served to both
  roles: `page_state`, `page_open`, `page_move`, `page_viewport`,
  `page_snapshot`, `page_screenshot`, `page_logs`, `page_click`, `page_hover`,
  `page_type`, `page_press`, `page_scroll`, `page_select`, `page_wait`,
  `page_evaluate` and `page_dialog`. A review's lead and a reviewer don't have
  them.
- **Whose page** is never an argument. The runtime reads it from the session:
  a lead reaches its task's page (`persist:task-<id>`), the coordinator its
  project's (`persist:project-<id>`), and nothing else.
- **The path** is the runtime's tool, then the host's `page` option, then the
  utility process's own channel to the main process, then `pages.ts`. The main
  process answers only the runtime it started, checks every call as it checks
  anything crossing a process, and drives only through `pages.ts`'s own
  functions, as the window does. The window has no channel for it and a page
  has no preload, so nothing but Althar's own processes can reach it.
- **Read.** `page_state` says what is open (address, title, viewport or
  device, whether it is shown beside the conversation, in a tab, waiting out of
  sight, or asleep). `page_snapshot` is the page's accessibility tree with a
  reference on each element (`e12`), built by the overlay's driver in the
  page's isolated world; a reference holds while its element stays on the page,
  and only in the document it was read from: once the page loads again (a dev
  server's reload, a navigation, a page that slept and woke), its old
  references are refused, with words to take a new snapshot.
  `page_screenshot` is the page at its current viewport as it is drawn, the
  same pixels the person sees, its whole length, or one element. `page_logs`
  gives console messages and failed requests since a mark.
- **Drive.** Navigate, back, forward, reload; click, type, press keys, hover,
  scroll and select, by a reference or a selector; wait for words or an
  element; set the viewport to the bar's devices; evaluate script in an
  isolated world of the page (its DOM, none of its scripts' variables), apart
  from the overlay's and never Althar's. Clicks, keys and text go in as real
  input through the debugger, so the page sees what it would from a person,
  and the lead never takes the keyboard from the window. Althar reading the
  page gives it no user gesture: only the lead's own input and script do.
- **Dialogs.** An alert or a confirm the page opens holds everything in it
  until it is answered. The debugger tells of it, so the action that opened it
  ends there and says what it asks, every later call says so at once rather
  than waiting on a page that answers nothing, and `page_dialog` answers it, OK
  or Cancel (Electron answers `prompt()` itself). Electron also shows it on the
  window, as a sheet on a Mac, which the person may answer instead; answered by
  the lead, the sheet goes. A page that asks to stay as the lead leaves it (its
  `beforeunload`, as for something unsaved) is left, and the lead hears it; as
  the person leaves it, it stays the page's to stop.
- **Open and wake.** `page_open` at an address opens a page beside the
  conversation where none is open, as Run's card would, and wakes one that
  went to sleep. The element words are the comment's (`describe`, the
  selector and label the overlay already produces).
- **Every guard holds.** Only `http:` and `https:` load; a sign-in to Claude,
  GitHub, GitLab or Linear goes to the person's browser; no permissions;
  downloads refused. What a guard refuses, the tool tells the lead in words,
  whether the lead asked for it or a click led there.
- **The person sees it, and wins.** While a lead acts, the element is outlined
  and a quiet line under the bar says who is at work there. A click, key or
  scroll the person makes in the page stops the lead's action in flight: the
  page counts the presses, keys and wheel turns it has from real input, and
  the lead's own are known, so any more is the person, in the page and in its
  frames of the same origin (Storybook's preview), a frame that loads another
  document listened to again; a frame of another origin
  can't be listened to. What waited its turn behind the stopped action isn't
  done either. While the person points at the page to comment, the lead's
  actions wait for them, and its reads go on.
- **A call the runtime gave up on** (its agent stopped, or it waited two
  minutes) is said to the main process: what hasn't begun isn't done, and an
  action under way stops at its next step. Every call into the page is
  bounded, so no page holds a lead or the calls behind it.
- **Asleep.** A page an agent works on while no conversation shows it is the
  one hidden last, so the last of the hidden pages put to sleep, and one with
  a call under way isn't. Woken, its log goes on from the mark it had.
- **When it isn't there,** the tool says so: no window of Althar's open,
  Althar quitting, nothing open beside the conversation, a task that is done.
  A call that only asks what is open (`page_state`) still answers.

## The step graph

A task's steps are a face of their own, Graph (`g`), beside Conversation (`c`)
and Outputs (`o`), offered once the task has rounds of work. It shows what the
header's track and the thread can't: a review that found something and was
settled and reviewed again, who did each step, a step waiting, a follow-up
after merge.

- **The runtime says what a task went through** (`ThreadSnapshot.task.graph`):
  each run with its steps in the order they ran, where each step's last try
  stands, its agent and model, and when it started and ended. It is read from
  the store's runs, nodes and tries (`graph.ts`), never stored. Only the
  runtime knows who ran a step or what held it; reading the graph from the
  thread's words broke on every wording change. What is still to come is only
  what the plan has and hasn't started, never guessed.
- **The window adds what each step came to,** from its report, and puts the
  person's waiting calls on the step they hold up
  (`features/task/graph/graph.ts`).
- **The kit's `StepGraph` draws it:** a lane for each agent and model, the
  lead's first and Althar's last; each step a card in the order the steps
  ran; straight lines between lanes; a marker where each round starts. A card
  opens its report, where a stuck step's call or waiting permissions can be
  answered. A marker takes the person to that place in the thread.

**Not built yet:** conflicts and fixing checks as steps. They aren't steps of
the run in the runtime, so they don't show on the graph.

## Files sent with a message

Any file or folder can go with a message, in a task's thread or the
coordinator's. Images go as images to an agent that takes them; anything
else goes as a file chip with its name and size. A message carries at most 10
files and folders, each at most 50 MB (a folder's files together, at most
2,000 of them), and 100 MB in all (`MESSAGE_FILES`).

- **The window never has the path.** The main process measures what is added
  and grants it to the runtime; the window gets the grant, name and size.
- **It is copied where the agent reads,** into
  `.althar/attachments/<message>/` in the folder its agent starts from: a
  task's worktree (or the folder holding several), or the coordinator's
  folder. A `.gitignore` there keeps the copies out of git. The person's file
  is usually in Downloads or on the Desktop, which an agent's sandbox may not
  reach; inside its own folder every agent reads it as it reads the task's
  files. What is copied is counted again as it is copied, and a file that has
  grown past the limits refuses the message.
- **Linked in every turn that delivers it,** as an ACP `resource_link`, which
  every agent can open. A text file of at most 100 KB goes as its words
  instead, to an agent that takes embedded context. No file goes as raw bytes.
- **Recorded with the message,** so the thread shows them after a restart and
  a new agent's brief says where they are. The copies go with the task's
  folder.

A message with files can't go to a task whose folder isn't on this computer
right now; the composer says so.

## Comments on the diff

In a task's diff (Outputs → Review the diff, ⌘D) the person picks a line or a
range, writes about it, gathers several, and Send delivers them to the lead in
one message. Posting them to the code host as a review is not built; the
shape is close enough to a review comment to be mapped later.

- **A comment is a value of its own (`LineComment`):** a file as the Changes
  view names it (the repository's slug first in a task of several), a side
  (`new` for the file as the task has it, `old` for lines the change only took
  out, with `under` the new line they were taken out after), a first and last
  line, the code as it showed (each line unchanged, added or removed) and what
  the person said. `LINE_COMMENTS` limits a message to 30 and a comment to 80
  quoted lines.
- **It rides on a message.** `Send` and `SwitchAgent` take `comments`; no call
  sends them on their own, so a message and its comments are one input and
  one turn. The command's envelope says how many there are, not what they say.
- **The lead reads text.** After the person's words come "N comments on the
  diff:", then each comment's file and lines ("as the file was before the
  change" for a removed line), its code fenced in the file's language, or as a
  diff where a line was taken out, in a fence longer than any run of backticks
  in it, and what the person said. No agent needs to know a new shape, and
  older clients need nothing: the field is optional.
- **The thread shows them on the person's message.** `UserMessageItem`'s
  content has an optional `comments` (`SentLineComment`, the comment with an
  id); the bubble shows each one's excerpt after the words, and an excerpt
  opens the diff at its line.
- **Addressed is worked out, never stored.** The runtime keeps each comment
  with its worktree's tree and HEAD as they were when it was sent.
  `GetLineComments` reads them back with where each one's lines are now,
  carried past what changed since. A comment is `addressed` once a commit
  since it was sent changed its lines, and they are still changed as the
  files are now; what isn't committed doesn't count. One whose lines no longer
  show in the change is listed above its file; one whose worktree is gone has
  no place and is never addressed.

## A diff since you looked

A task's diff is measured from its base unless the person picks otherwise:
**Since the base** (the whole change), **Since you looked** or **Since a
round**. Round 2 or 3 of a task needn't be read whole again to find what the
lead changed for the findings and the person's comments (DEV-332).

- **The choice is the "since" of the line that says how much the diff
  holds:** "12 lines in 3 files since you looked, Tuesday 14:02", a quiet
  menu in the sentence. The files list holds only what changed since, and a
  row under it, "2 more changed earlier", opens the whole change.
- **Every point is a turn's kept files.** Each turn of a task's lead keeps its
  worktrees' files as it starts and as it ends, under private refs, untracked
  files too (`sessions/turns/undo.ts`): what Undo puts back from a message, and
  now what the diff is measured from, so the plan's own turns before the
  person speaks keep them as well. A range's diff goes from that commit to the
  files now, read the same way (`treeOf`), so a line's number is its line in
  the file now, as in the whole change.
- **Since you looked is from the end of the turn that had ended when the
  person last opened the diff** (`SeeTaskDiff`, one row a task in
  `task_diff_seen`): never from the moment they looked, so what a turn under
  way wrote as they looked shows again rather than being taken as read. It is
  offered once something changed since. The look is kept as the diff opens,
  before anything is read, and its keeping answers the look it took the place
  of, in the same write: a turn that ends while the points are read is after
  it, and the view open is measured from that look, whoever opens the diff
  meanwhile. Open or closed, the points, and the file open on one, are read
  again as the task changes and as each turn of its lead starts or ends, which
  may change a file's lines and not its size; a file read from one point is
  never shown under another.
- **A round is named by what it was asked:** the person's first line, with
  how many comments on lines they sent, a review's findings settled, or news.
  Its diff is from the start of its first turn.
- **It never guesses.** A point is offered only where every worktree of the
  task is still there to read and kept its files at that turn, whole, in the
  folder it is in now: a folder of the person's own keeps none, a turn from
  before keeps none, and with one worktree of several gone, none is whole.
  The choice's foot, or a line where there is nothing to choose, says why,
  and a point not offered is refused by the runtime too.
- **Review the diff opens on Since you looked** where a round since the look
  answered a review or the person's comments, its turns all ended (a message
  still queued or a turn still running answered nothing yet), as the points
  read as it opens say, unless the person picked first; a file asked for, or a
  finding's note, opens on the whole change, where it is.
- **Comments work in any range.** A comment is on the file as it is now, so
  one made since a point anchors as on the whole change. Lines only taken out
  are numbered as the file was at the point, not the base, so they aren't
  picked there, and one made on the whole change on such lines sits above
  the file.
- **Instant.** The choice shows in the frame it is picked (`usePress`); Since
  you looked's files come with the points, a round's are read behind it, off
  the thread that answers the person, and a point that can't be read puts
  the choice back with a line.

## Dictation

Dictation is local, always. Speech is turned into text on this machine and
never leaves it: what someone says about their code is as private as the
code. The only thing dictation fetches is its model.

- **The model comes down only when asked for.** The first press of the
  microphone opens a tray that says what dictation needs and how big it is;
  nothing downloads until Download is pressed. The microphone is asked for
  first.
- **One pinned model, checked:** Parakeet TDT 0.6B v3 int8 (about 670 MB),
  each file checked against a SHA-256 in the app (`src/speech/model.ts`). A
  download resumes after a dropped connection and checks there is room first.
  The model is kept in the profile, shared by every window and launch. It
  covers 25 European languages.
- **Its own process.** The main process starts a speech utility process when
  someone dictates or downloads, and stops it after ten minutes idle, so a
  native addon failing can't take agent sessions with it, and its memory
  (about a gigabyte) goes with it.
- **What was said lands at the cursor, never sent.** Escape while listening
  throws it away. Words show faintly about once a second as they are said;
  when the person stops, it is all written down once more, which reads
  better.
- **The project's own names are spelt as its code spells them.** The runtime
  reads the project's multi-part names from git (`GetVocabulary`), and "refund
  ledger dot ts" becomes `RefundLedger.ts` where that file exists. Biasing the
  model itself was tried, and broke the words around the names. The agent is
  told the message was dictated, so it reads past what was misheard.
- **⌘⇧D (Ctrl+Shift+D)** starts and stops it from anywhere in the window;
  held down, letting go stops it. Leaving the composer while it listens keeps
  it listening in a pill that says whose it is. Once written, it goes to the
  thread it was said in, or into the composer on screen.
- **Unless the cursor is in a composer's field, the shortcut is the window's.**
  With it there, the words land in that composer; anywhere else, a composer on
  screen or none (the workspace, a board, the settings, a page, a task's outputs),
  it listens in a thread of its own, carried from the first word, whose pill
  says "Not placed yet". Written, the person places it (the search box in a
  choosing mode: a project, for its coordinator, or a task, an aside among
  them), and it waits in that composer, not sent, marked as dictated; or
  moves it into the composer they are on, or throws it away. What was said and
  not placed is kept, and carried again if the window is closed first. It is also in
  the search's actions with its key, and a page in a tab passes the key on.
  The key is the one the composers already had: it clashes with nothing
  macOS, Windows or Linux set, nor with ⌘D (a task's diff) or ⌘⇧C (a
  comment on a page). Shortcuts are fixed in Althar, so this one is too.

Hosted transcription would be better on accents and noise, but speech would
leave the machine. Windows on Arm has no build yet.

## The system's permissions

Althar uses two of the system's permissions: to show notifications, and the
microphone, for dictation. If either is off, what needs it never arrives and
nothing says why, so each is one quiet line in Settings, in the section it
matters to: there is no page of permissions (DEV-142). Accessibility, screen
recording and full disk access aren't among them.

- **Notifications › Permission.** Neither macOS nor Windows lets an app read
  whether its notifications are allowed, and Electron has no way to ask, so
  Althar hears it from each notification it sends (`main/attention/notify.ts`):
  one the system turns away (Electron's `failed`) means they're off; on a Mac,
  one shown means they're on, since macOS fails every notification it won't
  allow; Windows may fail one after showing it, so there one shown claims
  nothing. Until the first, the line says the system hasn't said, and claims
  nothing. Send a test shows a notification now, with the person's sound,
  though the window is in front; the button says Send another at once, and the
  line follows what the system did with it. Open System Settings (Open
  Settings on Windows) is beside it unless they're on; opening it forgets what
  was heard, since the person may change it there, until the next
  notification.
- **Dictation › Permission.** The microphone's, as the system says it (macOS
  and Windows), read again as the window comes back to the front, as from
  System Settings; Open System Settings beside it where it's off.
- **Linux shows neither.** It has no such setting to read or to open.

The Mac's notification settings could be read from its own preferences file
(`com.apple.ncprefs`), but that file is undocumented and changes between
versions, so Althar doesn't claim what it says. A native check of
`UNUserNotificationCenter`'s settings would know before a notification is
sent, and is the way to a line that does.

## Light and dark

Settings › Appearance offers Light, Dark and Match the system, worded for each
system (Match the Mac, the PC, the computer). It starts at Light; only a
written Match the system follows the system. There is one dark, a warm one.

- **The main process sets Electron's `nativeTheme.themeSource`** from the
  preference. On a Mac and Windows the system's scheme is followed by
  Electron. On Linux the main process follows the desktop's Settings portal
  (`color-scheme`). Every page follows the resulting `prefers-color-scheme`:
  a script in each page's head sets `data-theme` before the first frame. The
  window never reads the preference to theme itself.
- **Dark is a full second set of tokens** (`packages/ui/src/styles/dark.css`).
  Components name roles, never a theme: no CSS module mentions `data-theme`,
  and `packages/ui/tests/tokens.test.ts` keeps it so, along with WCAG AA for
  the pairs that carry meaning. A project's mark keeps its own inks in every
  theme, as an app's icon does.
- **Nothing of the other scheme shows first.** The first window opens once
  the preferences are read, and every window's background is the page's
  shade in its scheme.
- **The tray follows the taskbar or the panel, not the app.**

## The window on each desktop

The window is dressed for the desktop it sits on, decided by Althar, not by a
setting: the person asked that it belong without having to pick. On Linux it
has one bar wherever it can: Althar's own strip, with the window's buttons
drawn at its end (or start) in the desktop's manner, as GNOME's own apps
have it, on KDE and every other stacking desktop too. The person asked for
this over the window manager's title bar above Althar's strip, for a more
unified look. The main process reads the desktop (`main/windows/desktop.ts`,
`main/windows/desktopChrome.ts`) from the environment, the Settings portal, D-Bus,
gsettings, the desktop's config files and, on X11, the window manager's name
and what it supports. The only programs it ever runs are `gdbus`, `xprop`
and `gsettings`, with a timeout and no shell. Desktop programs
(`plasmashell`, `kreadconfig6`) crash without a display or open dialogs, so a
test holds the list.

| Desktop | Frame | Althar's buttons | Side and order out of the box | Its own setting, read from |
| --- | --- | --- | --- | --- |
| macOS | inset title bar | none: the system's traffic lights | left | |
| Windows | frameless | Windows' manner, the bar's full height | right: minimize, maximize, close | |
| A tiling window manager | frameless | none | | |
| GNOME and its remixes (Ubuntu, Pop, Zorin) | frameless | GNOME's | right: close | `org.gnome.desktop.wm.preferences button-layout`, through the portal, else gsettings |
| Budgie | frameless | GNOME's, plain | right: minimize, maximize, close | the same key |
| Pantheon | frameless | GNOME's, plain | close left, maximize right | the same key |
| Unity | frameless | GNOME's, plain | left: close, minimize, maximize | the same key |
| KDE Plasma | frameless | KDE's | right: minimize, maximize, close | kwinrc `ButtonsOnLeft`, `ButtonsOnRight` |
| LXQt | frameless | KDE's | right: minimize, maximize, close | Openbox's `lxqt-rc.xml` on X11, or kwinrc where KWin runs |
| Deepin | frameless | KDE's | right: minimize, maximize, close | |
| Cinnamon | frameless | GNOME's, plain | right: minimize, maximize, close | `org.cinnamon.desktop.wm.preferences button-layout` |
| MATE | frameless | GNOME's, plain | right: minimize, maximize, close | `org.mate.Marco.general button-layout` |
| Xfce | frameless | GNOME's, plain | right: minimize, maximize, close | xfwm4's xfconf file, `button_layout` |
| LXDE, Openbox | frameless | GNOME's, plain | right: minimize, maximize, close | Openbox's `lxde-rc.xml` or `rc.xml`, `titleLayout` |
| COSMIC | frameless | GNOME's, plain | right: minimize, maximize, close | its toolkit's `show_minimize`, `show_maximize` |
| labwc | frameless | GNOME's, plain | right: minimize, maximize, close | `rc.xml`, `<titlebar><layout>` |
| Wayfire | frameless | GNOME's, plain | right: minimize, maximize, close | `wayfire.ini`, `[decoration] button_order` |
| Another stacking window manager, or none known | frameless | GNOME's, plain | right: minimize, maximize, close | where its window manager is one above, there |
| An X11 window manager that can't move a window on its asking | the window manager's | none | | |
| KWin, Xfwm4, Marco or Muffin with a title bar double-click set to other than maximize | the window manager's | none | | kwinrc `TitlebarDoubleClickCommand`, xfwm4's `double_click_action`, `action-double-click-titlebar` |

- **The system's frame stays in two cases only.** First, an X11 window
  manager that can't move a window on its asking: one that doesn't list
  `_NET_WM_MOVERESIZE` in `_NET_SUPPORTED`, or one from before EWMH, known by
  its marks on the root window (Motif's `_MOTIF_WM_INFO`, GNOME 1's
  `_WIN_SUPPORTING_WM_CHECK`, Window Maker's, CDE's). A frameless window is
  moved and resized by asking the window manager to do it, and such a one
  wouldn't, so the window could be neither dragged nor resized. Every Wayland
  compositor does it (`xdg_toplevel.move` and `resize` are xdg-shell's own),
  and so do all the X11 window managers named above. A display with no
  window manager and no such marks stays frameless: either there is none,
  with no frame to draw, or it is one like twm, which frames every window
  whatever it asks, so the window still moves by that frame. Second, a
  window manager whose title bar double-click the person set to something
  other than maximize (shade, minimize, lower, nothing): Chromium's frameless
  bar can only maximize, by GTK's setting, which KDE doesn't sync, so the
  window manager's frame keeps the person's choice. It is read where the
  window manager keeps it: KWin's kwinrc, Xfwm4's xfconf file, Marco's and
  Muffin's gsettings keys. GNOME's key is the one Chromium follows.
  Openbox's, labwc's, Wayfire's and COSMIC's aren't read, and their default
  (maximize) stands.
- **What the frame gave, the strip gives:** its empty stretches drag the
  window, through the window manager; a double-click there maximizes and
  restores (Chromium does it, by GTK's titlebar setting); the window resizes
  from a few pixels inside its edges (Electron's frameless border); and the
  buttons are real, named buttons reached by keyboard. The window manager's
  right-click window menu isn't there yet: Electron doesn't ask for it on
  Linux.
- **The buttons go where the desktop puts them:** its own setting where it
  can be read, its own default where it can't, never a generic set. The
  setting is read where the window manager that runs keeps it, so Xfce on
  Mutter reads GNOME's key, LXQt on KWin kwinrc. A setting kept by a desktop
  other than the one running (GNOME's key on Xfce, which the portal also
  answers) is passed over. The first window waits for these quick reads.
- **The frame is decided as the first window opens,** since Electron fixes
  it then, so the first window waits for what it hangs on: on X11 xprop's
  word on the window manager, past the launch's usual wait if need be, up to
  xprop's own timeouts (a live display answers at once); and the
  double-click setting beside the button layout. Where xprop can't answer
  (not installed, or the display not answering), what was cached of this
  desktop decides, and else the desktop's name: every stacking window
  manager it names moves a frameless window. The slow reads (GNOME
  Shell's version, KDE's decoration) don't hold the launch: what they found
  last time is cached in the profile (`window-chrome.json`) for the same
  desktop, and what X11 says now replaces what was cached of it.
- **The buttons are Althar's own drawing** (`WindowButtons`), in each
  desktop's manner, never its artwork. Each is a real, named button reached
  by keyboard, its glyph always shown.
- **The accent is a setting** (Settings › Appearance › Accent colour,
  Althar's violet by default). Set to the system's, it takes the nearest
  shade that keeps WCAG contrast in each use and scheme; where none would,
  Althar keeps its own and says why.

**Not built yet:** Windows' own caption buttons (`titleBarOverlay`), left
until the build is checked on a real Windows machine. The window manager's
right-click menu on the strip, on Linux.

## Motion

Motion is one system, named by what happens, in CSS and the browser's own
animations, with no library. The person picked the crafted direction, with
springs, across the whole app: motion with a purpose, fast, and never in the
way of what is done often. The tokens and their values are in
[DESIGN.md § Motion](../../DESIGN.md#motion).

- **What arrives or goes** uses `--enter` and `--exit` (exits quicker);
  **what moves** uses `--move`, a spring; a selection moving between choices
  uses `--slide`. The springs are sampled as CSS `linear()` curves
  (`lib/motion/spring.ts`), with the same values in `lib/motion/motion.ts` for script.
- **Overlays grow from what opened them,** and dialogs from their middle. The
  search palette, opened by key many times a day, is there at once, and so
  is each list a key brings. Only what keeps its identity across a step
  glides (the chosen row's name into the field's chip and back, the box's
  height, the highlight), with nothing real hidden meanwhile; neither typing
  nor navigation waits on motion.
- **Lists move as a whole** (`ListMotion`): an item keyed by `data-move`
  slides when its place changes, and a board card that changes lanes travels
  there as a copy above the board. The board, Home's calls, the tabs and the
  composer's attachments use it. The board moves a card as soon as the
  runtime admits its work, including while the pointer rests in a lane.
- **What lands in a thread rises into its place** (`useArrivals`), but not as
  the thread opens, not many at once, and not streaming words.
- **Still, on purpose:** switching tabs, projects and rooms, opening Home or
  a task, anything done by key, and anything that repeats.
- **Reduced motion:** nothing travels, grows or slides; lists only fade.

## Undo from a task message

A delivered task message with a complete checkpoint offers **Undo from here**. The person confirms the prompt and the scope: that message and everything after it leave the conversation, and the files touched by those turns return to their contents before the first turn. Prompts and attachments return beside any unsent draft. Messages delivered together are one turn, so the action belongs to the first message of that batch.

- File boundaries are captured immediately before delivery and after the turn ends, including shell writes, untracked files and commits. Private Git refs keep those trees without moving HEAD, a branch or the person's index. Ignored files and external actions are outside this boundary. Existing commits stay in history; restored contents appear as local changes.
- Undo needs the task's own worktrees, with its plan, helpers and background commands stopped. Local checkouts, shared folders and turns without complete checkpoints do not support it. All folders are checked before any file changes. Overlapping later edits, affected staged files, a moved folder or branch, links and submodules refuse the entire undo. Unrelated manual edits, including those between turns, stay.
- A prepared recovery journal and private recovery refs precede file writes. Conversation changes, the command receipt and the completed journal commit together. An interrupted attempt restores its saved originals before another session starts; recovery preserves unexpected later manual edits and stays pending for an explicit retry.
- Undone items and deliveries remain as audit records, omitted from the visible transcript, search and future agent context. The idle provider session ends; the next message starts a fresh session with the retained transcript. A conversation version makes every window discard removed pages and streamed content. Retrying a successful command reads its original receipt.

[The T3 and Paradev research](../research/chat-turn-undo.md) informed the worktree boundary, selective file checks and prompt restoration. Althar refuses a conflicting restore as a whole, so the conversation and files cannot silently diverge through a partial undo. There is no redo control in this slice; recovery refs support interrupted operations rather than a second conversation branch.

## Althar's own tab

After an update, what changed shows in the window, not only on the site.
Althar has a tab of its own beside the workspace's, kept like a project's, with
two views: What's new and Coming next (`/althar`, `features/news`).

- **It arrives quietly.** The window opens where it was. Althar's tab has a
  quiet dot (the kit's "something new there", not the violet of what waits on
  the person) until it's opened or closed. Nothing opens by itself, and a
  first launch has no news: what runs is what has been seen. A build whose
  version has no notes of its own (one between releases) has none either.
- **Closed, it stays closed until the next update with news** brings it back,
  with its dot. The version line in the quick settings' foot and in About
  Althar opens it in the window, and is the way back in between.
- **What's new reads the site's notes**, bundled as the app is built (the
  site's `changelog.ts` and its highlights, through `@althar/site`), so the
  page is there offline and at once, and the notes are written once. It leads
  with the release's highlight, drawn where the app has a picture for it,
  then the features the app draws a tile for (by how their line starts; a
  release with none shows its first named ones), what feels better, where to
  follow Althar, and every release a fold away, those new to the person said
  so. The version the person updated from is kept with what they've seen.
- **Coming next is the roadmap, to shape.** The site's `ROADMAP`, what's being
  built first and largest, each with a way to say what you'd need from it (a
  new GitHub issue, its name filled in) and where to say what's missing. No
  votes yet: a vote needs somewhere to be kept. When there are, they can be
  reactions on an issue per item, read from GitHub and added with the GitHub
  sign-in Althar already has, with nothing of Althar's own to run.

## Commands in the composer

A slash at the start of a composer opens its commands on the composer's top edge, joined to it as dictation's tray is, with each command saying where it stands now: the goal's state, the model and effort, how full the context is. Typing narrows them; the arrows move, Tab takes one into the field, Enter takes it, and Escape shuts them, the field keeping the focus throughout (a combobox over the list, as the search palette's). A command that takes nothing (`/compact`, `/ship`) is done as it is picked. One that takes something opens into what it acts on: `/goal` shows the goal itself (its objective, its turns, its last progress), then what can be done to it (pause or resume, edit, clear), and the last row says what Enter will do with what is written ("Set the goal", "Replace the goal"). In the field the command reads in cobalt, Althar's colour, since what is done is Althar's and not said to the agent, and what it takes is written ahead of the caret in grey. While `/goal` is open the goal's own line over the composer steps aside, so it isn't shown twice.

Each screen offers what it can already do with a press, at the moment, and does it as that press does: nothing new happens through a command that couldn't happen without it. A task's composer (an aside's and an artifact's chat are tasks) offers `/goal`, `/model`, `/compact`, `/interrupt` while its lead works, `/ship` while it is held for Ship, `/done` and `/keep` where it finished, `/change` where it can be made one, `/board` or `/scratch` for a chat, `/run` where it has a worktree, and `/rename`. The coordinator's offers `/aside` (its words the aside's first), `/model`, `/compact`, `/interrupt`, `/clear`, and `/goal`, which says the objective to the coordinator for a task toward it ([A goal is a task's](coordinator.md#a-goal-is-a-tasks)). A slash that names none of them is sent as words, as is any slash inside ordinary words. The kit's `Composer` takes the commands as data (`commands`), and draws, filters and does them; the screens build them (`shared/composer/composerCommands.ts`).

## Workspaces in one window

A person with several workspaces (this computer, another computer, a server, a
WSL distro) moves between them in the window they're in, rather than in a
window for each. Projects in Althar Cloud aren't one more workspace here: the
window reaches them through Althar Cloud, an organization at a time
([the shape](../plans/shape.md)). The person found a window per workspace a poor
way to work and asked to swap in place. Of three directions prototyped
(switching the window, Home as every workspace's, one window holding every workspace),
they picked switching the window, with what waits in the other workspaces said on
Home.

- **The workspace leads the bar.** Where the window has another workspace to go to, the
  workspace it's on is the first thing in its bar, before its tabs: its glyph and
  name, a dropped connection said in it with Reconnect beside it, and a violet
  dot while something waits on the person in another workspace. With one workspace the
  bar is as before, the plug at its end for connecting the first.
- **Its menu goes to another workspace where the window is.** The menu (Computers,
  ⌘⇧H or Ctrl+Shift+H) lists every workspace with how many calls wait there, else
  how many tasks run there, else when it was last opened. Picking one shows
  at once: the menu closes and the chip names where the window is going
  until the workspace's window has come.
- **Each workspace keeps its own window underneath.** The workspace's window takes the
  place of the one the person was in, at its size and where it was,
  maximized or full screen as it was, and the window it was on is parked:
  hidden, still on its home and connected, its tabs, drafts and scroll as they
  were, so going back is as quick. Each workspace keeps its storage partition,
  connection and cache apart, as before; one page holding every workspace would
  have had to give that up. Closing the window closes every workspace parked
  behind it; a workspace's window that can't connect offers Go back instead, which
  gives the place back to the window it came from. A workspace's new window takes
  the place once it has drawn, so the place never shows an empty page, and
  only while it's still the person's latest pick there: one overtaken by a
  quicker pick waits parked, drawn, and Go back returns to where the person
  was, never to a workspace they didn't stay on. On macOS, a window taking a
  full-screen window's place goes full screen, and the one it replaced leaves
  full screen before it hides, as a hidden window can't leave its own space,
  unless the person has come back to it by then.
- **Two side by side is still a press away.** Picked with ⌘, Ctrl or Shift
  held, or with Open in a new window in Manage workspaces, a workspace opens in a window
  of its own beside this one.
- **What waits elsewhere is on Home.** Over Home, a line names each other workspace
  where something waits on the person, with how many, each a press from going
  there. The counts are what main hears from the windows on those workspaces,
  parked ones included, so a workspace no window is on says nothing until it's
  opened.
- **Connecting a workspace goes there.** Connecting or pairing a workspace from a window
  takes that window to it, on its welcome.
- **A notification goes where its thread is.** One on this computer's thread
  brings a window on this computer forward, a parked one taking its place
  back; one on a workspace's thread, that workspace's. A second launch of Althar brings
  forward the window as it is, on whichever workspace it's on.

## A WSL distro is a workspace

On Windows, people keep their code in a Linux distro under WSL. Run from Windows, through `\\wsl.localhost\…`, its git, tasks and terminals cross a file share many times slower than the distro's own disk, and its tools are the wrong ones. VS Code solves this by running a server of its own inside the distro. Althar has that shape already: a workspace is a runtime on another machine, opened in a window of its own. So a distro is a workspace, set up and connected through wsl.exe rather than OpenSSH. Its runtime runs in Linux, beside the code, and the window is Windows' own. Of four directions prototyped from the app's code (a way to connect, a distro offered in the bar, the folder saying where it is, and a distro offered on the first screen), the person picked two together: a way to connect, and the folder saying where it is.

- **WSL is a way to connect, and the easiest where it can be.** On a PC, Connect a workspace offers WSL first, tagged Easiest when a distro can be a workspace, and chosen until the person chooses otherwise. Its form lists the distros, with WSL's default picked. A stopped distro says it will be started, a distro on WSL 1 shows the command that moves it to WSL 2, and a distro that's a workspace already can't be picked. Setting it up runs the steps a server's setup runs, with the distro's own words. Done, Open takes the window to the distro's. Where WSL has no distro, or isn't installed, the form gives the command that installs it, and Look again.
- **The folder says where it is.** A folder picked or dropped on New project that is in a distro (`\\wsl.localhost\<distro>\…`, or `\\wsl$\…`) says "Make it a project in <distro>". The offer sets the distro up in its place, or opens it if it's a workspace already, and the distro's window opens on New project with that folder picked. "Keep it on this PC" takes the folder through the file share as before, because a WSL folder could already be a project here, and taking that away would break it.
- **Althar does what a server's administrator would.** WSL gives root without a password, so the person isn't asked to run commands by hand. A distro whose default user is root gets a user of Althar's own, `althar`, as a server's root login does. A distro without systemd shows Turn on systemd, which writes `/etc/wsl.conf` and restarts the distro. Althar does that only when the person presses it, because restarting stops what runs there.
- **The host is fetched in the distro, not shipped in the installer.** The distro downloads the signed release, as a server does. Where it can't, the desktop fetches it, checks it and copies it in through `/mnt` without asking. Bundling the host would have made every Windows download larger for the few people with WSL. It would also have tied the distro's host to the app's version, which updates separately everywhere else.
- **It runs while Althar is open.** WSL stops a distro soon after its last process ends, and the workspace's tasks with it. Althar keeps each distro with a workspace running while it's open. It starts a distro only when the person does something there.
- **It is saved apart.** A WSL workspace is kept under its own key in homes.json, so a release that knows none passes it by rather than refusing the file.

## A link drafts a task

A link can open Althar on a project with a task written in its composer, waiting for the person to send it: from an issue, a README, a chat or a script, `althar://new?project=acme/api&text=Fix%20the%20flaky%20checkout%20test`. It is the phone app's scheme and shape, but the phone doesn't follow all of it yet: its `/new` screen reads only `project`, and only as an id, so a link by id opens its new task on that project, while the link's words, and a project named by its repository, wait for the phone to read the link with `draftLinkIn` and ask `FindProjects` as the desktop does.

- **The project is named by its id or by a repository's path on its code host.** `project=proj_…` is what Althar's own links give, as the phone's do. `project=acme/api`, `github.com/acme/api`, or its address there is what a person writing a link knows. The workspace finds it (`FindProjects`, `read/queries/links.ts`) by the remotes it keeps for each repository, the project's own and a fork's, in any case, and on the host where the link names one. A folder's name or a project's name is never enough: two checkouts of one repository are two projects, and a name says nothing outside this computer. Where the repository is in several projects, the window asks which, newest first.
- **A link only drafts.** It comes from anywhere, so nothing in it is sent, started or changed: its words go under what the project's composer already holds, a blank line between, never over it, and once where the same link is opened again; the project opens on its coordinator's conversation, over any aside open there, with the composer taking the focus and the window brought forward. The person reads it and sends it, or doesn't. A link with no words just opens the project.
- **Main reads it, the window follows it.** Main reads the link as it reads anything from outside (contracts' `draftLinkIn`): only `althar://new`, its text at most 8,000 characters and the whole link at most 128 KB, invisible formatting characters (bidirectional overrides, zero-width spaces) taken out of its text and its project, and hands the window a plain draft, or why it can't be followed. A longer task is refused, not cut short: half a request drafted reads as the whole. So is a task that starts as a composer's command does (`/model haiku`, `/clear`, a lone `/word`), which Enter would do rather than send; a path that only starts with a slash (`/api/users returns 500`) is words. The window says each refusal over itself in plain words: a project Althar hasn't, with New project; a link that names no project, says too much or starts with a command; or that Althar couldn't look, with Try again, the dialog staying up, Try again busy, while it looks again.
- **On every desktop, running or not.** macOS hands a link to the app (`open-url`), as it starts too; Windows and Linux start Althar with it among its arguments, or hand a second launch's to the first (`second-instance`). Links that come as Althar starts wait for its first window. The Mac app's Info.plist and the Linux packages' desktop files name the scheme as they are built (`protocols` in `scripts/package.ts`, `MimeType` in the Flatpak's desktop file); Windows' installer names it as Althar installs and takes it away as it uninstalls (`resources/installer.nsh`), and the packaged app names it too as it starts, for an install from before. The phone's pairing link (`althar://pair`) isn't one of these: handed to Althar, by a second launch or by macOS, it only brings the window forward.

## Changes

- 8 Nov 2026: written from the ADRs under Replaces.
- 8 Nov 2026: what stands open after a turn folds carries everything the person needs, never "see above" (#699).
- 8 Nov 2026: comments on lines of the diff go to the lead with their file, lines and code, and show addressed once a commit changes their lines (DEV-175).
- 10 Nov 2026: a thread marks a new change as a stamped row of its own; the board keeps chats on Scratch behind one chip; the plan card's kicker names its preset; the header's parts move a task, point it elsewhere, run a review's code and stop a helper ([tasks](tasks.md#changing-parts)).
- 10 Nov 2026: Scratch is a shelf of its own, by each chat's latest exchange, with Clear; the board card says one sentence across a task's changes with a mark for each; Shipped, Merged and Helper rows in the thread, a helper's opening in place to its work, and helpers' lanes on the Graph face; the plan card's preset picks another; Settings edits presets ([tasks](tasks.md#asides)).
- 11 Nov 2026: asides over the coordinator's conversation replace Scratch's chip beside it; the chip stays with the board alone ([tasks](tasks.md#asides)).
- 13 Nov 2026: the cache is patched by what the person does, at once, and held until a read confirms it ([foundations § The UI is instant](foundations.md#the-ui-is-instant)); it used to say the cache was never patched.
- 14 Nov 2026: markdown files open rendered, with what the task changed marked, and Source a key away ([Code beside the conversation](#code-beside-the-conversation)).
- 14 Nov 2026: one bar on every Linux desktop but a tiling one, KDE and the other frame-drawing desktops included, with the buttons where each desktop puts them; the system's frame only where an X11 window manager can't move a frameless window ([The window on each desktop](#the-window-on-each-desktop)).
- 22 Nov 2026: Althar's own tab shows what's new after an update, and what's coming next, from the site's notes and roadmap; the version line opens it in the window ([Althar's own tab](#althars-own-tab)).
- 23 Nov 2026: a slash in a composer opens its commands on the composer's edge, each with where it stands, `/goal` opening into the goal itself; a task's and the coordinator's composers offer what each can do now ([Commands in the composer](#commands-in-the-composer)).
- 24 Nov 2026: `/goal` in the coordinator's composer says the objective to the coordinator, which plans a task toward it with the goal on it.
- 7 Dec 2026: workspaces switch in place: the workspace a window is on leads its bar, its menu takes the window to another workspace where it is, each workspace's window parked behind the one shown, and Home names the other workspaces where something waits ([Workspaces in one window](#workspaces-in-one-window)).
- 7 Dec 2026: an `althar://new` link opens Althar on a project, named by its id or a repository's path, with a task drafted under what its composer holds, sent by no one but the person; a project Althar hasn't, or a link it can't follow, a command among them, is said over the window ([A link drafts a task](#a-link-drafts-a-task), DEV-287).
- 7 Dec 2026: a CSV or TSV a task hands back reads as a table: its first rows on its card, the whole of it beside the conversation a page at a time, its source a key away, and plainly where it doesn't read as one ([Code beside the conversation](#code-beside-the-conversation), DEV-317).
- 7 Dec 2026: a folder that was a removed project brings that project back as it was, the new project's tab saying so before Create and its conversation after, rather than making a new one ([A new project](#a-new-project), DEV-108).
- 11 Dec 2026: the workspace asks first: a composer in its middle with ideas of what to ask that morph now and again, a place picker sending to a project's coordinator or starting a chat with no project, and the chats at its side, pinned, archived, and opened in place under a bar with the way back workspace, the chat's title and its options ([The workspace](#the-workspace)).
- 14 Dec 2026: a task's diff is measured since the person looked, or since a round, as well as since its base, from the files each turn of its lead keeps ([A diff since you looked](#a-diff-since-you-looked), DEV-332).
- 16 Dec 2026: PDF, Word, Excel and PowerPoint files, notebooks, film, sound, and SVG, AVIF and HEIC pictures show in Althar, the same wherever one opens, with before and after in Changes; a CSV or TSV shows as a table in those places too, and a spreadsheet is no longer a file like any other ([Files show as what they are](#files-show-as-what-they-are)).
- 19 Dec 2026: Settings › Notifications says whether the system shows Althar's notifications, as far as a notification has said, with a test and the way to the system's settings; the microphone's permission under Dictation is read again as the window comes back; Linux, which has neither, shows no line for either ([The system's permissions](#the-systems-permissions), DEV-142).
