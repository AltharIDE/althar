# The homes lab

How a person moves between their homes (this computer, another computer, a server, Althar Cloud, and on a PC a WSL distro) in the same window, instead of each opening a window of its own, as it does today (`homes.open` brings forward the home's window). Three directions, on the app's own screens: the tab bar (`ProjectTabs`), `Home`, a project's header and board, the home welcome (`HomeWelcome`), the homes chip and its menu drawn with the homes feature's styles, and the app's real **Connect a home** and **Manage homes** dialogs over a homes host the lab makes up. Nothing runs: the homes, projects and calls are made up (`world.ts`).

```bash
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/homes/vite.config.ts
```

At `http://localhost:6171` (Run › Homes lab). The window is live: pick a home, open and close tabs, answer a call, press another home's call, reconnect a home, connect a new one (any `user@host`; it checks, then connects). The bar along the bottom, or its keys, starts it at a moment:

- **A / B / C** the direction
- **1–5** the moment: switching, on another home, a home offline (on a PC, a distro stopped), a home asleep, connecting a home
- **H** one home, three, or many (ten)
- **P** a Mac, or a PC with WSL distros (the page loads again)
- **W** a wide or narrow window
- **T** light or dark

## The directions

- **A · Switch the window.** The window is on one home at a time, named at the start of its bar (its glyph, its name, a chevron), with a violet dot when another home waits on you. Its menu is today's Computers menu with every home in it, each saying what waits there or how it stands; picking one swaps the whole window in place, each home's tabs and the tab that had the window as they were left. `⌘⇧H` / `Ctrl+Shift+H` opens it, as it opens the Computers menu now. An offline home still switches at once, to what it last read, with Reconnect beside its name; an asleep one shows what it last read and catches up as it wakes. Connecting a home takes the window to its welcome. With one home, the bar is today's.
  *Trades:* closest to today, so the cheapest to build: the screens are one home's at a time, and the others are only glanced at for the menu's counts. Always plain where you are. But what other homes need hides behind one dot and the menu, and two homes side by side still take a second window.
- **B · Home is every home.** The tabs are the home the window is on (its name on the chip at the bar's end, where it is today), but Home is every home's: over it a card for each home with what waits there or how it stands (quiet homes fold into one card when there are many), and under it what waits on you in every home, each project named with its home. Pressing a home, or another home's call or project, takes the window there, tabs and all. A down home's calls leave Home until it's back.
  *Trades:* nothing that waits on you is out of sight, and the tabs stay one home's, so they never mix. But Home reads every home's calls in full, grows with each home, and acting on another home's call moves the whole window, tabs and all, under you.
- **C · One window, every home.** Nothing to switch. Every home's projects share the one bar and one Home; a project says its home at its header's end, and a tab says it only where two tabs share a name. The chip at the end is today's Computers menu, with every home and how it stands; a home that's down shows on the bar with Reconnect, and on Home in a line. Opening an asleep home's tab wakes it.
  *Trades:* the calmest once it works: nothing to switch, no "where am I". But it's the biggest change (one window on every home at once), the same project on two homes needs telling apart everywhere, and what belongs to a home (its settings, workers, updates, a new project) has to ask which.

All three keep the WSL lab's "among the homes": on a PC, the distros sit with This PC under **On this PC**, servers and the cloud under **Elsewhere**; a distro says Stopped and Start Ubuntu where a computer says Offline and Reconnect.

## The pick

**A, with one thing from B.** A home is where the code, the agents and their sign-ins are, and its tasks run there; a window on one home at a time keeps everything that belongs to a home (settings, workers, updates, New project, the coordinator) unambiguous, and it changes only how a home opens: in place, the window's client moving to that home and its tabs coming back from what that home kept, instead of a window of its own. From B, take what waits elsewhere: in A it is only a dot on the home's name and counts in the menu, which is easy to miss; a quiet line on Home naming the other homes where something waits ("studio · 2 need you") would carry it without making Home every home's. Keep opening a home in a new window as a way (a modifier-press in the menu) for the few who want two side by side.

Not B as it stands: moving the whole window because you answered one call on another home is a surprise, and Home growing a card per home crowds the one screen that should be calm. Not C now: one window on many runtimes at once is the largest change to the window, and every per-home thing then needs a home picker; it may be where this ends up, but A gets the person out of new windows first and doesn't rule it out.

## Not drawn

A find field for the menu with many homes; a home's own settings and workers once the window can change home under them; what Manage homes' "open" does with a modifier (new window); the homes on the phone.
