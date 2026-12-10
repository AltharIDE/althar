# The home lab

A prototype: Althar's home with a chat bound to no project, side by side on one live page, against today's. A is the
baseline; B–D are three takes on it, each changing one thing. It's the whole desktop app (its router, tabs and screens,
the real kit) on made-up data with no runtime, with two **seams** in the source as it is served (`vite.config.ts`): the
home's `<Home>` is drawn through the lab, and a This Mac chat's agent signs as itself. A seam names the words it
replaces and fails loudly once they're gone. Nothing outside `lab/home` changes.

```bash
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/home/vite.config.ts   # http://localhost:6197
node lab/home/shoot.mjs            # every shot, light and dark, at 1×, into lab/home/shots (git-ignored); outside a sandbox
```

In Althar it's kept as the run **Home lab**.

## The bar along the bottom

- **0** is today's home, **A** the baseline, **B–D** the takes on it.
- **Q** empties what needs you (the home at rest), **N** narrows the window to the app's narrowest, **T** turns it dark.
- The address picks too, for a screenshot: `?d=c&quiet=1&dark=1`, `&to=/projects/p_althar` for any place in the window,
  `&shot=1` to stop motion.

## A chat on no project

Each chat is a task on Scratch, as an aside is, but on This Mac rather than in a project: its thread is drawn by the
window's real conversation (TaskView in its aside form), its composer and model picker the real ones, and its agent
signs as itself (Claude Opus 5.5), not as a coordinator. The lab answers what's asked with a few scripts, picked by the
words: **what space can we free up** (then **yes**), **what's on port 6196**, **why is my Mac slow**. Each runs its
commands, folded under "Worked for…", then answers. A chat clears itself after a week with nothing said in it; Make it a
task moves it into a project, and Clear throws it away now.

- **A · Ask**, the baseline: today's home, with a composer opening its middle and what needs you under it. The chats
  sit under the projects at the side, the latest first. One open takes the middle, with Make it a task and Clear over
  its composer.
- **B · At the foot**: the composer moves to the foot of the middle, exactly where an open chat's composer is, so
  asking doesn't move it: the conversation grows above it. What needs you reads from the top; with nothing, the middle
  says so. An open chat gets a head: back home, its title, the day it clears.
- **C · Chats in the middle**: the chats come off the side into the page, under the composer and what needs you, each
  with the last thing its agent said, so you know which one before opening it; Clear on hover. The side is the
  projects alone, as today. An open chat gets the same head as B.
- **D · Sheet**: a chat is an errand on top of the home rather than in its place. Ask, or open one from the side, and
  it rises as a sheet from where you asked, the home still under it; Escape, × or a press outside puts it away, and
  the home is as you left it. Its title, the day it clears, Make it a task and Clear sit in its head.

## What's the lab's own

- The data is made up (`world.ts`): three projects, a call and a ready change waiting, tasks at work, three chats from
  earlier this week.
- The chats' answers are scripts (`directions/chats/engine.ts`); anything else asked gets a line saying so.
- Answering a call and Make it a task change only the page.
