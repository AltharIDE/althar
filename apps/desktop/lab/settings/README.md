# Settings lab

A system for Althar's settings pages, a project's and Althar's own, tried on the whole desktop app in the browser: its router, tabs, screens and kit, on made-up data (`world.ts`). Three looks of one system, beside the settings as main has them.

```sh
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/settings/vite.config.ts
# http://localhost:6236 (kept as the project's run "Settings lab")
```

Keys, and the lab's bar along the foot: `0` today, `A` Panels, `B` Ledger, `C` Open; `P` a project's settings, `S` Althar's own; `[` and `]` the page before and after; `N` a narrow window. The address keeps them: `?look=b&section=rules`, `?look=c&to=/settings/notifications`.

## The system

Every page is made of the same few parts (`system/Page.tsx`), and each look draws the same parts differently (`system/parts.module.css`, by `html[data-look]`):

- **Page**: its title, and only its title. What the page is for is under the title's ⓘ, never a lede.
- **Section**: a name, its ⓘ, and at most one quiet action. No subheaders, no ledes.
- **Row**: a setting. Its name (13, medium), at most one short line under it (12, quiet), its control at the end. Anything longer goes under the name's ⓘ (`cut` keeps a first sentence that fits and moves the rest). No glyphs before names; a mark only where the thing has one (a brand, a project).
- **List** and **Item**: what the page keeps, one per line (repositories, commands, what Run starts). What an item can do shows on hover, over its end, so the ends stand in one column. An item opens in place, flat: never a card in a card.
- **Code**: commands or files, flat, mono.
- **Figures**: a few numbers in a line, for a tally.
- **Note**: one line about the section's state; tinted only when it is the person's to act on.
- **More**: what most people never change, folded.

Four type sizes in all: the page title 22, a section 14 to 15, a row 13, its line 12. Hierarchy comes from those and from space, not from rules: a page has at most one kind of rule.

Today's kit parts reach the system through seams (`vite.config.ts`): `SettingsLayout`, `SettingGroup`, `SettingList` and `SettingRow` are swapped at serve time for the system's Page, Section, Rows and Row, so every page built on them, Althar's own included, takes the looks without being written again. A project's pages that weren't built on them, or that the person called out, are written anew in `pages/project/`.

## The looks

- **A · Panels**: each section's rows on a white panel on the canvas, ruled only between rows inside it. The closest to today, with the noise taken out.
- **B · Ledger**: one white sheet; a section's name in a column of its own on the left, its rows on the right, one rule between sections and none between rows. A repository is where all of its own is kept: the branch its tasks work toward beside it, its setup and teardown opened under it (Tasks and Running point there).
- **C · Open**: no panels and no rules, type and space alone, in a narrower column; a row is washed on hover. General shows the project's mark in a ring of its colours.

## A project's pages

- **General**: its name and colour, without an Identity heading. 24 colours: the 12 kept today and 12 brighter ones (lab only: `pages/project/inks.ts`; the contract keeps 12, so a bright one isn't saved). A shows a grid, B a strip round the wheel, C a ring round the mark; each previews on hover, and shows where the colour is seen (its tab, the Home card). Where it lives: the computer it's kept on, and where task folders go. The quick cards above the nav are gone from a project's settings; Althar's keep theirs.
- **Code and issues**: repositories as one list, each with where it is here and where its work goes; trackers as one line when there are none; Artifacts as a section like the others.
- **Tasks**: Start (where new tasks start, what they work toward: one row for every repository, and a repository set apart only when it differs), While they work, When they finish (the pull request preview kept, the finished sentence without its label and rule, then its switches). Review bots and repository files are folded under More.
- **Rules**: every rule a row with the same control, Ask me, Go ahead or Never; commands with a rule of their own as a list; the sandbox named for what it means (Full access, Sites without asking), each a count that opens to its list, grouped; the last 14 days as two figures and a line.
- **Running**: what Run starts as a list, the first tagged, its actions on hover; each repository's setup and teardown opening flat, edited in the kit's editor only when asked.
- **Instructions** and **Notes**: as the kit draws them, in the system's parts.

## Lab only

- Data is made up (`world.ts`), and changes last until the page reloads.
- The 12 bright colours aren't kept; account rotation isn't drawn; putting a repository only on this Mac on a host, and a fork's offer, aren't drawn in the new Code and issues.
- Althar's own pages are as the seams make them; their own parts (Agents' tabs, MCP servers' and Skills' tiles, Computers, Pull requests' previews, Appearance) are as today.

## Shots

```sh
cd apps/desktop
node lab/settings/shoot.mjs                     # every page in every look, at 1×, into lab/settings/shots (ignored)
node lab/settings/shoot.mjs b-rules c-code      # only those
node lab/settings/shoot.mjs a-rules --press=Show  # press a button first
node lab/settings/shoot.mjs --check             # every page in every look, errors only
node lab/settings/sheet.mjs sheet-b --start=b-  # a contact sheet of shots taken, to scan
```

Chromium must run outside the sandbox.
