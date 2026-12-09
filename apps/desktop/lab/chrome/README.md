# The chrome lab

A prototype: directions for eight things in the window, side by side on one live page. It's the whole desktop app (its
router, tabs and screens, the real kit) on made-up data with no runtime, with a few **seams** in the source as it is served
(`vite.config.ts`). Each seam puts one item's directions where the real thing is drawn. A seam names the words it
replaces and fails loudly once they're gone. Nothing outside `lab/chrome` changes.

```bash
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/chrome/vite.config.ts   # http://localhost:6196
node lab/chrome/shoot.mjs            # every shot, at 1×, into lab/chrome/shots (git-ignored); outside a sandbox
```

In Althar it's kept as the run **Chrome and settings lab**.

## The bar along the bottom

- **1–8** pick the item, and the window goes where it shows.
- **0** is today's; **A–F** are the item's directions; **P** is Settings' parts.
- **Z** puts the window in full screen (no traffic lights); **N** narrows it; **M** shows two automations instead of one.

Every item keeps its own pick, so picks add up: a This Mac picked under 1 stays while 4 is looked at. The address can
pick too, for a screenshot: `?item=merge&merge=b`, `&fs=1` for full screen, `&section=tasks` for a project settings
page, `&to=/settings/appearance` for any place in the window, `&open=run` to open the Run menu's picker, and `&shot=1`
to stop motion.

## The items and their directions

1. **This Mac**: the home's chip, now as tall as the tabs (28px), hover included. **A Quiet**: a tab among the tabs.
   **B Glyph**: the computer's icon alone, its name on hover. **C Crumb**: This Mac / then the tabs, a place you're in.
   **D Tile**: a raised tile, like the tab you're on.
2. **Merges after checks** (a task's Outputs, Ship under way at its merge stop, checks running). **A One control**:
   where it is and Don't merge as one control the size of Ship. **B Checks line**: Ship as it is, a quiet line of check
   ticks, how many are left, and Don't merge as a link, in place of the pill; Ship itself sunk into the card while it
   waits (no paper, no lift, quiet words), only its chevron live. **C Route lit**: no button where nothing
   can be pressed. Its route is shown as the task's own step bars, with Merge lit.
3. **Full screen** (F). **A Shift left**: This Mac and the tabs move into the room the traffic lights leave.
4. **The coordinator's bar**. **A Refined**: today's bar, but it never reorders, and a conversation's width doesn't
   change as it's lit. **B One bar**: the conversations go up into the project's header, a whole bar fewer.
   **C At the composer**: they sit over what you write. **D Floating**: a small pill over the thread.
5. **The Run menu's words**. **A Gone**. **B One line**. **C Info**: an ⓘ in the field holds them.
6. **Artifacts' header** (fuzzy search: it matches letters in order, best at word starts, and highlights them).
   **A One row**. **B Search first**: a wide field with the kinds inside it. **C Shelf**: the kinds as a shelf of tabs
   with counts. **D Spotlight**: one row; typing drops the best matches under the field, ↑ ↓ and Return to open.
   **E Rail**: what narrows them is a column at the left (kinds with counts, what to show, who made them).
   **F Sentence**: the page says what it shows (“Showing all 12 artifacts, newest first.”), each part of it a menu.
7. **Automations** with one or two. **A Week**: a strip of the week's runs on each card. **B Ideas**: starters
   beside yours. **C Wide**: one wide card that says more. **D Ghost**: a dashed tile where the next would go, writing
   out ideas as if typed. **E Posters**: each card topped with its week, its days filled at its hour. **F Lately**: the
   cards stacked on the left, their runs as a feed on the right.
8. **Settings, all of it**. **A The system**: every settings page made of the same parts, Althar's own and each
   project's. **B Grouped**: the same parts with a hierarchy and fewer words (below). **P Its parts**: each part
   live, with the rule it keeps (as A draws them).

## The settings system

Its parts are in `directions/settings/system.tsx`:

- **Page**: a title, and a lede saying what the page governs.
- **Summary**: the page read back in a sentence.
- **Section**: a name, a line, and an ⓘ for the rest.
- **Row**: a name and one line, the control at the end, and more under its ⓘ on hover. No glyphs.
- **Sentence**: a setting said as a sentence, with the row's anatomy.
- **Table**: one row per repository.
- **Well**: code, flat on the page.
- **Tokens**: long lists, grouped, counted and folded.
- **Tally**: figures and bars.
- **More**: what's rarely needed.
- **Notice**: a line that waits on you, or says how something stands.

The kit's `SettingGroup` and `SettingRow`, and so `SettingSwitch`, are drawn as Section and Row while the system is
picked. That way every settings page built from them takes it: Althar's own and each project's. On the sheet, cards
inside it lose their borders (`looks.css`), and the rules' sentences take a row's anatomy.

The project's General, Tasks and Running pages are drawn again (`LabSectionBody.tsx`), on the real models: renaming,
inks, the switches, Work toward, setup and what Run starts all work. Rules keeps its sentences, with its sandbox and its
last 14 days in Tokens and Tally. The quick cards are gone from a project's side.

## B · Grouped

What the person said of A: too much text, no hierarchy (a section's name and a row's name the same size), hairlines
everywhere, the two rules around When they finish, a heavy tally, and "Runs outside the sandbox" unclear. B keeps A's
parts and changes how they sit:

- **Four levels, no more**: the page's title on the canvas (22), a section's name (15), a row's name in its panel
  (13.5), a row's line (12.5, quiet). 32px above a section's name, 8px under it, so it belongs to what follows.
- **No sheet**: the page is on the canvas; a section's rows are one white panel, the only card. Hairlines only between
  rows inside a panel. Rows in separate wrappers still join into one panel (`looks.css`).
- **Fewer words**: no page lede, no section lede, no summary sentence. A row's line longer than 64 characters goes
  under its ⓘ, which shows only as the row is pointed at.
- **General**: where the project shows (its tab, its home card, its phone icon) drawn live under the palette, in place
  of the sentence saying so.
- **Rules**: Allow everything joins Agents may; the sandbox is "Commands with full access" and "Sites without asking",
  each a line of counted groups that opens to the list; the last 14 days are three figures and the one thing most
  refused.
- **When they finish**: the sentence set apart had a margin and a hairline of its own; both go (in A too).

## What's the lab's own

- The palette's six new inks (Saffron, Lime, Pine, Cobalt, Iris, Coral) are kept on the page only. The contract has twelve.
- The data is made up (`world.ts`). The sandbox lists, the tally and the runnables are as long as a real project's.
- Item 1 B shows the icon alone even for another computer's home: CSS can't tell them apart.
- Item 4 C can sit under the composer's floats when there are runs to show.
- The settings sheet's ⓘ tips show on hover or focus. They're not checked with a screen reader.
