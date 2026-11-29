# Tasks beside Artifacts lab

The project's views renamed and reordered, so the two you switch between most sit side by side: **Tasks · Artifacts · Automations · Settings** (Home is Tasks). An artifact that finished something you haven't opened yet says so in violet, the colour of what waits on you, kept quiet: a dot on the Artifacts segment, and on its card. Every card in Artifacts is the same size. The whole desktop app in the browser (its router, tabs, board, conversation and the Artifacts view), on made-up data with no runtime.

```bash
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/tasks-artifacts/vite.config.ts
```

At `http://localhost:6241` (or Run › Tasks beside Artifacts lab). The bar along the bottom, or its keys, swaps in place:

| Keys | What |
| --- | --- |
| `1`–`5` (or `←` `→`) | The moment: nothing new, one ready to view, several, one still drawing, one ready beside Needs you (a task asking, an automation that paused itself) |
| `H` `R` | The window on Tasks, or on Artifacts; its own switch moves it too |
| `N` `T` | The window's width (Fit, 1280, 880, the app's narrowest); dark |

The address opens on one: `?m=3&w=artifacts&theme=dark&size=880`.

What is pressed in the window works as it would. A new moment starts with nothing opened.

## The marks

- **On the switch:** a violet dot on Artifacts while one has something you haven't opened, as on Automations where one paused itself. It shows while you're elsewhere, as the conversation's news does; on Artifacts the cards say which. While an artifact's own chat draws its first version and nothing is new, the dot is cobalt, as work in motion is, and turns violet in place as it lands.
- **On the card:** where it says its versions, "● v2 new" in violet, or "● New" for a first version. One drawing says "● Drawing the first version" in cobalt, as the thread's picture says Drawing in the artifact-in-chat lab. The table puts a violet dot on the kind's glyph.
- **Opening it sees it,** in its room or beside a conversation. Back in Artifacts, its card shows "v2 new" a beat longer, then morphs back to "2 versions".
- **Nothing blinks.** A dot that comes grows in as its room beside the label opens. One that goes shrinks and fades as the room closes, in time with the selection's slide. One that stays stays still.

## Every card one size

Each card is its picture, its title and one row of facts: its kind, its versions (or what's new), then, quiet at the row's end before when, its open comments and, where it's saved in git, a commit glyph whose tooltip says where. Who made it is in the table, not on the card. The grid's rows are as tall as each other and each card fills its place, so every card is the same size, whatever the filter or the window's width.

## How it's put together

| The app's file | Takes from the lab | For |
| --- | --- | --- |
| `features/project/ProjectView.tsx` | `@althar/ui` → `kit.ts` | `ProjectHeader`, the lab's copy (`seams/ProjectHeader.tsx`): its views as `seams/rooms.ts` lays them, with the Artifacts dot |
| `features/canvases/ArtifactsView.tsx` | `@althar/ui` → `kit.ts` | `Artifacts`, the lab's copy (`seams/Artifacts.tsx`, `seams/unseen.module.css`): the cards one size, each marked, opening one seeing it |
| the kit's `chrome/TaskHeader/TaskHeader.tsx` | `Segmented` → `seams/Segmented.tsx` | Dots that morph as they come and go (`seams/dot.module.css`) |

The app draws the project's header again in another place when Artifacts opens, so its switch is a new one there, which neither slides nor lets a dot morph away. The lab's Segmented carries on from what the last switch in its place showed. Built, the header would stay mounted across the views instead, which also gives the selection its slide into Artifacts.

Which artifacts are new is the lab's (`data.ts`, `unseenOf`), not the runtime's: built, the runtime would keep the version each person last opened. The cobalt of the switch's dot while one draws is the lab's CSS over the kit's (`lab.module.css`); built, `Segmented` would take it as a dot of its own.

## Screenshots

With the lab running, outside an agent's sandbox (Chromium can't start in it on a Mac), from `apps/desktop`:

```bash
node lab/tasks-artifacts/shoot.ts         # every state, at 1×, into shots/ (git ignores it)
node lab/tasks-artifacts/shoot.ts 2-      # only those whose names start so
node lab/tasks-artifacts/record.ts        # the marks coming and going, as GIFs (needs ffmpeg)
```

Delete the lab once this is picked to build, before building it.
