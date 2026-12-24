# Stories that differ from the web

Light at scale 1, 2,956 compared: 2,875 pass, 34 accepted, 47 below, by the crate that draws them, each with the
rules it fails and its first difference (the play's, where its play stops). Made from `bun run compare` with the
web side captured on 23 and 24 December. Native is from eb1712e21, with what plays reach taken again near 00c3c367f. Dark at scale 1, all from eb1712e21: 2,858 pass, 33 accepted, 65 differ.

## kit foundations (1)

- `foundations-icon--all` (tree): tree: native has a listitem [101] that the web hasn't

## kit primitives (5)

- `primitives-dialog--stepping-back` (boxes, motion, pixels, play, texts, tree): play: native's play stopped at step 4: {"find":{"walk":"previous","of":{"ref":"shown"}},"as":"shade","optional":true}: native can't walk the document from it: the CSS engine didn't draw it
- `primitives-hovercard--citation` (boxes, texts): boxes: link "[1]" [0]: top 92 → 90, bottom 109 → 112.67
- `primitives-iconbutton--all-states` (pixels): pixels: a spot at 220, 330, 10×10, is #cfced6 on the web and #c6c7d7 on native (9 of 255 apart)
- `primitives-segmented--choosing-by-keyboard` (motion): motion: at 33 ms, part "indicator": dx 149.08 → 153.52 (±1.503)
- `primitives-switch--turning` (pixels): pixels: 0.70% of the pixels judged differ (4 of 570; under 0.50% may)

## kit-browser (1)

- `browser-pagepanel--in-a-tab` (pixels): pixels: a spot at 40, 145, 10×10, is #d2d2cf on the web and #c8c7c5 on native (10 of 255 apart)

## kit-composer (10)

- `composer-composer--adding-files` (motion): motion: at 33 ms, part "file#3": height 50.47 → 50.54 (±0.021)
- `composer-composer--choosing-the-microphone-while-dictating` (motion, pixels, texts, tree): tree: button "Stop dictating, 0:04" [3] is missing on native
- `composer-composer--long-dictation` (motion, pixels): pixels: a spot at 545, 295, 35×25, is #838281 on the web and #c0beba on native (60 of 255 apart)
- `composer-composer--narrow-foot` (texts): texts: "0:05" at 189.8,408.66 isn't on native
- `composer-composer--undo-brings-back-an-image-dark` (motion): motion: native has no sample at 1500 ms
- `composer-composer--undo-brings-back-an-image` (motion): motion: native has no sample at 1500 ms
- `composer-dictationpill--width-holds` (motion, pixels, texts): texts: "so the scroll on this task jumps back to" at 154.5,50.3 isn't on native
- `composer-mergingpill--all-in-a-conversation` (pixels): pixels: a spot at 380, 0, 10×10, is #ebe9e3 on the web and #f4f2ec on native (9 of 255 apart)
- `composer-mergingpill--many-in-a-short-window` (motion): motion: at 0 ms, native draws part "tick", which the web doesn't
- `composer-mergingpill--many-with-a-tall-composer` (motion): motion: at 0 ms, native draws part "tick", which the web doesn't

## kit-coordinator (1)

- `coordinator-presetoffer--nearly` (pixels): pixels: a spot at 105, 445, 110×35, is #fcfbf8 on the web and #ebe3f7 on native (24 of 255 apart)

## kit-outputs (6)

- `outputs-linecomments--by-key` (boxes, motion, play, texts, tree): play: native's play stopped at step 2: {"assert":"focused","target":{"role":"button","name":"Comment on line 23","in":"document"}}: focus is on button “Comment on line 22”
- `outputs-linecomments--empty` (motion): motion: at 0 ms, part "line span#34": width 20.52 → 41.02 (±0.02)
- `outputs-linecomments--gathering` (motion): motion: at 0 ms, part "sign span": color #5b1d15 → #14391f
- `outputs-shipbutton--guide-edits` (motion): motion: at 16 ms, part "knob": dx 10.72 → 10.56 (±0.074)
- `outputs-shipbutton--guide-no-reviewer` (motion): motion: at 16 ms, part "option": dx -6.18 → -10.05 (±0.062), scale 1.049 → 1.042 (±0.001), width 90.78 → 83.17 (±0.042)
- `outputs-whatitmade--amended-feature` (motion): motion: at 16 ms, native draws img "The refunds page with a generic error: Something went wrong." [26], which the web doesn't

## kit-screens (9)

- `screens-home--all-states` (boxes, pixels, texts): boxes: region "Why is my Mac slow" [195]: left 46.28 → 42.89, right 439.72 → 443.12
- `screens-welcome--coordinator` (motion, pixels, texts): texts: "One task. Opus 5 leads it and writes the change; GPT-5.2 reviews it. A security" at 180,435.98 isn't on native
- `screens-welcome--makers` (boxes, motion, pixels, texts): boxes: "01": left 261.93 → 375.11, top 489.26 → 442.36, right 271.91 → 385.09, bottom 500.45 → 453.55
- `screens-welcome--projects` (pixels, texts): texts: "418" at 617.92,411.2 isn't on native
- `screens-welcome--review` (boxes, motion, pixels, texts): boxes: "Review": top 311.39 → 319.89, bottom 326.39 → 334.89
- `screens-welcome--still` (motion): motion: at 16 ms, part "sealed": opacity 0.326 → 0 (±0.02), dy 5.39 → 8 (±0.08)
- `screens-whatsnew-yourworkers--fleet-dark` (pixels): pixels: a spot at 215, 85, 10×10, is #2f3146 on the web and #3f4264 on native (30 of 255 apart)
- `screens-whatsnew-yourworkers--fleet` (pixels): pixels: a spot at 225, 305, 20×20, is #2f3361 on the web and #292c49 on native (24 of 255 apart)
- `screens-whatsnew-yourworkers--one-worker` (pixels): pixels: a spot at 600, 130, 245×15, is #c9c7c3 on the web and #bebdb9 on native (10 of 255 apart)

## kit-setup (10)

- `setup-agenttabs--turned-off` (motion): motion: at 0 ms, native draws region "Models" [17], which the web doesn't
- `setup-computers-add-a-worker--cant-reach-its-workspace` (motion): motion: at 16 ms, part "card": dx -10 → -7 (±0.091), dy -8 → -6 (±0.086)
- `setup-edgemini--larger` (pixels): pixels: a spot at 500, 480, 10×10, is #babbc5 on the web and #c5c7d1 on native (11 of 255 apart)
- `setup-phones-phonelist--approval-on` (motion): motion: at 200 ms, part "remove": opacity 0.439 → 0.049 (±0.02)
- `setup-plansandreviews--changed` (motion): motion: at 16 ms, part "content": dy 1 → 0 (±0.034)
- `setup-preferences--nothing-to-choose` (pixels): pixels: a spot at 405, 480, 10×10, is #babbc5 on the web and #c5c7d1 on native (10 of 255 apart)
- `setup-projectpulse--rolling` (motion): motion: at 0 ms, part "notch" is drawn on the web and not on native
- `setup-repositoryclone--changing-where` (pixels, tree): tree: button "Choose where it goes" [15]: states collapsed → collapsed, focused
- `setup-taskfolders--remove-asks-first` (motion): motion: at 75 ms, native draws part "act", which the web doesn't
- `setup-trackerbinding--choosing` (motion): motion: at 200 ms, part "content#2": opacity 0.538 → 1 (±0.02), dx -1.2 → 0 (±0.02), dy -0.87 → 0 (±0.02), scale 0.982 → 1 (±0.001), width 127.14 → 129.53 (±0.028), height 92.26 → 94 (±0.02)

## kit-thread (4)

- `thread-lightbox--width-only` (boxes, motion): boxes: img "refunds-mobile.png" [1]: bottom 1395.25 → 656.5
- `thread-question--sent-then-answered` (motion): motion: at 0 ms, part "option" is drawn on the web and not on native
- `thread-reasoning--thinking-then-folding` (boxes, texts): boxes: "Checking how the refund router is wrapped": bottom 29.07 → 26.94
- `thread-snippet--all-states` (motion, pixels): pixels: a spot at 640, 350, 20×15, is #bab8b6 on the web and #979591 on native (33 of 255 apart)

## At scale 2 alone, light (11)

- `board-nextline--from-the-menu`
- `composer-comments--card`
- `composer-comments--hovered`
- `coordinator-taskask--every`
- `primitives-visuallyhidden--as-shown-and-as-read`
- `screens-automations--a-few-runs`
- `setup-charter--choosing-a-place`
- `setup-charter--word-open`
- `setup-controlcenter--on-windows`
- `setup-controlcenter--turning-co-author-off`
- `setup-phones-pairphone--paired`
