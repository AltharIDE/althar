# Tasks beside Artifacts lab

The project's views renamed and reordered, so the two you switch between most sit side by side (Home becomes Tasks, Artifacts next to it, Automations out of that place), and a mark for an artifact that finished something you haven't opened yet: on the Artifacts segment, and on the artifact itself in Artifacts. The whole desktop app in the browser (its router, tabs, board, conversation and the Artifacts view), on made-up data with no runtime.

```bash
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/tasks-artifacts/vite.config.ts
```

At `http://localhost:6241` (or Run › Tasks beside Artifacts lab). The bar along the bottom, or its keys, swaps in place:

| Keys | What |
| --- | --- |
| `A` `B` `C` | The views: A, Tasks · Artifacts · Automations · Settings; B, Tasks · Artifacts in words, Automations and Settings as icons; C, Tasks · Artifacts · Settings, Automations in ⋯ |
| `W` | The first view's name: Tasks or Work |
| `X` `Y` `Z` | The mark: X, the conversation's own grey news dot, and a dot before the card's title; Y, an ink dot, cobalt while one draws, and the card saying "v2 new" first; Z, the segment as Y, and an ink dot on the card's picture |
| `1`–`5` (or `←` `→`) | The moment: nothing new, one ready to view, several, one still drawing, one ready beside Needs you (a task asking, an automation that paused itself) |
| `H` `R` | The window on the home view, or on Artifacts; its own switch moves it too |
| `N` `T` | The window's width (Fit, 1280, 880, the app's narrowest); dark |

The address opens on one: `?c=b&i=y&m=3&w=artifacts&theme=dark&size=880&name=work`.

What is pressed in the window works as it would. Opening an artifact sees it: its mark goes at once, and the segment's once none is left. A new moment starts with nothing opened.

## What new means

An artifact is new to you while its latest version came after you last opened it: a first version, or a newer one of one you've seen. Opening it, in its room or beside a conversation, sees it. The segment's dot says there is one somewhere in Artifacts, and doesn't show while you're on Artifacts, where the cards say which. While an artifact's own chat draws its first version and nothing is new, Y and Z show a cobalt dot there instead, as work in motion is; the card says Drawing, as the thread's picture does in the artifact-in-chat lab.

## How it's put together

| The app's file | Takes from the lab | For |
| --- | --- | --- |
| `features/project/ProjectView.tsx` | `@althar/ui` → `kit.ts` | `ProjectHeader`, the lab's copy (`seams/ProjectHeader.tsx`): its views as `seams/rooms.ts` lays them, the Artifacts dot, and in C, Automations in ⋯ |
| `features/canvases/ArtifactsView.tsx` | `@althar/ui` → `kit.ts` | `Artifacts`, the lab's copy (`seams/Artifacts.tsx`): each card and row marked, opening one seeing it |

Which artifacts are new is the lab's (`data.ts`, `unseenOf`), not the runtime's: built, the runtime would keep the version each person last opened. The segment's dot colours are the lab's CSS over the kit's (`lab.module.css`); built, `Segmented` would take them as dots of its own.

## Screenshots

With the lab running, outside an agent's sandbox (Chromium can't start in it on a Mac), from `apps/desktop`:

```bash
node lab/tasks-artifacts/shoot.ts            # every state, at 1×, into shots/ (git ignores it)
node lab/tasks-artifacts/shoot.ts 0-sheet    # only those whose names start so
```

Delete the lab once a direction is picked to build, before building it.
