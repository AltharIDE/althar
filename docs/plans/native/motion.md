# What moves as the two apps are used

Read on 25 December, press by press, in the apps as they run: a story shows a part moving, not whether the app plays it. The
end-to-end specs ran in both apps with `ALTHAR_E2E_MOTION=<folder>`, which keeps, for each thing a spec does, what moved after it:
in Electron every animation and transition its document says it plays (`getAnimations()`, each frame), in native what changed of
each named part from frame to frame (the hook `moved`). 1,561 steps of some 70 specs stand in both, with 7,812 motions of
Electron's found in native by name and by what of them changed. Colours alone are left out.

Two bounds. Native names a part by its class where the kit does, so what is painted within a part (a turning chevron, the finder's
gliding highlight, a board's lanes, the words over Home's composer) reads as missing: each of those was looked for in the code
instead, and is there. And both ran on a loaded computer without a graphics card, where a motion under 150 ms can fall between
two frames: how many of a kind were seen says more than any one.

## By press

What moves in both, with its time in ms. Curves are the design tokens' in both, by the code: `out` is `--ease-out`, `spring` is
`--ease-slide` or `--ease-move`, `fold` is `--ease-fold`.

| Press | What moves in Electron | In native |
| --- | --- | --- |
| Send to the coordinator (104) | Your message comes from the composer: fade and move 200 out, 406 spring | The same |
| | Its reply, line of work and Copy rise 6 px and fade in, 200 out | **They were there at once.** Mended, and seen in 9 specs since |
| | The task's card: its rows 480, words rolling 420, maker's mark landing 560 and pulse 700 | The same |
| | "Thinking" fades in, 200 out | The same |
| Send on the side (4) | Message, reply | As above, mended with it |
| Start now on a task's card (46) | The card on the board slides, 406 spring; the count's bar, 1,000 linear | The same |
| | Your messages slide to where the shorter card leaves them, 406 spring | **They are there at once.** In left.md |
| Make it a task, on an aside (4) | The new card comes in on the board, 200 out | It comes in too, seen in one frame before the window goes on |
| Open a menu: More, a task's, a lead's (138) | Fade and grow 200 out | The same |
| Shut one: Escape, or a choice (125) | Fade and shrink 140 out | The same |
| Point at a button with a tip (90) | Tip 140 in and out | The same |
| Conversation, in More (23) | The board's lanes make room, 200 out | The same |
| | Up to six messages in it come in, 200 out | **There at once.** In left.md |
| Board, in More (27) | Up to six cards come in, 200 out | **There at once.** In left.md |
| Conversation, Outputs, Graph (23) | The switch's thumb, 351 spring | The same |
| Tasks, Artifacts, Settings (34) | The thumb, 351; the project's grid of merges, 260 each | The same |
| Worked for, a fold, a card's more (62) | Fold 320, its inside 320 and 140, chevron 320 fold | The same |
| Close a dialog: Done, Save, Abandon task, Escape (18) | Fade and shrink 140 out, and the ground behind it | **Gone at once.** The engine's, patch 219 |
| Open one (10) | 200 out | The same |
| A step within one: Make a token, Paste it myself, Check (21) | Card 200, page's height 180, tick 260 | The same |
| Pin a chat, or archive it, on Home | The rows slide, 406 spring; one that goes fades, 140 out | **They were there at once.** Mended, held by a test: no spec pins one |
| Open Home, a project, Settings by its tab (32) | The tab's close, count and grip 110 to 200 | The same |
| Home, as it first shows (14) | Its lines come in one after another, 852 spring and 340 | The same |
| The project's first tab (63) | It grows in, 200 out | **There at once.** In left.md |
| A new project's tab, its colour (8) | 200 out; the mark's colour 260 | The same |
| Drag a tab, a task in Up next (9) | 406 spring; let go, 180 | The same |
| Continue, Skip, in setting up (189) | Page 200 out, the track's step fills 620 fold | The same |
| A choice of a few: High, Hourly (10) | The thumb, 351 spring | The same |
| A switch (6) | Its knob, 351 spring | The same |
| Type in the composer over its line (108) | It grows with no motion | The same |
| Give a file or a picture, take it away | It grows in 200 and fades out 140, those after it slide 406 | The same, by the code |
| The finder (⌘K), arrows, into a page (10) | The highlight 351 spring; the chosen name carries into the field | The same, by the code |
| Run, Terminal bar (6) | Panel 200 out, 140 going | The same |
| A file beside the thread (8) | Panel 200 out, 140 going | The same |
| Accept and merge (2) | The button's ring 520, the pill 200, its dot 471 | The ring and the dot the same; the pill goes in 200, Electron's in 140: the engine's |
| Back to the project (10) | What an agent does now fades in, 200; its card's words roll, 420 | Not seen: whether it is drawn anew there wasn't looked into |

What moved in native alone was the size of parts laid out again beside one that moves, which Electron's list doesn't name: read by
kind, not one by one.
