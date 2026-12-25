# The mends of Electron, for main

What was found in the Electron app and `packages/ui` while the native app was made, each a commit of its own with its test.
They apply in this order to main at c7a466b34, by `git cherry-pick`, with a hand on four of them. "Nothing" means that one
applies to that main by itself as well, whichever of the others are there.

| | Commit | What it mends | Stands on |
|---|---|---|---|
| 1 | 288c70065 | Words an ask, an aside or the instructions can't take join what was written since | nothing |
| 2 | 44988e314 | A runnable dragged while the list changes goes back, and no other moves | nothing |
| 3 | 0b76e6554 | What the person wrote with an answer that didn't go through is there again to send | nothing |
| 4 | ceb1d6e35 | What the person said of a project's note that didn't hold is there again to say | 0b76e6554 (the note form it uses) |
| 5 | 8e6f6f5c1 | What the person changed a goal to is there again where that didn't hold | nothing |
| 6 | 382fad340 | An issue or a review being reworded stays in its form where the save didn't go through | nothing |
| 7 | 572ac6a26 | A permission whose answer didn't go through waits again behind the card in front | 0b76e6554: conflicts without it |
| 8 | 5e6b349fa | A comment being written on a file's lines stays as the agent changes the file | nothing |
| 9 | 8b33b737e | A comment half written on a file's lines is there on coming back from another file | 5e6b349fa: conflicts without it |
| 10 | be1430a72 | What is being written in a preset, a name or a handle stays as an answer comes | nothing |
| 11 | ab9b481f4 | A name that didn't go through is there again to keep, change or put back | nothing, but **see 1**: be1430a72 is in the same file |
| 12 | 0d4e88237 | The cloud account's test doesn't leave React waiting on a name's answer | ab9b481f4, whose test it mends |
| 13 | 40e312b4a | A command that wasn't kept is there to add again, and an account's later change outlives an earlier one's answer | nothing, but **see 2**: ab9b481f4 is in the same file |
| 14 | c49d329e8 | What is half written in a card of the thread is there on coming back to it | 0b76e6554, 382fad340 and 572ac6a26: conflicts without them |
| 15 | ab81b0dd4 | A comment half written on what a task changed is there on opening it again | c49d329e8 (`halfWritten.ts`) and 8b33b737e |
| 16 | 10eadc645 | A checkout's question and a step held start afresh where the answer didn't go through | ab81b0dd4, c49d329e8 and 572ac6a26, and **see 3**; lowers `measures.json` by one |
| 17 | 6c18b4b5e | The outputs' test doubles say a skipped review went through | 10eadc645, whose types it mends in a test: the two land together |
| 18 | ed0d9670b | What a person is writing stays as they ask the lead from a task's outputs | nothing |
| 19 | 2e0e32e2f | Enter takes the row the arrows are on, whatever the list does meanwhile | nothing |
| 20 | cc2e50529 | A press refused late says nothing of the one made after it | nothing |
| 21 | d77737cd9 | An agent's command is being saved until its own answer, and its form keeps what is written since | nothing |
| 22 | f456f7121 | Something to run being written stays open as the one before it is kept, and a naming pattern as another is set | nothing |
| 23 | b44cff24d | The welcome's scene is drawn at no size in a frame with no room, never upside down | nothing |
| 24 | 03e722d2f | What is written in a chat that doesn't start comes back with the words it began with | nothing |
| 25 | 88544e975 | An aside started again with its words leaves the person where they went meanwhile | nothing |
| 26 | e0d61872f | Two pull requests closed at once from Settled each say how their own went | nothing |
| 27 | cfd50967b | The question to abandon a plan goes as the plan begins | nothing |
| 28 | adce8cb4a | A change in two repositories of one name shows each one's files | nothing |
| 29 | 03207322a | The finder prepares a title once, not again each time what it searches changes | nothing |
| 30 | c82d7b9cb | Preferences that can't be read are never written over | nothing |
| 31 | 9516ce823 | A worker's host key is added to known_hosts, never written over it | nothing |
| 32 | 00fe474b0 | A worker's preview says its page stopped, and loads it again | nothing |
| 33 | 4f72f39a1 | Trying again on a profile in use starts a runtime where the one that said so has gone | nothing |
| 34 | a4a131c22 | A page that crashes as it is drawn fails its screenshot or download at once | nothing |
| 35 | 3db23ed94 | A second start leaves an unpacked AppImage's files to the Althar that is open | nothing |
| 36 | e7230cf62 | Althar opened while it quits opens once it has gone | 3db23ed94: conflicts without it, and **see 4** |
| 37 | f3163e08f | A few bytes in a terminal no longer hold the window: repeats and marks are kept to what a program means | nothing |
| 38 | 47c6707b9 | A new aside's first words take the pictures, files and comments beside them | 288c70065: conflicts without it |
| 39 | d2ca86dff | A command or site the sandbox's list didn't keep is there again to add | 40e312b4a: conflicts without it |

Four need a hand:

1. **ab9b481f4** conflicts in `packages/ui/src/screens/YourAccount/KeptField.tsx`, after be1430a72. The file as it is with
   both: `git checkout 6c18b4b5e -- packages/ui/src/screens/YourAccount/KeptField.tsx`.
2. **40e312b4a** conflicts in `apps/desktop/src/renderer/shared/account/useCloudAccount.ts`, after ab9b481f4. Take
   40e312b4a's file, with `return press({` for `void press({` in `change`, and `setName` and `setHandle` typed
   `=> Promise<boolean>`, under the comment `/** Each says whether it went through. */`. In `useCloudAccount.test.tsx`, its
   new test's four calls become `act(() => void model().setName(…))` and `setHandle(…)`: act waits on a promise given back
   to it, and every test after fails. The shared branch has both files as they should be, but for what else it has.
3. **10eadc645** conflicts on `apps/desktop/e2e/commentAsItChanges.spec.ts`, which main doesn't have: `git rm` it.
4. **e7230cf62** picks cleanly, but what it adds to `apps/desktop/e2e/quit.spec.ts` is written for the shared end-to-end
   driver, below, and fails the type check: put main's back (`git checkout origin/main -- apps/desktop/e2e/quit.spec.ts`,
   then `git commit --amend --no-edit`), and bring its case with the driver.

Left out: 96a591b76 (the spec of a comment half written as the file changes) and e478b082e (the questions' spec) stand on
the end-to-end driver both apps share, `apps/desktop/e2e/driver`, and go to main with it. 2604f7545 and e6523c39e are the
same mend as 0d4e88237, made on other branches.

## Checked

The whole stack was made in a worktree on that main. At each commit, the check (types, lint, format) of `packages/ui` and
`apps/desktop`, and the counts that may only fall, pass, but for 10eadc645, whose types the next one mends. At its end, the
tests of every file it touches pass: 237 in 21 files of `packages/ui`, and all 34 files of
`apps/desktop`, `profileInUse.test.tsx` on Node 24 alone, as the repository asks: it doesn't load on 22. Not run: the other
packages' tests, coverage, and the end-to-end specs.
