# The mends of Electron, for main

**All 39 are on main,** in 0.13.1 (`619df4e7b`, 25 December), so nothing here is left to do. One found since isn't: `aca69080a` on
`claude/fixes-0.13.1`, by which a graph's markers take the room their words do. What follows is how they were taken there.

What was found in the Electron app and `packages/ui` while the native app was made, each a commit of its own with its test.
They apply in this order to main at c7a466b34, by `git cherry-pick`, with a hand on four of them. "Nothing" means that one
applies to that main by itself as well, whichever of the others are there.

| | Commit | What it mends | Stands on |
|---|---|---|---|
| 1 | 19d14c989 | Words an ask, an aside or the instructions can't take join what was written since | nothing |
| 2 | 8f191f719 | A runnable dragged while the list changes goes back, and no other moves | nothing |
| 3 | a1031de3b | What the person wrote with an answer that didn't go through is there again to send | nothing |
| 4 | b415317b3 | What the person said of a project's note that didn't hold is there again to say | a1031de3b (the note form it uses) |
| 5 | 25b511e71 | What the person changed a goal to is there again where that didn't hold | nothing |
| 6 | 47de7d576 | An issue or a review being reworded stays in its form where the save didn't go through | nothing |
| 7 | 882289ebb | A permission whose answer didn't go through waits again behind the card in front | a1031de3b: conflicts without it |
| 8 | 87f295bed | A comment being written on a file's lines stays as the agent changes the file | nothing |
| 9 | 6f6c2a5d1 | A comment half written on a file's lines is there on coming back from another file | 87f295bed: conflicts without it |
| 10 | 648eec94d | What is being written in a preset, a name or a handle stays as an answer comes | nothing |
| 11 | bd4590e2c | A name that didn't go through is there again to keep, change or put back | nothing, but **see 1**: 648eec94d is in the same file |
| 12 | 3622eb125 | The cloud account's test doesn't leave React waiting on a name's answer | bd4590e2c, whose test it mends |
| 13 | f576ca696 | A command that wasn't kept is there to add again, and an account's later change outlives an earlier one's answer | nothing, but **see 2**: bd4590e2c is in the same file |
| 14 | 3bba068a6 | What is half written in a card of the thread is there on coming back to it | a1031de3b, 47de7d576 and 882289ebb: conflicts without them |
| 15 | 172d1b8fa | A comment half written on what a task changed is there on opening it again | 3bba068a6 (`halfWritten.ts`) and 6f6c2a5d1 |
| 16 | 81a81013a | A checkout's question and a step held start afresh where the answer didn't go through | 172d1b8fa, 3bba068a6 and 882289ebb, and **see 3**; lowers `measures.json` by one |
| 17 | 19f2be178 | The outputs' test doubles say a skipped review went through | 81a81013a, whose types it mends in a test: the two land together |
| 18 | 52d1a6ff6 | What a person is writing stays as they ask the lead from a task's outputs | nothing |
| 19 | d2e7b0c16 | Enter takes the row the arrows are on, whatever the list does meanwhile | nothing |
| 20 | 3b4e7c718 | A press refused late says nothing of the one made after it | nothing |
| 21 | cdd689c00 | An agent's command is being saved until its own answer, and its form keeps what is written since | nothing |
| 22 | c983fea07 | Something to run being written stays open as the one before it is kept, and a naming pattern as another is set | nothing |
| 23 | 46f0f0a25 | The welcome's scene is drawn at no size in a frame with no room, never upside down | nothing |
| 24 | 6c8aa2462 | What is written in a chat that doesn't start comes back with the words it began with | nothing |
| 25 | db78f0da3 | An aside started again with its words leaves the person where they went meanwhile | nothing |
| 26 | 5a2348469 | Two pull requests closed at once from Settled each say how their own went | nothing |
| 27 | 6b4c5ffd8 | The question to abandon a plan goes as the plan begins | nothing |
| 28 | a35667ced | A change in two repositories of one name shows each one's files | nothing |
| 29 | 48a2cb21b | The finder prepares a title once, not again each time what it searches changes | nothing |
| 30 | 87ec17fff | Preferences that can't be read are never written over | nothing |
| 31 | 9cec31772 | A worker's host key is added to known_hosts, never written over it | nothing |
| 32 | 10811f2c8 | A worker's preview says its page stopped, and loads it again | nothing |
| 33 | 6e69c40bc | Trying again on a profile in use starts a runtime where the one that said so has gone | nothing |
| 34 | bb9ddeca8 | A page that crashes as it is drawn fails its screenshot or download at once | nothing |
| 35 | ca39b77b5 | A second start leaves an unpacked AppImage's files to the Althar that is open | nothing |
| 36 | 06a712f4a | Althar opened while it quits opens once it has gone | ca39b77b5: conflicts without it, and **see 4** |
| 37 | 65433fd78 | A few bytes in a terminal no longer hold the window: repeats and marks are kept to what a program means | nothing |
| 38 | c09fae7d9 | A new aside's first words take the pictures, files and comments beside them | 19d14c989: conflicts without it |
| 39 | f301447bc | A command or site the sandbox's list didn't keep is there again to add | f576ca696: conflicts without it |

Four need a hand:

1. **bd4590e2c** conflicts in `packages/ui/src/screens/YourAccount/KeptField.tsx`, after 648eec94d. The file as it is with
   both: `git checkout 19f2be178 -- packages/ui/src/screens/YourAccount/KeptField.tsx`.
2. **f576ca696** conflicts in `apps/desktop/src/renderer/shared/account/useCloudAccount.ts`, after bd4590e2c. Take
   f576ca696's file, with `return press({` for `void press({` in `change`, and `setName` and `setHandle` typed
   `=> Promise<boolean>`, under the comment `/** Each says whether it went through. */`. In `useCloudAccount.test.tsx`, its
   new test's four calls become `act(() => void model().setName(…))` and `setHandle(…)`: act waits on a promise given back
   to it, and every test after fails. The shared branch has both files as they should be, but for what else it has.
3. **81a81013a** conflicts on `apps/desktop/e2e/commentAsItChanges.spec.ts`, which main doesn't have: `git rm` it.
4. **06a712f4a** picks cleanly, but what it adds to `apps/desktop/e2e/quit.spec.ts` is written for the shared end-to-end
   driver, below, and fails the type check: put main's back (`git checkout origin/main -- apps/desktop/e2e/quit.spec.ts`,
   then `git commit --amend --no-edit`), and bring its case with the driver.

Left out: 32da6d5f6 (the spec of a comment half written as the file changes) and 727be8bf0 (the questions' spec) stand on
the end-to-end driver both apps share, `apps/desktop/e2e/driver`, and go to main with it. 94565afe2 and 360829bc0 are the
same mend as 3622eb125, made on other branches.

## Checked

The whole stack was made in a worktree on that main. At each commit, the check (types, lint, format) of `packages/ui` and
`apps/desktop`, and the counts that may only fall, pass, but for 81a81013a, whose types the next one mends. At its end, the
tests of every file it touches pass: 237 in 21 files of `packages/ui`, and all 34 files of
`apps/desktop`, `profileInUse.test.tsx` on Node 24 alone, as the repository asks: it doesn't load on 22. Not run: the other
packages' tests, coverage, and the end-to-end specs.
