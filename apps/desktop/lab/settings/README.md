# Settings lab

A system for Althar's settings pages, a project's and Althar's own, tried on the whole desktop app in the browser: its router, tabs, screens and kit, on made-up data (`world.ts`). Three looks of one system, beside the settings as main has them.

```sh
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/settings/vite.config.ts
# http://localhost:6236 (kept as the project's run "Settings lab")
```

Keys, and the lab's bar along the foot: `0` today, `A` Panels, `B` Modules, `C` Studio; `P` a project's settings, `S` Althar's own; `[` and `]` the page before and after; `N` a narrow window. The address keeps them: `?look=b&section=rules`, `?look=c&to=/settings/notifications`.

## The system

Every page is made of the same few parts (`system/Page.tsx`). Panels draws them (`system/parts.module.css`); Modules and Studio are Panels with a layer each on top, by `html[data-look]`:

- **Page**: its title, and only its title. What the page is for is under the title's ⓘ, never a lede.
- **Section**: a name, its ⓘ, and at most one quiet action. No subheaders, no ledes.
- **Row**: a setting. Its name (13, medium), at most one short line under it (12, quiet), its control at the end. Anything longer goes under the name's ⓘ (`cut` keeps a first sentence that fits and moves the rest). No glyphs before names; a mark only where the thing has one (a brand, a project).
- **List** and **Item**: what the page keeps, one per line (repositories, commands, what Run starts). What an item can do shows on hover, over its end, so the ends stand in one column. An item opens in place, flat: never a card in a card.
- **Drill** (`system/Drill.tsx`): in Modules, what an item keeps opens over the page as Computers opens a computer, the kit's `ControlDetail` with its round way back.
- **Code**: commands or files, flat, mono.
- **Figures**: a few numbers in a line, for a tally.
- **Note**: one line about the section's state; tinted only when it is the person's to act on.
- **More**: what most people never change, folded.

Four type sizes in all: the page title 22, a section 14 to 15, a row 13, its line 12. Hierarchy comes from those and from space, not from rules: a page has at most one kind of rule.

Today's kit parts reach the system through seams (`vite.config.ts`): `SettingsLayout`, `SettingGroup`, `SettingList` and `SettingRow` are swapped at serve time for the system's Page, Section, Rows and Row, so every page built on them, Althar's own included, takes the looks without being written again. A project's pages that weren't built on them, or that the person called out, are written anew in `pages/project/`.

## The looks

- **A · Panels**: each section's rows on a white panel on the canvas, ruled only between rows inside it. The closest to today, with the noise taken out, and the base of the other two.
- **B · Modules**: Panels in Computers' language. What a list keeps has a round picture, as Computers' and Appearance's rows have, and a chevron; pressed, it opens over the page in place, with a round way back (a repository, a repository's setup, the sandbox's lists). Code and issues draws its repositories as modules fanning into the host they push to.
- **C · Studio**: Panels in the project's own colour, with a nod to the Mac. The nav's icons sit in small rounded squares, as the Mac's settings have them, in the project's ink (Althar's own pages, with no project, in ink; Remove in the danger colour); switches turned on and the repositories' wires take the ink too. Pick a new colour on General and the whole page goes with it.

## A project's pages

- **General**: its name and colour first, without a heading, and playful each its own way. 24 colours: the 12 kept today and 12 brighter ones (lab only: `pages/project/inks.ts`; the contract keeps 12, so a bright one isn't saved). A: the project's own mark in every ink, as tiles to press, the bright row over the calm one. B: Pulse (below), the inks a strip that turns under it, stepped or rolled with Surprise me: a roll turns the strip a whole way round and more, quick at first and slowing a good while, as a wheel let go; once still, the notch ticks, the stage's colour glides to the new ink and the mark lands with a small spring. C: a hero washed in the colour, which a new ink floods from the drop pressed, the inks Calm or Bright. Each previews on hover; a dot under an ink says another project has it. Where it lives: the computer it's kept on, and where task folders go. The quick cards above the nav are gone from a project's settings; Althar's keep theirs.
- **General's head in Modules: Pulse** (`pages/project/Pulse.tsx`): the mark, the name and what merged since the project began, beside half a year of merged work, a square a day in the project's colour, the day pointed at said under it. When the project began and what merged each day are made up (`pages/project/story.ts`).
- **Code and issues**: each repository wired to where its work goes: in A and C a short wire at its end to its remote, the wires in one column; in B the map, opened into a repository's own page (where it is, where its work goes, the branch it works toward, and leaving it out). Trackers as one line when there are none; Artifacts as a section like the others.
- **Tasks**: Start (where new tasks start, what they work toward: one row for every repository, and a repository set apart only when it differs), While they work, When they finish (the pull request preview and its seal kept, the finished sentence without its label and rule, then its switches). Review bots and repository files are folded under More.
- **Rules**: every rule a row with the same control, Ask me, Go ahead or Never; the sandbox named for what it means (Full access, Sites without asking), each a count that opens to its list (in B, over the page); the last 14 days as two figures and a line.
  - **Commands with a rule of their own**: a list, Never first, then Ask me, then Go ahead. Add a command opens a composer (in B, over the page; in A and C, in place): the command large and mono, how it matches, and the three outcomes as cards; under them, live, what the rule will do, the rule it changes, and the broader rule beside it that wins or that it wins over. A rule that would change nothing can't be added. The one just added is lit a moment in the list.
  - **The sandbox's lists** (`pages/project/SandboxList.tsx`): an entry typed at the top says the group it goes in, or that it's there already, before it's added; added, it's lit where it lands. Each entry shows its program or its site's domain in bold.
  - **Their groups** (`pages/project/sandboxGroups.ts`, tested beside it with `node --test`) are worked out the same way every time: every entry in exactly one group, the groups in a fixed order, entries in a group by program and then by line, so adding one never moves the others. A command goes by the program it runs, past runners (`bunx`, `npx`, `env`, `bundle exec`, variables set before it), by the word after it where that decides (`cargo run` is a server, `cargo fetch` a build), by the script a package manager runs, and by the path of a file an interpreter runs (`node scripts/e2e.ts` is a test); a program the table doesn't know goes in Other. A site goes by who runs it, the longest suffix the table knows winning (`playwright.download.prss.microsoft.com` is Playwright's); a domain it doesn't know is a group of its own once it has two sites, and alone goes in Other, last; localhost and 127.x are This Mac.
- **Running**: what Run starts as a list, the first tagged, its actions on hover. A repository's setup (`pages/project/Setup.tsx`) opens as the timeline of a task's folder (in B, over the page; in A and C, flat in place): what's copied in from the checkout, the commands run in order, the lead starting, and what runs as the folder goes. Each line is edited where it is (pressed, Enter keeps it, Escape leaves it), a command moves up or goes on hover, and each step adds another; under them, whose the setup is, and letting an agent record it again.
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
node lab/settings/shoot.mjs a-rules --press=Show  # press a button first; Show#2 the second so named, /^althar.*2 commands/ a pattern
node lab/settings/shoot.mjs b-rules --press=Show "--type=bunx vitest" --as=typed  # then type; --as names the shot
node lab/settings/shoot.mjs --check             # every page in every look, errors only
node lab/settings/sheet.mjs sheet-b --start=b-  # a contact sheet of shots taken, to scan
node lab/settings/record.mjs b-roll "look=b&section=general" --of="[class*=poster]" --press="Surprise me" --at=0.4,3.4
                                                # a GIF of what moves (ffmpeg); --press presses a button --at seconds in,
                                                # --sweep moves the pointer across it, --speed plays it faster
```

Chromium must run outside the sandbox.
