# Stories that differ from the web

Light at scale 1, 2,925 compared: 2,739 pass, 17 accepted, 169 below, by the crate that draws them, each with the
rules it fails and its first difference (the play's, where its play stops). Made from `bun run compare` with the
web side captured on 23 December. Dark at scale 1: 2,742 pass, 16 accepted, 167 differ.

## kit foundations (1)

- `foundations-light--sink` (pixels): pixels: a spot at 215, 435, 75×85, is #88b4f8 on the web and #6ea0fb on native (26 of 255 apart)

## kit primitives (10)

- `primitives-branchselect--open` (pixels): pixels: a spot at 70, 95, 10×10, is #c1bfbf on the web and #cac9c7 on native (10 of 255 apart)
- `primitives-dialog--stepping-back` (boxes, motion, pixels, play, texts, tree): play: native's play stopped at step 4: {"find":{"walk":"previous","of":{"ref":"shown"}},"as":"shade","optional":true}: native can't walk the document from it: the CSS engine didn't draw it
- `primitives-hovercard--citation` (boxes, texts): boxes: link "[1]" [0]: top 92 → 90, bottom 109 → 112.67
- `primitives-iconbutton--all-states` (pixels): pixels: a spot at 220, 330, 10×10, is #cfced6 on the web and #c6c7d7 on native (9 of 255 apart)
- `primitives-inkswatches--choosing-by-keyboard` (motion): motion: at 200 ms, native draws part "card#2", which the web doesn't
- `primitives-mergefeel--felt` (motion, pixels, play, texts, tree): play: native's play stopped at step 2: {"assert":"text","target":{"role":"status","in":{"ref":"thread"}},"text":"Merging"}: found nothing
- `primitives-segmented--choosing-by-keyboard` (motion): motion: at 33 ms, part "indicator": dx 149.08 → 153.52 (±1.503)
- `primitives-select--back-to-the-field` (boxes, pixels, play, texts, tree): play: native's play stopped at step 2: {"assert":"focused","target":{"role":"textbox","name":"Note"}}: focus is on combobox “Default effort”
- `primitives-select--searchable` (pixels, tree): tree: button "Claude Code model" [0]: states collapsed → collapsed, focused
- `primitives-switch--turning` (pixels): pixels: 0.70% of the pixels judged differ (4 of 570; under 0.50% may)

## kit-board (5)

- `board-board--beside-the-conversation` (pixels): pixels: a spot at 375, 115, 25×20, is #eaeaea on the web and #b6b6b6 on native (52 of 255 apart)
- `board-board--finished` (motion): motion: at 16 ms, button "Settled 2" [29]: dx 94.95 → 26.95 (±1.667)
- `board-board--sorting-running` (motion): motion: at 16 ms, part "menu": dx -51 → -53 (±0.55)
- `board-chips--pictures` (pixels): pixels: 0.58% of the pixels judged differ (140 of 24140; under 0.50% may)
- `board-foldedrow--resuming` (pixels): pixels: a spot at 240, 65, 15×15, is #e6e4df on the web and #d0cfcc on native (15 of 255 apart)

## kit-browser (1)

- `browser-pagepanel--in-a-tab` (pixels): pixels: a spot at 40, 145, 10×10, is #d2d2cf on the web and #c8c7c5 on native (10 of 255 apart)

## kit-chrome (9)

- `chrome-projecttabs--all-states` (motion, pixels): pixels: a spot at 515, 440, 10×15, is #c8c5c1 on the web and #d6d4ce on native (15 of 255 apart)
- `chrome-projecttabs--dot-into-close-dark` (motion, pixels): pixels: a spot at 195, 235, 30×35, is #322e37 on the web and #181614 on native (33 of 255 apart)
- `chrome-projecttabs--dot-into-close` (motion, pixels): pixels: a spot at 390, 235, 30×35, is #e1dbea on the web and #f9f8f5 on native (27 of 255 apart)
- `chrome-projecttabs--missed-release` (motion): motion: native has motion.json and the web hasn't
- `chrome-projecttabs--reordering` (motion): motion: at 33 ms, listitem [18]: background #ebe9e072 → #00000000
- `chrome-projecttabs--switching-opening-and-closing` (motion): motion: at 0 ms, part "arc#2" is drawn on the web and not on native
- `chrome-statusline--narrow` (pixels): pixels: a spot at 205, 540, 10×10, is #e4e1da on the web and #d9d6d0 on native (10 of 255 apart)
- `chrome-titlebar--all-states` (pixels): pixels: a spot at 455, 45, 15×20, is #a0a3da on the web and #c8c6c4 on native (39 of 255 apart)
- `chrome-windowbuttons--all-states` (motion): motion: at 150 ms, part "close::before#5": background #eb5b2bc2 → #e15121c2

## kit-composer (21)

- `composer-behind--running` (motion): motion: at 16 ms, dialog "Behind this task" [2]: dy 145.94 → 6.77 (±1.459)
- `composer-comments--all-states` (pixels): pixels: a spot at 100, 405, 10×10, is #ddcccb on the web and #e9d8d6 on native (13 of 255 apart)
- `composer-comments--hovered` (pixels): pixels: a spot at 50, 155, 10×10, is #dbcac9 on the web and #d0c1c0 on native (9 of 255 apart)
- `composer-composer--adding-files` (motion, pixels, play, texts, tree): play: native's play stopped at step 22: {"assert":"attribute","target":{"ref":"input"},"name":"accept","not":true}: it isn't there
- `composer-composer--choosing-the-microphone-while-dictating` (pixels, tree): tree: button "Choose the microphone" [4]: states collapsed → collapsed, focused
- `composer-composer--enter-ends-dictation-at-its-size` (boxes, motion, pixels, texts): boxes: root: bottom 859 → 808
- `composer-composer--file-refused` (motion): motion: at 0 ms, native draws part "composer", which the web doesn't
- `composer-composer--long-dictation` (boxes, motion, pixels, play, texts): play: native's play stopped at step 2: {"assert":"measure","left":{"scroll":"height","of":{"ref":"overlay"}},"is":">","right":{"op":"+","of":[{"client":"height","of":{"ref":"overlay"}},40]}}: 230 > 240 doesn't hold
- `composer-composer--long-queued` (pixels): pixels: a spot at 325, 305, 10×10, is #4a4a4c on the web and #404042 on native (11 of 255 apart)
- `composer-composer--queueing-and-editing` (motion): motion: native has motion.json and the web hasn't
- `composer-composer--send-held-back-when-it-fails` (motion): motion: at 0 ms, listitem [3] is drawn on the web and not on native
- `composer-composer--sending-queued-now` (motion): motion: native has motion.json and the web hasn't
- `composer-composer--undo-brings-back-an-image-dark` (motion): motion: at 0 ms, part "file" is drawn on the web and not on native
- `composer-composer--undo-brings-back-an-image` (motion): motion: at 0 ms, part "file" is drawn on the web and not on native
- `composer-dictationpill--width-holds` (pixels, texts): texts: "so the scroll on this task jumps back to the top every time" at 49.81,50.3 isn't on native
- `composer-mergingpill--all-in-a-conversation` (pixels): pixels: a spot at 380, 0, 10×10, is #ebe9e3 on the web and #f4f2ec on native (9 of 255 apart)
- `composer-mergingpill--many-in-a-short-window` (motion): motion: at 0 ms, native draws part "tick", which the web doesn't
- `composer-mergingpill--many-with-a-tall-composer` (motion): motion: at 0 ms, native draws part "tick", which the web doesn't
- `composer-mergingpill--one-at-a-time` (motion): motion: at 0 ms, native draws part "surface", which the web doesn't
- `composer-modelbrowser--switching-off` (motion): motion: at 0 ms, part "model" is drawn on the web and not on native
- `composer-placepick--open` (motion): motion: at 200 ms, button "Where it goes: Kestrel" [1]: background #f4f1ed70 → #00000000

## kit-coordinator (16)

- `coordinator-automationcard--asks-to-resume` (play): play: native's play stopped at step 3: {"assert":"focused","target":{"walk":"parent","of":{"text":"Resumed."}}}: focus is on group “”
- `coordinator-issuedraft--filed` (play): play: native's play stopped at step 2: {"assert":"attribute","target":{"ref":"link"},"name":"target","value":"_blank"}: native publishes no target attribute
- `coordinator-presetoffer--declined` (pixels): pixels: a spot at 125, 460, 15×10, is #dbdad9 on the web and #cfc8da on native (9 of 255 apart)
- `coordinator-presetoffer--name-taken` (motion): motion: at 16 ms, dialog "Keep as a preset" [16]: dy -26.82 → 2.92 (±0.287)
- `coordinator-presetoffer--nearly` (motion, pixels): pixels: a spot at 105, 445, 110×30, is #fcfbf8 on the web and #ebe3f7 on native (24 of 255 apart)
- `coordinator-presetoffer--offered` (pixels): pixels: a spot at 125, 460, 15×10, is #dbdad9 on the web and #cfc8da on native (9 of 255 apart)
- `coordinator-taskcard--widths` (pixels): pixels: a spot at 730, 330, 10×10, is #ede8f6 on the web and #e3dfec on native (10 of 255 apart)
- `coordinator-tasklaunch--a-review` (motion): motion: native has motion.json and the web hasn't
- `coordinator-tasklaunch--all-states` (pixels): pixels: a spot at 405, 885, 15×15, is #d2d1d0 on the web and #f7f6f3 on native (26 of 255 apart)
- `coordinator-tasklaunch--choosing-an-ending` (pixels): pixels: a spot at 130, 380, 10×10, is #fbfbfa on the web and #f3f3f3 on native (8 of 255 apart)
- `coordinator-tasklaunch--counting-down-with-workers-dark` (motion): motion: at 0 ms, part "bar" is drawn on the web and not on native
- `coordinator-tasklaunch--counting-down-with-workers` (motion): motion: at 0 ms, part "bar" is drawn on the web and not on native
- `coordinator-tasklaunch--held` (pixels): pixels: a spot at 130, 380, 10×10, is #fcfcfc on the web and #f4f4f4 on native (8 of 255 apart)
- `coordinator-tasklaunch--toward-a-new-branch` (pixels): pixels: a spot at 130, 380, 10×10, is #fcfcfc on the web and #f4f4f4 on native (8 of 255 apart)
- `coordinator-tasklaunch--toward-the-only-branch` (pixels): pixels: a spot at 130, 380, 10×10, is #fcfcfc on the web and #f4f4f4 on native (8 of 255 apart)
- `coordinator-tasklaunch--waits-for-other-tasks` (motion): motion: at 0 ms, part "cover" is drawn on the web and not on native

## kit-files (2)

- `files-fileviewer--before-and-after` (motion): motion: at 0 ms, part "waiting" is drawn on the web and not on native
- `files-fileviewer--slides` (pixels): pixels: a spot at 455, 235, 10×10, is #cac9c9 on the web and #c2c1c0 on native (8 of 255 apart)

## kit-home (2)

- `home-needline--long-command` (pixels): pixels: a spot at 440, 50, 10×10, is #e0dcd4 on the web and #d0cdc7 on native (11 of 255 apart)
- `home-projectlist--managed` (motion): motion: at 33 ms, part "more": opacity 0 → 0.447 (±0.02)

## kit-outputs (12)

- `outputs-changeset--refused-here` (play): play: native's play stopped at step 2: {"expect":{"call":[{"fn":["path"],"does":[{"let":"shown","be":{"get":[{"n":"path"},"firstElementChild"]}},{"ret":{"pick":[{"op":["===",{"n":"shown"},{"v":null}]},{"v":""},{"do":[{"do":[{"do":[{"list":…
- `outputs-changeview--findings-in-one-file` (motion): motion: at 0 ms, part "sign span": dy 0 → 317 (±0.02)
- `outputs-changeview--markdown-new-and-gone` (motion): motion: at 0 ms, part "indicator" is drawn on the web and not on native
- `outputs-changeview--markdown-source` (motion): motion: at 0 ms, part "indicator" is drawn on the web and not on native
- `outputs-linecomments--empty` (motion): motion: at 0 ms, part "sign span#4": dy -137 → 0 (±1.37)
- `outputs-linecomments--gathering` (motion): motion: at 0 ms, part "sign span": color #5b1d15 → #14391f
- `outputs-shipbutton--guide-edits` (motion, pixels, tree): tree: button "How far it goes" [1]: states collapsed → collapsed, focused
- `outputs-shipbutton--guide-no-reviewer` (motion): motion: at 0 ms, part "stop" is drawn on the web and not on native
- `outputs-shipbutton--sets-the-route` (motion): motion: at 0 ms, part "stop" is drawn on the web and not on native
- `outputs-usage--card` (motion): motion: motion.json is missing on native
- `outputs-whatitmade--amended-feature` (motion): motion: at 0 ms, img "The refunds page with a generic error: Something went wrong." [4]: dy 316 → 0 (±3.16)
- `outputs-whatitmade--seventy-six-pictures` (motion): motion: at 0 ms, img "The refunds page with a generic error: Something went wrong." [4]: dy 262 → 0 (±2.62)

## kit-screens (18)

- `screens-accountdoor--door` (motion, pixels): pixels: a spot at 295, 550, 25×25, is #cdcdcd on the web and #d7d7d7 on native (11 of 255 apart)
- `screens-accountdoor--narrow` (motion, pixels): pixels: a spot at 205, 550, 25×25, is #cdcdcd on the web and #d7d7d7 on native (11 of 255 apart)
- `screens-accountdoor--starting` (motion, pixels): pixels: a spot at 675, 465, 55×55, is #fcfbf8 on the web and #eae9e2 on native (22 of 255 apart)
- `screens-accountdoor--through` (motion, pixels): pixels: a spot at 295, 550, 25×25, is #cdcdcd on the web and #d7d7d7 on native (11 of 255 apart)
- `screens-artifacts--none-narrow` (pixels): pixels: a spot at 315, 315, 15×10, is #9b9a98 on the web and #8d8c8b on native (12 of 255 apart)
- `screens-artifacts--none` (pixels): pixels: a spot at 485, 315, 15×10, is #9b9a98 on the web and #8d8c8b on native (12 of 255 apart)
- `screens-automations--pausing-all` (motion): motion: at 0 ms, native draws part "dot", which the web doesn't
- `screens-home--all-states` (boxes, pixels, texts): boxes: region "Why is my Mac slow" [195]: left 46.28 → 42.89, right 439.72 → 443.12
- `screens-home--call-comes` (pixels): pixels: a spot at 15, 855, 95×35, is #a8a8a9 on the web and #edf4ff on native (85 of 255 apart)
- `screens-projecttaskrules--choosing-a-limit` (motion): motion: at 0 ms, native draws button "waits for you" [9], which the web doesn't
- `screens-projecttaskrules--choosing-accounts` (motion): motion: at 0 ms, native draws button "Work" [10], which the web doesn't
- `screens-whatsnew--dark` (motion): motion: at 0 ms, part "scene" is drawn on the web and not on native
- `screens-whatsnew--from-the-release-before` (motion): motion: at 0 ms, native draws part "ping", which the web doesn't
- `screens-whatsnew--from-two-before` (motion): motion: at 0 ms, part "scene" is drawn on the web and not on native
- `screens-whatsnew--narrow` (motion): motion: at 0 ms, part "scene" is drawn on the web and not on native
- `screens-whatsnew-yourworkers--fleet-dark` (pixels): pixels: a spot at 215, 85, 10×10, is #3a3d5c on the web and #3f4264 on native (9 of 255 apart)
- `screens-whatsnew-yourworkers--one-worker` (pixels): pixels: a spot at 600, 130, 245×15, is #c9c7c3 on the web and #bebdb9 on native (10 of 255 apart)
- `screens-workspacewelcome--opened` (motion, pixels): pixels: a spot at 20, 830, 50×70, is #efd9d3 on the web and #d6dff3 on native (29 of 255 apart)

## kit-setup (38)

- `setup-accountsignin--in-the-browser` (motion): motion: at 0 ms, native draws part "under", which the web doesn't
- `setup-accountsignin--paste-refused` (motion): motion: at 0 ms, native draws part "under", which the web doesn't
- `setup-accountsignin--walkthrough` (motion): motion: at 0 ms, native draws part "under", which the web doesn't
- `setup-charter--word-open` (pixels, texts): texts: "Catches git push origin --delete old-spike and" at 14,276.38 isn't on native
- `setup-computers-add-a-worker--cant-reach-its-workspace` (motion): motion: at 0 ms, part "card": dy -7 → -8 (±0.076)
- `setup-connectcard--focus-moves-on` (motion): motion: at 0 ms, part "card" is drawn on the web and not on native
- `setup-controlcenter--connecting-a-service` (motion): motion: at 0 ms, native draws part "detail", which the web doesn't
- `setup-controlcenter--in-other-apps` (motion): motion: at 0 ms, native draws part "pictureImage", which the web doesn't
- `setup-controlcenter--on-linux-without-a-tray` (pixels): pixels: a spot at 480, 170, 20×25, is #15151a on the web and #030409 on native (17 of 255 apart)
- `setup-controlcenter--on-windows` (motion, pixels): pixels: a spot at 460, 245, 10×10, is #a8aab4 on the web and #9597a0 on native (9 of 255 apart)
- `setup-controlcenter--opening-a-module` (motion): motion: at 0 ms, native draws part "pictureImage", which the web doesn't
- `setup-controlcenter--stepping-back` (motion): motion: at 0 ms, native draws part "pictureImage", which the web doesn't
- `setup-controlcenter--turning-co-author-off` (motion): motion: at 75 ms, dialog "Settings" [1]: dy -23.29 → -25.72 (±0.44), height 329.49 → 324.63 (±0.764)
- `setup-edgemini--all-states` (pixels): pixels: a spot at 425, 690, 20×20, is #838386 on the web and #727376 on native (17 of 255 apart)
- `setup-edgemini--larger` (pixels): pixels: 1.78% of the pixels judged differ (254 of 14288; under 0.50% may)
- `setup-phones-phonelist--approval-on` (motion): motion: at 200 ms, part "remove": opacity 0.439 → 0.049 (±0.02)
- `setup-plansandreviews--changed` (motion): motion: at 16 ms, part "content": dy 1 → 0 (±0.034)
- `setup-preferences--agents-at-once-compact` (motion): motion: at 0 ms, part "breathe" is drawn on the web and not on native
- `setup-preferences--agents-at-once-fewer-for-now` (motion): motion: at 0 ms, part "thumb" is drawn on the web and not on native
- `setup-preferences--agents-at-once-setting` (motion): motion: at 0 ms, part "breathe" is drawn on the web and not on native
- `setup-preferences--nothing-to-choose` (pixels): pixels: 0.54% of the pixels judged differ (258 of 47564; under 0.50% may)
- `setup-projectnotes--editing` (motion): motion: at 0 ms, native draws part "actions", which the web doesn't
- `setup-projectpulse--rolling` (motion): motion: at 0 ms, part "mark" is drawn on the web and not on native
- `setup-storage--copy-refused` (motion): motion: at 0 ms, native draws listitem [8], which the web doesn't
- `setup-taskfolderplace--low` (pixels): pixels: a spot at 120, 450, 10×10, is #242426 on the web and #38383a on native (14 of 255 apart)
- `setup-taskfolderplace--missing` (pixels): pixels: a spot at 120, 450, 10×10, is #242426 on the web and #38383a on native (14 of 255 apart)
- `setup-taskfolders--folders` (motion): motion: at 16 ms, button "CI on Windows: checks, unit tests and an e2e smoke today 2.4 GB" [8] is drawn on the web and not on native
- `setup-taskfolders--remove-asks-first` (motion): motion: at 16 ms, dialog "Finished tasks’ folders" [3]: dy -6.73 → -5.95 (±0.067), height 322.89 → 285.45 (±0.134)
- `setup-tooltiles-addserverdialog--blank` (motion): motion: at 16 ms, dialog "Add an MCP server" [0]: dy -19.5 → 0 (±0.195), height 356.76 → 394.7 (±0.537)
- `setup-tooltiles-addserverdialog--command` (boxes, motion): boxes: "npx -y @modelcontextprotocol/server-postgres "postgresql://localhost/my db"": left 187 → 144.87, right 722.14 → 680.01
- `setup-tooltiles-addserverdialog--pick-agents` (motion): motion: at 0 ms, dialog "Add an MCP server" [0]: dy -13.34 → 0 (±0.133)
- `setup-tooltiles-servertiles--crowded-opened` (motion): motion: at 0 ms, part "mark" is drawn on the web and not on native
- `setup-tooltiles-servertiles--long-names` (motion): motion: motion.json is missing on native
- `setup-tooltiles-servertiles--opens-in-place` (motion): motion: at 75 ms, part "detail#2" is drawn on the web and not on native
- `setup-tooltiles-servertiles--removing` (motion): motion: at 75 ms, part "overlay#2" is drawn on the web and not on native
- `setup-tooltiles-servertiles--turning-sync-on` (motion): motion: at 16 ms, part "cell": background #00000000 → #ffffff
- `setup-tooltiles-skilltiles--same-skills` (motion): motion: at 75 ms, switch "Same skills everywhere" [13]: background #14141971 → #14141880
- `setup-trackerbinding--choosing` (motion, pixels, tree): tree: combobox "Team" [3]: states collapsed → collapsed, focused

## kit-thread (34)

- `thread-artifactpicture--drawing` (pixels): pixels: a spot at 460, 155, 10×10, is #9f9d9b on the web and #969592 on native (9 of 255 apart)
- `thread-asides--on-the-coordinator` (motion): motion: at 16 ms, part "dot#2": dx 0.89 → 0 (±0.02), dy 3.64 → 0 (±0.036), scale 0.854 → 0.82 (±0.001)
- `thread-canvas--a-boards-canvas` (pixels): pixels: a spot at 425, 75, 10×10, is #888889 on the web and #909092 on native (8 of 255 apart)
- `thread-canvas--a-page` (pixels): pixels: 1.62% of the pixels judged differ (13108 of 806674; under 0.50% may)
- `thread-canvas--boards-in-room` (boxes, pixels): boxes: button "Pages: Directions" [9]: left 17 → 41, top 64 → 606.97, right 109.47 → 133.47, bottom 90 → 632.97
- `thread-code--in-a-message` (motion, pixels, texts, tree): tree: button "Open src/refunds/limits.ts:22–33" [0]: states expanded → collapsed
- `thread-code--on-the-workbench` (motion): motion: at 0 ms, part "lines" is drawn on the web and not on native
- `thread-commands--failure` (boxes, pixels): boxes: "✖ 2 problems (1 error, 1 warning)": right 345.58 → 348.3
- `thread-gallery--grouped` (motion): motion: at 0 ms, img "The refunds page saying too many refunds right now, sent again in 12 seconds." [3]: dy 24 → 0 (±0.24)
- `thread-gallery--recording` (motion): motion: at 16 ms, img "opening.gif" [1]: opacity 0 → 0.422 (±0.02)
- `thread-graph--all-states` (boxes, motion, texts): boxes: button "Undo" [1]: left 588.41 → 581.88
- `thread-lightbox--width-only` (boxes, motion): boxes: img "refunds-mobile.png" [1]: bottom 1395.25 → 656.5
- `thread-markdown--all-states` (boxes): boxes: columnheader "Finding" [53]: right 270.66 → 265.63
- `thread-markdown--diagram-source` (motion): motion: at 0 ms, native draws part "copy", which the web doesn't
- `thread-markdown--long-table` (boxes, pixels, texts): boxes: root: bottom 861.42 → 915.8
- `thread-permission--allow-always-by-prefix` (motion): motion: at 200 ms, part "card": scale 1.005 → 1 (±0.001), width 703.47 → 700 (±0.188), height 318.92 → 317.34 (±0.085)
- `thread-permission--only-by-prefix` (pixels): pixels: 1.47% of the pixels judged differ (1416 of 96582; under 0.50% may)
- `thread-permission-can-t-be-undone--not-now` (motion): motion: at 0 ms, part "button": dx 15.77 → 15 (±0.158)
- `thread-question--sent-then-answered` (motion): motion: at 0 ms, part "option" is drawn on the web and not on native
- `thread-reasoning--thinking-then-folding` (boxes, pixels, texts): boxes: "Checking how the refund router is wrapped": bottom 29.07 → 26.94
- `thread-selectedwords--quoted-dark` (motion): motion: at 16 ms, part "composer": dy -41.5 → 0 (±0.765), height 117 → 201 (±1.53)
- `thread-selectedwords--quoted` (motion): motion: at 16 ms, part "composer": dy -41.5 → 0 (±0.765), height 117 → 201 (±1.53)
- `thread-selectedwords--scrolled-under-the-bar-dark` (motion, pixels, play): play: native's play stopped at step 11: {"assert":"absent","target":{"role":"button","name":"Quote","in":"document"}}: it is there
- `thread-selectedwords--scrolled-under-the-bar` (motion, pixels, play): play: native's play stopped at step 11: {"assert":"absent","target":{"role":"button","name":"Quote","in":"document"}}: it is there
- `thread-selectedwords--undo-takes-it-back` (motion): motion: motion.json is missing on native
- `thread-snippet--all-states` (motion, pixels): pixels: a spot at 640, 540, 20×15, is #bebcb9 on the web and #9e9b97 on native (27 of 255 apart)
- `thread-stepgraph--goes-to-what-was-said` (motion): motion: native has motion.json and the web hasn't
- `thread-stepgraph--opens-a-report` (boxes, motion, pixels, play, texts): play: native's play stopped at step 2: {"find":{"role":"dialog","name":"Review 1","wait":true,"in":"document"},"as":"panel"}: found nothing
- `thread-task-thread--live-turn` (motion): motion: at 2500 ms, part "sheen#2": dx 99.76 → 105.63 (±1.761)
- `thread-taskface--with-a-canvas` (pixels): pixels: 25.99% of the pixels judged differ (195234 of 751159; under 0.50% may)
- `thread-taskface--with-the-browser` (pixels): pixels: 3.97% of the pixels judged differ (29634 of 746681; under 0.50% may)
- `thread-threadnavigator--with-screenshots-in-narrow-pane` (pixels): pixels: a spot at 45, 815, 15×15, is #f0eee8 on the web and #e1dfd9 on native (15 of 255 apart)
- `thread-undoturn--restored` (pixels): pixels: a spot at 770, 240, 10×10, is #58585a on the web and #505052 on native (9 of 255 apart)
- `thread-you--all-states` (motion): motion: native has no sample at 2000 ms
