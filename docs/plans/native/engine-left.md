# Stories that differ from the web

All 3,117 stories both sides draw, in light and dark at 1x, on 26 December: native at 3e16ba052, the web taken whole on the same head. 2x was last
counted whole at 34647db2d.

| | pass | accepted | fail |
| --- | --- | --- | --- |
| light | 3,044 | 45 | 28 |
| dark | 3,043 | 48 | 26 |

28 stories fail somewhere, all but two of them in both themes. What is accepted is in `conformance/accepted.json`, 59 entries, each with its reason; an
entry that only raises a threshold leaves its story counted as passing, so it isn't unused for that.

The gallery draws from data written out of the stories (`bun run stories`, `bun run plays`), which git doesn't keep: write it anew after a merge, or a
story that changed fails for its old data. Take the web on a quiet machine: two stories failed for a busy one, and passed taken again.

## The web's own fault (4)

- `screens-accountdoor--door`, `--narrow`, `--through`, `screens-accountdoor-cloudaccountpanel--signed-out`: the web's small pictures of what an account
  brings stand low and are cut off. `.benefitFrame`'s `min-height: 0` (`AccountDoor.module.css`) and `.frame`'s `220px` (`RoadmapPicture.module.css`)
  weigh the same, so the one that loads last wins, and the order turned as Storybook was built anew. Electron's own build has that order too. Native
  draws them as the first means. A heavier selector, `.benefits .benefitFrame`, would settle it; it is the kit's to change.

## The gallery's, not the app's (3)

- `primitives-hovercard--citation`: a link the story puts in a line by hand is a box of the line's height natively, so its card stands 2 px higher. The
  app's own citation (`thread-inline`) agrees.
- `screens-newproject--all-states`: its screens are drawn at `zoom: 0.62`, where Chromium rounds each font's height and each border at the smaller size:
  1.03 px by the foot, where 1 may be. The screen at its own size agrees.
- `screens-welcome--coordinator`: the same words in the same place, given by native a word at a time and by the web a line at a time.

## A line broken a letter apart (1)

- `thread-question--long-words`: a word of 200 letters has one letter more in its third line on the web, which runs it 0.02 px past its room. Both allow a
  64th of a pixel; where the rest comes from wasn't looked for.

## A frame early or late, or a part one side doesn't name (16)

Judged by their numbers, not by eye. Where no cause is said, it wasn't looked for.

- `screens-projectrules--removing-a-command`, `--removing-an-outside-command`: the command's × is still drawn in the first frame natively; the web's has gone.
- `setup-phones-phonelist--approval-on`: Remove has faded further natively at 200 ms.
- `setup-plansandreviews--changed`: the content is 1 px down in one frame of the web's.
- `primitives-segmented--choosing-by-keyboard`, `setup-taskpreviews-planpreview--changing-the-setting`: the segments glide by up to 4 px and by a
  thirtieth of one otherwise, on their way.
- `outputs-shipbutton--guide-edits`, `--guide-no-reviewer`: the guide's switch glides 0.16 px otherwise and its options a step behind.
- `screens-whatsnew--narrow`: two bars of the log are half a pixel narrower.
- `outputs-whatitmade--amended-feature`, `setup-agenttabs--turned-off`, `setup-taskfolders--remove-asks-first`, `thread-code--on-the-workbench`: native goes on
  naming a part that the web has let go.
- `screens-welcome--makers`, `--review`, `setup-projectpulse--rolling`: the web names moving parts of the picture that native doesn't.

## Faint spots (4)

About 10 parts in 255 apart, in a few pixels; in the switch, four pixels of its edge by more.

- `browser-pagepanel--in-a-tab`, `primitives-iconbutton--all-states` (light), `primitives-switch--turning`, `screens-whatsnew--from-two-before` (light): edges of
  small drawings and letters, smoothed otherwise.

## At 1.1x, 1.25x and 1.5x

All 3,040 stories in light, native at 0fa707710 and the web's pictures taken anew: 42 failed at 1.25x and 56 at 1.5x, 31 of them at both; two at 1.5x are mended since. Many are at 1x
too. At 1.1x, 139 failed at a head of the night before; it wasn't counted again. What differs there and not at 1x or 2x:

- In the gallery alone: a mermaid sequence is 14 px taller (`thread-markdown--diagram-dark`, `--sequence-diagram`, `thread-docpanel--with-diagrams`, at
  1.25x and 1.5x), as the stories' drawings were recorded at 1x and Chromium measures words at the display's scale. The app draws its own at the
  window's, 537 px as the web does (`crates/web-helper/tests/live.rs`).
- Barely seen: the focus ring of a branch's button in `coordinator-tasklaunch--toward-the-only-branch` and `--toward-a-new-branch` has round corners
  and ends a device pixel lower (1.5x).
- `coordinator-tasklaunch--waits-for-other-tasks` (1.25x) and `screens-projectrules--choosing-the-rest` (1.5x): the menu comes in from the other side. In
  the first the web opens it above its button though there is room below, and below at 1x; native always below. The second wasn't looked into.
- `setup-connectcard--pasting-it` (1.5x): the hidden field's value isn't read on native. Not looked into.
- `thread-code--panel-long` (1.5x): native paints one line number more. Not looked into.
- `screens-home--all-states` (1.25x): the conversation's column is wider in the story's own `zoom: 0.66`, and nowhere else.
- `setup-tooltiles-*` (1.25x): the dialog's place is reported 0.4 px off while it comes in. At 1.1x the tiles' dot stands 0.1 px off its line.
- `files-fileviewer--workbook`, `--slides` (1.25x): 0.5 to 0.65% of the pixels differ, where under 0.5% may.
- `composer-composer--long-dictation`: the bars of the voice are drawn at another moment.
- The rest, `thread-stepgraph`, `screens-accountdoor`, `screens-datanotmoved` and others: letters or a box a device pixel off, or a spot of a few parts in 255.
- Windows' and macOS' text is measured by the same rule, from Blink's shared code; no picture was taken there at these scales.

## Left as it is

- The frame kept where the processor draws (patch 184) costs about 9 MB of shared memory for a window of 1440×900, hidden or not. Letting it go
  gives nothing back: wgpu's allocator puts it in a block with other things, and keeps the block. An allocation of its own would, by a patch of
  wgpu-hal, which isn't vendored; 5 to 9 MB on a computer without a graphics card isn't worth another vendored crate.
