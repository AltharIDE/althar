# System lines lab

A prototype: ways to collapse the small lines between messages (a lost connection, a merge, checks, a release) in the coordinator's chat and a task's thread. It is the desktop app's own window in the browser, on made-up data with no runtime. Nothing of the product changes.

    cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/lines/vite.config.ts

Then http://localhost:6227/. The bar at the foot is the lab's, with its keys:

| Keys | What |
| --- | --- |
| 0, A to E | today's lines, or a direction |
| 1, 2 | the coordinator's chat, a task's thread |
| L, O, S | the last stretch while it happens, once it is over, or stopped on something |
| ←, →, Space | a step back or on, or play the stretch from its start |
| T, N, K | dark, narrow, and every kind of line in one table |

A query opens it the same way: `?d=e&p=task&m=stuck&dark=1`.

## The directions

- **A, Between messages**: whatever stands between two messages is one line, which opens to a row for each event.
- **B, By story**: one line for each story (a connection, a pull request), rewritten as it goes, which opens to its steps.
- **C, In the turn**: no lines between messages. The turn's "Worked for" header says it, and its work holds it.
- **D, At the foot**: a pill on the composer's edge while it runs. Only outcomes stay in the thread.
- **E, Mixed**: what happens while an agent works is in its turn, as in C. Between messages, one line as in A that opens to stories as in B. Merges under way stay on the composer's edge, as today.

In each of them, what hasn't recovered stands open with its ways on: in the thread, or on the composer's edge (D, and a merge in E).

## How it is put together

```mermaid
flowchart LR
  data[data.ts<br>made-up snapshots] --> app[the app's own screens]
  app --> blocks[the app's blocks and rounds]
  blocks --> story[story.ts<br>each line as an event of a story]
  story --> group[group.ts<br>grouped as the direction says]
  group --> lines[Lines.tsx<br>drawn on the kit]
  lines --> app
```

`vite.config.ts` swaps five imports of the app's for the lab's (`seams/`). Each passes the app's own through for Today.

`story.ts` reads which story a line belongs to, and where it stands, from the runtime's sentences. Built for real, the runtime would say both beside the sentence, since words change and are translated.

Made up: the project, its pull requests and their times. The ways on (Try again, Have them fixed) and Undo only show that they were pressed.

`node lab/lines/shoot.ts [only]` takes the screenshots into `shots/`, which isn't committed.
