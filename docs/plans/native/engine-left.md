# Stories that differ from the web

Light at scale 1, 2,535 compared: 2,269 pass, 15 accepted, 251 below, by the crate that draws them, each with the
rules it fails and its first difference (the play's, where its play stops). Made from `bun run compare` with the
web side captured on 22 December, before the light's rise and sinking were fixed there; capture the web side again before
comparing. Dark at scale 1 differs in the same stories but for a dozen each way: 2,260 pass, 15 accepted, 258 differ.

## kit foundations (4)

- `foundations-light--drift` (motion): motion: at 150 ms, part "column#12": dy 91.62 → 89.69 (±1.119), height 0 → 3.86 (±2.239)
- `foundations-light--low` (motion): motion: at 150 ms, part "column#12": dy 44.33 → 43.4 (±0.542), height 0 → 1.86 (±1.083)
- `foundations-light--sink` (motion): motion: at 150 ms, part "column#12": dy 91.62 → 89.69 (±1.119), height 0 → 3.86 (±2.239)
- `foundations-light--still` (motion): motion: motion.json is missing on native

## kit primitives (11)

- `primitives-dialog--stepping-back` (boxes, motion, pixels, play, texts, tree): play: native's play stopped at step 4: {"find":{"walk":"previous","of":{"ref":"shown"}},"as":"shade","optional":true}: native can't walk the document from it: the CSS engine didn't draw it
- `primitives-hovercard--citation` (boxes, texts): boxes: link "[1]" [0]: top 92 → 90, bottom 109 → 112.67
- `primitives-inkswatches--choosing-by-keyboard` (motion): motion: at 200 ms, native draws part "card#2", which the web doesn't
- `primitives-menu--settings-in-place` (motion): motion: at 16 ms, menuitemradio "Auto" [4] is drawn on the web and not on native
- `primitives-mergefeel--felt` (motion, play, texts, tree): play: native's play stopped at step 2: {"assert":"text","target":{"role":"status","in":{"ref":"thread"}},"text":"Merging"}: found nothing
- `primitives-nextstep--two-steps` (play): play: native's play stopped at step 3: {"assert":"attribute","target":{"ref":"buttons","all":true,"index":1},"name":"class","value":{"regexp":"signal"}}: its class is button quiet small
- `primitives-resizehandle--committing-once` (motion, play): play: native's play stopped at step 2: {"assert":"text","target":{"testId":"kept"},"text":"336 352"}: found nothing
- `primitives-segmented--choosing-by-keyboard` (motion): motion: at 0 ms, radio "Low" [1]: width 61.38 → 61.36 (±0.02)
- `primitives-select--back-to-the-field` (boxes, play, texts, tree): play: native's play stopped at step 2: {"assert":"focused","target":{"role":"textbox","name":"Note"}}: focus is on combobox “Default effort”
- `primitives-select--searchable` (tree): tree: button "Claude Code model" [0]: states collapsed → collapsed, focused
- `primitives-switch--turning` (pixels): pixels: 0.70% of the pixels judged differ (4 of 570; under 0.50% may)

## kit-board (27)

- `board-acceptcard--all-states` (motion): motion: motion.json is missing on native
- `board-artifacttile--press-reaches` (play): play: native's play stopped at step 2: {"expect":{"do":[{"q":{"body":true}},"elementFromPoint",[{"op":["+",{"get":[{"rect":"box"},"x"]},{"op":["/",{"get":[{"rect":"box"},"width"]},{"v":2}]}]},{"op":["+",{"get":[{"rect":"box"},"y"]},{"op":[…
- `board-board--all-states` (motion): motion: at 0 ms, button "Collapse Running" [27] is drawn on the web and not on native
- `board-board--beside-the-conversation` (motion): motion: at 50 ms, part "now i::after": dx 0.78 → 0.56 (±0.162)
- `board-board--finished` (boxes, motion, play, texts, tree): play: native's play stopped at step 1: {"assert":"present","target":{"text":"kept 2d ago"}}: found nothing
- `board-board--needs-you-stays-open` (motion): motion: at 0 ms, button "Needs you stays open while something waits on you" [56] is drawn on the web and not on native
- `board-board--opening-a-card` (motion): motion: at 75 ms, article [21]: dx -17.45 → -13.17 (±0.4), scale 0.954 → 0.966 (±0.001), width 243.03 → 245.88 (±0.267)
- `board-board--pointing-at-a-lane` (play): play: native's play stopped at step 1: {"called":"onPointerLane","with":["next"],"last":true}: onPointerLane: its last call was
- `board-board--sorting-running` (motion, play, texts, tree): play: native's play stopped at step 4: {"assert":"attribute","target":{"role":"button","name":"Sort Running","in":{"ref":"lane"}},"name":"class","value":{"regexp":"sorted"}}: its class is button small default
- `board-boardcard--all-states` (boxes): boxes: root: bottom 3080.42 → 3057.61
- `board-boardcard--crowded-marks` (pixels, play): play: native's play stopped at step 3: {"expect":{"get":[{"n":"box"},"right"]},"to":"toBeLessThanOrEqual","args":[{"get":[{"rect":"card"},"right"]}]}: 225 isn't toBeLessThanOrEqual 216
- `board-boardcard--long-footers` (play): play: native's play stopped at step 6: {"expect":{"do":[{"do":[{"q":{"ref":"from"}},"closest",[{"v":"p"}]]},"getAttribute",[{"v":"title"}]]},"to":"toBe","args":[{"v":{"$stringContaining":"A nightly automation"}}]}: null isn't toBe {"$string
- `board-boardcard--ready-checks-failed-with-push` (play): play: native's play stopped at step 0: {"assert":"attribute","target":{"role":"button","name":"Push 1 commit to #344"},"name":"class","value":{"regexp":"signal"}}: its class is button quiet small
- `board-boardcard--ready-push-resolves-conflict-narrow` (play): play: native's play stopped at step 6: {"expect":{"do":[{"q":{"ref":"button"}},"matches",[{"v":":focus-visible"}]]},"to":"toBe","args":[{"v":false}]}: true isn't toBe false
- `board-boardcard--runs-on-a-worker-narrow` (play): play: native's play stopped at step 2: {"assert":"attribute","target":{"ref":"tag"},"name":"title","value":"Runs on gpu-runner-frankfurt-02.internal.example, offline"}: its title is not set
- `board-boardcard--started-by-a-long-title` (play): play: native's play stopped at step 6: {"assert":"measure","left":{"scroll":"width","of":{"ref":"link"}},"is":">","right":{"client":"width","of":{"ref":"link"}}}: 116 > 116 doesn't hold
- `board-boardcard--translated` (play, texts): play: native's play stopped at step 0: {"assert":"present","target":{"text":"Prüfung"}}: found nothing
- `board-callcard--all-states` (motion): motion: motion.json is missing on native
- `board-chips--all-states` (boxes, texts, tree): tree: native has a list [8] that the web hasn't
- `board-chips--pictures` (pixels): pixels: 0.58% of the pixels judged differ (140 of 24140; under 0.50% may)
- `board-nextline--different-heights` (boxes, motion, play, tree): play: native's play stopped at step 15: {"expect":{"call":[{"fn":["li"],"is":{"do":[{"global":"Number"},"parseFloat",[{"op":["??",{"get":[{"do":[{"v":{"$regexp":"translateY\\((-?[\\d.]+)px\\)"}},"exec",[{"op":["??",{"get":[{"get":[{"n":"li"
- `board-nextline--dragged-across-groups` (play): play: native's play stopped at step 11: {"expect":{"get":[{"call":[{"fn":["canvas"],"is":{"do":[{"global":"Array"},"from",[{"do":[{"n":"canvas"},"querySelectorAll",[{"v":"li [title]"}]]},{"fn":["title"],"is":{"do":[{"n":"title"},"getAttribu
- `board-nextline--dragging` (boxes, motion, play, tree): play: native's play stopped at step 11: {"expect":{"call":[{"fn":["canvas"],"is":{"do":[{"global":"Array"},"from",[{"do":[{"n":"canvas"},"querySelectorAll",[{"v":"li [title]"}]]},{"fn":["title"],"is":{"do":[{"n":"title"},"getAttribute",[{"v
- `board-nextline--from-the-keys` (motion, play): play: native's play stopped at step 3: {"expect":{"call":[{"fn":["canvas"],"is":{"do":[{"global":"Array"},"from",[{"do":[{"n":"canvas"},"querySelectorAll",[{"v":"li [title]"}]]},{"fn":["title"],"is":{"do":[{"n":"title"},"getAttribute",[{"v…
- `board-nextline--from-the-menu` (motion, play): play: native's play stopped at step 6: {"expect":{"call":[{"fn":["canvas"],"is":{"do":[{"global":"Array"},"from",[{"do":[{"n":"canvas"},"querySelectorAll",[{"v":"li [title]"}]]},{"fn":["title"],"is":{"do":[{"n":"title"},"getAttribute",[{"v…
- `board-nextline--scrolling` (boxes, motion, play, texts, tree): play: native's play stopped at step 2: it isn't there
- `board-scratchshelf--clears` (motion): motion: at 0 ms, button "Clear “Why is the board slow to open?”" [11] is drawn on the web and not on native

## kit-chrome (18)

- `chrome-finder--keyboard` (pixels, play, texts, tree): play: native's play stopped at step 12: {"called":"opened","local":true,"prop":"onOpen","with":["t414"]}: opened: its calls were [["t416"]]
- `chrome-finder--press-and-escape` (play): play: native's play stopped at step 3: {"do":"click","target":{"role":"option","name":{"regexp":"Fix the flaky refund settlement test"},"wait":true,"in":"document"}}: found nothing
- `chrome-projectheader--made-of` (motion, play, texts, tree): play: native's play stopped at step 2: {"assert":"texts","target":{"role":"menuitem","in":{"ref":"menu"},"all":true},"texts":["kestrel-apiOpen on GitHub","kestrel-webOpen on GitHub","kestrel-infraOpen on GitHub","KES issuesOpen in Linear"]…
- `chrome-projectheader--what-needs-you` (motion): motion: at 200 ms, part "preview": dx -2.77 → 2.77 (±0.032), dy -1.76 → -1.44 (±0.02), height 186.7 → 152.35 (±0.041)
- `chrome-projecttabs--all-states` (boxes, motion): boxes: button "CPU 63%, MEM 61%" [158]: left 598.28 → 600.23, right 727.91 → 725.97
- `chrome-projecttabs--dot-into-close-dark` (motion): motion: at 0 ms, part "arc" is drawn on the web and not on native
- `chrome-projecttabs--dot-into-close` (motion): motion: at 0 ms, part "arc" is drawn on the web and not on native
- `chrome-projecttabs--every-line` (boxes): boxes: list [8]: right 216.05 → 210.05
- `chrome-projecttabs--missed-release` (motion): motion: native has motion.json and the web hasn't
- `chrome-projecttabs--reordering` (boxes, motion, pixels, texts, tree): tree: native has a button "All open projects" [21] that the web hasn't
- `chrome-projecttabs--switching-opening-and-closing` (motion): motion: at 0 ms, part "arc" is drawn on the web and not on native
- `chrome-projecttabs--with-settings` (motion): motion: at 0 ms, part "arc" is drawn on the web and not on native
- `chrome-taskheader--waiting` (motion): motion: at 0 ms, part "card": height 105.56 → 122.56 (±0.042)
- `chrome-taskmenu--changing-conflicts` (motion): motion: at 16 ms, menuitemradio "Off" [6] is drawn on the web and not on native
- `chrome-taskparts--a-failing-check` (boxes): boxes: "✗ e2e · macOS": right 318.17 → 311.06
- `chrome-updates--put-aside` (texts): texts: native paints "Still in Settings › Computers" at 711.17,9, which the web doesn't
- `chrome-windowbuttons--all-states` (motion): motion: at 150 ms, part "close::before#5": background #eb5b2bc2 → #e15121c2
- `chrome-workstatus--at-the-start` (play): play: native's play stopped at step 3: {"assert":"attribute","target":{"walk":"parent","of":{"ref":"list"}},"name":"data-align","value":"start"}: its parent isn't one the CSS engine drew

## kit-composer (30)

- `composer-behind--heard` (boxes): boxes: root: right 656 → 884
- `composer-behind--running` (motion): motion: at 16 ms, dialog "Behind this task" [2]: dy 145.94 → 6.77 (±1.459)
- `composer-composer--adding-files` (boxes, motion, play, texts, tree): play: native's play stopped at step 22: {"assert":"attribute","target":{"ref":"input"},"name":"accept","not":true}: it isn't there
- `composer-composer--all-states` (motion): motion: at 0 ms, button "Send" [21] is drawn on the web and not on native
- `composer-composer--choosing-the-microphone-while-dictating` (texts, tree): tree: button "Stop dictating, 0:05" [3] is missing on native
- `composer-composer--dictation-downloading` (boxes): boxes: "Before the PR,": right 110.02 → 106.28
- `composer-composer--enter-ends-dictation-at-its-size` (boxes, motion, pixels, texts): boxes: root: bottom 859 → 808
- `composer-composer--file-refused` (boxes, motion): boxes: img "shot.png" [3]: left 11 → 32, top 94.67 → 115.67, right 67 → 46, bottom 150.67 → 129.67
- `composer-composer--long-dictation` (boxes, motion, play, texts): play: native's play stopped at step 2: {"assert":"measure","left":{"scroll":"height","of":{"ref":"overlay"}},"is":">","right":{"op":"+","of":[{"client":"height","of":{"ref":"overlay"}},40]}}: 230 > 240 doesn't hold
- `composer-composer--narrow-foot` (texts): texts: "0:05" at 189.8,408.66 isn't on native
- `composer-composer--queueing-and-editing` (motion): motion: native has motion.json and the web hasn't
- `composer-composer--send-goes-with-the-transcript` (motion): motion: native has no sample at 1500 ms
- `composer-composer--send-held-back-when-it-fails` (motion): motion: at 0 ms, listitem [3] is drawn on the web and not on native
- `composer-composer--sending-queued-now` (motion): motion: native has motion.json and the web hasn't
- `composer-composer--sends-on-enter` (motion): motion: at 0 ms, textbox "Tell the lead" [0] is drawn on the web and not on native
- `composer-composer--undo-brings-back-an-image-dark` (motion): motion: at 0 ms, part "image" is drawn on the web and not on native
- `composer-composer--undo-brings-back-an-image` (motion): motion: at 0 ms, part "image" is drawn on the web and not on native
- `composer-composer--with-files-and-images` (motion): motion: at 0 ms, part "file" is drawn on the web and not on native
- `composer-dictationpill--width-holds` (texts): texts: "so the scroll on this task jumps back to the top" at 111.89,50.3 isn't on native
- `composer-mergingpill--many-in-a-short-window` (motion): motion: at 0 ms, native draws part "tick", which the web doesn't
- `composer-mergingpill--many-with-a-tall-composer` (motion): motion: at 0 ms, native draws part "tick", which the web doesn't
- `composer-mergingpill--narrow-crowded-opened` (motion): motion: at 16 ms, part "dot::after#3": dx 0 → -188 (±0.02), dy 0 → -254 (±0.02), scale 0.6 → 1 (±0.002)
- `composer-mergingpill--narrow-opened` (motion): motion: at 16 ms, part "dot::after#2": dx 0 → -239.88 (±0.02), dy 0 → -286 (±0.02), scale 0.6 → 1 (±0.002)
- `composer-mergingpill--one-at-a-time` (motion): motion: at 0 ms, native draws part "dot::after", which the web doesn't
- `composer-mergingpill--opened` (motion): motion: at 16 ms, part "dot::after#2": dx 0 → -369.55 (±0.02), dy 0 → -286 (±0.02), scale 0.6 → 1 (±0.002)
- `composer-mergingpill--sent-back-opened` (motion): motion: at 0 ms, part "behind" is drawn on the web and not on native
- `composer-modelbrowser--switching-off` (motion): motion: at 0 ms, part "model" is drawn on the web and not on native
- `composer-placepick--dark` (motion): motion: at 16 ms, part "menu": height 185.5 → 218.44 (±0.074)
- `composer-placepick--open` (motion): motion: at 16 ms, part "menu": height 185.5 → 218.44 (±0.074)
- `composer-running--on-a-branch` (tree): tree: button "Running 2 processes" [0]: states collapsed → collapsed, focused

## kit-files (8)

- `files-fileviewer--before-and-after` (motion, play): play: native's play stopped at step 1: {"assert":"attribute","target":{"role":"img","name":"refunds.svg"},"name":"src","value":"data:image/svg+xml,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20width%3D%22480%22%20height%3D%…
- `files-fileviewer--finding` (boxes, motion): boxes: link "The terms are on example.com." [14]: right 470.37 → 483.91
- `files-fileviewer--pdf-dark` (boxes): boxes: link "The terms are on example.com." [10]: right 470.37 → 483.91
- `files-fileviewer--pdf` (boxes): boxes: link "The terms are on example.com." [10]: right 470.37 → 483.91
- `files-fileviewer--slides` (boxes, pixels): boxes: link "The terms are on example.com." [10]: right 439.94 → 451.37
- `files-fileviewer--unopened` (boxes): boxes: link "The terms are on example.com." [11]: right 470.37 → 483.91
- `files-fileviewer--workbook-dark` (tree): tree: gridcell "Globex" [10]: depth 3 → 2
- `files-fileviewer--workbook` (tree): tree: gridcell "Globex" [10]: depth 3 → 2

## kit-home (2)

- `home-needline--answering` (motion): motion: motion.json is missing on native
- `home-projectlist--managed` (motion, tree): tree: button "Manage Ferrous" [15]: description "Manage Ferrous" → ""

## kit-outputs (19)

- `outputs-changeset--all-states` (boxes): boxes: root: bottom 7566.28 → 7528.78
- `outputs-changeset--branch-pushed` (play): play: native's play stopped at step 2: {"assert":"attribute","target":{"role":"link","name":{"regexp":"Open a pull request on GitHub"}},"name":"href","value":"https://github.com/kestrel/api/compare/main...althar/return-409-on-reuse?expand=…
- `outputs-changeset--refused-here` (play, texts): play: native's play stopped at step 1: {"find":{"title":"tests/unit/middleware.test.js"},"as":"path"}: found nothing
- `outputs-changeset--ship-while-queued` (boxes, pixels): boxes: root: bottom 449.94 → 431.19
- `outputs-changetrack--all-states` (boxes): boxes: radio "All" [133]: right 63.98 → 60.13
- `outputs-changetrack--four-repositories` (boxes): boxes: radio "All" [15]: right 51.98 → 49.36
- `outputs-linecomments--in-the-thread` (boxes, pixels, tree): tree: button "Open src/refunds/router.ts, lines 22–23, in the diff" [1]: description "src/refunds/router.ts" → ""
- `outputs-mergeneeds--in-the-queue` (boxes, motion): boxes: status [7]: left 67.59 → 18, right 177.98 → 227.59
- `outputs-nooutputs--all-states` (boxes, motion, pixels, texts): boxes: region "Nothing changed yet" [0]: bottom 452.5 → 503.95
- `outputs-nooutputs--ended` (motion): motion: at 0 ms, part "column" is drawn on the web and not on native
- `outputs-nooutputs--many` (motion): motion: at 150 ms, part "column#12": dy 54.11 → 52.96 (±0.661), height 0 → 2.28 (±1.322)
- `outputs-nooutputs--nothing-looked-at` (motion): motion: at 150 ms, part "column#12": dy 54.11 → 52.96 (±0.661), height 0 → 2.28 (±1.322)
- `outputs-nooutputs--working` (motion): motion: at 150 ms, part "column#12": dy 54.11 → 52.96 (±0.661), height 0 → 2.28 (±1.322)
- `outputs-shipbutton--all-states` (boxes, motion, pixels): boxes: button "Ship review, then push, then ready" [6]: left 451 → 455.08, right 723 → 718.92
- `outputs-shipbutton--guide-edits` (motion): motion: at 16 ms, part "switch": dx -1.2 → 0 (±0.02), dy 0.92 → 0 (±0.02), scale 1.042 → 1 (±0.001)
- `outputs-shipbutton--guide-no-reviewer` (boxes, motion, play, texts, tree): play: native's play stopped at step 4: {"assert":"visible","target":{"title":"This task has no reviewer","in":{"ref":"dialog"}}}: found nothing
- `outputs-shipbutton--sets-the-route` (motion, play): play: native's play stopped at step 5: {"assert":"present","target":{"label":"push, then ready, then merge"}}: found nothing
- `outputs-usage--card` (motion, play): play: native's play stopped at step 5: {"assert":"attribute","target":{"ref":"toggle"},"name":"aria-expanded","value":"true"}: its aria-expanded is false
- `outputs-usage--per-use` (play): play: native's play stopped at step 0: {"assert":"attribute","target":{"text":"~$21.59"},"name":"title","value":"An estimate"}: its title is not set

## kit-setup (75)

- `setup-accounts--editing` (motion): motion: at 200 ms, part "menu#3" is drawn on the web and not on native
- `setup-accountsignin--in-the-browser` (boxes, motion): boxes: "AB12-CD34": left 70 → 73.44, right 145.53 → 142.08
- `setup-accountsignin--naming` (boxes): boxes: "Side project": left 60 → 63.3, right 140.55 → 137.24
- `setup-accountsignin--paste-refused` (motion): motion: at 0 ms, native draws part "under", which the web doesn't
- `setup-accountsignin--walkthrough` (motion): motion: at 0 ms, native draws part "under", which the web doesn't
- `setup-agenttabs--all-states` (boxes, motion, texts): boxes: banner [16]: right 405 → 696, bottom 313.5 → 245.5
- `setup-agenttabs--one-at-a-time` (play): play: native's play stopped at step 8: {"assert":"present","target":{"role":"heading","name":"Claude Code","level":3}}: found nothing
- `setup-agenttabs--turned-off` (play): play: native's play stopped at step 5: {"assert":"attribute","target":{"ref":"use"},"name":"aria-checked","value":"true"}: its aria-checked is false
- `setup-charter--adding-empty` (pixels): pixels: 0.54% of the pixels judged differ (336 of 62020; under 0.50% may)
- `setup-charter--adding-typed` (pixels): pixels: 0.53% of the pixels judged differ (315 of 59559; under 0.50% may)
- `setup-charter--typing` (pixels): pixels: 0.53% of the pixels judged differ (315 of 59559; under 0.50% may)
- `setup-charter--word-open` (texts): texts: "Catches git push origin --delete old-spike and" at 14,276.38 isn't on native
- `setup-computers--agent-could-not-start-out-of-reach` (play): play: native's play stopped at step 2: {"assert":"present","target":{"text":"systemctl --user start althar-worker-check.service"}}: found nothing
- `setup-computers--never-connected-opened` (motion): motion: at 0 ms, part "caret": scale 1 → 0.985 (±0.001)
- `setup-computers-add-a-worker--cant-reach-its-workspace` (motion): motion: at 0 ms, part "card": dy -7 → -8 (±0.076)
- `setup-computers-add-a-worker--with-a-code` (play): play: native's play stopped at step 0: {"assert":"present","target":{"text":{"regexp":"althar-worker\\.sh \\| ALTHAR_RELEASE_BASE=\\S+\\/host-v0\\.11\\.0 sh -s -- join"},"in":"document"}}: found nothing
- `setup-connectcard--focus-moves-on` (motion): motion: at 0 ms, part "card" is drawn on the web and not on native
- `setup-controlcenter--connecting-a-service` (motion, play): play: native's play stopped at step 1: {"assert":"style","target":{"ref":"panel"},"property":"width","value":"800px","inline":true}: its width is “”
- `setup-controlcenter--in-other-apps` (motion): motion: at 0 ms, native draws part "pictureImage", which the web doesn't
- `setup-controlcenter--on-windows` (motion): motion: at 0 ms, part "fit" is drawn on the web and not on native
- `setup-controlcenter--opening-a-module` (boxes, motion, pixels, texts, tree): tree: banner [2] in layer 1 is missing on native
- `setup-controlcenter--stepping-back` (motion, tree): tree: button "Settings" [0]: description "Settings" → ""
- `setup-controlcenter--turning-co-author-off` (motion): motion: at 0 ms, part "fit" is drawn on the web and not on native
- `setup-edgemini--larger` (pixels): pixels: 2.02% of the pixels judged differ (289 of 14288; under 0.50% may)
- `setup-firstconnections--walking` (motion): motion: at 0 ms, part "card div" is drawn on the web and not on native
- `setup-instructions--changing` (play): play: native's play stopped at step 9: {"assert":"value","target":{"ref":"field"},"value":"Write in British English, and keep replies short: a line or two unless I ask for more.\n\nRun the tests with `bun run test` before you say something…
- `setup-instructions--near-the-limit` (boxes, tree): tree: textbox "Instructions" [0]: value "Write in British English, and keep replies short: a line or two unless I ask for more.\n\nRun the tests with `bun run test` before you say something works.\nAsk me before adding a dependency.        
- `setup-newprojectdefaults--account-strategies` (motion, tree): tree: native has a combobox "When a task is done" [0] that the web hasn't
- `setup-othertools--take-and-open` (boxes, motion, pixels, play, texts, tree): play: native's play stopped at step 8: {"called":"onPick","with":[["w-oslo"],true],"last":true}: onPick: its last call was [["c-4"],true]
- `setup-ownsetup--on-settings-page` (tree): tree: banner [5] is missing on native
- `setup-phones-phonelist--approval-on` (motion): motion: motion.json is missing on native
- `setup-phones-phonelist--phones` (motion): motion: at 0 ms, part "remove" is drawn on the web and not on native
- `setup-plansandreviews--changed` (motion): motion: at 16 ms, part "content": dy 1 → 0 (±0.034)
- `setup-preferences--agents-at-once-compact` (motion): motion: at 0 ms, part "breathe" is drawn on the web and not on native
- `setup-preferences--agents-at-once-fewer-for-now` (motion): motion: at 0 ms, part "thumb" is drawn on the web and not on native
- `setup-preferences--agents-at-once-setting` (motion): motion: at 0 ms, part "breathe" is drawn on the web and not on native
- `setup-preferences--nothing-to-choose` (pixels): pixels: 0.59% of the pixels judged differ (279 of 47564; under 0.50% may)
- `setup-preferences--where-it-shows` (play): play: native's play stopped at step 15: {"assert":"absent","target":{"selector":"[aria-hidden]:not([class*=radio])","in":{"closest":{"selector":"label"},"of":{"role":"radio","name":{"regexp":"Round the notch"}}}}}: nothing holding it matche
- `setup-projectnotes--as-it-is` (texts): texts: "Dependency setup runs outside the sandbox: bun" at 38,144.5 isn't on native
- `setup-projectnotes--editing` (boxes, motion, pixels, play, texts, tree): play: native's play stopped at step 9: {"assert":"absent","target":{"role":"textbox"}}: it is there
- `setup-projectnotes--failed` (texts): texts: "Dependency setup runs outside the sandbox: bun" at 38,144.5 isn't on native
- `setup-projectnotes--near-the-limit` (boxes, pixels, texts): boxes: root: bottom 261 → 273
- `setup-projectpulse--choosing-an-ink` (boxes, motion, pixels, play, tree): play: native's play stopped at step 1: {"called":"onInk","with":["rose"]}: onInk: its calls were [["moss"]]
- `setup-projectpulse--composing` (motion, play): play: native's play stopped at step 2: {"do":"fire","event":"keyDown","target":{"ref":"field"},"init":{"key":"Enter","isComposing":true}}: native can't press a key while an input method composes text: GPUI's test window has none
- `setup-projectpulse--day-pointed-at` (play): play: native's play stopped at step 3: {"assert":"present","target":{"text":{"regexp":"^Mon 15 Jun · "}}}: found nothing
- `setup-projectpulse--no-name` (motion): motion: at 0 ms, textbox "Name" [0] is drawn on the web and not on native
- `setup-projectpulse--putting-it-back` (motion): motion: at 0 ms, textbox "Name" [0] is drawn on the web and not on native
- `setup-projectpulse--renaming` (motion): motion: at 0 ms, textbox "Name" [0] is drawn on the web and not on native
- `setup-projectpulse--rolling` (motion, pixels): pixels: 5.33% of the pixels judged differ (8769 of 164368; under 0.50% may)
- `setup-repositoryfiles--in-settings` (play, texts, tree): play: native's play stopped at step 0: {"find":{"role":"dialog","name":"Kestrel’s settings","wait":true,"in":"document"},"as":"panel"}: found nothing
- `setup-repositorymap--kestrel` (motion, play): play: native's play stopped at step 4: {"assert":"count","target":{"selector":"svg g","all":true},"count":3}: 0 found
- `setup-reviewseal--picking-a-look` (play): play: native's play stopped at step 5: {"expect":{"do":[{"q":{"role":"img","in":{"js":{"q":{"role":"figure","name":"A pull request as GitHub shows it"}}}}},"getAttribute",[{"v":"src"}]]},"to":"toBe","args":[{"n":"ring"}],"not":true}: null i
- `setup-runnables--list` (motion): motion: at 0 ms, native draws part "card", which the web doesn't
- `setup-running-page--made-first` (pixels): pixels: 0.94% of the pixels judged differ (6946 of 738097; under 0.50% may)
- `setup-running-page--setup-opened` (pixels): pixels: 0.94% of the pixels judged differ (6946 of 738097; under 0.50% may)
- `setup-settinginfo--default` (motion): motion: at 300 ms, part "card" is drawn on the web and not on native
- `setup-settingsnav--all-states` (texts): texts: "Agents" is #45454c on the web and #141417 on native
- `setup-storage--copy-refused` (motion, play): play: native's play stopped at step 5: {"expect":{"get":[{"q":{"ref":"field"}},"selectionEnd"]},"to":"toBe","args":[{"v":28}]}: native publishes no selection of it
- `setup-taskfolders--folders` (motion): motion: at 16 ms, button "CI on Windows: checks, unit tests and an e2e smoke today 2.4 GB" [8] is drawn on the web and not on native
- `setup-taskfolders--remove-asks-first` (motion): motion: at 16 ms, dialog "Finished tasks’ folders" [3]: dy -6.73 → -5.95 (±0.067), height 322.89 → 285.45 (±0.134)
- `setup-taskpreviews-planpreview--changing-the-setting` (motion): motion: native has no sample at 2000 ms
- `setup-tooltiles-addserverdialog--blank` (motion): motion: at 16 ms, dialog "Add an MCP server" [0]: dy -19.5 → 0 (±0.195), height 356.76 → 394.7 (±0.537)
- `setup-tooltiles-addserverdialog--command` (boxes, motion): boxes: "npx -y @modelcontextprotocol/server-postgres "postgresql://localhost/my db"": left 187 → 144.87, right 722.14 → 680.01
- `setup-tooltiles-addserverdialog--pick-agents` (motion): motion: at 0 ms, dialog "Add an MCP server" [0]: dy -13.34 → 0 (±0.133)
- `setup-tooltiles-servertiles--crowded-opened` (motion): motion: at 0 ms, part "mark" is drawn on the web and not on native
- `setup-tooltiles-servertiles--long-names` (motion): motion: motion.json is missing on native
- `setup-tooltiles-servertiles--narrowest` (boxes, pixels, texts): boxes: root: bottom 1305.95 → 1001.95
- `setup-tooltiles-servertiles--opens-in-place` (motion): motion: at 75 ms, part "detail#2" is drawn on the web and not on native
- `setup-tooltiles-servertiles--removing` (motion): motion: at 75 ms, part "overlay#2" is drawn on the web and not on native
- `setup-tooltiles-servertiles--turning-sync-off` (motion): motion: at 0 ms, part "cell" is drawn on the web and not on native
- `setup-tooltiles-servertiles--turning-sync-on` (motion): motion: at 0 ms, part "cell" is drawn on the web and not on native
- `setup-tooltiles-servertiles--what-it-changed` (boxes, motion, pixels, play, texts, tree): play: native's play stopped at step 5: {"do":"click","target":{"role":"button","name":"Back"}}: found nothing
- `setup-tooltiles-skilltiles--same-skills` (motion): motion: at 0 ms, part "circle" is drawn on the web and not on native
- `setup-trackerbinding--all-states` (boxes, texts): boxes: combobox "Issues go to" [3]: left 253.28 → 258.09, right 368.19 → 373
- `setup-trackerbinding--choosing` (motion, tree): tree: combobox "Team" [3]: states collapsed, focused → collapsed

## kit-thread, kit-reads (57)

- `thread-artifactdrawing--room` (pixels): pixels: 1.99% of the pixels judged differ (11651 of 584834; under 0.50% may)
- `thread-artifactdrawing--short` (pixels): pixels: 3.45% of the pixels judged differ (7522 of 218338; under 0.50% may)
- `thread-artifactdrawing--tall` (pixels): pixels: 3.27% of the pixels judged differ (9625 of 294434; under 0.50% may)
- `thread-artifactpicture--drawing` (pixels): pixels: 3.00% of the pixels judged differ (7926 of 264102; under 0.50% may)
- `thread-asides--on-the-coordinator` (motion): motion: at 16 ms, part "dot#2": dx 0.89 → 0 (±0.02), dy 3.64 → 0 (±0.036), scale 0.854 → 0.82 (±0.001)
- `thread-canvas--a-document` (boxes, texts, tree): tree: native has an img "Diagram" [5] that the web hasn't
- `thread-canvas--a-page` (pixels): pixels: 1.62% of the pixels judged differ (13108 of 806674; under 0.50% may)
- `thread-canvas--boards-in-room` (boxes, pixels): boxes: button "Pages: Directions" [9]: left 17 → 41, top 64 → 606.97, right 109.47 → 133.47, bottom 90 → 632.97
- `thread-code--in-a-message` (motion, texts, tree): tree: button "Open src/refunds/limits.ts:22–33" [0]: states expanded → collapsed
- `thread-code--on-the-workbench` (boxes, motion, texts): boxes: "3": top 118 → 112, bottom 134 → 128
- `thread-code--panel-long` (boxes, pixels, texts, tree): tree: button "Open in Cursor" [3] is missing on native
- `thread-commands--failure` (boxes): boxes: "✖ 2 problems (1 error, 1 warning)": right 345.58 → 348.3
- `thread-computeruse--all-states` (motion): motion: at 0 ms, native draws img "Latest view of Reader" [27], which the web doesn't
- `thread-computeruse--observed-tall` (motion): motion: native has motion.json and the web hasn't
- `thread-computeruse--observed` (motion): motion: at 0 ms, native draws part "img", which the web doesn't
- `thread-computeruse--plays` (motion): motion: motion.json is missing on native
- `thread-docpanel--all-states` (motion): motion: at 0 ms, native draws button "Open in editor" [68], which the web doesn't
- `thread-document--all-states` (motion): motion: at 0 ms, native draws button "Copy markdown" [28], which the web doesn't
- `thread-fileartifact--a-table` (boxes, motion, play, texts): play: native's play stopped at step 6: {"assert":"present","target":{"text":"4 rows","in":{"ref":"panel"}}}: found nothing
- `thread-fileartifact--written` (boxes, motion, texts): boxes: root: bottom 638.53 → 763.31
- `thread-gallery--grouped` (motion): motion: at 0 ms, img "The refunds page saying too many refunds right now, sent again in 12 seconds." [3]: dy 24 → 0 (±0.24)
- `thread-gallery--recording` (motion, texts, tree): tree: img "opening.gif" [1] is missing on native
- `thread-graph--all-states` (motion): motion: at 0 ms, button "Undo" [1] is drawn on the web and not on native
- `thread-inline--citation` (motion): motion: at 16 ms, part "card": height 80.17 → 74.17 (±0.032)
- `thread-lightbox--unsized-small` (play): play: native's play stopped at step 2: a step the translator couldn't say (defineProperty() of what the page has): Object.defineProperty(img, 'naturalWidth', { value: width, configurable: true })
- `thread-lightbox--unsized` (play): play: native's play stopped at step 3: a step the translator couldn't say (defineProperty() of what the page has): Object.defineProperty(img, 'naturalWidth', { value: width, configurable: true })
- `thread-lightbox--width-only` (play): play: native's play stopped at step 2: a step the translator couldn't say (defineProperty() of what the page has): Object.defineProperty(img, 'naturalWidth', { value: width, configurable: true })
- `thread-markdown--diagram-source` (motion): motion: at 0 ms, native draws part "copy", which the web doesn't
- `thread-permission--allow-all` (motion): motion: at 33 ms, part "peek": opacity 0.53 → 1 (±0.02)
- `thread-permission--allow-always-by-prefix` (motion): motion: at 16 ms, part "content": dx 0 → 2 (±0.05), dy 0 → -1 (±0.02)
- `thread-permission--only-by-prefix` (pixels): pixels: 1.49% of the pixels judged differ (1443 of 96582; under 0.50% may)
- `thread-permission-can-t-be-undone--merge` (motion): motion: at 0 ms, part "button": dx -4.3 → 0 (±0.079), dy 10.38 → 9 (±0.11), scale 1.015 → 1 (±0.001)
- `thread-permission-can-t-be-undone--not-now` (motion): motion: at 0 ms, part "button": dx 15.77 → 15 (±0.158)
- `thread-permission-in-small--always-allow` (tree): tree: button "More answers" [2]: description "More answers" → ""
- `thread-question--sent-then-answered` (motion): motion: at 0 ms, part "option" is drawn on the web and not on native
- `thread-ratelimit--all-states` (boxes, motion): boxes: button "Continue with Codex" [17]: left 28.49 → 26, right 189.74 → 192.25
- `thread-reasoning--all-states` (motion): motion: native has no sample at 1500 ms
- `thread-reasoning--thinking-then-folding` (motion, texts, tree): tree: button "Checking how the refund router is wrapped" [0] is missing on native
- `thread-relayed--all-states` (motion): motion: at 150 ms, button "Show all" [2]: color #29292d → #63636b
- `thread-reviewdraft--all-states` (boxes, motion): boxes: button "Post review" [126]: left 552.76 → 551.36, right 642.61 → 644
- `thread-runcard--why-opens-its-console` (texts, tree): tree: button "Output" [4]: states collapsed → collapsed, focused
- `thread-selectedwords--scrolled-under-the-bar-dark` (boxes, motion, play, texts, tree): play: native's play stopped at step 13: {"find":{"walk":"parent","of":{"role":"button","name":"Quote","wait":true,"in":"document"}},"as":"sheet"}: found nothing
- `thread-selectedwords--scrolled-under-the-bar` (boxes, motion, play, texts, tree): play: native's play stopped at step 13: {"find":{"walk":"parent","of":{"role":"button","name":"Quote","wait":true,"in":"document"}},"as":"sheet"}: found nothing
- `thread-shots--all-states` (motion): motion: at 0 ms, native draws img "The refunds page with a generic error: Something went wrong." [11], which the web doesn't
- `thread-shots--without-a-lightbox` (motion): motion: native has motion.json and the web hasn't
- `thread-snippet--all-states` (motion): motion: native has motion.json and the web hasn't
- `thread-snippet--showing-all` (motion): motion: at 0 ms, part "action svg" is drawn on the web and not on native
- `thread-stepgraph--goes-to-what-was-said` (motion): motion: native has motion.json and the web hasn't
- `thread-stepgraph--opens-a-report` (motion, play): play: native's play stopped at step 2: {"find":{"role":"dialog","name":"Review 1","wait":true,"in":"document"},"as":"panel"}: found nothing
- `thread-stuck--from-all-models` (boxes, motion, pixels, play, texts, tree): play: native's play stopped at step 3: {"do":"click","target":{"role":"button","name":"Use Kimi K2","wait":true,"in":{"role":"dialog","wait":true,"in":"document"}}}: found nothing
- `thread-tablepanel--long` (play): play: native's play stopped at step 1: {"assert":"present","target":{"role":"cell","name":"re_100000"}}: found nothing
- `thread-task-thread--live-turn` (motion): motion: at 0 ms, part "sheen": dx -45.77 → -178.34 (±1.783)
- `thread-taskface--last-message-clears-the-edge` (boxes, texts): boxes: region "Task 432" [0]: top -819 → -815, bottom 207 → 211
- `thread-taskface--with-a-canvas` (pixels): pixels: 25.99% of the pixels judged differ (195234 of 751159; under 0.50% may)
- `thread-taskface--with-the-browser` (pixels): pixels: 3.97% of the pixels judged differ (29672 of 746681; under 0.50% may)
- `thread-tool--edit-that-opens-the-file` (motion): motion: at 0 ms, part "tool" is drawn on the web and not on native
- `thread-tool--opening-a-command` (motion): motion: at 0 ms, part "row" is drawn on the web and not on native
