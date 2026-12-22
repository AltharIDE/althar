# Stories that differ from the web

Light at scale 1, 2,535 compared: 2,229 pass, 15 accepted, 289 below, by the crate that draws them, each with the
rules it fails and its first difference (the play's, where its play stops). Made from `bun run compare` at 687f5609 with the
web side captured since; capture the web side again before comparing.

## kit foundations (4)

- `foundations-light--drift` (motion): motion: at 150 ms, part "column#12": dy 91.62 → 89.69 (±1.119), height 0 → 3.86 (±2.239)
- `foundations-light--low` (motion): motion: at 150 ms, part "column#12": dy 44.33 → 43.4 (±0.542), height 0 → 1.86 (±1.083)
- `foundations-light--sink` (motion): motion: at 150 ms, part "column#12": dy 91.62 → 89.69 (±1.119), height 0 → 3.86 (±2.239)
- `foundations-light--still` (motion): motion: motion.json is missing on native

## kit primitives (11)

- `primitives-dialog--stepping-back` (boxes, motion, pixels, play, texts, tree): play: native's play stopped at step 4: {"find":{"walk":"previous","of":{"ref":"shown"}},"as":"shade","optional":true}: native can't walk the document from it: the CSS engine di
- `primitives-hovercard--citation` (boxes, texts): boxes: link "[1]" [0]: top 92 → 90, bottom 109 → 112.67
- `primitives-inkswatches--choosing-by-keyboard` (motion): motion: at 200 ms, native draws part "card", which the web doesn't
- `primitives-menu--settings-in-place` (motion): motion: at 16 ms, menu "This project" [1]: dy 11.12 → -4.69 (±0.165), height 256.88 → 225.25 (±0.329)
- `primitives-mergefeel--felt` (motion, play, texts, tree): play: native's play stopped at step 2: {"assert":"text","target":{"role":"status","in":{"ref":"thread"}},"text":"Merging"}: found nothing
- `primitives-nextstep--two-steps` (play): play: native's play stopped at step 3: {"assert":"attribute","target":{"ref":"buttons","all":true,"index":1},"name":"class","value":{"regexp":"signal"}}: its class is button qu
- `primitives-resizehandle--committing-once` (motion, play): play: native's play stopped at step 2: {"assert":"text","target":{"testId":"kept"},"text":"336 352"}: found nothing
- `primitives-segmented--choosing-by-keyboard` (motion): motion: at 0 ms, radio "Low" [1]: width 61.38 → 61.36 (±0.02)
- `primitives-select--back-to-the-field` (boxes, play, texts, tree): play: native's play stopped at step 2: {"assert":"focused","target":{"role":"textbox","name":"Note"}}: focus is on combobox “Default effort”
- `primitives-select--searchable` (tree): tree: button "Claude Code model" [0]: states collapsed → collapsed, focused
- `primitives-switch--turning` (pixels): pixels: 0.70% of the pixels judged differ (4 of 570; under 0.50% may)

## kit-board (27)

- `board-acceptcard--all-states` (motion): motion: motion.json is missing on native
- `board-artifacttile--press-reaches` (play): play: native's play stopped at step 2: {"expect":{"do":[{"q":{"body":true}},"elementFromPoint",[{"op":["+",{"get":[{"rect":"box"},"x"]},{"op":["/",{"get":[{"rect":"box"},"width
- `board-board--all-states` (motion): motion: motion.json is missing on native
- `board-board--beside-the-conversation` (motion): motion: at 50 ms, part "now i::after": dx 0.78 → 0.56 (±0.162)
- `board-board--finished` (boxes, motion, play, texts, tree): play: native's play stopped at step 1: {"assert":"present","target":{"text":"kept 2d ago"}}: found nothing
- `board-board--needs-you-stays-open` (motion): motion: at 0 ms, button "Needs you stays open while something waits on you" [56] is drawn on the web and not on native
- `board-board--opening-a-card` (motion): motion: at 75 ms, article [21]: dx -17.45 → -13.17 (±0.4), scale 0.954 → 0.966 (±0.001), width 243.03 → 245.88 (±0.267)
- `board-board--pointing-at-a-lane` (play): play: native's play stopped at step 1: {"called":"onPointerLane","with":["next"],"last":true}: onPointerLane: its last call was 
- `board-board--sorting-running` (motion, play, texts, tree): play: native's play stopped at step 4: {"assert":"attribute","target":{"role":"button","name":"Sort Running","in":{"ref":"lane"}},"name":"class","value":{"regexp":"sorted"}}: i
- `board-boardcard--all-states` (boxes, texts): boxes: root: bottom 3080.42 → 3057.61
- `board-boardcard--crowded-marks` (pixels, play): play: native's play stopped at step 3: {"expect":{"get":[{"n":"box"},"right"]},"to":"toBeLessThanOrEqual","args":[{"get":[{"rect":"card"},"right"]}]}: 225 isn't toBeLessThanOrE
- `board-boardcard--long-footers` (play): play: native's play stopped at step 6: {"expect":{"do":[{"do":[{"q":{"ref":"from"}},"closest",[{"v":"p"}]]},"getAttribute",[{"v":"title"}]]},"to":"toBe","args":[{"v":{"$stringC
- `board-boardcard--ready-checks-failed-with-push` (play): play: native's play stopped at step 0: {"assert":"attribute","target":{"role":"button","name":"Push 1 commit to #344"},"name":"class","value":{"regexp":"signal"}}: its class is
- `board-boardcard--ready-push-resolves-conflict-narrow` (play): play: native's play stopped at step 6: {"expect":{"do":[{"q":{"ref":"button"}},"matches",[{"v":":focus-visible"}]]},"to":"toBe","args":[{"v":false}]}: true isn't toBe false
- `board-boardcard--runs-on-a-worker-narrow` (boxes, motion, play, texts): play: native's play stopped at step 2: {"assert":"attribute","target":{"ref":"tag"},"name":"title","value":"Runs on gpu-runner-frankfurt-02.internal.example, offline"}: its tit
- `board-boardcard--started-by-a-long-title` (play): play: native's play stopped at step 6: {"assert":"measure","left":{"scroll":"width","of":{"ref":"link"}},"is":">","right":{"client":"width","of":{"ref":"link"}}}: 116 > 116 doe
- `board-boardcard--translated` (play, texts): play: native's play stopped at step 0: {"assert":"present","target":{"text":"Prüfung"}}: found nothing
- `board-callcard--all-states` (motion): motion: motion.json is missing on native
- `board-chips--all-states` (boxes, texts, tree): tree: native has a list [8] that the web hasn't
- `board-chips--pictures` (pixels): pixels: 0.83% of the pixels judged differ (200 of 24140; under 0.50% may)
- `board-nextline--different-heights` (boxes, motion, play, tree): play: native's play stopped at step 15: {"expect":{"call":[{"fn":["li"],"is":{"do":[{"global":"Number"},"parseFloat",[{"op":["??",{"get":[{"do":[{"v":{"$regexp":"translateY\\((
- `board-nextline--dragged-across-groups` (play): play: native's play stopped at step 11: {"expect":{"get":[{"call":[{"fn":["canvas"],"is":{"do":[{"global":"Array"},"from",[{"do":[{"n":"canvas"},"querySelectorAll",[{"v":"li [t
- `board-nextline--dragging` (boxes, motion, play, tree): play: native's play stopped at step 11: {"expect":{"call":[{"fn":["canvas"],"is":{"do":[{"global":"Array"},"from",[{"do":[{"n":"canvas"},"querySelectorAll",[{"v":"li [title]"}]
- `board-nextline--from-the-keys` (motion, play): play: native's play stopped at step 3: {"expect":{"call":[{"fn":["canvas"],"is":{"do":[{"global":"Array"},"from",[{"do":[{"n":"canvas"},"querySelectorAll",[{"v":"li [title]"}]]
- `board-nextline--from-the-menu` (motion, play): play: native's play stopped at step 6: {"expect":{"call":[{"fn":["canvas"],"is":{"do":[{"global":"Array"},"from",[{"do":[{"n":"canvas"},"querySelectorAll",[{"v":"li [title]"}]]
- `board-nextline--scrolling` (boxes, motion, play, texts, tree): play: native's play stopped at step 2: it isn't there
- `board-scratchshelf--clears` (motion): motion: at 0 ms, button "Clear “Why is the board slow to open?”" [11] is drawn on the web and not on native

## kit-chrome (26)

- `chrome-finder--keyboard` (pixels, play, texts, tree): play: native's play stopped at step 12: {"called":"opened","local":true,"prop":"onOpen","with":["t414"]}: opened: its calls were [["t416"]]
- `chrome-finder--press-and-escape` (play): play: native's play stopped at step 3: {"do":"click","target":{"role":"option","name":{"regexp":"Fix the flaky refund settlement test"},"wait":true,"in":"document"}}: found not
- `chrome-projectheader--made-of` (motion, play, texts, tree): play: native's play stopped at step 2: {"assert":"texts","target":{"role":"menuitem","in":{"ref":"menu"},"all":true},"texts":["kestrel-apiOpen on GitHub","kestrel-webOpen on Gi
- `chrome-projectheader--what-needs-you` (motion): motion: at 200 ms, part "preview": opacity 0.538 → 0.338 (±0.02), dx -2.77 → 3.97 (±0.032), dy -1.76 → -2.05 (±0.02), scale 0.982 → 0.974 (±0.001), width 294.45 → 292.06 (±0.064)
- `chrome-projecttabs--all-states` (boxes, motion, texts): boxes: button "CPU 63%, MEM 61%" [158]: left 598.28 → 600.23, right 727.91 → 725.97
- `chrome-projecttabs--dot-into-close` (motion): motion: at 0 ms, part "arc" is drawn on the web and not on native
- `chrome-projecttabs--dot-into-close-dark` (motion): motion: at 0 ms, part "arc" is drawn on the web and not on native
- `chrome-projecttabs--every-line` (boxes): boxes: list [8]: right 216.05 → 210.05
- `chrome-projecttabs--missed-release` (motion): motion: native has motion.json and the web hasn't
- `chrome-projecttabs--reordering` (boxes, motion, pixels, texts, tree): tree: native has a button "All open projects" [21] that the web hasn't
- `chrome-projecttabs--switching-opening-and-closing` (motion): motion: at 0 ms, part "arc" is drawn on the web and not on native
- `chrome-projecttabs--with-settings` (motion): motion: at 0 ms, part "arc" is drawn on the web and not on native
- `chrome-roomswitch--all-states` (motion): motion: motion.json is missing on native
- `chrome-taskheader--stopped` (motion, play): play: native's play stopped at step 3: {"assert":"text","target":{"role":"tooltip","in":"document"},"text":"Stopped when you interrupted it"}: found nothing
- `chrome-taskheader--waiting` (motion, play): play: native's play stopped at step 2: {"find":{"role":"tooltip","wait":true,"in":"document"},"as":"card"}: found nothing
- `chrome-taskmenu--changing-conflicts` (motion): motion: at 16 ms, menuitemradio "Off" [6] is drawn on the web and not on native
- `chrome-taskmenu--saying-what-it-does` (motion): motion: at 16 ms, menu "This task" [1]: dy 14.53 → -1.5 (±0.187), dy passes where it settles by 14.53 on the web, and by -1.5 on native, height 140.06 → 108.01 (±0.374), height p
- `chrome-taskparts--a-failing-check` (boxes): boxes: "✗ e2e · macOS": right 318.17 → 311.06
- `chrome-taskparts--a-worktree` (boxes, texts): boxes: button "Goes into main. Work toward another branch" [9]: left 486.66 → 629.11, right 539 → 681.45
- `chrome-taskparts--a-worktree-long-target` (motion, pixels, play, texts, tree): play: native's play stopped at step 7: {"assert":"text","target":{"role":"alert","wait":true,"in":"document"},"text":"release/9 isn’t a branch of althar."}: found nothing
- `chrome-taskparts--a-worktree-opened` (motion, pixels, play, texts, tree): play: native's play stopped at step 5: {"assert":"visible","target":{"text":"Its commits go to a new pull request into it.","in":"document"}}: found nothing
- `chrome-updates--put-aside` (texts): texts: native paints "Still in Settings › Computers" at 711.17,9, which the web doesn't
- `chrome-windowbuttons--all-states` (motion): motion: at 150 ms, button "Close the window" [65]: color #c1c1c2 → #ffffff
- `chrome-windowbuttons--all-states-dark` (motion): motion: at 150 ms, button "Close the window" [65]: color #fbf9f7 → #ffffff
- `chrome-workstatus--at-the-start` (play): play: native's play stopped at step 3: {"assert":"attribute","target":{"walk":"parent","of":{"ref":"list"}},"name":"data-align","value":"start"}: its parent isn't one the CSS e
- `chrome-workstatus--showing-what-needs-you` (motion): motion: at 200 ms, part "preview": opacity 0.538 → 0.338 (±0.02), dx 2.77 → 3.97 (±0.032), dy -3.09 → -4.43 (±0.036), scale 0.982 → 0.974 (±0.001), width 294.45 → 292.06 (±0.064)

## kit-composer (34)

- `composer-behind--heard` (boxes): boxes: root: right 656 → 884
- `composer-behind--long-names` (boxes): boxes: "· althar-landing-preview.localhost:51730/fea…": left 288 → 281.33
- `composer-behind--running` (motion): motion: at 16 ms, dialog "Behind this task" [2]: dy 145.94 → 6.77 (±1.459)
- `composer-composer--adding-files` (boxes, motion, play, texts, tree): play: native's play stopped at step 22: {"assert":"attribute","target":{"ref":"input"},"name":"accept","not":true}: it isn't there
- `composer-composer--all-states` (boxes, motion, tree): tree: native has a button "Lead: Opus 5 High" [87] that the web hasn't
- `composer-composer--choosing-the-microphone-while-dictating` (texts, tree): tree: button "Stop dictating, 0:05" [3] is missing on native
- `composer-composer--dictation-downloading` (boxes): boxes: "Before the PR,": right 110.02 → 106.28
- `composer-composer--dictation-first-time` (motion): motion: at 0 ms, part "button" is drawn on the web and not on native
- `composer-composer--enter-ends-dictation-at-its-size` (boxes, motion, pixels, texts): boxes: root: bottom 859 → 808
- `composer-composer--file-refused` (boxes, motion): boxes: img "shot.png" [3]: left 11 → 32, top 94.67 → 115.67, right 67 → 46, bottom 150.67 → 129.67
- `composer-composer--long-dictation` (boxes, motion, play, texts): play: native's play stopped at step 2: {"assert":"measure","left":{"scroll":"height","of":{"ref":"overlay"}},"is":">","right":{"op":"+","of":[{"client":"height","of":{"ref":"ov
- `composer-composer--narrow-foot` (boxes, texts): boxes: button "Send now" [26]: left 57.06 → 62.06
- `composer-composer--queueing-and-editing` (motion): motion: native has motion.json and the web hasn't
- `composer-composer--reading-image` (play): play: native's play stopped at step 0: {"assert":"present","target":{"closest":"status","of":{"text":"Reading huge.png"}}}: nothing holding it is a status
- `composer-composer--send-goes-with-the-transcript` (motion): motion: native has no sample at 1500 ms
- `composer-composer--send-held-back-when-it-fails` (motion): motion: at 0 ms, listitem [3] is drawn on the web and not on native
- `composer-composer--sending-queued-now` (motion): motion: native has motion.json and the web hasn't
- `composer-composer--sends-on-enter` (motion): motion: at 0 ms, textbox "Tell the lead" [0] is drawn on the web and not on native
- `composer-composer--undo-brings-back-an-image` (motion): motion: at 0 ms, part "image" is drawn on the web and not on native
- `composer-composer--undo-brings-back-an-image-dark` (motion): motion: at 0 ms, part "image" is drawn on the web and not on native
- `composer-composer--with-files-and-images` (motion): motion: at 0 ms, part "file" is drawn on the web and not on native
- `composer-contextring--with-compact` (motion): motion: at 200 ms, dialog "Context" [1] is drawn on the web and not on native
- `composer-dictationpill--width-holds` (texts): texts: "so the scroll on this task jumps back to the top" at 111.89,50.3 isn't on native
- `composer-mergingpill--many-in-a-short-window` (motion): motion: at 0 ms, native draws part "tick", which the web doesn't
- `composer-mergingpill--many-with-a-tall-composer` (motion): motion: at 0 ms, native draws part "tick", which the web doesn't
- `composer-mergingpill--narrow-crowded-opened` (motion): motion: at 16 ms, part "dot::after#3": dx 0 → -188 (±0.02), dy 0 → -254 (±0.02), scale 0.6 → 1 (±0.002)
- `composer-mergingpill--narrow-opened` (motion): motion: at 16 ms, part "dot::after#2": dx 0 → -239.41 (±0.02), dy 0 → -286 (±0.02), scale 0.6 → 1 (±0.002)
- `composer-mergingpill--one-at-a-time` (motion): motion: at 0 ms, native draws part "dot::after", which the web doesn't
- `composer-mergingpill--opened` (motion): motion: at 16 ms, part "dot::after#2": dx 0 → -369.2 (±0.02), dy 0 → -286 (±0.02), scale 0.6 → 1 (±0.002)
- `composer-mergingpill--sent-back-opened` (motion): motion: at 0 ms, part "behind" is drawn on the web and not on native
- `composer-modelbrowser--switching-off` (motion): motion: at 0 ms, part "model" is drawn on the web and not on native
- `composer-placepick--dark` (motion): motion: at 16 ms, part "menu" is drawn on the web and not on native
- `composer-placepick--open` (motion): motion: at 16 ms, part "menu" is drawn on the web and not on native
- `composer-running--on-a-branch` (tree): tree: button "Running 2 processes" [0]: states collapsed → collapsed, focused

## kit-dock (1)

- `dock-listpeek--all-states` (motion): motion: at 0 ms, button "Checkout timeouts follow cold Lambda starts task 420 · 6 findings · 41m ago" [42] is drawn on the web and not on native

## kit-files (8)

- `files-fileviewer--before-and-after` (motion, play): play: native's play stopped at step 1: {"assert":"attribute","target":{"role":"img","name":"refunds.svg"},"name":"src","value":"data:image/svg+xml,%3Csvg%20xmlns%3D%22http%3A%2
- `files-fileviewer--finding` (boxes, motion): boxes: link "The terms are on example.com." [14]: right 470.37 → 483.91
- `files-fileviewer--pdf` (boxes): boxes: link "The terms are on example.com." [10]: right 470.37 → 483.91
- `files-fileviewer--pdf-dark` (boxes): boxes: link "The terms are on example.com." [10]: right 470.37 → 483.91
- `files-fileviewer--slides` (boxes, pixels): boxes: link "The terms are on example.com." [10]: right 439.94 → 451.37
- `files-fileviewer--unopened` (boxes): boxes: link "The terms are on example.com." [11]: right 470.37 → 483.91
- `files-fileviewer--workbook` (tree): tree: gridcell "Globex" [10]: depth 3 → 2
- `files-fileviewer--workbook-dark` (tree): tree: gridcell "Globex" [10]: depth 3 → 2

## kit-home (3)

- `home-chatlist--all-states` (motion): motion: at 0 ms, button "Free up space on this Mac, at work" [67] is drawn on the web and not on native
- `home-needline--answering` (motion): motion: motion.json is missing on native
- `home-projectlist--managed` (motion, tree): tree: button "Manage Ferrous" [15]: description "Manage Ferrous" → ""

## kit-outputs (19)

- `outputs-changeset--all-states` (boxes): boxes: root: bottom 7566.28 → 7528.78
- `outputs-changeset--branch-pushed` (play): play: native's play stopped at step 2: {"assert":"attribute","target":{"role":"link","name":{"regexp":"Open a pull request on GitHub"}},"name":"href","value":"https://github.co
- `outputs-changeset--refused-here` (play, texts): play: native's play stopped at step 1: {"find":{"title":"tests/unit/middleware.test.js"},"as":"path"}: found nothing
- `outputs-changeset--ship-while-queued` (boxes, pixels): boxes: root: bottom 449.94 → 431.19
- `outputs-changetrack--all-states` (boxes): boxes: radio "All" [133]: right 63.98 → 60.13
- `outputs-changetrack--four-repositories` (boxes): boxes: radio "All" [15]: right 51.98 → 49.36
- `outputs-linecomments--in-the-thread` (boxes, pixels, tree): tree: button "Open src/refunds/router.ts, lines 22–23, in the diff" [1]: description "src/refunds/router.ts" → ""
- `outputs-mergeneeds--in-the-queue` (boxes, motion): boxes: status [7]: left 67.59 → 18, right 177.98 → 227.59
- `outputs-nooutputs--all-states` (boxes, motion, pixels, texts): boxes: region "Nothing changed yet" [0]: right 492.41 → 433, bottom 452.5 → 503.95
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

## kit-setup (87)

- `setup-accounts--editing` (motion): motion: at 0 ms, native draws button "More for Personal" [7], which the web doesn't
- `setup-accounts--the-usual-one-removed` (motion): motion: at 0 ms, native draws button "More for main" [5], which the web doesn't
- `setup-accounts--usual-menu` (motion): motion: at 0 ms, native draws button "More for Personal" [5], which the web doesn't
- `setup-accounts--usual-sign-out` (motion): motion: at 0 ms, native draws button "More for Northwind" [7], which the web doesn't
- `setup-accountsignin--choosing` (play): play: native's play stopped at step 15: {"called":"onCancel","times":1}: onCancel: it was called 0 times
- `setup-accountsignin--in-the-browser` (boxes, motion): boxes: "AB12-CD34": left 70 → 73.44, right 145.53 → 142.08
- `setup-accountsignin--naming` (boxes): boxes: "Side project": left 60 → 63.3, right 140.55 → 137.24
- `setup-accountsignin--paste-refused` (motion): motion: at 0 ms, native draws part "under", which the web doesn't
- `setup-accountsignin--walkthrough` (motion): motion: at 0 ms, native draws part "under", which the web doesn't
- `setup-agenttabs--all-states` (boxes, motion, texts): boxes: banner [16]: right 405 → 696, bottom 313.5 → 245.5
- `setup-agenttabs--one-at-a-time` (play): play: native's play stopped at step 8: {"assert":"present","target":{"role":"heading","name":"Claude Code","level":3}}: found nothing
- `setup-agenttabs--turned-off` (play): play: native's play stopped at step 5: {"assert":"attribute","target":{"ref":"use"},"name":"aria-checked","value":"true"}: its aria-checked is false
- `setup-charter--adding-empty` (pixels): pixels: 0.54% of the pixels judged differ (336 of 62021; under 0.50% may)
- `setup-charter--adding-typed` (pixels): pixels: 0.53% of the pixels judged differ (316 of 59561; under 0.50% may)
- `setup-charter--sentences` (boxes): boxes: button "Remove aws s3 rm" [6]: top 64.8 → 66, bottom 80.8 → 82
- `setup-charter--typing` (pixels): pixels: 0.53% of the pixels judged differ (316 of 59561; under 0.50% may)
- `setup-charter--word-open` (texts): texts: "Catches git push origin --delete old-spike and" at 14,276.38 isn't on native
- `setup-computers--agent-could-not-start-out-of-reach` (play): play: native's play stopped at step 2: {"assert":"present","target":{"text":"systemctl --user start althar-worker-check.service"}}: found nothing
- `setup-computers--never-connected-opened` (motion): motion: at 0 ms, part "caret": scale 1 → 0.985 (±0.001)
- `setup-computers-add-a-worker--cant-reach-its-workspace` (motion): motion: at 0 ms, part "card": dy -7 → -8 (±0.076)
- `setup-computers-add-a-worker--with-a-code` (play): play: native's play stopped at step 0: {"assert":"present","target":{"text":{"regexp":"althar-worker\\.sh \\| ALTHAR_RELEASE_BASE=\\S+\\/host-v0\\.11\\.0 sh -s -- join"},"in":"
- `setup-connectcard--focus-moves-on` (motion): motion: at 0 ms, part "card" is drawn on the web and not on native
- `setup-controlcenter--all-states` (boxes): boxes: button "Usage data" [5]: left 198.75 → 159.84, right 307.95 → 269.04
- `setup-controlcenter--connecting-a-service` (motion, play): play: native's play stopped at step 1: {"assert":"style","target":{"ref":"panel"},"property":"width","value":"800px","inline":true}: its width is “”
- `setup-controlcenter--in-other-apps` (motion): motion: at 0 ms, native draws part "pictureImage", which the web doesn't
- `setup-controlcenter--on-windows` (motion): motion: at 0 ms, part "fit" is drawn on the web and not on native
- `setup-controlcenter--opening-a-module` (boxes, motion, pixels, texts, tree): tree: banner [2] in layer 1 is missing on native
- `setup-controlcenter--quick-foot` (boxes): boxes: link "What’s new" [0]: left 525.09 → 121.09, right 600.78 → 196.78
- `setup-controlcenter--stepping-back` (motion, tree): tree: button "Settings" [0]: description "Settings" → ""
- `setup-controlcenter--turning-co-author-off` (motion): motion: at 0 ms, part "fit" is drawn on the web and not on native
- `setup-edgemini--all-states` (boxes, pixels, texts): boxes: root: left 347.91 → -1070642, top 109.45 → 380.95, right 552.1 → 1071542, bottom 790.54 → 519.04
- `setup-edgemini--larger` (pixels): pixels: 2.10% of the pixels judged differ (300 of 14288; under 0.50% may)
- `setup-firstconnections--walking` (motion): motion: at 0 ms, part "card div" is drawn on the web and not on native
- `setup-instructions--changing` (play): play: native's play stopped at step 9: {"assert":"value","target":{"ref":"field"},"value":"Write in British English, and keep replies short: a line or two unless I ask for more
- `setup-instructions--near-the-limit` (boxes, tree): tree: textbox "Instructions" [0]: value "Write in British English, and keep replies short: a line or two unless I ask for more.\n\nRun the tests with 'bun run test' before you 
- `setup-newprojectdefaults--account-strategies` (motion, tree): tree: native has a combobox "When a task is done" [0] that the web hasn't
- `setup-othertools--take-and-open` (boxes, motion, pixels, play, texts, tree): play: native's play stopped at step 8: {"called":"onPick","with":[["w-oslo"],true],"last":true}: onPick: its last call was [["c-4"],true]
- `setup-ownsetup--on-settings-page` (tree): tree: banner [5] is missing on native
- `setup-phones-phonelist--approval-on` (motion): motion: motion.json is missing on native
- `setup-phones-phonelist--phones` (motion): motion: at 0 ms, part "remove" is drawn on the web and not on native
- `setup-plansandreviews--changed` (motion): motion: at 16 ms, part "content": dy 1 → 0 (±0.034)
- `setup-preferences--agents-at-once-compact` (motion): motion: at 0 ms, part "breathe" is drawn on the web and not on native
- `setup-preferences--agents-at-once-fewer-for-now` (motion): motion: motion.json is missing on native
- `setup-preferences--agents-at-once-setting` (motion): motion: at 0 ms, part "breathe" is drawn on the web and not on native
- `setup-preferences--nothing-to-choose` (pixels): pixels: 0.62% of the pixels judged differ (294 of 47564; under 0.50% may)
- `setup-preferences--where-it-shows` (play): play: native's play stopped at step 15: {"assert":"absent","target":{"selector":"[aria-hidden]:not([class*=radio])","in":{"closest":{"selector":"label"},"of":{"role":"radio","n
- `setup-projectnotes--as-it-is` (texts): texts: "Dependency setup runs outside the sandbox: bun" at 38,144.5 isn't on native
- `setup-projectnotes--editing` (boxes, motion, texts): boxes: root: bottom 240.75 → 252.75
- `setup-projectnotes--failed` (texts): texts: "Dependency setup runs outside the sandbox: bun" at 38,144.5 isn't on native
- `setup-projectnotes--near-the-limit` (boxes, pixels, texts): boxes: root: bottom 261 → 273
- `setup-projectpulse--choosing-an-ink` (boxes, motion, pixels, play, tree): play: native's play stopped at step 1: {"called":"onInk","with":["rose"]}: onInk: its calls were [["moss"]]
- `setup-projectpulse--composing` (motion, play): play: native's play stopped at step 2: {"do":"fire","event":"keyDown","target":{"ref":"field"},"init":{"key":"Enter","isComposing":true}}: native can't press a key while an inp
- `setup-projectpulse--day-pointed-at` (play): play: native's play stopped at step 3: {"assert":"present","target":{"text":{"regexp":"^Mon 15 Jun · "}}}: found nothing
- `setup-projectpulse--no-name` (motion): motion: at 0 ms, textbox "Name" [0] is drawn on the web and not on native
- `setup-projectpulse--putting-it-back` (motion): motion: at 0 ms, textbox "Name" [0] is drawn on the web and not on native
- `setup-projectpulse--renaming` (motion): motion: at 0 ms, textbox "Name" [0] is drawn on the web and not on native
- `setup-projectpulse--rolling` (boxes, motion, pixels, tree): tree: radio "Umber" [7]: states none → checked
- `setup-repositoryfiles--in-settings` (play, texts, tree): play: native's play stopped at step 0: {"find":{"role":"dialog","name":"Kestrel’s settings","wait":true,"in":"document"},"as":"panel"}: found nothing
- `setup-repositorymap--kestrel` (motion, play): play: native's play stopped at step 4: {"assert":"count","target":{"selector":"svg g","all":true},"count":3}: 0 found
- `setup-reviewseal--picking-a-look` (play): play: native's play stopped at step 4: {"expect":{"do":[{"q":{"role":"img","in":{"js":{"q":{"role":"figure","name":"A pull request as GitHub shows it"}}}}},"getAttribute",[{"v"
- `setup-runnables--list` (motion): motion: at 0 ms, native draws part "card", which the web doesn't
- `setup-running-page--made-first` (pixels): pixels: 0.94% of the pixels judged differ (6946 of 738097; under 0.50% may)
- `setup-running-page--setup-opened` (pixels): pixels: 0.94% of the pixels judged differ (6946 of 738097; under 0.50% may)
- `setup-settinginfo--default` (motion): motion: at 300 ms, part "card" is drawn on the web and not on native
- `setup-settingsnav--all-states` (motion, texts): texts: "Agents" is #45454c on the web and #141417 on native
- `setup-setuptimeline--all-states` (tree): tree: textbox "The command" [79] is missing on native
- `setup-setuptimeline--all-states-dark` (tree): tree: textbox "The command" [79] is missing on native
- `setup-storage--all-states` (motion): motion: motion.json is missing on native
- `setup-storage--copy-refused` (motion, play): play: native's play stopped at step 5: {"expect":{"get":[{"q":{"ref":"field"}},"selectionEnd"]},"to":"toBe","args":[{"v":28}]}: native publishes no selection of it
- `setup-taskfolders--folders` (motion): motion: at 16 ms, button "CI on Windows: checks, unit tests and an e2e smoke today 2.4 GB" [8] is drawn on the web and not on native
- `setup-taskfolders--measuring-some` (texts): texts: "Measuring…" at 131.97,101.56 isn't on native
- `setup-taskfolders--remove-asks-first` (motion): motion: at 16 ms, dialog "Finished tasks’ folders" [3]: dy -6.73 → -5.95 (±0.067), height 322.89 → 285.45 (±0.134)
- `setup-taskpreviews-planpreview--changing-the-setting` (motion): motion: at 0 ms, part "bar" is drawn on the web and not on native
- `setup-tooltiles-addserverdialog--blank` (motion): motion: at 16 ms, dialog "Add an MCP server" [0]: dy -19.5 → 0 (±0.195), height 356.76 → 394.7 (±0.537)
- `setup-tooltiles-addserverdialog--command` (boxes, motion): boxes: "npx -y @modelcontextprotocol/server-postgres "postgresql://localhost/my db"": left 187 → 144.87, right 722.14 → 680.01
- `setup-tooltiles-addserverdialog--pick-agents` (motion): motion: at 0 ms, dialog "Add an MCP server" [0]: dy -13.34 → 0 (±0.133)
- `setup-tooltiles-servertiles--crowded-opened` (motion): motion: at 0 ms, part "mark" is drawn on the web and not on native
- `setup-tooltiles-servertiles--long-names` (motion): motion: motion.json is missing on native
- `setup-tooltiles-servertiles--narrowest` (boxes, pixels, texts): boxes: root: bottom 1305.95 → 1001.95
- `setup-tooltiles-servertiles--opens-in-place` (motion): motion: at 75 ms, part "detail#2" is drawn on the web and not on native
- `setup-tooltiles-servertiles--removing` (motion): motion: at 16 ms, part "dialog" is drawn on the web and not on native
- `setup-tooltiles-servertiles--turning-sync-off` (motion): motion: at 0 ms, part "cell" is drawn on the web and not on native
- `setup-tooltiles-servertiles--turning-sync-on` (motion): motion: at 0 ms, part "cell" is drawn on the web and not on native
- `setup-tooltiles-servertiles--what-it-changed` (boxes, motion, pixels, play, texts, tree): play: native's play stopped at step 5: {"do":"click","target":{"role":"button","name":"Back"}}: found nothing
- `setup-tooltiles-skilltiles--same-skills` (motion): motion: at 0 ms, part "circle" is drawn on the web and not on native
- `setup-trackerbinding--all-states` (boxes, texts): boxes: combobox "Issues go to" [3]: left 253.28 → 258.09, right 368.19 → 373
- `setup-trackerbinding--choosing` (motion, tree): tree: combobox "Team" [3]: states collapsed, focused → collapsed

## kit-thread, kit-reads (69)

- `thread-artifactdrawing--room` (pixels): pixels: 1.99% of the pixels judged differ (11651 of 584834; under 0.50% may)
- `thread-artifactdrawing--short` (pixels, play): play: native's play stopped at step 1: {"assert":"visible","target":{"text":"First version"},"not":true}: found nothing
- `thread-artifactdrawing--tall` (pixels): pixels: 3.27% of the pixels judged differ (9625 of 294434; under 0.50% may)
- `thread-artifactpicture--drawing` (pixels): pixels: 3.00% of the pixels judged differ (7926 of 264102; under 0.50% may)
- `thread-asides--on-the-coordinator` (motion): motion: at 16 ms, part "dot#2": dx 0.89 → 0 (±0.02), dy 3.64 → 0 (±0.036), scale 0.854 → 0.82 (±0.001)
- `thread-canvas--a-document` (boxes, texts, tree): tree: native has an img "Diagram" [5] that the web hasn't
- `thread-canvas--a-page` (pixels): pixels: 1.62% of the pixels judged differ (13108 of 806674; under 0.50% may)
- `thread-canvas--boards-in-room` (boxes, pixels): boxes: button "Pages: Directions" [9]: left 17 → 41, top 64 → 606.97, right 109.47 → 133.47, bottom 90 → 632.97
- `thread-code--in-a-message` (motion, texts, tree): tree: button "Open src/refunds/limits.ts:22–33" [0]: states expanded → collapsed
- `thread-code--on-the-workbench` (boxes, motion, pixels, play, texts): play: native's play stopped at step 4: {"assert":"attribute","target":{"ref":"edge"},"name":"aria-valuenow","value":"476"}: its aria-valuenow is 460
- `thread-code--panel-long` (boxes, pixels, texts, tree): tree: button "Open in Cursor" [3] is missing on native
- `thread-code--panel-markdown` (motion): motion: at 33 ms, radio "Source" [10]: color #53535a → #404045
- `thread-commands--failure` (boxes): boxes: "✖ 2 problems (1 error, 1 warning)": right 345.58 → 348.3
- `thread-computeruse--all-states` (boxes, motion): boxes: region "Computer use" [22]: right 355.78 → 292.34
- `thread-computeruse--observed` (motion): motion: at 0 ms, native draws part "img", which the web doesn't
- `thread-computeruse--observed-tall` (motion): motion: native has motion.json and the web hasn't
- `thread-computeruse--plays` (motion): motion: motion.json is missing on native
- `thread-docpanel--all-states` (motion): motion: at 0 ms, button "Copy" [67] is drawn on the web and not on native
- `thread-document--all-states` (motion): motion: at 0 ms, button "Side panel" [29] is drawn on the web and not on native
- `thread-fileartifact--a-table` (boxes, motion, play, texts): play: native's play stopped at step 6: {"assert":"present","target":{"text":"4 rows","in":{"ref":"panel"}}}: found nothing
- `thread-fileartifact--written` (boxes, motion, play, texts, tree): play: native's play stopped at step 1: {"assert":"present","target":{"role":"complementary","name":"refunds-rate-limits.md"}}: found nothing
- `thread-gallery--grouped` (motion): motion: at 0 ms, img "The refunds page saying too many refunds right now, sent again in 12 seconds." [3]: dy 24 → 0 (±0.24)
- `thread-gallery--recording` (motion, texts, tree): tree: img "opening.gif" [1] is missing on native
- `thread-graph--all-states` (motion): motion: at 0 ms, button "Undo" [1] is drawn on the web and not on native
- `thread-inline--citation` (motion): motion: at 16 ms, part "card": height 80.17 → 74.17 (±0.032)
- `thread-lightbox--unsized` (play): play: native's play stopped at step 3: a step the translator couldn't say (defineProperty() of what the page has): Object.defineProperty(img, 'naturalWidth', { value: width, co
- `thread-lightbox--unsized-small` (play): play: native's play stopped at step 2: a step the translator couldn't say (defineProperty() of what the page has): Object.defineProperty(img, 'naturalWidth', { value: width, co
- `thread-lightbox--width-only` (play): play: native's play stopped at step 2: a step the translator couldn't say (defineProperty() of what the page has): Object.defineProperty(img, 'naturalWidth', { value: width, co
- `thread-markdown--diagram-source` (motion): motion: at 0 ms, native draws part "copy", which the web doesn't
- `thread-permission--allow-all` (motion): motion: at 0 ms, part "stack" is drawn on the web and not on native
- `thread-permission--allow-always-by-prefix` (motion): motion: at 16 ms, part "content": dx 0 → 2 (±0.05), dy 0 → -1 (±0.02)
- `thread-permission--only-by-prefix` (pixels): pixels: 1.49% of the pixels judged differ (1443 of 96582; under 0.50% may)
- `thread-permission-can-t-be-undone--merge` (motion): motion: at 0 ms, part "button": dx -4.3 → 0 (±0.079), dy 10.38 → 9 (±0.11), scale 1.015 → 1 (±0.001), width 73.38 → 123.27 (±0.02)
- `thread-permission-can-t-be-undone--not-now` (motion): motion: at 0 ms, part "card" is drawn on the web and not on native
- `thread-permission-in-small--always-allow` (tree): tree: button "More answers" [2]: description "More answers" → ""
- `thread-question--sent-then-answered` (motion): motion: at 0 ms, part "option" is drawn on the web and not on native
- `thread-ratelimit--all-states` (boxes, motion): boxes: button "Continue with Codex" [17]: left 28.49 → 26, right 189.74 → 192.25
- `thread-reasoning--all-states` (motion): motion: native has no sample at 1500 ms
- `thread-reasoning--thinking-then-folding` (motion, texts, tree): tree: button "Checking how the refund router is wrapped" [0] is missing on native
- `thread-relayed--all-states` (motion): motion: at 150 ms, button "Show all" [2]: color #29292d → #63636b
- `thread-reviewdraft--all-states` (boxes, motion): boxes: button "Post review" [126]: left 552.76 → 551.36, right 642.61 → 644
- `thread-reviewdraft--posted-from-the-card` (motion): motion: at 0 ms, part "option": width 70.25 → 112.64 (±0.02), color #63636b → #141417
- `thread-round--all-states` (boxes): boxes: article "Claude Opus 5" [0]: bottom 246.16 → 249.16
- `thread-runcard--why-opens-its-console` (texts, tree): tree: button "Output" [4]: states collapsed → collapsed, focused
- `thread-selectedwords--scrolled-under-the-bar` (boxes, motion, play, texts, tree): play: native's play stopped at step 13: {"find":{"walk":"parent","of":{"role":"button","name":"Quote","wait":true,"in":"document"}},"as":"sheet"}: found nothing
- `thread-selectedwords--scrolled-under-the-bar-dark` (boxes, motion, play, texts, tree): play: native's play stopped at step 13: {"find":{"walk":"parent","of":{"role":"button","name":"Quote","wait":true,"in":"document"}},"as":"sheet"}: found nothing
- `thread-shots--all-states` (motion): motion: at 0 ms, native draws img "The refunds page with a generic error: Something went wrong." [11], which the web doesn't
- `thread-shots--without-a-lightbox` (motion): motion: native has motion.json and the web hasn't
- `thread-snippet--all-states` (motion): motion: native has motion.json and the web hasn't
- `thread-snippet--showing-all` (motion): motion: at 0 ms, part "action svg" is drawn on the web and not on native
- `thread-step--all-states` (motion): motion: at 0 ms, button "What Security review found" [14] is drawn on the web and not on native
- `thread-stepgraph--goes-to-what-was-said` (motion): motion: native has motion.json and the web hasn't
- `thread-stepgraph--keyboard` (boxes, pixels, play, texts): play: native's play stopped at step 3: {"expect":{"call":[{"fn":[],"is":{"get":[{"q":{"text":{"regexp":"%$"},"in":{"js":{"q":{"role":"group","name":"Zoom"}}}}},"textContent"]}}
- `thread-stepgraph--opens-a-report` (boxes, motion, play, texts): play: native's play stopped at step 2: {"find":{"role":"dialog","name":"Review 1","wait":true,"in":"document"},"as":"panel"}: found nothing
- `thread-stuck--from-all-models` (boxes, motion, pixels, play, texts, tree): play: native's play stopped at step 3: {"do":"click","target":{"role":"button","name":"Use Kimi K2","wait":true,"in":{"role":"dialog","wait":true,"in":"document"}}}: found noth
- `thread-tablepanel--all-states` (boxes, motion): boxes: "4 rows": left 344.63 → 346.7, right 381.22 → 383.29
- `thread-tablepanel--long` (play): play: native's play stopped at step 1: {"assert":"present","target":{"role":"cell","name":"re_100000"}}: found nothing
- `thread-tablepanel--narrow` (play): play: native's play stopped at step 0: {"assert":"present","target":{"text":"12,480 rows"}}: found nothing
- `thread-task-thread--live-turn` (boxes, motion, play, texts, tree): play: native's play stopped at step 1: {"assert":"present","target":{"role":"button","name":{"regexp":"Working for"}}}: found nothing
- `thread-taskface--end-sits-close` (play): play: native's play stopped at step 3: {"assert":"measure","left":{"op":"-","of":[{"box":"bottom","of":{"ref":"scroller"}},{"js":{"get":[{"do":[{"n":"actions"},"getBoundingClie
- `thread-taskface--last-message-clears-the-edge` (boxes, play, texts): play: native's play stopped at step 6: {"do":"scroll","target":{"selector":"[class*=\"scroll\"]","in":{"ref":"host"}},"top":1000000}: only a part of the page scrolls
- `thread-taskface--with-a-canvas` (pixels): pixels: 25.99% of the pixels judged differ (195234 of 751159; under 0.50% may)
- `thread-taskface--with-the-browser` (pixels): pixels: 3.97% of the pixels judged differ (29672 of 746681; under 0.50% may)
- `thread-tool--edit-that-opens-the-file` (motion): motion: at 0 ms, part "tool" is drawn on the web and not on native
- `thread-tool--opening-a-command` (motion): motion: at 0 ms, part "row" is drawn on the web and not on native
- `thread-turn--all-states` (motion): motion: at 0 ms, part "actions#3" is drawn on the web and not on native
- `thread-undoturn--restored` (boxes): boxes: status [3]: top 164.36 → 165.86, bottom 179.36 → 180.86
- `thread-you--image-that-does-not-load` (play): play: native's play stopped at step 0: {"do":"fire","event":"error","target":{"selector":"img"}}: found nothing
- `thread-you--with-images` (play): play: native's play stopped at step 1: {"called":"openImage","local":true,"prop":"openImage","with":[{"id":"after","kind":"image","name":"refunds-after.png","src":"data:image/s
