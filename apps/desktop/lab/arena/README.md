# Design arena lab

Two models take the same brief; you take one of the two designs. The lab puts the arena in four places in the app, each from the brief to what happens after the pick.

`cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/arena/vite.config.ts`, then <http://localhost:6219>.

The page is the desktop app's own window and kit on made-up data, with a bar under it: **A** to **D** swap the direction, **←** and **→** step through the round (Brief, At work, Compare, Chosen, After), **H** hides or shows the models' names, **N** narrows the window to its smallest. **1**, **2** and **3** are the arena's own: the two takes, and both.

|     | What an arena is                                                                                | Where                                             |
| --- | ----------------------------------------------------------------------------------------------- | ------------------------------------------------- |
| A   | A question the chat asks, with two drawn answers. One item in the conversation, all the way on. | The coordinator's chat, the takes open beside it  |
| B   | A room with two artifacts in it, a chat each, and one composer across both.                     | The project's Artifacts                           |
| C   | One task with two leads, a branch each. The one not chosen reviews the one that is.             | A plan card, then the task's screen               |
| D   | The size of what you point at: two takes on one part of a page that stands, flipped in place.   | A page's own room, on a comment                   |

Names are hidden until the pick in A and D, shown in B and C; H turns that round. The address takes a moment for a screenshot: `?d=b&m=3&pick=two&names=hidden&deal=opus`.

## What is real

The designs. Claude Opus 5.5 and GPT-6.2 Sol, both at high, each drew the gift page (`entries/opus`, `entries/sol`) and redid the booking page's part (`entries/booking`) from the same words, in a copy of its own, without seeing the other's. Their words about their work, in `said.ts`, are theirs. The times and line counts in C are those of the gift page's first version.

## What is made up

Kiln, its chats, its tasks and its pull request; the booking page as it stood (`entries/booking/now.html`), which was drawn for the lab; the four rounds before this one in A's record. C shows the same pages as the other directions, not a site built on two branches. Picking other models in a brief changes nothing that is drawn.

## How it is put together

`vite.config.ts` swaps one import of one of the app's files at a time for the lab's (`seams/`); nothing in `src` or in the kit is changed. The app draws an HTML canvas in a view of its own that the main process lays over the window; here it is a frame. `node lab/arena/shoot.ts` shoots every moment into `shots/`, with the lab running.
