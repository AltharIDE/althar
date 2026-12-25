# Stories that differ from the web

All 3,050 stories in light and dark at 1x, on 25 December, native at b9b4b34b8. The web was taken whole at 20780bac4, and the stories of each component
changed since once more. 2x was last counted whole at 34647db2d.

| | pass | accepted | fail |
| --- | --- | --- | --- |
| light | 2,987 | 40 | 23 |
| dark | 2,988 | 41 | 21 |

23 stories fail somewhere, all but two of them in both themes. What is accepted is in `conformance/accepted.json`, 56 entries, each with its reason; an
entry that only raises a threshold leaves its story counted as passing, so it isn't unused for that.

## The gallery's, not the app's (3)

- `primitives-hovercard--citation`: a link the story puts in a line by hand is a box of the line's height natively, so its card stands 2 px higher. The
  app's own citation (`thread-inline`) agrees.
- `screens-newproject--all-states`: its screens are drawn at `zoom: 0.62`, where Chromium rounds each font's height and each border at the smaller size:
  1.03 px by the foot, where 1 may be. The screen at its own size agrees.
- `screens-welcome--coordinator`: the same words in the same place, given by native a word at a time and by the web a line at a time.

## A frame early or late, or a part one side doesn't name (16)

Judged by their numbers, not by eye. Where no cause is said, it wasn't looked for.

- `screens-projectrules--removing-a-command`, `--removing-an-outside-command`: the command's × is still drawn in the first frame natively; the web's has gone.
- `setup-phones-phonelist--approval-on`: Remove has faded further natively at 200 ms.
- `setup-plansandreviews--changed`: the content is 1 px down in one frame of the web's.
- `primitives-segmented--choosing-by-keyboard`, `setup-taskpreviews-planpreview--changing-the-setting`: the segments glide by up to 4 px and by a
  thirtieth of one otherwise, on their way.
- `outputs-shipbutton--guide-edits`, `--guide-no-reviewer`: the guide's switch glides 0.16 px otherwise and its options a step behind; the dialog it opens is
  named by the web alone.
- `screens-whatsnew--narrow`: two bars of the log are half a pixel narrower.
- `outputs-whatitmade--amended-feature`, `setup-agenttabs--turned-off`, `setup-taskfolders--remove-asks-first`, `thread-code--on-the-workbench`: native goes on
  naming a part that the web has let go.
- `screens-welcome--makers`, `--review`, `setup-projectpulse--rolling`: the web names moving parts of the picture that native doesn't.

## Faint spots (4)

About 10 parts in 255 apart, in a few pixels; in the switch, four pixels of its edge by more.

- `browser-pagepanel--in-a-tab`, `primitives-iconbutton--all-states` (light), `primitives-switch--turning`, `screens-whatsnew--from-two-before` (light): edges of
  small drawings and letters, smoothed otherwise.

## At 1.1x, 1.25x and 1.5x

What differs there and not at 1x or 2x, in light, from a list of the stories that failed there first; what the lists above name is left out.
Of the 315 stories that failed at 1.25x or 1.5x, 65 still do at 1.25x, the 24 named above and 19 with a step graph, whose web pictures were from before
the graph changed, among them. At 1.1x, 139 of 3,040 fail.

- The dot in the tool tiles stands 0.1 px off its line at 1.1x (about 20 stories of `setup-tooltiles`).
- `setup-tooltiles-*--removing`, `--turning-sync-off`, `--same-skills` (1.25x): the dialog's place is reported 0.4 px off while it comes in.
- `setup-connectparts--all-states` (1.25x): one line wraps on native and not on the web; the two widths are a 64th of a pixel apart.
- `thread-markdown--diagram-dark`, `--sequence-diagram`, `thread-docpanel--with-diagrams`, `thread-artifactpicture--drawing` (1.25x): a mermaid
  diagram is 14 px taller, as its picture was made at 1x.
- `files-fileviewer--workbook` (1.25x, both themes): 0.65% of the pixels differ, where 0.5% may.
- Windows' and macOS' text is measured by the same rule, from Blink's shared code; no picture was taken there at these scales.

## Left as it is

- The frame kept where the processor draws (patch 184) costs about 9 MB of shared memory for a window of 1440×900, hidden or not. Letting it go
  gives nothing back: wgpu's allocator puts it in a block with other things, and keeps the block. An allocation of its own would, by a patch of
  wgpu-hal, which isn't vendored; 5 to 9 MB on a computer without a graphics card isn't worth another vendored crate.
