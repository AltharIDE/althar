# Stories that differ from the web

All 3,117 stories both sides draw, in light and dark at 1x, on 26 December: native at 9d4aa1397, the web taken whole on the same head. 2x was last
counted whole at 8eab2ec56.

| | pass | accepted | fail |
| --- | --- | --- | --- |
| light | 3,044 | 45 | 28 |
| dark | 3,043 | 48 | 26 |

28 stories fail somewhere, all but two of them in both themes. What is accepted is in `conformance/accepted.json`, 59 entries, each with its reason; an
entry that only raises a threshold leaves its story counted as passing, so it isn't unused for that.

The gallery draws from data written out of the stories (`bun run stories`, `bun run plays`), which git doesn't keep: write it anew after a merge, or a
story that changed fails for its old data. Take the web on a quiet machine: two stories failed for a busy one, and passed taken again.

Four of them were a fault of the web's own and are mended since: the small pictures of what an account brings (`screens-accountdoor`,
`screens-accountdoor-cloudaccountpanel--signed-out`) were cut off, as two rules of one weight went by which file loaded last.

On 2 January the 23 stories of these that still differed, but `thread-question--long-words`, were gone through: 18 agree since, and 5 are accepted, as neither side is wrong
in them.

## A line broken a letter apart (1)

- `thread-question--long-words`: a word of 200 letters has one letter more in its third line on the web, which runs it 0.02 px past its room. Both allow a
  64th of a pixel; where the rest comes from wasn't looked for.

## What they were

Faults of the app's own, mended wherever the kit had them:

- A row's free space was given out a 64th of a pixel or two apart from Chromium's (`setup-taskpreviews-planpreview--changing-the-setting`, `primitives-segmented--choosing-by-keyboard`).
- A selection that slides turned a frame late as another was chosen on its way, and its width began again though it went where it went already (`primitives-segmented`).
- Remove showed for a moment and faded as its question was cancelled (`setup-taskfolders--remove-asks-first`).
- A picture already shown faded in again elsewhere, and two of one name faded as one (`outputs-whatitmade--amended-feature`).
- The ring round a button's glyph, a countdown's and the context's were drawn between two pixels (`primitives-iconbutton--all-states`).
- The words of the release's picture stood a pixel high at some sizes (`screens-whatsnew--from-two-before`).
- "Got it" became "Close" at once, where it is one button that changes (`outputs-shipbutton--guide-no-reviewer`).
- A command after the one removed eased from where it stood before (`screens-projectrules--removing-a-command`, `--removing-an-outside-command`).
- The words of the welcome's reply were boxes of their own as they faded in, not a line (`screens-welcome--coordinator`), and its scenes were measured in parts of a pixel (`--review`, `--makers`).

Of the gallery and the comparison: parts a component places that native didn't name (`screens-welcome`, `setup-projectpulse--rolling`), one said to be sized that isn't
(`thread-code--on-the-workbench`), a play that went on where the web's stops (`setup-agenttabs--turned-off`), a wait for a dialog nobody saw
(`setup-phones-phonelist--approval-on`), a link drawn as a box in its line (`primitives-hovercard--citation`), and, on the web's side, where a part that has gone rested in
something that shrinks (`outputs-shipbutton--guide-edits`).

Accepted, each with its reason in `accepted.json`: `browser-pagepanel--in-a-tab`, `primitives-switch--turning`, `screens-newproject--all-states`, `screens-whatsnew--narrow`
and `setup-plansandreviews--changed`.

## At 1.1x, 1.25x and 1.5x

All 3,040 stories in light, native at edc64b17b and the web's pictures taken anew: 42 failed at 1.25x and 56 at 1.5x, 31 of them at both; two at 1.5x are mended since. Many are at 1x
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
