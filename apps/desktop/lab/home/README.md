# The home lab

A prototype: Althar's home with a chat bound to no project, side by side on one live page, against today's. A is the
baseline; E the next step from it, its composer in the middle; F, U and Y what could stand over that composer, with
three more takes each on U and Y. It's the whole desktop app (its router, tabs and screens,
the real kit) on made-up data with no runtime, with two **seams** in the source as it is served (`vite.config.ts`): the
home's `<Home>` is drawn through the lab, and a This Mac chat's agent signs as itself. A seam names the words it
replaces and fails loudly once they're gone. Nothing outside `lab/home` changes.

```bash
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/home/vite.config.ts   # http://localhost:6197
node lab/home/shoot.mjs            # every shot, light and dark, at 1×, into lab/home/shots (git-ignored); outside a sandbox
```

In Althar it's kept as the run **Home lab**.

## The bar along the bottom

- **0** is today's home, **A** the baseline, **E** the next step from it, **F** a greeting over its composer and **M**
  ideas of what to ask;
  **Drawn**, the mark drawn over it (**U**, **G–I**); **Window**, the mark as a window onto the light (**Y**, **J–L**).
- **Q** empties what needs you (the home at rest), **N** narrows the window to the app's narrowest, **T** turns it dark.
- The address picks too, for a screenshot: `?d=u&quiet=1&dark=1`, `&to=/projects/p_althar` for any place in the window,
  `&shot=1` to stop motion.

## A chat on no project

Each chat is a task on Scratch, as an aside is, but on This Mac rather than in a project: its thread is drawn by the
window's real conversation (TaskView in its aside form), its composer and model picker the real ones, and its agent
signs as itself (Claude Opus 5.5), not as a coordinator. The lab answers what's asked with a few scripts, picked by the
words: **what space can we free up** (then **yes**), **what's on port 6196** (then **stop it**), **why is my Mac slow**
(then **yes**). Each runs its commands, folded under "Worked for…", then answers. A chat clears itself after a week
with nothing said in it; Make it a task moves it into a project, and Clear throws it away now.

- **A · Ask**, the baseline: today's home, with a composer opening its middle and what needs you under it. The chats
  sit under the projects at the side, the latest first. One open takes the middle, with Make it a task and Clear over
  its composer.
- **E · Centred**, the next step from A: the composer stands in the middle of the home with what needs you under it,
  and Althar's light (the kit's `Light`, as the launch and the home at rest have it) stands at the foot of the middle.
  The composer's lower row says where what's asked goes before who answers it: **No project**, a chat on This Mac that
  clears itself after a week, or a project, where it starts as a task there (the side says so, and it leaves This
  Mac's chats). The chats stay beside the projects, as A's.
- **F · Greeting**, over E's composer, which stays where it is so only what's over it changes: a greeting by the time
  of day.
- **M · Ideas**, over E's composer: something to ask, as the end of "Ask Althar to …", from a pool of about 175 (some
  120 for This Mac: the Mac, files, a bit of code, something to learn, write or sort out; some 50 for a project: its
  tests, build, code and issues), following where it goes. One is picked at random each time the home is shown; every
  24 seconds or so, while nothing is written and the composer isn't in use, the next morphs in: the words both share
  glide to where they stand in it, the rest dissolve where they stood, and its own come in out of a blur, one after
  another. Pressing it puts it in the composer. `&every=3000` in the address swaps every 3 seconds, to watch it.

### The mark, large, over E's composer

Taken from what it is: the section through an architect's triangular scale ruler, bored, a cobalt point in the bore.

**Drawn**, as an architect would draw it: the construction under it (the triangle it's cut from, its hollows' arcs, the
medians, the bore's centre) and its dimensions, then the ink.

- **U · Drafted**: on the page, the construction dashed, then inked.
- **G · Sheet**: on a drawing sheet, zoned A–D and 1–2 round its edge, a title block in its corner dated today.
- **H · Pencil**: on squared paper lined up with the mark's grid, the construction drawn in cobalt pencil, each line
  along its length and overshooting as a hand's does, then inked over.
- **I · Blueprint**: white lines on a cobalt card, the section outlined.

**Window**: the section as a window onto Althar's light (the kit's `Light`), rising inside it.

- **Y · Window**: the section in ink, the light at its foot.
- **J · Paper**: the page's own paper inside, a hairline round it, the light raised to where the arms end.
- **K · Screen**: the light seen through a screen of dots in the section's shape, on a faint panel so its unlit part
  still reads.
- **L · Glow**: larger, its light spilling out round it and its point blooming slowly; the light at the page's foot
  gives way to it.

## What's the lab's own

- The data is made up (`world.ts`): three projects, a call and a ready change waiting, tasks at work, three chats from
  earlier this week.
- The chats' answers are scripts (`directions/chats/engine.ts`); anything else asked gets a line saying so.
- Answering a call and Make it a task change only the page.
