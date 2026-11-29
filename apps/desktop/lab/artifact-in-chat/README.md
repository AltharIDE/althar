# Artifact in chat lab

How an artifact shows in the thread that started it (`start_artifact`, from the coordinator or a lead), through its life: its chat drawing the first version, v1 published, a newer version later, its several directions on boards, and opening it or talking to it from there. And the artifact's room while its chat draws the first version, whose canvas today is a grey pane saying "Drawing the first version": three looks for it, from Althar's own brand, which the card in the thread shares small. The whole desktop app in the browser (its router, tabs, threads and the artifact's room), on made-up data with no runtime.

```bash
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/artifact-in-chat/vite.config.ts
```

At `http://localhost:6231` (or Run › Artifact in chat lab). The bar along the bottom, or its keys, swaps in place:

| Keys | What |
| --- | --- |
| `A`–`D` | How the artifact shows in the thread |
| `1`–`4` (or `←` `→`) | The moment: its chat drawing, v1, v2 later, talking to it |
| `P` `L` `R` | Where the window is: the coordinator's thread, a lead's, the artifact's room |
| `X` `Y` `Z` | The look of its first minutes, in the room and small in the thread |
| `N` `T` `M` | The app's narrowest window, dark, still (every look as reduced motion leaves it) |

The address opens on one: `?d=b&m=2&w=lead&look=z&theme=dark&narrow=1&still=1`. What is pressed in the window works as it would: Open goes to the artifact's room, Beside and a direction open it beside the conversation, a field sends to its chat.

## The story

The person asked the coordinator for first directions for the phone app's App Store and Play screenshots; it started an artifact, whose own chat (Claude Opus 5.5) draws it. In a lead's thread, the store listing task's lead started the same one while it writes the description. v1 is four directions on boards, five frames each, with placeholder headlines; v2, after the person talked to it, has the headlines and says which it would pick (B); at 4, the person says "Make B's headlines a size bigger, and try D on the dark screens" from where they are, and its chat starts on v3.

## The directions in the thread

- **A · Card.** Althar's card, as a task's or an aside's, kept current in place: Artifact, where it stands (Drawing · 2 min, or v2 · 1 min ago), its title, its latest boards (each direction's first frames, named, its chat's pick ticked), the version's line, and Beside and Open. A direction pressed opens beside the conversation at that direction. Talking to it is in its room: moment 4 opens there.
- **B · Picture.** The artifact itself, as large as the conversation, a strip of its directions a scroll wide; a caption with Beside and Open. Each new version arrives where it started as a picture of its own ("Its chat drew v2"), the earlier folding to a line. Pressed, it opens beside the conversation, where a field on the canvas talks to its chat.
- **C · Line.** Today's quiet canvas line, with a live thumbnail and where it stands. Pressed, a peek: its boards, what its chat last said, a field to tell it, Beside and Open.
- **D · Its chat.** A window onto its chat in the thread: its boards, what it says and is at, and a field to tell it. Talking to it never leaves the thread.

## The looks of its first minutes

- **X · Light.** The launch's light stands at the foot of the canvas and drifts, and the mark comes up out of it as a halftone (the kit's `Light` and `HalftoneMark`). Still: the light standing, the mark set.
- **Y · Drafting.** A drafting sheet; a cobalt pen rules in boards one by one, the scale ruler (the mark is its section) sliding along under it, their headlines scribbled in. Still: the sheet half ruled.
- **Z · Print.** The mark's halftone spills its dots out into boards, which set as a print does, the cobalt point staying where the mark was; then it gathers them back. Still: the print set.

In the room each says only what it is and what its chat is at ("Reading the phone app's screens"), the thread's own thinking light passing along it.

## How it's put together

| The app's file | Takes from the lab | For |
| --- | --- | --- |
| `shared/ThreadBlocks.tsx` | `@althar/ui` → `kit.ts` | The artifact's item, spoken as a canvas line, drawn as the direction has it (`CanvasLine`, wrapped) |
| `features/canvases/CanvasHost.tsx` | `@althar/ui` → `kit.ts` | The artifact's boards drawn in the canvas's place, where the app lays a view of its own (`CanvasPagePlace`); the canvas's chip drawn in the window, with its close (`CanvasPanel`); B's field on the canvas |
| `features/canvases/ArtifactsView.tsx` | `./ArtifactRoom` → `seams/ArtifactRoom.tsx` | The app's room, with the look drawn into its empty canvas |

In the app, the item would be one of its own that Althar posts as `start_artifact` returns, and keeps current, as it does a task's card; the lab speaks it as a canvas line. The frames the artifact draws are `looks/Frames.tsx`; the looks, `looks/Drawing.tsx`; what each thread and the artifact's chat hold at each moment, `data.ts`.

## Screenshots

With the lab running, outside an agent's sandbox (Chromium can't start in it on a Mac):

```bash
node lab/artifact-in-chat/shoot.ts           # every state, the window at 1×, into shots/ (git ignores it)
node lab/artifact-in-chat/shoot.ts b room    # those whose names start so
node lab/artifact-in-chat/record.ts          # the looks moving, as GIFs (needs ffmpeg)
```

Delete the lab once a direction is picked to build, before building it.
