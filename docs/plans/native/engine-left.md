# Stories that differ from the web

All 3,030 stories, from c4d1775b4 on 24 December, native and web in both themes at both scales. Of them fail, and are accepted:

| | @1 | @2 |
| --- | --- | --- |
| light | 40 fail, 41 accepted | 42 fail, 39 accepted |
| dark | 39 fail, 42 accepted | 40 fail, 37 accepted |

51 stories fail somewhere. 9 are mended since, and are left out here. For each of the rest: where it fails, its first difference, and whether a person could see it.

## Seen by a person (1)

- `screens-newproject--long` (light@1, light@2, dark@1, dark@2): the web scrolls a page too wide for its window sideways to the field it focuses, 127 px; native leaves it.

## Not seen (41)

Faint spots of a few parts in 255, a frame early or late, how a play is scripted, or what each side lists as moving. Most are judged by their numbers, not
by eye; least sure are the three `screens-welcome` scenes and `setup-phones-phonelist--approval-on`, whose button starts to fade a frame early.

- `browser-pagepanel--in-a-tab` (light@1, dark@1): pixels: a spot at 40, 145, 10×10, is #d2d2cf on the web and #c8c7c5 on native (10 of 255 apart)
- `coordinator-presetoffer--nearly` (light@1, light@2, dark@1, dark@2): pixels: a spot at 105, 445, 110×35, is #fcfbf8 on the web and #ebe3f7 on native (24 of 255 apart)
- `coordinator-taskask--every` (light@2, dark@2): texts: "Task" at 117,882.78 isn't on native
- `outputs-linecomments--empty` (dark@1, dark@2): motion: native has no sample at 2000 ms
- `outputs-shipbutton--guide-edits` (light@1, light@2, dark@1, dark@2): motion: at 16 ms, part "knob": dx 10.72 → 10.56 (±0.074)
- `outputs-shipbutton--guide-no-reviewer` (light@1, light@2, dark@1, dark@2): motion: at 16 ms, part "option": dx -6.18 → -10.05 (±0.062), scale 1.049 → 1.042 (±0.001), width 90.78 → 83.17 (±0.042)
- `outputs-whatitmade--amended-feature` (light@1, light@2, dark@1, dark@2): motion: at 16 ms, native draws img "The refunds page with a generic error: Something went wrong." [26], which the web doesn't
- `primitives-dialog--stepping-back` (light@1, light@2, dark@1, dark@2): play: native's play stopped at step 4: {"find":{"walk":"previous","of":{"ref":"shown"}},"as":"shade","optional":true}: native can't walk the document from it: the CSS engine didn't draw it
- `primitives-hovercard--citation` (light@1, light@2, dark@1, dark@2): a link the story puts in a line by hand is a box of the line's height natively, so its card stands 2 px higher; the app's own citation (`thread-inline`) agrees.
- `primitives-iconbutton--all-states` (light@1): pixels: a spot at 220, 330, 10×10, is #cfced6 on the web and #c6c7d7 on native (9 of 255 apart)
- `primitives-segmented--choosing-by-keyboard` (light@1, light@2, dark@1, dark@2): motion: at 33 ms, part "indicator": dx 149.08 → 153.52 (±1.503)
- `primitives-switch--turning` (light@1, dark@1): pixels: 0.70% of the pixels judged differ (4 of 570; under 0.50% may)
- `primitives-visuallyhidden--as-shown-and-as-read` (light@2, dark@2): boxes: root: bottom 170.44 → 169.38
- `screens-automations--a-few-runs` (light@2): pixels: a spot at 65, 135, 10×10, is #e8e8f7 on the web and #f1f1f7 on native (9 of 255 apart)
- `screens-home--all-states` (light@1, light@2, dark@1, dark@2): texts: "Decision" at 42.34,433.03 isn't on native
- `screens-newproject--all-states` (light@1, light@2, dark@1): boxes: region "On this Mac" [20]: top 270.02 → 268.99, bottom 341.55 → 340.53
- `screens-projecthome--expanded-coordinator` (light@1): motion: at 0 ms, part "tick" is drawn on the web and not on native
- `screens-projecthome--narrow-coordinator` (light@1, light@2, dark@1, dark@2): motion: at 0 ms, part "now i::after": dx 8.92 → 0 (±0.669)
- `screens-projectrules--editing-a-built-in` (light@2, dark@2): motion: at 16 ms, menu "Deleting branches that aren’t the task’s" [53]: height 274.82 → 273.85 (±0.114)
- `screens-projectrules--removing-a-command` (light@1, light@2, dark@1, dark@2): motion: at 0 ms, native draws button "Remove docker push" [19], which the web doesn't
- `screens-projectrules--removing-an-outside-command` (light@1, light@2, dark@1, dark@2): motion: at 0 ms, native draws button "Remove ps" [42], which the web doesn't
- `screens-welcome--coordinator` (light@1, light@2, dark@1, dark@2): texts: "One task. Opus 5 leads it and writes the change; GPT-5.2 reviews it. A security" at 180,435.98 isn't on native
- `screens-welcome--makers` (light@1, light@2, dark@1, dark@2): motion: at 16 ms, part "lane" is drawn on the web and not on native
- `screens-welcome--review` (light@1, light@2, dark@1, dark@2): motion: at 16 ms, part "stage" is drawn on the web and not on native
- `screens-whatsnew--from-two-before` (light@1): pixels: a spot at 95, 740, 10×10, is #92908d on the web and #878683 on native (9 of 255 apart)
- `setup-agenttabs--turned-off` (light@1, light@2, dark@1, dark@2): motion: at 0 ms, native draws region "Models" [17], which the web doesn't
- `setup-charter--choosing-a-place` (light@2, dark@2): motion: at 16 ms, part "menu": height 286.27 → 285.27 (±0.114)
- `setup-charter--word-open` (light@2, dark@2): motion: at 0 ms, menu "Deleting branches that aren’t the task’s" [1]: height 274.82 → 273.85 (±0.114)
- `setup-controlcenter--on-windows` (light@2, dark@2): motion: at 200 ms, dialog "Settings" [1]: dx 4.22 → 3.22 (±0.932)
- `setup-controlcenter--turning-co-author-off` (light@2, dark@2): motion: at 50 ms, part "pictureImage": dx -38.77 → -39.54 (±0.388)
- `setup-edgemini--larger` (light@1, dark@1): pixels: a spot at 500, 480, 10×10, is #babbc5 on the web and #c5c7d1 on native (11 of 255 apart)
- `setup-phones-pairphone--paired` (light@2): pixels: a spot at 140, 125, 10×10, is #7a7a81 on the web and #828289 on native (8 of 255 apart)
- `setup-phones-phonelist--approval-on` (light@1, light@2, dark@1, dark@2): motion: at 200 ms, part "remove": opacity 0.439 → 0.049 (±0.02)
- `setup-plansandreviews--changed` (light@1, dark@1): motion: at 16 ms, part "content": dy 1 → 0 (±0.034)
- `setup-preferences--nothing-to-choose` (light@1, dark@1): pixels: a spot at 405, 480, 10×10, is #babbc5 on the web and #c5c7d1 on native (10 of 255 apart)
- `setup-projectpulse--rolling` (light@1, light@2, dark@1, dark@2): motion: at 0 ms, part "notch" is drawn on the web and not on native
- `setup-repositoryclone--changing-where` (light@1, light@2, dark@1, dark@2): the button that opened the menu has the focus back on native, and in the web's capture lost it as the play ended; in a browser it has it too.
- `setup-taskfolders--remove-asks-first` (light@1, light@2, dark@1, dark@2): motion: at 75 ms, native draws part "act", which the web doesn't
- `setup-trackerbinding--choosing` (light@1, light@2, dark@1, dark@2): motion: at 200 ms, part "content#2": opacity 0.538 → 1 (±0.02), dx -1.2 → 0 (±0.02), dy -0.87 → 0 (±0.02), scale 0.982 → 1 (±0.001), width 127.14 → 129.53 (±0.028), height 92.26 → 94 (±0.02)
- `thread-question--sent-then-answered` (light@1, light@2, dark@1, dark@2): motion: at 0 ms, part "option" is drawn on the web and not on native
- `thread-threadnavigator--with-screenshots-in-narrow-pane` (light@2, dark@1, dark@2): motion: 4 parts "tick" rest on the web and 6 on native: native's "tick#2", native's "tick#6" has no pair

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
