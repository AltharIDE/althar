# The home lab

A prototype: Althar's home with a chat bound to no project, side by side on one live page, against today's. A is the
baseline; B–D are three takes on it, each with its own idea of what the chat on the home is for. It's the whole desktop app (its router, tabs and screens,
the real kit) on made-up data with no runtime, with two **seams** in the source as it is served (`vite.config.ts`): the
home's `<Home>` is drawn through the lab, and a This Mac chat's agent signs as itself. A seam names the words it
replaces and fails loudly once they're gone. Nothing outside `lab/home` changes.

```bash
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/home/vite.config.ts   # http://localhost:6197
node lab/home/shoot.mjs            # every shot, light and dark, at 1×, into lab/home/shots (git-ignored); outside a sandbox
```

In Althar it's kept as the run **Home lab**.

## The bar along the bottom

- **0** is today's home, **A** the baseline, **E** the next step from it with **F–Z** what could stand over its
  composer, **B–D** the takes on A. In E's group and the takes', each shows its name once picked, and on hover.
- **Q** empties what needs you (the home at rest), **N** narrows the window to the app's narrowest, **T** turns it dark.
- The address picks too, for a screenshot: `?d=c&quiet=1&dark=1`, `&to=/projects/p_althar` for any place in the window,
  `&shot=1` to stop motion.

## A chat on no project

Each chat is a task on Scratch, as an aside is, but on This Mac rather than in a project: its thread is drawn by the
window's real conversation (TaskView in its aside form), its composer and model picker the real ones, and its agent
signs as itself (Claude Opus 5.5), not as a coordinator. The lab answers what's asked with a few scripts, picked by the
words: **what space can we free up** (then **yes**), **what's on port 6196** (then **stop it**), **why is my Mac slow**
(then **yes**). Each runs its commands, folded under "Worked for…", then answers, and says what it came to (a figure,
a line, the step it offers next) for D. A chat clears itself after a week with nothing said in it; Make it a
task moves it into a project, and Clear throws it away now.

- **A · Ask**, the baseline: today's home, with a composer opening its middle and what needs you under it. The chats
  sit under the projects at the side, the latest first. One open takes the middle, with Make it a task and Clear over
  its composer.
- **E · Centred**, the next step from A: the composer stands in the middle of the home with what needs you under it,
  and Althar's light (the kit's `Light`, as the launch and the home at rest have it) stands at the foot of the middle.
  The composer's lower row says where what's asked goes before who answers it: **No project**, a chat on This Mac that
  clears itself after a week, or a project, where it starts as a task there (the side says so, and it leaves This
  Mac's chats). The chats stay beside the projects, as A's.
- **F–K**, over E's composer, which stays where it is so only what's over it changes: **F** a greeting by the time of
  day; **G** Althar's mark; **H** the mark printed as the launch sets it, coming up dot by dot in its breathing halo;
  **I** the mark and the greeting on one line; **J** "Ask Althar to …", its end changing every few seconds and
  offered to the composer as its suggestion, for Tab to take; **K** the mark, its cobalt point breathing while agents
  are at work, and how many.
- **L–S**, more over E's composer: **L** where it goes, as places to press, This Mac and each project with what's at
  work there (the composer's picker follows); **M** starters, the familiar row of asks that start a chat at once;
  **O** a sentence saying where work stands, the projects' marks in it, ending on the mark's cobalt point; **P** the
  greeting printed in dots as the launch prints the mark, coming up letter by letter, its full stop the cobalt point;
  **R** the mark sending out rings of dots, slowly; **S** Althar's light rising from behind the composer, as from a
  horizon, in place of the light at the foot. (Q, N and T stay the bar's switches.)
- **U–Z**, the mark itself, large, taken from what it is (the section through an architect's triangular scale
  ruler, bored, a cobalt point in the bore): **U** drafted, the construction under it (the triangle it's cut from,
  its hollows' arcs, the medians, the bore's centre) and its dimensions, then inked; **V** the ruler as a prism, its
  length going back from the section, its face graduated, 1:100; **W** contours of its outline going out from the
  bore; **X** pressed into a card of paper, the point an enamel inlay; **Y** the section as a window onto Althar's
  light, rising inside it; **Z** facets, the section as a pyramid seen from above, the light going round its faces.
- **B · Noticed**: This Mac speaks first. Before you ask, Althar has looked around and says what it found, each with
  the one figure that matters: the disk 95% full and the 75 GB of it that can go (drawn as the disk), a lab still
  holding port 6196 and which task started it, Spotlight at 212% on the worktrees. Your replies wait under each as
  bubbles in your words; press one and it's sent, and the chat opens with what This Mac said first. Back home, the
  notice carries on from its chat: your reply sent and the chat at it, a question asked back as another reply, or done
  (the disk redrawn with what was freed). The composer under it is for anything else.
- **C · Say it**: voice first. The home's one thing to do is a microphone in a ring: press it, or hold ⌘⇧D, and say
  what you need. The ring moves with your voice and your words land large where you'd type, the newest faint until it
  settles; stop, or fall quiet, and it's written down and sent, and the chat opens on it. Typing is a press away. The
  chats are kept as you said them, quoted, each with what came of it. The lab hears the same sentence whatever is said.
- **D · Answers**: a chat leaves its answer, not a transcript. Ask, and the home stays: a card takes the first place,
  showing its commands as they run, then turns into what it came to, one figure large (75 GB, 6196, 23) and a line
  saying what it is, with the next step a press away (Clear them, Stop it), taken there without opening the chat. The
  conversation is under the card. Each card says the day it clears; the chats leave the side.

## What's the lab's own

- The data is made up (`world.ts`): three projects, a call and a ready change waiting, tasks at work, three chats from
  earlier this week.
- The chats' answers are scripts (`directions/chats/engine.ts`); anything else asked gets a line saying so.
- What This Mac noticed (B) is written into the lab, and so is what C hears.
- Answering a call and Make it a task change only the page.
