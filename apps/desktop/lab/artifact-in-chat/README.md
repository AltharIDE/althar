# Artifact in chat lab

How an artifact shows in the thread that started it (`start_artifact`, from the coordinator or a lead), through its life: its chat drawing the first version, v1 published, a newer version later, its several directions on boards, and talking to it from there. And the artifact's room while its chat draws the first version, whose canvas today is a grey pane saying "Drawing the first version". The whole desktop app in the browser (its router, tabs, threads and the artifact's room), on made-up data with no runtime.

Settled: in the thread, **B, the picture**; the room's first minutes, **Print · Ripple** (B's picture shows it small too); on the board, **Tile**, still, with nothing moving: before anything is drawn, the board's own card marked Artifact, then the tile with its latest version, in Needs you while its chat asks and in Running while it works on the answer. The other prints and cards stay a key away (`?z=`, `?card=`) to compare.

```bash
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/artifact-in-chat/vite.config.ts
```

At `http://localhost:6231` (or Run › Artifact in chat lab). The bar along the bottom, or its keys, swaps in place:

| Keys | What |
| --- | --- |
| `A`–`E` | The print: Spill, Press, Ripple, Two inks, Rain |
| `1`–`4` (or `←` `→`) | The moment: its chat drawing, v1, v2 later, talking to it |
| `P` `L` `R` `O` | Where the window is: the coordinator's thread, a lead's, the artifact's room, the project's board |
| `X` `Y` `Z` `0` | On the board, the artifact's card: Picture, Marked, Tile, or Today's |
| `N` | The window's width: Fit (the browser's), 1440, 1024, 880 (the app's narrowest) |
| `T` `M` | Dark; still (every print as reduced motion leaves it) |

On the board the moments are its own: its chat drawing the first version, asking you which direction to write headlines for first, working on your answer, and idle. The address opens on one: `?z=inks&m=1&w=room&size=880&theme=dark&still=1`, or `?w=board&card=tile&m=2`. What is pressed in the window works as it would: Open goes to the artifact's room, Beside and a direction open it beside the conversation, the field on the canvas sends to its chat. With Fit, making the browser narrower, or dragging the room's chat column wider, lays the print out again as it goes.

## The story

The person asked the coordinator for first directions for the phone app's App Store and Play screenshots; it started an artifact, whose own chat (Claude Opus 5.5) draws it. In a lead's thread, the store listing task's lead started the same one while it writes the description. v1 is four directions on boards, five frames each, with placeholder headlines; v2, after the person talked to it, has the headlines and says which it would pick (B); at 4, the person says "Make B's headlines a size bigger, and try D on the dark screens" from the canvas beside the conversation, and its chat starts on v3.

## B in the thread

The artifact itself, as large as the conversation: its directions a strip a scroll wide, each pressed opening it beside the conversation at that direction; a caption with what it is, where it stands (Drawing, v2 · 1 min ago, Drawing v3), Beside and Open; and the version's line. While its chat draws the first version, the picture is the room's print, small. Each new version arrives where it started as a picture of its own ("Its chat drew v2"), the earlier folding to a line that points on. Open beside the conversation, a field on the canvas talks to its chat, its answer over the field.

## On the board

Today an artifact's chat is an aside on Scratch, so the board keeps it off the lanes while it works, in Asides at the head of Up next; while a question of its waits on the person it counts as a task, and Needs you shows it as an ordinary task card ("Question"). Answering it, it seems to vanish. In each card here it is plainly an artifact, its question is answered on the card (its choices, A B C D or All four), and while its chat works (drawing its first version, or on the answer) it is in Running, never gone; idle, it is nowhere, as today. Pressed, a card opens the artifact in its room, not its chat as a task.

- **Picture.** B's picture on a card: its boards across its top (each direction's first frame), or its print while its chat draws; then Asks you or Drawing v2, Artifact, its title, and what its chat asks with its choices, or what it is at with what you answered.
- **Marked.** The board's own card, said to be an artifact: Asks you or Drawing v2 with Artifact as its kind, what its chat asks or is at under the title, its boards small where a task shows its pull request (the print, while it draws), its choices, and Open.
- **Tile.** Mostly the artifact itself: its boards or print filling the tile, Asks you or Drawing v2 on a chip, its title on a band across the foot; what it asks and its choices under it. A violet edge while it asks.
- **Today.** As the app has it, to compare.

## Print, five ways

- **Spill.** The mark's halftone spills its dots out into boards, which set as a print does, the cobalt point staying where the mark was; then it gathers them back. Still: the last dots on their way out.
- **Press.** A cobalt roller passes over the mark, lifting it, and prints the boards behind it, then rolls back and sets the mark again. Still: the roller part way across.
- **Ripple.** Rings go out from the cobalt point across a faint field of dots; the boards glint as each passes. Still: a ring half way out.
- **Two inks.** The ink plate and the cobalt plate (the headlines and buttons), each on a screen of its own angle as a second colour is, slide into register on a spring, corner marks meeting; then they part. Still: just out of register, the corner marks doubled.
- **Rain.** The mark crumbles and its dots rain down, the boards stacking from the bottom with a bounce; then they lift away and the mark sets again. Still: the bottom set, the rest falling.

Every one lays itself out again whenever its place changes size, and carries on from where it was: a row of boards where the place is wide, two by two where it is tall; its dots and the mark scaled to the boards, never so large they shout; the words under the boards, the group in the middle, the kicker dropped and the title on one line where the place is small (the room stacked under 760 wide, or short). In the thread, the same print fills B's picture, a third as tall as it is wide.

In the room each says only what it is and what its chat is at ("Reading the phone app's screens"), the thread's own thinking light passing along it.

## How it's put together

| The app's file | Takes from the lab | For |
| --- | --- | --- |
| `shared/ThreadBlocks.tsx` | `@althar/ui` → `kit.ts` | The artifact's item, spoken as a canvas line, drawn as B (`CanvasLine`, wrapped) |
| `features/canvases/CanvasHost.tsx` | `@althar/ui` → `kit.ts` | The artifact's boards drawn in the canvas's place, where the app lays a view of its own (`CanvasPagePlace`); the canvas's chip drawn in the window, with its close (`CanvasPanel`); the field on the canvas |
| `features/canvases/ArtifactsView.tsx` | `./ArtifactRoom` → `seams/ArtifactRoom.tsx` | The app's room, with the print drawn into its empty canvas |
| `features/board/BoardView.tsx` | `@althar/ui` → `kit.ts` | The artifact's chat's card drawn as the card has it (`BoardCard`, wrapped: `cards/OnBoard.tsx`) |
| `features/project/ProjectView.tsx` | `../board/lanes` → `seams/lanes.ts` | Its chat in Running while it works, rather than in Asides |

In the app, the item would be one of its own that Althar posts as `start_artifact` returns, and keeps current; the lab speaks it as a canvas line. The prints are `looks/Drawing.tsx`, one canvas each, drawn every frame: built, they should draw off the main thread (an `OffscreenCanvas` in a worker). The frames the artifact draws are `looks/Frames.tsx`; what each thread and the artifact's chat hold at each moment, `data.ts`.

## Screenshots

With the lab running, outside an agent's sandbox (Chromium can't start in it on a Mac), from `apps/desktop`:

```bash
node lab/artifact-in-chat/shoot.ts           # every state, at 1×, into shots/ (git ignores it)
node lab/artifact-in-chat/shoot.ts room-inks # those whose names start so
node lab/artifact-in-chat/sheet.ts           # each print at every size on one sheet, and the board's cards: shots/sheet-*.png
node lab/artifact-in-chat/record.ts          # the prints moving, one laid out again as the chat column is dragged, and each board card answered: GIFs (needs ffmpeg)
```

Delete the lab once a direction is picked to build, before building it.
