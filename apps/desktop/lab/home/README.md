# The home lab

A prototype: ten directions for Althar's home, side by side on one live page, against today's. It's the whole desktop
app (its router, tabs and screens, the real kit) on made-up data with no runtime, with a few **seams** in the source as
it is served (`vite.config.ts`): the home's `<Home>` is drawn through the lab, a This Mac chat's agent signs as itself,
and C puts Ask in the window's bar. A seam names the words it replaces and fails loudly once they're gone. Nothing
outside `lab/home` changes.

```bash
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/home/vite.config.ts   # http://localhost:6197
node lab/home/shoot.mjs            # every shot, light and dark, at 1×, into lab/home/shots (git-ignored); outside a sandbox
```

In Althar it's kept as the run **Home lab**.

## The bar along the bottom

- **0** is today's home. **A–C** are a chat bound to no project; **D–F** a home with more use to it; **G–J** the bolder
  round, made to be looked at.
- **Q** empties what needs you (the home at rest), **N** narrows the window to the app's narrowest, **T** turns it dark.
- The address picks too, for a screenshot: `?d=c&quiet=1&dark=1`, `&to=/projects/p_althar` for any place in the window,
  `&shot=1` to stop motion.

## A chat on no project

Each chat is a task on Scratch, as an aside is, but on This Mac rather than in a project: its thread is drawn by the
window's real conversation (TaskView in its aside form), its composer and model picker the real ones, and its agent
signs as itself (Claude Opus 5.5), not as a coordinator. The lab answers what's asked with a few scripts, picked by the
words: **what space can we free up** (then **yes**), **what's on port 6196**, **why is my Mac slow**. Each runs its
commands, folded under "Worked for…", then answers.

- **A · Ask**: the chat path, taken plainly. The middle opens on a composer; what needs you is under it; the chats sit
  beside the projects, the latest first, until a week passes with nothing said in one. One open takes the middle, with
  Make it a task (into a project) and Clear over its composer. The closest to a ChatGPT: a composer and a list.
- **B · Scratch**: what a project's conversation already has, given to the home. Today's home, unchanged, with the
  asides bar over its middle: Home first, then each chat as a pill, + for a new one, × to throw one away, older ones
  under the bar's search. No list or page of chats.
- **C · Drop-down**: a chat isn't a place. Ask sits beside This Mac in the window's bar, on every screen (⇧⌘A, Ctrl+Shift+A);
  it drops a composer, which grows into the chat once something is asked. There is only ever one: New chat throws it
  away. Shut while its agent works, Ask keeps a still dot; an answer not read yet marks it. The home is today's.

## A home with more use

Each keeps what needs you first, as today's lines, and the projects at the side.

- **D · The day**: the home as today's page. Its title is the day; then what needs you, what's at work now (when it
  started, its step), what's due later (an automation's run, a hold that ends, a task waiting for another to merge),
  and what happened earlier, every line open, its time down the left.
- **E · Start**: the home as where work begins. One composer, and beside its model where it goes: a project, whose
  coordinator takes it (the window goes to its conversation, the words sent), or This Mac, a chat that opens here.
  Under what needs you, what's ready to start across projects: issues assigned to you, a plan you held, a task kept
  for later, each started with one press.
- **F · This Mac**: the home is named for the computer, so it's about the computer. What's at work on it (each agent,
  its task, how much CPU and memory it takes; a worker's apart), what runs on it that someone started (a dev server,
  Storybook, a lab: its address, Open and Stop on hover), and the room left, with what Althar can give back, each a
  Clear. Rows, never tiles; the one bar is the disk's.

## Bolder

Four that go further, each a picture of the work as much as a list of it. They draw from the whole day
(`directions/day.ts`): every task of today, merged ones too, each step with its agent and when.

- **G · Sky**: everything at once, as a night sky. Each project a constellation, its tasks its stars: what an agent is
  at now cobalt and twinkling, what needs you violet and ringed with its call beside it (answered there), what merged
  today bright white, what settled before fainter with age. A star that moved since you looked trails a tail. Althar's
  light stands on the horizon; in light, the same sky is a printed star chart.
- **H · Front page**: the home as the evening's paper, written by your coordinators from what happened since you
  looked. What needs you is the lead, its call answered in the story; what's ready to merge stands beside it with the
  picture its task handed in, printed in halftone as Althar's mark is (`h/Halftone.tsx`, from the app's real load
  popover). Under the fold a column per project; in the margin, this Mac and what's due tonight. A serif for what is
  written, which the kit doesn't have: the system's Iowan Old Style.
- **I · Instruments**: a chat about this Mac that answers with a picture as well as words. Ask what space can go and the
  disk draws itself ring by ring as each command comes back, what can go lit in cobalt; tick what goes and Clear says
  yes in the chat, each slice closing as its removal comes back. Ask why it's slow and the processes stand as discs,
  the cause ringed in violet with the one press that deals with it. Its agent answers briefly, since the picture says
  the rest. At rest: this Mac's three gauges, each the way into its chat, over Althar's light, and this week's chats
  fading as they near the day they clear.
- **J · River**: the day as each project's main, with the tasks that branch off it and flow back when they merge. Each
  step in the project's ink, the one at work in cobalt up to the now line, and past it what each is doing; a call ends
  its line in violet, answered there. The hours since you looked are shaded; ahead, an automation's run and a task
  that starts once another merges (merge #1497 and it starts). A narrower window shows fewer hours past, never fewer
  ahead.

## What's the lab's own

- The data is made up (`world.ts`, `directions/extra.ts`, `directions/day.ts`): three projects, a call and a ready
  change waiting, four tasks at work, six things since you looked, three earlier chats, the day's merged work.
- H's two pictures (`directions/h/*.png`) are crops of the lab itself: the app's load popover and the window's bar.
- The chats' answers are scripts (`directions/chats/engine.ts`); anything else asked gets a line saying so.
- E's Start, F's Stop and Clear, the calls answered in G, H and J, and Make it a task change only the page. E's
  message to a project lands in its coordinator's conversation with a canned reply.
- F's and I's CPU and memory, the runs and the disk are made up; nothing reads the Mac.
